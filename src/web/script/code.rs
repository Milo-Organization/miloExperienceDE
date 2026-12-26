//! What scripts get turned into: short steps that work on a stack of values.

use super::names::{Name, Names};
use super::read::tree::{Import, PassedOn};
use alloc::sync::Arc;
use alloc::vec::Vec;

/// One step. The remarks show the top of the stack before and after it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    // Values.
    Undefined,
    Null,
    True,
    False,
    Hole,
    Int(i32),
    Number(u32),
    Text(Name),
    Pattern(u32),
    /// The texts of a template for a function.
    Texts(u32),
    Function(u32),
    // The stack.
    Pop,
    /// a → a a
    Copy,
    /// a b → a b a b
    CopyTwo,
    /// a b → b a
    Swap,
    // Variables.
    Get(u32),
    Set(u32),
    /// How many scopes to go out, and the place in that one.
    GetFar(u16, u32),
    SetFar(u16, u32),
    GetGlobal(Name),
    /// Fine if there is none.
    TryGlobal(Name),
    SetGlobal(Name),
    NewVar(Name),
    /// `true` for "const".
    NewLet(bool, Name),
    StartLet(Name),
    /// Fails if the variable has no value yet.
    Check(Name),
    FailConst(Name),
    OpenScope(u32),
    CloseScopes(u32),
    /// Gives the next round of a loop its own variables.
    RenewScope,
    // What a function gets when it starts.
    This,
    Own,
    NewTarget,
    /// The things given to it, as "arguments".
    Given(u32),
    /// list → the part of it from a place on
    RestOf(u32),
    GlobalThis,
    // Properties.
    /// object → value
    Member(Name),
    /// object → object value
    Method(Name),
    /// object value → value
    SetMember(Name),
    /// object key → value
    Index,
    /// object key → object value
    IndexMethod,
    /// object key value → value
    SetIndex,
    /// object key → object key value
    IndexKeep,
    DeleteMember(Name),
    DeleteIndex,
    /// this key → value
    Super,
    /// this key value → value
    SetSuper,
    // New objects.
    Object,
    /// The last values of the stack become a list.
    Array(u32),
    /// list value → list
    Append,
    /// list values → list
    AppendAll,
    /// object value → object
    Put(Name),
    /// object key value → object
    PutIndex,
    /// object key function → object. For getters (1) and setters (2), and whether
    /// loops over the object find it.
    PutMethod(u8, bool),
    /// object other → object
    PutAll,
    /// object prototype → object
    PutPrototype,
    /// object keys… → an object with all the rest
    Rest(u32),
    ToKey,
    /// parent constructor → class prototype
    Class(bool),
    /// object function → object function, where the function knows the object
    Home,
    /// class prototype function → class prototype
    Fields,
    /// this class → what is left of giving it its fields
    StartFields,
    // Operators.
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Power,
    And,
    Or,
    Xor,
    ShiftLeft,
    ShiftRight,
    ShiftRightPlain,
    Equal,
    NotEqual,
    Same,
    NotSame,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    In,
    InstanceOf,
    Minus,
    /// Makes a number, also a big one.
    ToNumber,
    Plus,
    Not,
    Invert,
    Typeof,
    Up,
    Down,
    /// Counts a variable up or down.
    Count(i16, u32),
    ToText,
    // Jumps.
    Jump(u32),
    JumpIf(u32),
    JumpIfNot(u32),
    /// These keep the value if they jump, and only then.
    JumpKeepIf(u32),
    JumpKeepIfNot(u32),
    JumpKeepIfValue(u32),
    JumpKeepIfDefined(u32),
    JumpKeepIfObject(u32),
    /// These drop one or two values if they jump, and only then.
    JumpIfNullish(u32),
    JumpIfNullishCall(u32),
    /// a b → (nothing). Jumps if a < b is wrong.
    JumpIfNotLess(u32),
    JumpIfNotSame(u32),
    // Calls.
    /// this function given… → result
    Call(u32),
    /// this function list → result
    CallAll,
    /// nothing class given… → object
    New(u32),
    NewAll,
    /// class new.target list → object
    SuperCall,
    Return,
    Throw,
    /// Where errors go from now on.
    Try(u32),
    EndTry,
    // Loops. They keep what they go over in two variables.
    Each(u32),
    EachName(u32),
    EachAwait(u32),
    /// Puts the next value on the stack and skips the following step. If it has to
    /// ask an iterator, the answer goes to the next step instead.
    Next(u32),
    /// answer → value, or jumps
    Answer(u32),
    /// Gets one more value for a pattern.
    Take(u32),
    TakeRest(u32),
    EndEach(u32),
    /// The same after an error, so that others do not matter.
    EndEachQuietly(u32),
    /// Leaves what the iterator says on the stack.
    EndEachAwait(u32),
    // Functions that stop and go on.
    Start,
    Yield,
    Await,
    /// value how → value. Goes on as "next", "throw" or "return" wanted, and jumps
    /// for "next".
    Resume(u32),
    /// value how → value how. Passes on everything that another iterator gives.
    YieldAll(u32),
    Import,
    ImportMeta,
    FailType(Name),
}

/// Variables that functions inside use too.
#[derive(Default, Clone, Debug)]
pub struct Shape {
    pub size: u32,
    /// These have no value until their line runs.
    pub holes: Vec<u32>,
}

/// One function.
#[derive(Default, Clone, Debug)]
pub struct Code {
    pub name: Name,
    pub ops: Vec<Op>,
    pub numbers: Vec<f64>,
    pub patterns: Vec<(Name, Name)>,
    pub texts: Vec<(Vec<Option<Name>>, Vec<Name>)>,
    pub shapes: Vec<Shape>,
    pub holes: Vec<u32>,
    /// Steps and the places in the text they come from.
    pub places: Vec<(u32, u32)>,
    pub parameters: u32,
    /// How many of them count for "length".
    pub length: u32,
    /// All variables, the parameters first.
    pub variables: u32,
    /// Wants a list of everything given, right behind the parameters.
    pub wants_all: bool,
    pub is_arrow: bool,
    pub is_strict: bool,
    pub is_async: bool,
    pub is_generator: bool,
    /// Can be used with "new".
    pub is_constructor: bool,
    /// Can only be used with "new".
    pub is_class: bool,
    pub is_derived: bool,
    pub text: (u32, u32),
}

/// A whole script, ready to run. The first code is the script itself.
#[derive(Clone)]
pub struct Built {
    pub codes: Vec<Code>,
    pub names: Names,
    pub text: Arc<str>,
    pub is_module: bool,
    pub imports: Vec<Import>,
    pub passed_on: Vec<PassedOn>,
    /// Names for others, and where the variables are.
    pub exports: Vec<(Name, Export)>,
    /// Where the modules it wants go.
    pub alls: Vec<u32>,
}

#[derive(Clone)]
pub enum Export {
    Variable(u32),
    /// Something that came from another module: which one, and the name there.
    Import(u32, Option<Name>),
}

impl Op {
    /// Changes the name in this step, if it has one.
    pub fn rename(&mut self, new: impl Fn(Name) -> Name) {
        match self {
            Self::Text(name)
            | Self::GetGlobal(name)
            | Self::TryGlobal(name)
            | Self::SetGlobal(name)
            | Self::NewVar(name)
            | Self::NewLet(_, name)
            | Self::StartLet(name)
            | Self::Check(name)
            | Self::FailConst(name)
            | Self::Member(name)
            | Self::Method(name)
            | Self::SetMember(name)
            | Self::DeleteMember(name)
            | Self::Put(name)
            | Self::FailType(name) => *name = new(*name),
            _ => {}
        }
    }

    fn target(&mut self) -> Option<&mut u32> {
        match self {
            Self::Jump(to)
            | Self::JumpIf(to)
            | Self::JumpIfNot(to)
            | Self::JumpKeepIf(to)
            | Self::JumpKeepIfNot(to)
            | Self::JumpKeepIfValue(to)
            | Self::JumpKeepIfDefined(to)
            | Self::JumpKeepIfObject(to)
            | Self::JumpIfNullish(to)
            | Self::JumpIfNullishCall(to)
            | Self::JumpIfNotLess(to)
            | Self::JumpIfNotSame(to)
            | Self::Try(to)
            | Self::Answer(to)
            | Self::Resume(to) => Some(to),
            _ => None,
        }
    }

    pub fn set_target(&mut self, place: usize) {
        if let Some(target) = self.target() {
            *target = place as u32;
        }
    }
}
