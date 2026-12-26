//! Patterns, which take values apart: "{a, b: [c]} = x".

use super::super::scopes::Kind;
use super::super::tokens::{Token, sign};
use super::super::tree::{Expression, Key, Pattern, Property};
use super::statements::named;
use super::{END_BLOCK, Parser, Result};
use alloc::boxed::Box;
use alloc::vec::Vec;

impl Parser<'_> {
    /// Reads new variables. Each gets declared, if there is a kind for that.
    pub(super) fn read_binding(&mut self, kind: Option<Kind>) -> Result<Pattern> {
        self.go_deeper()?;
        let pattern = if self.eat(sign("["))? {
            self.read_array_binding(kind)
        } else if self.eat(sign("{"))? {
            self.read_object_binding(kind)
        } else {
            let name = self.read_variable()?;
            if let Some(kind) = kind {
                self.declare(name, kind)?;
            }
            self.scopes.use_name(name);
            Ok(Pattern::Target(Expression::Name(name)))
        };
        self.depth -= 1;
        pattern
    }

    /// Reads what a part of a pattern uses if there is nothing.
    pub(super) fn read_default(&mut self, target: &Pattern) -> Result<Option<Expression>> {
        if !self.eat(sign("="))? {
            return Ok(None);
        }
        let had_no_in = core::mem::replace(&mut self.mode.has_no_in, false);
        let value = self.read_assignment()?;
        self.mode.has_no_in = had_no_in;
        Ok(Some(named(value, target)))
    }

    fn read_array_binding(&mut self, kind: Option<Kind>) -> Result<Pattern> {
        let mut parts = Vec::new();
        let mut rest = None;
        while !self.eat(sign("]"))? {
            if self.eat(sign(","))? {
                parts.push(None);
                continue;
            }
            if self.eat(sign("..."))? {
                rest = Some(Box::new(self.read_binding(kind)?));
                self.eat(sign(","))?;
                self.expect(sign("]"))?;
                break;
            }
            let target = self.read_binding(kind)?;
            let default = self.read_default(&target)?;
            parts.push(Some((target, default)));
            if !self.is(sign("]")) {
                self.expect(sign(","))?;
            }
        }
        Ok(Pattern::Array(parts, rest))
    }

    fn read_object_binding(&mut self, kind: Option<Kind>) -> Result<Pattern> {
        let mut parts = Vec::new();
        let mut rest = None;
        while !self.eat(END_BLOCK)? {
            if self.eat(sign("..."))? {
                rest = Some(Box::new(self.read_binding(kind)?));
                self.eat(sign(","))?;
                self.expect(END_BLOCK)?;
                break;
            }
            let name = match self.token() {
                Token::Name(name, _) if self.is_variable(name) => Some(name),
                _ => None,
            };
            let key = self.read_key()?;
            let target = if self.eat(sign(":"))? {
                self.read_binding(kind)?
            } else if let Some(name) = name {
                if let Some(kind) = kind {
                    self.declare(name, kind)?;
                }
                self.scopes.use_name(name);
                Pattern::Target(Expression::Name(name))
            } else {
                return self.unexpected();
            };
            let default = self.read_default(&target)?;
            parts.push((key, target, default));
            if !self.is(END_BLOCK) {
                self.expect(sign(","))?;
            }
        }
        Ok(Pattern::Object(parts, rest))
    }

    /// Something that was read as a value turns out to be a pattern.
    pub(super) fn to_pattern(&mut self, expression: Expression) -> Result<Pattern> {
        Ok(match expression {
            Expression::Name(_)
            | Expression::Member(_, _, false, _)
            | Expression::Index(_, false, _)
            | Expression::SuperMember(_) => Pattern::Target(expression),
            Expression::Array(items) => {
                let mut parts = Vec::new();
                let mut rest = None;
                for item in items {
                    match item {
                        None => parts.push(None),
                        Some(Expression::Spread(inner)) => {
                            rest = Some(Box::new(self.to_pattern(*inner)?));
                        }
                        Some(item) => parts.push(Some(self.to_part(item)?)),
                    }
                }
                Pattern::Array(parts, rest)
            }
            Expression::Object(properties) => {
                let mut parts = Vec::new();
                let mut rest = None;
                for property in properties {
                    match property {
                        Property::Value(key, Expression::ShortDefault(name, value)) => {
                            let target = Pattern::Target(Expression::Name(name));
                            let value = named(*value, &target);
                            parts.push((key, target, Some(value)));
                        }
                        Property::Value(key, value) => {
                            let (target, default) = self.to_part(value)?;
                            parts.push((key, target, default));
                        }
                        Property::Prototype(value) => {
                            let (target, default) = self.to_part(value)?;
                            let key = Key::Name(crate::script::names::words::PROTO);
                            parts.push((key, target, default));
                        }
                        Property::Spread(value) => {
                            rest = Some(Box::new(self.to_pattern(value)?));
                        }
                        Property::Method(..) => {
                            return self.problem("Invalid destructuring assignment target");
                        }
                    }
                }
                Pattern::Object(parts, rest)
            }
            _ => return self.problem("Invalid left-hand side in assignment"),
        })
    }

    fn to_part(&mut self, expression: Expression) -> Result<(Pattern, Option<Expression>)> {
        Ok(match expression {
            Expression::Assign(both) => (both.0, Some(both.1)),
            other => (self.to_pattern(other)?, None),
        })
    }
}
