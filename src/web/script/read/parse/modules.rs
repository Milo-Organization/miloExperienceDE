//! What modules get from each other: "import" and "export".

use super::super::scopes::Kind;
use super::super::tokens::{Token, sign};
use super::super::tree::{Expression, Import, PassedOn, Pattern, Statement, VariableKind};
use super::statements::with_name;
use super::{END_BLOCK, Parser, Result};
use crate::script::names::{Name, words};
use alloc::format;
use alloc::vec::Vec;

impl Parser<'_> {
    pub(super) fn read_import(&mut self) -> Result<()> {
        self.step()?;
        let mut names = Vec::new();
        if let Token::Text(from) = self.token() {
            self.step()?;
            return self.end_import(from, names);
        }
        if !self.is(sign("{")) && !self.is(sign("*")) {
            names.push((Some(words::DEFAULT), self.read_variable()?));
            self.eat(sign(","))?;
        }
        if self.eat(sign("*"))? {
            self.expect_word(words::AS)?;
            names.push((None, self.read_variable()?));
        } else if self.eat(sign("{"))? {
            while !self.eat(END_BLOCK)? {
                let name = self.read_shared_name()?;
                let own = if self.eat_word(words::AS)? {
                    self.read_variable()?
                } else {
                    name
                };
                names.push((Some(name), own));
                if !self.is(END_BLOCK) {
                    self.expect(sign(","))?;
                }
            }
        }
        let from = self.read_from()?;
        self.end_import(from, names)
    }

    fn end_import(&mut self, from: Name, names: Vec<(Option<Name>, Name)>) -> Result<()> {
        self.skip_attributes()?;
        for &(_, name) in &names {
            self.declare(name, Kind::Import)?;
        }
        let all = format!("\0module{}", self.imports.len());
        let all = self.tokens.names.add_str(&all);
        self.declare(all, Kind::Let)?;
        self.imports.push(Import { from, all, names });
        self.end_statement()
    }

    fn read_from(&mut self) -> Result<Name> {
        self.expect_word(words::FROM)?;
        let Token::Text(from) = self.token() else {
            return self.unexpected();
        };
        self.step()?;
        Ok(from)
    }

    /// Goes over "with { type: ... }".
    fn skip_attributes(&mut self) -> Result<()> {
        if self.eat_word(words::WITH)? {
            while !self.eat(END_BLOCK)? {
                self.step()?;
            }
        }
        Ok(())
    }

    /// A name that modules use for something, which can be any word or a text.
    fn read_shared_name(&mut self) -> Result<Name> {
        let (Token::Name(name, _) | Token::Text(name)) = self.token() else {
            return self.unexpected();
        };
        self.step()?;
        Ok(name)
    }

    pub(super) fn read_export(&mut self, to: &mut Vec<Statement>) -> Result<()> {
        self.step()?;
        if self.eat(sign("*"))? {
            let name = if self.eat_word(words::AS)? {
                Some(self.read_shared_name()?)
            } else {
                None
            };
            let from = self.read_from()?;
            self.skip_attributes()?;
            let names = Vec::from([(None, name)]);
            self.passed_on.push(PassedOn { from, names });
            return self.end_statement();
        }
        if self.eat(sign("{"))? {
            let mut names = Vec::new();
            while !self.eat(END_BLOCK)? {
                let own = self.read_shared_name()?;
                let name = if self.eat_word(words::AS)? {
                    self.read_shared_name()?
                } else {
                    own
                };
                names.push((own, name));
                if !self.is(END_BLOCK) {
                    self.expect(sign(","))?;
                }
            }
            if self.is_word(words::FROM) {
                let from = self.read_from()?;
                self.skip_attributes()?;
                let names = names.into_iter();
                let names = names.map(|(own, name)| (Some(own), Some(name))).collect();
                self.passed_on.push(PassedOn { from, names });
            } else {
                self.exports.extend(names);
            }
            return self.end_statement();
        }
        if self.eat_word(words::DEFAULT)? {
            return self.read_default_export(to);
        }
        let Some(statement) = self.read_statement()? else {
            return self.unexpected();
        };
        match &statement {
            Statement::Variables(_, list) => {
                for (target, _) in list {
                    self.export_all(target);
                }
            }
            Statement::Function(function) => self.exports.push((function.name, function.name)),
            Statement::Class(class) => self.exports.push((class.name, class.name)),
            _ => return self.unexpected(),
        }
        to.push(statement);
        Ok(())
    }

    fn export_all(&mut self, target: &Pattern) {
        match target {
            Pattern::Target(Expression::Name(name)) => self.exports.push((*name, *name)),
            Pattern::Target(_) => {}
            Pattern::Array(parts, rest) => {
                for (part, _) in parts.iter().flatten() {
                    self.export_all(part);
                }
                rest.iter().for_each(|rest| self.export_all(rest));
            }
            Pattern::Object(parts, rest) => {
                for (_, part, _) in parts {
                    self.export_all(part);
                }
                rest.iter().for_each(|rest| self.export_all(rest));
            }
        }
    }

    fn read_default_export(&mut self, to: &mut Vec<Statement>) -> Result<()> {
        let next = self.peek()?.token;
        let has_name =
            |parser: &Self, next| matches!(next, Token::Name(name, _) if parser.is_variable(name));
        let is_function = self.is_word(words::FUNCTION);
        let is_async = self.is_word(words::ASYNC) && next == Token::Name(words::FUNCTION, false);
        // Functions and classes with a name are variables as well.
        let own = if (is_function || self.is_word(words::CLASS)) && has_name(self, next) {
            self.read_statement()?
        } else if is_async || is_function {
            let back = self.mark();
            let mut count = 1 + usize::from(is_async);
            while count > 0 {
                self.step()?;
                count -= 1;
            }
            self.eat(sign("*"))?;
            let is_named = has_name(self, self.token());
            self.go_back(back);
            if is_named {
                self.read_statement()?
            } else {
                None
            }
        } else {
            None
        };
        match own {
            Some(Statement::Function(function)) => {
                self.exports.push((function.name, words::DEFAULT));
                to.push(Statement::Function(function));
            }
            Some(Statement::Class(class)) => {
                self.exports.push((class.name, words::DEFAULT));
                to.push(Statement::Class(class));
            }
            _ => {
                let value = self.read_assignment()?;
                if !matches!(value, Expression::Function(_) | Expression::Class(_)) {
                    self.end_statement()?;
                }
                let name = words::DEFAULT_EXPORT;
                self.declare(name, Kind::Let)?;
                self.scopes.use_name(name);
                let target = Pattern::Target(Expression::Name(name));
                let value = with_name(value, words::DEFAULT);
                let list = Vec::from([(target, Some(value))]);
                to.push(Statement::Variables(VariableKind::Let, list));
                self.exports.push((name, words::DEFAULT));
            }
        }
        Ok(())
    }
}
