//! Expressions, which have a value.

use super::super::scopes::Owner;
use super::super::tokens::{Sign, Token, sign};
use super::super::tree::{
    Binary, Call, Expression, FunctionKind, Logic, Pattern, Property, Tagged, Unary,
};
use super::statements::named;
use super::{END_BLOCK, Parser, Result};
use crate::script::names::{Name, words};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// What a sign between two values does.
enum Between {
    Binary(Binary),
    Logic(Logic),
}

/// Also returns how strongly it holds its sides together.
fn between(token: Token) -> Option<(u8, Between)> {
    macro_rules! find {
        ($sign:expr, $($text:literal $level:literal $kind:ident $name:ident,)*) => {
            match $sign {
                $(s if s == const { sign($text) } => ($level, Between::$kind($kind::$name)),)*
                _ => return None,
            }
        };
    }
    Some(match token {
        Token::Name(words::IN, false) => (7, Between::Binary(Binary::In)),
        Token::Name(words::INSTANCEOF, false) => (7, Between::Binary(Binary::InstanceOf)),
        Token::Sign(s) => find!(s,
            "&&" 2 Logic And, "||" 1 Logic Or, "??" 1 Logic Nullish,
            "===" 6 Binary Same, "!==" 6 Binary NotSame, "+" 9 Binary Add,
            "-" 9 Binary Subtract, "*" 10 Binary Multiply, "<" 7 Binary Less,
            ">" 7 Binary Greater, "==" 6 Binary Equal, "!=" 6 Binary NotEqual,
            "/" 10 Binary Divide, "%" 10 Binary Remainder, "&" 5 Binary And,
            "|" 3 Binary Or, "^" 4 Binary Xor, "<=" 7 Binary LessEqual,
            ">=" 7 Binary GreaterEqual, "<<" 8 Binary ShiftLeft,
            ">>" 8 Binary ShiftRight, ">>>" 8 Binary ShiftRightPlain,
            "**" 11 Binary Power,
        ),
        _ => return None,
    })
}

/// Signs such as "+=".
fn changes(sign_here: Sign) -> Option<Between> {
    let rest = match sign_here {
        s if s & 0xFF != u32::from(b'=') || s <= 0xFF => return None,
        s if s == sign("=>") => return None,
        s => s >> 8,
    };
    const NO: [Sign; 7] = [
        sign("="),
        sign("=="),
        sign("!"),
        sign("!="),
        sign("<"),
        sign(">"),
        sign("==="),
    ];
    if NO.contains(&rest) {
        return None;
    }
    between(Token::Sign(rest)).map(|(_, between)| between)
}

impl Parser<'_> {
    pub(super) fn read_expression(&mut self) -> Result<Expression> {
        let first = self.read_assignment()?;
        if !self.is(sign(",")) {
            return Ok(first);
        }
        let mut list = Vec::from([first]);
        while self.eat(sign(","))? {
            list.push(self.read_assignment()?);
        }
        Ok(Expression::Sequence(list))
    }

    /// Reads one with "in" allowed again, because it is in brackets.
    fn read_free<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let had_no_in = core::mem::replace(&mut self.mode.has_no_in, false);
        let result = read(self);
        self.mode.has_no_in = had_no_in;
        result
    }

    /// Is a "=>" right behind this token?
    fn is_before_arrow(&self) -> bool {
        let rest = &self.tokens.text.as_bytes()[self.tokens.now.end..];
        let spaces = rest.iter().take_while(|&&b| b == b' ').count();
        rest[spaces..].starts_with(b"=>")
    }

    pub(super) fn read_assignment(&mut self) -> Result<Expression> {
        self.go_deeper()?;
        let expression = self.read_deeper();
        self.depth -= 1;
        expression
    }

    fn read_deeper(&mut self) -> Result<Expression> {
        match self.token() {
            Token::Name(words::YIELD, false) if self.mode.is_generator => return self.read_yield(),
            Token::Name(words::ASYNC, false) => {
                let next = self.peek()?;
                let is_arrow = match next.token {
                    Token::Sign(s) => s == sign("("),
                    Token::Name(name, _) => name != words::FUNCTION && self.is_variable(name),
                    _ => false,
                };
                if is_arrow
                    && !next.is_new_line
                    && let Some(arrow) = self.try_arrow(true)?
                {
                    return Ok(arrow);
                }
                if self.is_before_arrow()
                    && let Some(arrow) = self.try_arrow(false)?
                {
                    return Ok(arrow);
                }
            }
            Token::Name(name, _) if self.is_before_arrow() && self.is_variable(name) => {
                if let Some(arrow) = self.try_arrow(false)? {
                    return Ok(arrow);
                }
            }
            Token::Sign(s) if s == sign("(") && !self.not_arrows.contains(&self.start()) => {
                if let Some(arrow) = self.try_arrow(false)? {
                    return Ok(arrow);
                }
                self.not_arrows.insert(self.start());
            }
            _ => {}
        }
        let left = self.read_choice()?;
        let Token::Sign(s) = self.token() else {
            return Ok(left);
        };
        if s == sign("=") {
            let target = self.to_pattern(left)?;
            self.step()?;
            let value = self.read_assignment()?;
            let value = named(value, &target);
            return Ok(Expression::Assign(Box::new((target, value))));
        }
        let Some(change) = changes(s) else {
            return Ok(left);
        };
        let Pattern::Target(target) = self.to_pattern(left)? else {
            return self.problem("Invalid left-hand side in assignment");
        };
        self.step()?;
        let value = self.read_assignment()?;
        Ok(match change {
            Between::Binary(kind) => Expression::Change(kind, Box::new((target, value))),
            Between::Logic(kind) => {
                let target = Pattern::Target(target);
                let value = named(value, &target);
                let Pattern::Target(target) = target else {
                    return self.unexpected();
                };
                Expression::ChangeLogic(kind, Box::new((target, value)))
            }
        })
    }

    fn read_yield(&mut self) -> Result<Expression> {
        self.step()?;
        let now = &self.tokens.now;
        let is_end = now.is_new_line
            || match now.token {
                Token::End | Token::Name(words::IN | words::OF, false) => true,
                Token::Sign(s) => [")", "]", "}", ",", ";", ":"].iter().any(|t| s == sign(t)),
                _ => false,
            };
        if is_end {
            return Ok(Expression::Yield(None));
        }
        if self.eat(sign("*"))? {
            return Ok(Expression::YieldAll(Box::new(self.read_assignment()?)));
        }
        Ok(Expression::Yield(Some(Box::new(self.read_assignment()?))))
    }

    fn read_choice(&mut self) -> Result<Expression> {
        let test = self.read_binary(0)?;
        if !self.eat(sign("?"))? {
            return Ok(test);
        }
        let yes = self.read_free(Self::read_assignment)?;
        self.expect(sign(":"))?;
        let no = self.read_assignment()?;
        Ok(Expression::Choice(Box::new((test, yes, no))))
    }

    /// Reads values with signs between them that hold stronger than a level.
    fn read_binary(&mut self, lowest: u8) -> Result<Expression> {
        let mut left = if let Token::Private(name) = self.token() {
            self.step()?;
            self.expect_word(words::IN)?;
            Expression::PrivateIn(name, Box::new(self.read_binary(7)?))
        } else {
            self.read_unary()?
        };
        while let Some((level, kind)) = between(self.token()) {
            let is_no_in = self.mode.has_no_in && self.is_word(words::IN);
            if level <= lowest || is_no_in {
                break;
            }
            self.step()?;
            let is_power = level == 11;
            let right = self.read_binary(if is_power { level - 1 } else { level })?;
            let both = Box::new((left, right));
            left = match kind {
                Between::Binary(kind) => Expression::Binary(kind, both),
                Between::Logic(kind) => Expression::Logic(kind, both),
            };
        }
        Ok(left)
    }

    fn read_unary(&mut self) -> Result<Expression> {
        let kind = match self.token() {
            Token::Sign(s) if s == sign("!") => Unary::Not,
            Token::Sign(s) if s == sign("-") => Unary::Minus,
            Token::Sign(s) if s == sign("+") => Unary::Plus,
            Token::Sign(s) if s == sign("~") => Unary::Invert,
            Token::Sign(s) if s == sign("++") || s == sign("--") => {
                self.step()?;
                let target = self.read_unary()?;
                return self.count(target, s == sign("++"), true);
            }
            Token::Name(words::TYPEOF, false) => Unary::Typeof,
            Token::Name(words::VOID, false) => Unary::Void,
            Token::Name(words::DELETE, false) => Unary::Delete,
            Token::Name(words::AWAIT, false) if self.mode.is_async => {
                self.step()?;
                self.go_deeper()?;
                let value = self.read_unary()?;
                self.depth -= 1;
                return Ok(Expression::Await(Box::new(value)));
            }
            _ => {
                let value = self.read_postfix()?;
                for (text, is_up) in [("++", true), ("--", false)] {
                    if self.is(sign(text)) && !self.tokens.now.is_new_line {
                        self.step()?;
                        return self.count(value, is_up, false);
                    }
                }
                return Ok(value);
            }
        };
        self.step()?;
        self.go_deeper()?;
        let value = self.read_unary()?;
        self.depth -= 1;
        // So that these are simply numbers.
        if let (Unary::Minus, Expression::Number(number)) = (kind, &value) {
            return Ok(Expression::Number(-number));
        }
        Ok(Expression::Unary(kind, Box::new(value)))
    }

    fn count(&mut self, target: Expression, is_up: bool, is_before: bool) -> Result<Expression> {
        let Pattern::Target(target) = self.to_pattern(target)? else {
            return self.problem("Invalid left-hand side expression in postfix operation");
        };
        Ok(Expression::Count {
            is_up,
            is_before,
            target: Box::new(target),
        })
    }

    pub(super) fn read_given(&mut self) -> Result<Vec<Expression>> {
        self.expect(sign("("))?;
        self.read_free(|parser| {
            let mut given = Vec::new();
            while !parser.eat(sign(")"))? {
                given.push(parser.read_spread()?);
                if !parser.is(sign(")")) {
                    parser.expect(sign(","))?;
                }
            }
            Ok(given)
        })
    }

    fn read_spread(&mut self) -> Result<Expression> {
        if self.eat(sign("..."))? {
            return Ok(Expression::Spread(Box::new(self.read_assignment()?)));
        }
        self.read_assignment()
    }

    fn read_new(&mut self) -> Result<Expression> {
        self.step()?;
        if self.eat(sign("."))? {
            self.expect_word(words::TARGET)?;
            self.scopes.use_name(words::NEW_TARGET);
            return Ok(Expression::Name(words::NEW_TARGET));
        }
        self.go_deeper()?;
        let class = if self.is_word(words::NEW) {
            self.read_new()?
        } else {
            let class = self.read_primary()?;
            self.read_parts(class, true)?
        };
        self.depth -= 1;
        let given = if self.is(sign("(")) {
            self.read_given()?
        } else {
            Vec::new()
        };
        Ok(Expression::New(Box::new(class), given))
    }

    /// Reads a value with everything that comes after it, such as ".name" and "(1)".
    pub(super) fn read_postfix(&mut self) -> Result<Expression> {
        let first = if self.is_word(words::NEW) {
            self.read_new()?
        } else {
            self.read_primary()?
        };
        self.read_parts(first, false)
    }

    fn read_parts(&mut self, mut value: Expression, is_new: bool) -> Result<Expression> {
        let mut is_chain = false;
        loop {
            let place = self.start() as u32;
            let Token::Sign(s) = self.token() else {
                break;
            };
            let is_optional = s == sign("?.");
            if s == sign(".") || is_optional {
                if is_optional && is_new {
                    return self.unexpected();
                }
                is_chain |= is_optional;
                self.step()?;
                value = match self.token() {
                    Token::Name(name, _) | Token::Private(name) => {
                        self.step()?;
                        Expression::Member(Box::new(value), name, is_optional, place)
                    }
                    Token::Sign(s) if s == sign("[") && is_optional => {
                        self.read_index(value, true, place)?
                    }
                    Token::Sign(s) if s == sign("(") && is_optional => {
                        let given = self.read_given()?;
                        Expression::Call(Box::new(Call {
                            function: value,
                            given,
                            is_optional,
                            place,
                        }))
                    }
                    _ => return self.unexpected(),
                };
            } else if s == sign("[") {
                value = self.read_index(value, false, place)?;
            } else if s == sign("(") && !is_new {
                let given = self.read_given()?;
                value = Expression::Call(Box::new(Call {
                    function: value,
                    given,
                    is_optional: false,
                    place,
                }));
            } else if s == sign("`") {
                value = self.read_tagged(value)?;
            } else {
                break;
            }
        }
        if is_chain {
            value = Expression::Chain(Box::new(value));
        }
        Ok(value)
    }

    fn read_index(&mut self, of: Expression, is_optional: bool, place: u32) -> Result<Expression> {
        self.step()?;
        let index = self.read_free(Self::read_expression)?;
        self.expect(sign("]"))?;
        if let Expression::Text(name) = index
            && !is_number_like(self.tokens.names.text(name))
        {
            return Ok(Expression::Member(Box::new(of), name, is_optional, place));
        }
        Ok(Expression::Index(Box::new((of, index)), is_optional, place))
    }

    fn read_template(&mut self) -> Result<Expression> {
        let mut texts = Vec::new();
        let mut parts = Vec::new();
        loop {
            let (text, _, is_last) = self.tokens.read_template()?;
            let Some(text) = text else {
                return self.problem("Invalid escape sequence in template");
            };
            texts.push(text);
            if is_last {
                break;
            }
            parts.push(self.read_free(Self::read_expression)?);
            if !self.is(END_BLOCK) {
                return self.unexpected();
            }
        }
        if let [text] = texts[..] {
            return Ok(Expression::Text(text));
        }
        Ok(Expression::Template(texts, parts))
    }

    fn read_tagged(&mut self, tag: Expression) -> Result<Expression> {
        let mut tagged = Tagged {
            tag,
            texts: Vec::new(),
            raw: Vec::new(),
            parts: Vec::new(),
        };
        loop {
            let (text, raw, is_last) = self.tokens.read_template()?;
            tagged.texts.push(text);
            tagged.raw.push(raw);
            if is_last {
                return Ok(Expression::Tagged(Box::new(tagged)));
            }
            let part = self.read_free(Self::read_expression)?;
            tagged.parts.push(part);
            if !self.is(END_BLOCK) {
                return self.unexpected();
            }
        }
    }

    fn read_primary(&mut self) -> Result<Expression> {
        let value = match self.token() {
            Token::Number(number) => Expression::Number(number),
            Token::Text(text) => Expression::Text(text),
            Token::Name(name, is_escaped) => return self.read_word(name, is_escaped),
            Token::Sign(s) if s == sign("(") => {
                self.step()?;
                let value = self.read_free(Self::read_expression)?;
                self.expect(sign(")"))?;
                // What is in brackets does not get left out with the rest.
                return Ok(value);
            }
            Token::Sign(s) if s == sign("[") => return self.read_array(),
            Token::Sign(s) if s == sign("{") => return self.read_object(),
            Token::Sign(s) if s == sign("`") => return self.read_template(),
            Token::Sign(s) if s == sign("/") || s == sign("/=") => {
                let (pattern, flags) = self.tokens.read_pattern()?;
                return Ok(Expression::Pattern(pattern, flags));
            }
            _ => return self.unexpected(),
        };
        self.step()?;
        Ok(value)
    }

    fn read_word(&mut self, name: Name, is_escaped: bool) -> Result<Expression> {
        let value = match name {
            words::TRUE => Expression::True,
            words::FALSE => Expression::False,
            words::NULL => Expression::Null,
            words::THIS => {
                self.scopes.use_name(words::THIS);
                Expression::Name(words::THIS)
            }
            words::FUNCTION => {
                let function = self.read_function(false, FunctionKind::Plain, false)?;
                return Ok(Expression::Function(Box::new(function)));
            }
            words::CLASS => {
                let class = self.read_class(false)?;
                return Ok(Expression::Class(Box::new(class)));
            }
            words::SUPER => return self.read_super(),
            words::IMPORT => {
                self.step()?;
                if self.eat(sign("."))? {
                    self.expect_word(words::META)?;
                    return Ok(Expression::ImportMeta);
                }
                let mut given = self.read_given()?;
                if given.is_empty() {
                    return self.unexpected();
                }
                return Ok(Expression::Import(Box::new(given.swap_remove(0))));
            }
            words::ASYNC if !is_escaped => {
                let next = self.peek()?;
                if next.token == Token::Name(words::FUNCTION, false) && !next.is_new_line {
                    let function = self.read_function(true, FunctionKind::Plain, false)?;
                    return Ok(Expression::Function(Box::new(function)));
                }
                self.scopes.use_name(name);
                Expression::Name(name)
            }
            _ if self.is_variable(name) => {
                self.scopes.use_name(name);
                Expression::Name(name)
            }
            _ => return self.unexpected(),
        };
        self.step()?;
        Ok(value)
    }

    fn read_super(&mut self) -> Result<Expression> {
        self.step()?;
        self.scopes.use_name(words::THIS);
        if self.is(sign("(")) {
            self.scopes.use_name(words::NEW_TARGET);
            self.scopes.use_name(words::SELF);
            return Ok(Expression::SuperCall(self.read_given()?));
        }
        let key = if self.eat(sign("."))? {
            let (Token::Name(name, _) | Token::Private(name)) = self.token() else {
                return self.unexpected();
            };
            self.step()?;
            Expression::Text(name)
        } else {
            self.expect(sign("["))?;
            let key = self.read_free(Self::read_expression)?;
            self.expect(sign("]"))?;
            key
        };
        Ok(Expression::SuperMember(Box::new(key)))
    }

    fn read_array(&mut self) -> Result<Expression> {
        self.step()?;
        self.read_free(|parser| {
            let mut items = Vec::new();
            while !parser.eat(sign("]"))? {
                if parser.eat(sign(","))? {
                    items.push(None);
                    continue;
                }
                items.push(Some(parser.read_spread()?));
                if !parser.is(sign("]")) {
                    parser.expect(sign(","))?;
                }
            }
            Ok(Expression::Array(items))
        })
    }

    fn read_object(&mut self) -> Result<Expression> {
        self.step()?;
        self.read_free(|parser| {
            let mut properties = Vec::new();
            while !parser.eat(END_BLOCK)? {
                let property = if parser.eat(sign("..."))? {
                    Property::Spread(parser.read_assignment()?)
                } else {
                    parser.read_property()?
                };
                properties.push(property);
                if !parser.is(END_BLOCK) {
                    parser.expect(sign(","))?;
                }
            }
            Ok(Expression::Object(properties))
        })
    }

    /// Reads an arrow function, or goes back and returns nothing if it is not one.
    fn try_arrow(&mut self, is_async: bool) -> Result<Option<Expression>> {
        let back = self.mark();
        let start = self.start();
        if is_async {
            self.step()?;
        }
        let scope = self.scopes.open(Owner::Arrow);
        (self.mode.is_async, self.mode.is_generator) = (is_async, false);
        let given = if self.is(sign("(")) {
            self.read_parameters()
        } else {
            self.read_binding(Some(super::super::scopes::Kind::Parameter))
                .map(|name| (Vec::from([(name, None)]), None))
        };
        let is_arrow = self.is(sign("=>")) && !self.tokens.now.is_new_line;
        let (true, Ok(given)) = (is_arrow, given) else {
            self.go_back(back);
            return Ok(None);
        };
        self.step()?;
        let function = self.read_arrow_body(given, scope, start, is_async, back.2)?;
        Ok(Some(Expression::Function(Box::new(function))))
    }
}

/// Can this text be the place of something in a list?
pub(super) fn is_number_like(text: &[u16]) -> bool {
    text.first().is_some_and(|&first| (48..58).contains(&first))
}
