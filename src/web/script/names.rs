//! Names and other texts of scripts, each kept only once and known by its number.

use alloc::sync::Arc;
use alloc::vec::Vec;

/// Which text of a `Names`.
pub type Name = u32;

const EMPTY: u32 = u32::MAX;

/// Texts with a number for each. The same text always has the same number.
#[derive(Clone)]
pub struct Names {
    texts: Vec<Arc<[u16]>>,
    /// Where to look for a text, by its hash. Never full.
    slots: Vec<u32>,
}

pub fn hash(text: &[u16]) -> u32 {
    let mut hash: u32 = 0x811C_9DC5;
    for &unit in text {
        hash = (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193);
    }
    hash ^ hash >> 15
}

impl Names {
    pub fn new() -> Self {
        let mut names = Self {
            texts: Vec::new(),
            slots: alloc::vec![EMPTY; 512],
        };
        for word in words::ALL {
            names.add_str(word);
        }
        names
    }

    fn find(&self, text: &[u16]) -> Result<Name, usize> {
        let mask = self.slots.len() - 1;
        let mut place = hash(text) as usize & mask;
        loop {
            match self.slots[place] {
                EMPTY => return Err(place),
                name if *self.texts[name as usize] == *text => return Ok(name),
                _ => place = (place + 1) & mask,
            }
        }
    }

    pub fn add(&mut self, text: &[u16]) -> Name {
        let place = match self.find(text) {
            Ok(name) => return name,
            Err(place) => place,
        };
        let name = self.texts.len() as Name;
        self.texts.push(text.into());
        self.slots[place] = name;
        if self.texts.len() * 2 > self.slots.len() {
            self.grow();
        }
        name
    }

    fn grow(&mut self) {
        let size = self.slots.len() * 2;
        self.slots.clear();
        self.slots.resize(size, EMPTY);
        for (name, text) in self.texts.iter().enumerate() {
            let mut place = hash(text) as usize & (size - 1);
            while self.slots[place] != EMPTY {
                place = (place + 1) & (size - 1);
            }
            self.slots[place] = name as u32;
        }
    }

    pub fn add_str(&mut self, text: &str) -> Name {
        let mut short = [0; 64];
        if text.is_ascii() && text.len() <= short.len() {
            for (unit, byte) in short.iter_mut().zip(text.bytes()) {
                *unit = u16::from(byte);
            }
            return self.add(&short[..text.len()]);
        }
        self.add(&text.encode_utf16().collect::<Vec<_>>())
    }

    pub fn text(&self, name: Name) -> &[u16] {
        &self.texts[name as usize]
    }

    /// The same, to keep it.
    pub fn shared(&self, name: Name) -> Arc<[u16]> {
        self.texts[name as usize].clone()
    }

    pub fn len(&self) -> usize {
        self.texts.len()
    }
}

/// Words that the engine knows. They are the first ones in every `Names`, so that
/// their numbers never change.
macro_rules! words {
    ($($name:ident = $text:literal,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        enum Number { $($name,)* COUNT }
        #[allow(dead_code)]
        pub mod words {
            use super::{Name, Number};
            $(pub const $name: Name = Number::$name as Name;)*
            pub const COUNT: Name = Number::COUNT as Name;
            pub const ALL: &[&str] = &[$($text,)*];
        }
    };
}

words! {
    // The first ones, up to "with", can never be names of variables.
    BREAK = "break",
    CASE = "case",
    CATCH = "catch",
    CLASS = "class",
    CONST = "const",
    CONTINUE = "continue",
    DEBUGGER = "debugger",
    DEFAULT = "default",
    DELETE = "delete",
    DO = "do",
    ELSE = "else",
    EXPORT = "export",
    EXTENDS = "extends",
    FALSE = "false",
    FINALLY = "finally",
    FOR = "for",
    FUNCTION = "function",
    IF = "if",
    IMPORT = "import",
    IN = "in",
    INSTANCEOF = "instanceof",
    NEW = "new",
    NULL = "null",
    RETURN = "return",
    SUPER = "super",
    SWITCH = "switch",
    THIS = "this",
    THROW = "throw",
    TRUE = "true",
    TRY = "try",
    TYPEOF = "typeof",
    VAR = "var",
    VOID = "void",
    WHILE = "while",
    WITH = "with",
    LET = "let",
    STATIC = "static",
    YIELD = "yield",
    AWAIT = "await",
    ASYNC = "async",
    OF = "of",
    GET = "get",
    SET = "set",
    AS = "as",
    FROM = "from",
    META = "meta",
    TARGET = "target",
    ARGUMENTS = "arguments",
    CONSTRUCTOR = "constructor",
    PROTOTYPE = "prototype",
    PROTO = "__proto__",
    LENGTH = "length",
    NAME = "name",
    MESSAGE = "message",
    STACK = "stack",
    CAUSE = "cause",
    VALUE = "value",
    DONE = "done",
    NEXT = "next",
    THEN = "then",
    TO_STRING = "toString",
    VALUE_OF = "valueOf",
    TO_JSON = "toJSON",
    INDEX = "index",
    INPUT = "input",
    GROUPS = "groups",
    INDICES = "indices",
    LAST_INDEX = "lastIndex",
    RAW = "raw",
    WRITABLE = "writable",
    ENUMERABLE = "enumerable",
    CONFIGURABLE = "configurable",
    HAS = "has",
    DELETE_PROPERTY = "deleteProperty",
    OWN_KEYS = "ownKeys",
    GET_OWN = "getOwnPropertyDescriptor",
    DEFINE = "defineProperty",
    GET_PROTO = "getPrototypeOf",
    SET_PROTO = "setPrototypeOf",
    APPLY = "apply",
    CONSTRUCT = "construct",
    UNDEFINED = "undefined",
    OBJECT = "object",
    BOOLEAN = "boolean",
    NUMBER = "number",
    STRING = "string",
    SYMBOL = "symbol",
    BIGINT = "bigint",
    USE_STRICT = "use strict",
    EMPTY_TEXT = "",
    // No script can write these, so nothing else has the same name.
    NEW_TARGET = "\0new.target",
    SELF = "\0self",
    HERE = "\0here",
    DEFAULT_EXPORT = "\0default",
}

/// Up to here, words have a meaning everywhere.
pub fn is_reserved(name: Name) -> bool {
    name <= words::WITH
}
