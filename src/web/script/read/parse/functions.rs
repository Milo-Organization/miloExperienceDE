//! Functions, classes and what objects are written with.

use super::super::scopes::{Kind, Owner, ScopeId};
use super::super::tokens::{Token, sign};
use super::super::tree::{
    Access, Class, Expression, Function, FunctionKind, Key, Method, Pattern, Property, Statement,
};
use super::expressions::is_number_like;
use super::statements::with_name;
use super::{END_BLOCK, Mode, Parser, Result};
use crate::script::names::{Name, words};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// What a function gets, and where all the rest of it goes.
type Parameters = (Vec<(Pattern, Option<Expression>)>, Option<Pattern>);

impl Parser<'_> {
    pub(super) fn read_parameters(&mut self) -> Result<Parameters> {
        self.expect(sign("("))?;
        self.mode.has_no_in = false;
        let mut parameters = Vec::new();
        let mut rest = None;
        while !self.eat(sign(")"))? {
            if self.eat(sign("..."))? {
                rest = Some(self.read_binding(Some(Kind::Parameter))?);
                self.expect(sign(")"))?;
                break;
            }
            let target = self.read_binding(Some(Kind::Parameter))?;
            let default = self.read_default(&target)?;
            parameters.push((target, default));
            if !self.is(sign(")")) {
                self.expect(sign(","))?;
            }
        }
        Ok((parameters, rest))
    }

    /// Reads a function from its "(" on, while its scope is already open.
    fn read_rest(
        &mut self,
        name: Name,
        scope: ScopeId,
        kind: FunctionKind,
        start: usize,
        (is_async, is_generator): (bool, bool),
    ) -> Result<Function> {
        let mode = self.mode;
        self.mode = Mode {
            is_strict: mode.is_strict,
            is_async,
            is_generator,
            has_no_in: false,
        };
        let (parameters, rest) = self.read_parameters()?;
        if !self.is(sign("{")) {
            return self.unexpected();
        }
        self.step()?;
        self.read_directives()?;
        self.go_deeper()?;
        let body = self.read_statements_until_end()?;
        self.depth -= 1;
        let is_strict = self.mode.is_strict;
        let end = self.tokens.now.end;
        self.mode = mode;
        self.step()?;
        self.scopes.close();
        Ok(Function {
            name,
            parameters,
            rest,
            body,
            scope,
            kind,
            is_async,
            is_generator,
            is_strict,
            has_own_name: false,
            text: (start as u32, end as u32),
        })
    }

    /// Stays at the "}", because what comes next depends on what is around it.
    fn read_statements_until_end(&mut self) -> Result<Vec<Statement>> {
        let mut body = Vec::new();
        while !self.is(END_BLOCK) {
            self.read_item(&mut body)?;
        }
        Ok(body)
    }

    /// Reads one that starts with "function" or "async function".
    pub(super) fn read_function(
        &mut self,
        is_async: bool,
        kind: FunctionKind,
        is_statement: bool,
    ) -> Result<Function> {
        let start = self.start();
        if is_async {
            self.step()?;
        }
        self.step()?;
        let is_generator = self.eat(sign("*"))?;
        let mut name = words::EMPTY_TEXT;
        if let Token::Name(own, _) = self.token() {
            // The name of a statement belongs to what is around it.
            let is_good = self.is_variable(own) || (!is_statement && own == words::YIELD);
            if !is_good {
                return self.unexpected();
            }
            name = own;
            self.step()?;
        } else if is_statement {
            return self.unexpected();
        }
        if is_statement {
            self.declare_function(name);
        }
        let scope = self.scopes.open(Owner::Function);
        let has_own_name = !is_statement && name != words::EMPTY_TEXT;
        if has_own_name {
            self.declare(name, Kind::OwnName)?;
        }
        let mut function = self.read_rest(name, scope, kind, start, (is_async, is_generator))?;
        function.has_own_name = has_own_name;
        Ok(function)
    }

    pub(super) fn read_arrow_body(
        &mut self,
        (parameters, rest): Parameters,
        scope: ScopeId,
        start: usize,
        is_async: bool,
        mode: Mode,
    ) -> Result<Function> {
        let body;
        let mut is_strict = mode.is_strict;
        self.mode.has_no_in = mode.has_no_in;
        let is_block = self.is(sign("{"));
        if is_block {
            self.mode.has_no_in = false;
            self.step()?;
            self.read_directives()?;
            body = self.read_statements_until_end()?;
            is_strict = self.mode.is_strict;
        } else {
            let value = self.read_assignment()?;
            body = Vec::from([Statement::Return(Some(value))]);
        }
        let end = if is_block {
            self.tokens.now.end
        } else {
            self.tokens.now.last_end
        };
        self.mode = mode;
        if is_block {
            self.step()?;
        }
        self.scopes.close();
        Ok(Function {
            name: words::EMPTY_TEXT,
            parameters,
            rest,
            body,
            scope,
            kind: FunctionKind::Arrow,
            is_async,
            is_generator: false,
            is_strict,
            has_own_name: false,
            text: (start as u32, end as u32),
        })
    }

    /// Reads the name of a property.
    pub(super) fn read_key(&mut self) -> Result<Key> {
        let key = match self.token() {
            Token::Name(name, _) | Token::Private(name) => Key::Name(name),
            Token::Text(name) if is_number_like(self.tokens.names.text(name)) => {
                Key::Computed(Expression::Text(name))
            }
            Token::Text(name) => Key::Name(name),
            Token::Number(number) => Key::Computed(Expression::Number(number)),
            Token::Sign(s) if s == sign("[") => {
                self.step()?;
                let had_no_in = core::mem::replace(&mut self.mode.has_no_in, false);
                let key = self.read_assignment()?;
                self.mode.has_no_in = had_no_in;
                if !self.is(sign("]")) {
                    return self.unexpected();
                }
                match key {
                    Expression::Text(name) if !is_number_like(self.tokens.names.text(name)) => {
                        Key::Name(name)
                    }
                    key => Key::Computed(key),
                }
            }
            _ => return self.unexpected(),
        };
        self.step()?;
        Ok(key)
    }

    /// Is the word before this token only a name, and does not say what comes next?
    fn is_after_key(&self) -> bool {
        match self.token() {
            Token::Sign(s) => ["(", ":", ",", "}", "=", ";"].iter().any(|t| s == sign(t)),
            Token::End => true,
            _ => false,
        }
    }

    /// Goes over "async", "*", "get" and "set" in front of a name.
    fn read_kind(&mut self) -> Result<(bool, bool, Access, Option<Key>)> {
        let mut is_async = false;
        let mut access = Access::Value;
        if let Token::Name(word @ (words::ASYNC | words::GET | words::SET), false) = self.token() {
            self.step()?;
            let is_line = self.tokens.now.is_new_line && word == words::ASYNC;
            if self.is_after_key() || is_line {
                return Ok((false, false, access, Some(Key::Name(word))));
            }
            match word {
                words::ASYNC => is_async = true,
                words::GET => access = Access::Get,
                _ => access = Access::Set,
            }
        }
        let is_generator = self.eat(sign("*"))?;
        Ok((is_async, is_generator, access, None))
    }

    fn read_method(
        &mut self,
        key: &Key,
        kind: FunctionKind,
        start: usize,
        what: (bool, bool),
        access: Access,
    ) -> Result<Function> {
        let scope = self.scopes.open(Owner::Function);
        let name = match key {
            Key::Name(name) => *name,
            Key::Computed(_) => words::EMPTY_TEXT,
        };
        let name = match access {
            Access::Value => name,
            Access::Get | Access::Set => {
                let start = if access == Access::Get { "get" } else { "set" };
                let name = String::from_utf16_lossy(self.tokens.names.text(name));
                self.tokens.names.add_str(&format!("{start} {name}"))
            }
        };
        self.read_rest(name, scope, kind, start, what)
    }

    pub(super) fn read_property(&mut self) -> Result<Property> {
        let start = self.start();
        let first = self.token();
        let (is_async, is_generator, access, key) = self.read_kind()?;
        let key = match key {
            Some(key) => key,
            None => self.read_key()?,
        };
        if self.is(sign("(")) || is_async || is_generator || access != Access::Value {
            let kind = FunctionKind::Method;
            let method = self.read_method(&key, kind, start, (is_async, is_generator), access)?;
            return Ok(Property::Method(key, Box::new(method), access));
        }
        if self.eat(sign(":"))? {
            let value = self.read_assignment()?;
            return Ok(match key {
                Key::Name(words::PROTO) if !matches!(first, Token::Sign(_)) => {
                    Property::Prototype(value)
                }
                Key::Name(name) => Property::Value(key, with_name(value, name)),
                key => Property::Value(key, value),
            });
        }
        let Token::Name(name, _) = first else {
            return self.unexpected();
        };
        if !self.is_variable(name) {
            return self.unexpected();
        }
        self.scopes.use_name(name);
        let value = if self.eat(sign("="))? {
            Expression::ShortDefault(name, Box::new(self.read_assignment()?))
        } else {
            Expression::Name(name)
        };
        Ok(Property::Value(key, value))
    }

    /// Reads a class. The name of one that is a statement is a variable.
    pub(super) fn read_class(&mut self, is_statement: bool) -> Result<Class> {
        let start = self.start();
        self.step()?;
        let had_strict = core::mem::replace(&mut self.mode.is_strict, true);
        let mut name = words::EMPTY_TEXT;
        if !self.is_word(words::EXTENDS) && !self.is(sign("{")) {
            name = self.read_variable()?;
            if is_statement {
                self.declare(name, Kind::Let)?;
                self.scopes.use_name(name);
            }
        } else if is_statement {
            return self.unexpected();
        }
        let scope = self.scopes.open(Owner::Block);
        if name != words::EMPTY_TEXT {
            self.declare(name, Kind::Const)?;
            self.scopes.use_name(name);
        }
        let parent = if self.eat_word(words::EXTENDS)? {
            Some(self.read_postfix()?)
        } else {
            None
        };
        let mut class = Class {
            name,
            scope,
            constructor: None,
            methods: Vec::new(),
            fields: None,
            start: None,
            keys: Vec::new(),
            parent,
            text: (0, 0),
        };
        let place = self.start();
        self.expect(sign("{"))?;
        let mode = self.mode;
        let mut own = Vec::new();
        let mut shared = Vec::new();
        let fields = self.open_fields();
        let first = self.open_fields();
        while !self.is(END_BLOCK) {
            if !self.eat(sign(";"))? {
                self.read_member(&mut class, (fields, &mut own), (first, &mut shared))?;
            }
        }
        for (id, body, to) in [
            (fields, own, &mut class.fields),
            (first, shared, &mut class.start),
        ] {
            self.scopes.enter(id);
            self.scopes.close();
            if !body.is_empty() {
                *to = Some(Box::new(Function {
                    name: words::EMPTY_TEXT,
                    parameters: Vec::new(),
                    rest: None,
                    body,
                    scope: id,
                    kind: FunctionKind::Method,
                    is_async: false,
                    is_generator: false,
                    is_strict: true,
                    has_own_name: false,
                    text: (place as u32, place as u32),
                }));
            }
        }
        self.mode = mode;
        self.mode.is_strict = had_strict;
        class.text = (start as u32, self.tokens.now.end as u32);
        self.step()?;
        self.scopes.close();
        Ok(class)
    }

    fn open_fields(&mut self) -> ScopeId {
        let scope = self.scopes.open(Owner::Function);
        self.scopes.use_name(words::THIS);
        self.scopes.leave_open();
        scope
    }

    fn read_member(
        &mut self,
        class: &mut Class,
        (fields, own): (ScopeId, &mut Vec<Statement>),
        (first, shared): (ScopeId, &mut Vec<Statement>),
    ) -> Result<()> {
        let mut start = self.start();
        let mut is_static = false;
        let mut key = None;
        if self.is_word(words::STATIC) {
            self.step()?;
            if self.is_after_key() {
                key = Some(Key::Name(words::STATIC));
            } else {
                is_static = true;
                start = self.start();
            }
        }
        if is_static && self.is(sign("{")) {
            self.scopes.enter(first);
            let mode = self.mode;
            (self.mode.is_async, self.mode.is_generator) = (false, false);
            let block = self.read_statement();
            self.mode = mode;
            self.scopes.enter(class.scope);
            shared.extend(block?);
            return Ok(());
        }
        let mut what = (false, false);
        let mut access = Access::Value;
        if key.is_none() {
            let kind = self.read_kind()?;
            (what, access) = ((kind.0, kind.1), kind.2);
            key = kind.3;
        }
        let key = match key {
            Some(key) => key,
            None => self.read_key()?,
        };
        if self.is(sign("(")) {
            let is_constructor = !is_static
                && access == Access::Value
                && matches!(key, Key::Name(words::CONSTRUCTOR));
            if is_constructor {
                let kind = if class.parent.is_some() {
                    FunctionKind::Derived
                } else {
                    FunctionKind::Constructor
                };
                let mut function = self.read_method(&key, kind, start, what, access)?;
                function.name = class.name;
                class.constructor = Some(Box::new(function));
                return Ok(());
            }
            let kind = FunctionKind::Method;
            let function = self.read_method(&key, kind, start, what, access)?;
            class.methods.push(Method {
                key,
                function: Box::new(function),
                access,
                is_static,
            });
            return Ok(());
        }
        // A field. Its name only gets worked out once, when the class is made.
        let (scope, to) = if is_static {
            (first, shared)
        } else {
            (fields, own)
        };
        let key = match key {
            Key::Computed(value)
                if !matches!(value, Expression::Text(_) | Expression::Number(_)) =>
            {
                let name = format!("\0key{}", class.keys.len());
                let name = self.tokens.names.add_str(&name);
                self.declare(name, Kind::Let)?;
                class.keys.push((name, value));
                self.scopes.enter(scope);
                self.scopes.use_name(name);
                self.scopes.enter(class.scope);
                Key::Computed(Expression::Name(name))
            }
            key => key,
        };
        let value = if self.eat(sign("="))? {
            self.scopes.enter(scope);
            let mode = self.mode;
            (self.mode.is_async, self.mode.is_generator) = (false, false);
            let value = self.read_assignment();
            self.mode = mode;
            self.scopes.enter(class.scope);
            let value = value?;
            Some(match key {
                Key::Name(name) => with_name(value, name),
                Key::Computed(_) => value,
            })
        } else {
            None
        };
        to.push(Statement::Field(key, value));
        self.end_statement()
    }
}
