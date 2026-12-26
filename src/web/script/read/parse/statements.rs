//! Statements, which do things one after the other.

use super::super::scopes::{Kind, Owner};
use super::super::tokens::{Token, sign};
use super::super::tree::{
    Each, Expression, For, ForEach, FunctionKind, Pattern, Statement, Switch, Try, VariableKind,
};
use super::{END_BLOCK, Parser, Result};
use crate::script::names::{Name, words};
use alloc::boxed::Box;
use alloc::vec::Vec;

impl Parser<'_> {
    /// Reads a statement or something that a module says about itself.
    pub(super) fn read_item(&mut self, to: &mut Vec<Statement>) -> Result<()> {
        if self.is_module && self.depth == 0 {
            if self.is_word(words::EXPORT) {
                return self.read_export(to);
            }
            if self.is_word(words::IMPORT) {
                let next = self.peek()?.token;
                if !matches!(next, Token::Sign(s) if s == sign("(") || s == sign(".")) {
                    return self.read_import();
                }
            }
        }
        self.depth += 1;
        let statement = self.read_statement();
        self.depth -= 1;
        to.extend(statement?);
        Ok(())
    }

    /// Reads one that is only there if something is true, or again and again.
    fn read_body(&mut self) -> Result<Statement> {
        let statement = self.read_statement()?;
        Ok(statement.unwrap_or(Statement::Expression(Expression::Undefined)))
    }

    /// Returns nothing for a statement that does nothing.
    pub(super) fn read_statement(&mut self) -> Result<Option<Statement>> {
        self.go_deeper()?;
        let statement = self.read_any();
        self.depth -= 1;
        statement
    }

    fn read_any(&mut self) -> Result<Option<Statement>> {
        let word = match self.token() {
            Token::Sign(s) if s == sign(";") => {
                self.step()?;
                return Ok(None);
            }
            Token::Sign(s) if s == sign("{") => {
                let scope = self.scopes.open(Owner::Block);
                self.step()?;
                let body = self.read_statements()?;
                self.scopes.close();
                return Ok(Some(Statement::Block(scope, body)));
            }
            Token::Name(word, false) => word,
            _ => return self.read_simple().map(Some),
        };
        Ok(Some(match word {
            words::VAR => self.read_variables(VariableKind::Var)?,
            words::CONST => self.read_variables(VariableKind::Const)?,
            words::LET if self.is_declaration()? => self.read_variables(VariableKind::Let)?,
            words::FUNCTION => return self.read_declared(false).map(Some),
            words::ASYNC => {
                let next = self.peek()?;
                if next.token == Token::Name(words::FUNCTION, false) && !next.is_new_line {
                    return self.read_declared(true).map(Some);
                }
                self.read_simple()?
            }
            words::CLASS => {
                let class = self.read_class(true)?;
                Statement::Class(Box::new(class))
            }
            words::RETURN => {
                if !self.scopes.is_in_function() {
                    return self.problem("Illegal return statement");
                }
                self.step()?;
                let now = &self.tokens.now;
                let is_end = now.is_new_line
                    || matches!(now.token, Token::End | Token::Sign(END_BLOCK))
                    || self.is(sign(";"));
                let value = if is_end {
                    None
                } else {
                    Some(self.read_expression()?)
                };
                self.end_statement()?;
                Statement::Return(value)
            }
            words::IF => {
                self.step()?;
                let test = self.read_in_brackets()?;
                let then = Box::new(self.read_body()?);
                let other = if self.eat_word(words::ELSE)? {
                    Some(Box::new(self.read_body()?))
                } else {
                    None
                };
                Statement::If(test, then, other)
            }
            words::FOR => self.read_for()?,
            words::WHILE => {
                self.step()?;
                let test = self.read_in_brackets()?;
                Statement::While(test, Box::new(self.read_body()?))
            }
            words::WITH => {
                self.step()?;
                let object = self.read_in_brackets()?;
                let scope = self.scopes.open_with();
                let body = Box::new(self.read_body()?);
                self.scopes.close();
                Statement::With(scope, object, body)
            }
            words::DO => {
                self.step()?;
                let body = Box::new(self.read_body()?);
                self.expect_word(words::WHILE)?;
                let test = self.read_in_brackets()?;
                self.eat(sign(";"))?;
                Statement::DoWhile(body, test)
            }
            words::BREAK | words::CONTINUE => {
                self.step()?;
                let label = match self.token() {
                    Token::Name(label, _)
                        if self.is_variable(label) && !self.tokens.now.is_new_line =>
                    {
                        self.step()?;
                        Some(label)
                    }
                    _ => None,
                };
                self.end_statement()?;
                if word == words::BREAK {
                    Statement::Break(label)
                } else {
                    Statement::Continue(label)
                }
            }
            words::THROW => {
                let place = self.start() as u32;
                self.step()?;
                let value = self.read_expression()?;
                self.end_statement()?;
                Statement::Throw(value, place)
            }
            words::TRY => self.read_try()?,
            words::SWITCH => self.read_switch()?,
            words::DEBUGGER => {
                self.step()?;
                self.end_statement()?;
                return Ok(None);
            }
            _ => self.read_simple()?,
        }))
    }

    /// An expression, or a label with a statement.
    fn read_simple(&mut self) -> Result<Statement> {
        if let Token::Name(name, _) = self.token()
            && self.is_variable(name)
            && self.peek()?.token == Token::Sign(sign(":"))
        {
            self.step()?;
            self.step()?;
            return Ok(Statement::Label(name, Box::new(self.read_body()?)));
        }
        let expression = self.read_expression()?;
        self.end_statement()?;
        Ok(Statement::Expression(expression))
    }

    /// Does "let" start new variables here, or is it a name itself?
    fn is_declaration(&mut self) -> Result<bool> {
        Ok(match self.peek()?.token {
            Token::Name(name, _) => {
                self.is_variable(name) || !matches!(name, words::IN | words::INSTANCEOF)
            }
            Token::Sign(s) => s == sign("[") || s == sign("{"),
            _ => false,
        })
    }

    fn read_in_brackets(&mut self) -> Result<Expression> {
        self.expect(sign("("))?;
        let expression = self.read_expression()?;
        self.expect(sign(")"))?;
        Ok(expression)
    }

    /// A function with a name, as a statement.
    pub(super) fn read_declared(&mut self, is_async: bool) -> Result<Statement> {
        let function = self.read_function(is_async, FunctionKind::Plain, true)?;
        Ok(Statement::Function(Box::new(function)))
    }

    /// Makes the variable for a function that is a statement.
    pub(super) fn declare_function(&mut self, name: Name) {
        let is_block = self.scopes.now().owner == Owner::Block;
        if is_block {
            self.scopes.declare(name, Kind::Let);
        }
        // In old scripts, functions in a block can be seen from everywhere in the
        // function around it.
        if !is_block || !self.mode.is_strict {
            self.scopes.declare(name, Kind::Var);
        }
        self.scopes.use_name(name);
    }

    pub(super) fn read_variables(&mut self, kind: VariableKind) -> Result<Statement> {
        self.step()?;
        let list = self.read_variable_list(kind, false)?;
        self.end_statement()?;
        Ok(Statement::Variables(kind, list))
    }

    fn read_variable_list(
        &mut self,
        kind: VariableKind,
        is_loop: bool,
    ) -> Result<Vec<(Pattern, Option<Expression>)>> {
        let mut list = Vec::new();
        loop {
            let target = self.read_binding(Some(kind.into()))?;
            let value = if self.eat(sign("="))? {
                let value = self.read_assignment()?;
                Some(named(value, &target))
            } else {
                let needs_value =
                    kind == VariableKind::Const || !matches!(target, Pattern::Target(_));
                if needs_value && !is_loop {
                    return self.problem("Missing initializer in declaration");
                }
                None
            };
            list.push((target, value));
            if !self.eat(sign(","))? {
                return Ok(list);
            }
        }
    }

    fn read_for(&mut self) -> Result<Statement> {
        self.step()?;
        let is_await = self.eat_word(words::AWAIT)?;
        self.expect(sign("("))?;
        let scope = self.scopes.open(Owner::Block);
        let kind = match self.token() {
            Token::Name(words::VAR, false) => Some(VariableKind::Var),
            Token::Name(words::CONST, false) => Some(VariableKind::Const),
            Token::Name(words::LET, false) if self.is_declaration()? => Some(VariableKind::Let),
            _ => None,
        };
        let had_no_in = core::mem::replace(&mut self.mode.has_no_in, true);
        let mut start = None;
        let mut target = None;
        if let Some(kind) = kind {
            self.step()?;
            let mut list = self.read_variable_list(kind, true)?;
            let is_each = self.is_word(words::OF) || self.is_word(words::IN);
            if is_each && list.len() == 1 {
                target = list.pop().map(|(target, _)| target);
            } else {
                start = Some(Statement::Variables(kind, list));
            }
        } else if !self.is(sign(";")) {
            let expression = self.read_expression()?;
            if self.is_word(words::OF) || self.is_word(words::IN) {
                target = Some(self.to_pattern(expression)?);
            } else {
                start = Some(Statement::Expression(expression));
            }
        }
        self.mode.has_no_in = had_no_in;
        let statement = if let Some(target) = target {
            let each = match (self.eat_word(words::IN)?, is_await) {
                (true, _) => Each::In,
                (_, true) => Each::AwaitOf,
                _ => Each::Of,
            };
            let over = if each == Each::In {
                self.read_expression()?
            } else {
                self.expect_word(words::OF)?;
                self.read_assignment()?
            };
            self.expect(sign(")"))?;
            let body = self.read_body()?;
            Statement::ForEach(Box::new(ForEach {
                scope,
                kind: each,
                variable: kind,
                target,
                over,
                body,
            }))
        } else {
            self.expect(sign(";"))?;
            let mut part = |end| {
                let part = if self.is(sign(end)) {
                    None
                } else {
                    Some(self.read_expression()?)
                };
                self.expect(sign(end))?;
                Ok(part)
            };
            let test = part(";")?;
            let step = part(")")?;
            let body = self.read_body()?;
            Statement::For(Box::new(For {
                scope,
                start,
                test,
                step,
                body,
            }))
        };
        self.scopes.close();
        Ok(statement)
    }

    fn read_try(&mut self) -> Result<Statement> {
        self.step()?;
        let block = |parser: &mut Self| {
            let scope = parser.scopes.open(Owner::Block);
            parser.expect(sign("{"))?;
            let body = parser.read_statements()?;
            parser.scopes.close();
            Ok((scope, body))
        };
        let (scope, body) = block(self)?;
        let catch = if self.eat_word(words::CATCH)? {
            let scope = self.scopes.open(Owner::Block);
            let target = if self.eat(sign("("))? {
                let target = self.read_binding(Some(Kind::Let))?;
                self.expect(sign(")"))?;
                Some(target)
            } else {
                None
            };
            self.expect(sign("{"))?;
            let body = self.read_statements()?;
            self.scopes.close();
            Some((scope, target, body))
        } else {
            None
        };
        let finally = if self.eat_word(words::FINALLY)? {
            Some(block(self)?)
        } else {
            None
        };
        if catch.is_none() && finally.is_none() {
            return self.problem("Missing catch or finally after try");
        }
        Ok(Statement::Try(Box::new(Try {
            scope,
            body,
            catch,
            finally,
        })))
    }

    fn read_switch(&mut self) -> Result<Statement> {
        self.step()?;
        let value = self.read_in_brackets()?;
        self.expect(sign("{"))?;
        let scope = self.scopes.open(Owner::Block);
        let mut cases = Vec::new();
        while !self.eat(END_BLOCK)? {
            let test = if self.eat_word(words::DEFAULT)? {
                None
            } else {
                self.expect_word(words::CASE)?;
                Some(self.read_expression()?)
            };
            self.expect(sign(":"))?;
            let mut body = Vec::new();
            let is_end = |parser: &Self| {
                parser.is(END_BLOCK)
                    || parser.is_word(words::CASE)
                    || parser.is_word(words::DEFAULT)
            };
            while !is_end(self) {
                self.read_item(&mut body)?;
            }
            cases.push((test, body));
        }
        self.scopes.close();
        Ok(Statement::Switch(Box::new(Switch {
            scope,
            value,
            cases,
        })))
    }
}

/// Functions without a name get the one of what they go into.
pub(super) fn named(value: Expression, target: &Pattern) -> Expression {
    match target {
        Pattern::Target(Expression::Name(name)) => with_name(value, *name),
        _ => value,
    }
}

pub(super) fn with_name(mut value: Expression, name: Name) -> Expression {
    match &mut value {
        Expression::Function(function) if function.name == words::EMPTY_TEXT => {
            function.name = name;
        }
        Expression::Class(class) if class.name == words::EMPTY_TEXT => class.name = name,
        _ => {}
    }
    value
}
