//! What variables of a script can hold.

use crate::script::names::Name;

/// Which text, object, scope or symbol. The heap has them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct TextId(pub u32);
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Id(pub u32);
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ScopeId(pub u32);
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct SymbolId(pub u32);

#[derive(Clone, Copy, Debug)]
pub enum Value {
    Undefined,
    Null,
    Bool(bool),
    /// Every number that fits is one of these, because they are much faster.
    Int(i32),
    /// All the others, also -0.
    Number(f64),
    Text(TextId),
    Symbol(SymbolId),
    Object(Id),
    /// Nothing at all: a gap in a list, or a variable before its line.
    Hole,
}

/// An error, or anything else that a script throws.
pub type Fallible<T = Value> = Result<T, Value>;

/// The whole number that a number is, if it fits. Works without floating point math,
/// which is slow here.
pub fn whole(number: f64) -> Option<i32> {
    let bits = number.to_bits();
    if bits == 0 {
        return Some(0);
    }
    let exponent = (bits >> 52 & 0x7FF) as i32 - 1023;
    if !(0..31).contains(&exponent) {
        return (bits == 0xC1E0_0000_0000_0000).then_some(i32::MIN);
    }
    let digits = bits & ((1 << 52) - 1) | 1 << 52;
    let below = 52 - exponent;
    if digits & ((1 << below) - 1) != 0 {
        return None;
    }
    let size = (digits >> below) as i32;
    Some(if bits >> 63 == 1 { -size } else { size })
}

impl Value {
    pub fn number(number: f64) -> Self {
        match whole(number) {
            Some(whole) => Self::Int(whole),
            None => Self::Number(number),
        }
    }

    pub fn count(count: usize) -> Self {
        match i32::try_from(count) {
            Ok(count) => Self::Int(count),
            Err(_) => Self::Number(count as f64),
        }
    }

    pub fn is_nullish(self) -> bool {
        matches!(self, Self::Undefined | Self::Null)
    }

    pub fn object(self) -> Option<Id> {
        match self {
            Self::Object(id) => Some(id),
            _ => None,
        }
    }

    /// Something else for a gap.
    pub fn filled(self) -> Self {
        match self {
            Self::Hole => Self::Undefined,
            value => value,
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<Option<Id>> for Value {
    fn from(value: Option<Id>) -> Self {
        value.map_or(Self::Null, Self::Object)
    }
}

/// The name of a property.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Key {
    /// A place in a list.
    Index(u32),
    Name(Name),
    Symbol(SymbolId),
    /// The property was deleted.
    Gone,
}

/// Symbols that the language itself uses.
pub mod symbols {
    use super::SymbolId;

    pub const ITERATOR: SymbolId = SymbolId(0);
    pub const ASYNC_ITERATOR: SymbolId = SymbolId(1);
    pub const HAS_INSTANCE: SymbolId = SymbolId(2);
    pub const TO_PRIMITIVE: SymbolId = SymbolId(3);
    pub const TO_STRING_TAG: SymbolId = SymbolId(4);
    pub const NAMES: &[&str] = &[
        "iterator",
        "asyncIterator",
        "hasInstance",
        "toPrimitive",
        "toStringTag",
        "species",
        "match",
        "matchAll",
        "replace",
        "search",
        "split",
        "unscopables",
        "isConcatSpreadable",
        "dispose",
        "asyncDispose",
    ];
}
