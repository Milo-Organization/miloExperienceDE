//! Makes a tree out of the tokens of a script.

mod expressions;
mod functions;
mod modules;
mod patterns;
mod statements;

use super::scopes::{Kind, Mark, Owner, Scopes};
use super::tokens::{Place, Problem, Sign, Token, Tokens, sign};
use super::tree::{Import, PassedOn, Script, Statement};
use crate::script::names::{Name, Names, is_reserved, words};
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

type Result<T> = core::result::Result<T, Problem>;

/// How deep things can be in each other, so that the stack is never full.
const DEEPEST: usize = 1500;
/// How big a stack has to be for that.
pub const STACK: usize = 24 << 20;

/// What makes sense in the function that gets read.
#[derive(Clone, Copy, Default)]
struct Mode {
    is_strict: bool,
    is_async: bool,
    is_generator: bool,
    /// "in" ends an expression here, at the start of a "for".
    has_no_in: bool,
}

struct Parser<'a> {
    tokens: Tokens<'a>,
    scopes: Scopes,
    mode: Mode,
    depth: usize,
    /// Places of "(" that do not start an arrow function.
    not_arrows: BTreeSet<usize>,
    imports: Vec<Import>,
    passed_on: Vec<PassedOn>,
    exports: Vec<(Name, Name)>,
    is_module: bool,
}

/// To read something once more in another way.
#[derive(Clone, Copy)]
struct Back(Place, Mark, Mode, usize);

/// Reads a whole script.
pub fn read(text: &str, is_module: bool) -> Result<Script> {
    let mut parser = Parser {
        tokens: Tokens::new(text, Names::new()),
        scopes: Scopes::default(),
        mode: Mode {
            is_strict: is_module,
            is_async: is_module,
            ..Mode::default()
        },
        depth: 0,
        not_arrows: BTreeSet::new(),
        imports: Vec::new(),
        passed_on: Vec::new(),
        exports: Vec::new(),
        is_module,
    };
    let owner = if is_module {
        Owner::Module
    } else {
        Owner::Script
    };
    let scope = parser.scopes.open(owner);
    parser.step()?;
    parser.read_directives()?;
    let mut body = Vec::new();
    while parser.token() != Token::End {
        parser.read_item(&mut body)?;
    }
    parser.scopes.close();
    Ok(Script {
        body,
        scope,
        scopes: parser.scopes,
        names: parser.tokens.names,
        is_strict: parser.mode.is_strict,
        imports: parser.imports,
        passed_on: parser.passed_on,
        exports: parser.exports,
    })
}

impl Parser<'_> {
    fn token(&self) -> Token {
        self.tokens.now.token
    }

    fn step(&mut self) -> Result<()> {
        self.tokens.next()
    }

    fn start(&self) -> usize {
        self.tokens.now.start
    }

    fn problem<T>(&self, text: &str) -> Result<T> {
        Err(self.tokens.problem(text))
    }

    /// Something else should be here.
    fn unexpected<T>(&self) -> Result<T> {
        let now = &self.tokens.now;
        let end = self
            .tokens
            .text
            .floor_char_boundary(now.end.min(now.start + 30));
        let text = &self.tokens.text[now.start..end];
        if text.is_empty() {
            return self.problem("Unexpected end of input");
        }
        self.problem(&format!("Unexpected token '{text}'"))
    }

    fn mark(&self) -> Back {
        Back(self.tokens.now, self.scopes.mark(), self.mode, self.depth)
    }

    fn go_back(&mut self, back: Back) {
        self.tokens.now = back.0;
        self.scopes.go_back(back.1);
        (self.mode, self.depth) = (back.2, back.3);
    }

    fn is(&self, sign: Sign) -> bool {
        self.token() == Token::Sign(sign)
    }

    /// Goes over a sign, if it is here.
    fn eat(&mut self, sign: Sign) -> Result<bool> {
        let is_here = self.is(sign);
        if is_here {
            self.step()?;
        }
        Ok(is_here)
    }

    fn expect(&mut self, sign: Sign) -> Result<()> {
        if self.eat(sign)? {
            return Ok(());
        }
        self.unexpected()
    }

    fn is_word(&self, word: Name) -> bool {
        self.token() == Token::Name(word, false)
    }

    fn eat_word(&mut self, word: Name) -> Result<bool> {
        let is_here = self.is_word(word);
        if is_here {
            self.step()?;
        }
        Ok(is_here)
    }

    fn expect_word(&mut self, word: Name) -> Result<()> {
        if self.eat_word(word)? {
            return Ok(());
        }
        self.unexpected()
    }

    /// The token after this one.
    fn peek(&mut self) -> Result<Place> {
        let now = self.tokens.now;
        self.step()?;
        let next = self.tokens.now;
        self.tokens.now = now;
        Ok(next)
    }

    /// The end of a statement, which the ";" may be missing for.
    fn end_statement(&mut self) -> Result<()> {
        let now = &self.tokens.now;
        let is_end = now.is_new_line || matches!(now.token, Token::End | Token::Sign(END_BLOCK));
        if self.eat(sign(";"))? || is_end {
            return Ok(());
        }
        self.unexpected()
    }

    /// Can a variable have this name here?
    fn is_variable(&self, name: Name) -> bool {
        !is_reserved(name)
            && !(name == words::AWAIT && (self.mode.is_async || self.is_module))
            && !(name == words::YIELD && (self.mode.is_generator || self.mode.is_strict))
    }

    /// Reads the name of a variable.
    fn read_variable(&mut self) -> Result<Name> {
        if let Token::Name(name, _) = self.token()
            && self.is_variable(name)
        {
            self.step()?;
            return Ok(name);
        }
        self.unexpected()
    }

    fn declare(&mut self, name: Name, kind: Kind) -> Result<()> {
        if self.scopes.declare(name, kind) {
            return Ok(());
        }
        let name = String::from_utf16_lossy(self.tokens.names.text(name));
        self.problem(&format!("Identifier '{name}' has already been declared"))
    }

    /// Reads texts at the start of a function, where "use strict" can be.
    fn read_directives(&mut self) -> Result<()> {
        let back = self.tokens.now;
        while let Token::Text(name) = self.token() {
            let is_plain = self.tokens.now.end - self.tokens.now.start == 12;
            if name == words::USE_STRICT && is_plain {
                self.mode.is_strict = true;
            }
            self.step()?;
            if !self.eat(sign(";"))? && !self.tokens.now.is_new_line {
                break;
            }
        }
        // They do nothing, so it does not matter that they are read again.
        self.tokens.now = back;
        Ok(())
    }

    fn go_deeper(&mut self) -> Result<()> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return self.problem("this script is nested too deep");
        }
        Ok(())
    }

    /// Statements up to the "}".
    fn read_statements(&mut self) -> Result<Vec<Statement>> {
        let mut body = Vec::new();
        while !self.is(END_BLOCK) {
            self.read_item(&mut body)?;
        }
        self.step()?;
        Ok(body)
    }
}

const END_BLOCK: Sign = sign("}");
