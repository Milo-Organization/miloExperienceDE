//! What a script says, as a tree.

use super::scopes::{ScopeId, Scopes};
use crate::script::names::{Name, Names};
use alloc::boxed::Box;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Binary {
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
}

/// These may not look at their right side at all.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Logic {
    And,
    Or,
    Nullish,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unary {
    Minus,
    Plus,
    Not,
    Invert,
    Typeof,
    Void,
    Delete,
}

pub enum Expression {
    Undefined,
    Null,
    True,
    False,
    Number(f64),
    Text(Name),
    /// A pattern and its flags.
    Pattern(Name, Name),
    /// The parts of the text, and what goes between them.
    Template(Vec<Name>, Vec<Expression>),
    Tagged(Box<Tagged>),
    /// Also "this" and the like. The place is for messages.
    Name(Name),
    /// Nothing means that there is a hole.
    Array(Vec<Option<Expression>>),
    Object(Vec<Property>),
    Function(Box<Function>),
    Class(Box<Class>),
    Unary(Unary, Box<Expression>),
    Binary(Binary, Box<(Expression, Expression)>),
    Logic(Logic, Box<(Expression, Expression)>),
    Assign(Box<(Pattern, Expression)>),
    Change(Binary, Box<(Expression, Expression)>),
    ChangeLogic(Logic, Box<(Expression, Expression)>),
    /// "++" or "--", and whether that is in front.
    Count {
        is_up: bool,
        is_before: bool,
        target: Box<Expression>,
    },
    Choice(Box<(Expression, Expression, Expression)>),
    Call(Box<Call>),
    New(Box<Expression>, Vec<Expression>),
    /// `true` for "?.".
    Member(Box<Expression>, Name, bool, u32),
    Index(Box<(Expression, Expression)>, bool, u32),
    /// Everything that gets left out if one "?." in it finds nothing.
    Chain(Box<Expression>),
    SuperCall(Vec<Expression>),
    SuperMember(Box<Expression>),
    PrivateIn(Name, Box<Expression>),
    Sequence(Vec<Expression>),
    Spread(Box<Expression>),
    Yield(Option<Box<Expression>>),
    YieldAll(Box<Expression>),
    Await(Box<Expression>),
    /// The function that loads modules, with what it should load.
    Import(Box<Expression>),
    ImportMeta,
    /// "{a = 1}", which only makes sense as a pattern.
    ShortDefault(Name, Box<Expression>),
}

pub struct Call {
    pub function: Expression,
    pub given: Vec<Expression>,
    pub is_optional: bool,
    pub place: u32,
}

pub struct Tagged {
    pub tag: Expression,
    pub texts: Vec<Option<Name>>,
    pub raw: Vec<Name>,
    pub parts: Vec<Expression>,
}

pub enum Key {
    Name(Name),
    /// It gets worked out when the script runs.
    Computed(Expression),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Access {
    Value,
    Get,
    Set,
}

pub enum Property {
    Value(Key, Expression),
    /// A function that knows the object it is in.
    Method(Key, Box<Function>, Access),
    Spread(Expression),
    /// "__proto__: x"
    Prototype(Expression),
}

/// Where values go. Every part can have something to use if there is nothing.
pub enum Pattern {
    Target(Expression),
    Array(
        Vec<Option<(Pattern, Option<Expression>)>>,
        Option<Box<Pattern>>,
    ),
    Object(
        Vec<(Key, Pattern, Option<Expression>)>,
        Option<Box<Pattern>>,
    ),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FunctionKind {
    Plain,
    Arrow,
    /// It has no "prototype" and cannot be used with "new".
    Method,
    Constructor,
    /// A constructor of a class that extends another one.
    Derived,
}

pub struct Function {
    pub name: Name,
    pub parameters: Vec<(Pattern, Option<Expression>)>,
    pub rest: Option<Pattern>,
    pub body: Vec<Statement>,
    pub scope: ScopeId,
    pub kind: FunctionKind,
    pub is_async: bool,
    pub is_generator: bool,
    pub is_strict: bool,
    /// The variable for the function itself, if only it can see that.
    pub has_own_name: bool,
    /// Where it is in the text.
    pub text: (u32, u32),
}

pub struct Class {
    pub name: Name,
    pub scope: ScopeId,
    pub parent: Option<Expression>,
    pub constructor: Option<Box<Function>>,
    pub methods: Vec<Method>,
    /// Gives new objects their fields.
    pub fields: Option<Box<Function>>,
    /// Runs once when the class is there: fields and blocks of the class itself.
    pub start: Option<Box<Function>>,
    /// Names of fields that get worked out only once, and the variables for them.
    pub keys: Vec<(Name, Expression)>,
    pub text: (u32, u32),
}

pub struct Method {
    pub key: Key,
    pub function: Box<Function>,
    pub access: Access,
    pub is_static: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum VariableKind {
    Var,
    Let,
    Const,
}

pub enum Statement {
    Expression(Expression),
    Variables(VariableKind, Vec<(Pattern, Option<Expression>)>),
    /// It is there from the start of the block.
    Function(Box<Function>),
    Class(Box<Class>),
    Return(Option<Expression>),
    If(Expression, Box<Statement>, Option<Box<Statement>>),
    For(Box<For>),
    ForEach(Box<ForEach>),
    While(Expression, Box<Statement>),
    DoWhile(Box<Statement>, Expression),
    /// The things in an object are like variables in here.
    With(ScopeId, Expression, Box<Statement>),
    Break(Option<Name>),
    Continue(Option<Name>),
    Throw(Expression, u32),
    Try(Box<Try>),
    Switch(Box<Switch>),
    Block(ScopeId, Vec<Statement>),
    Label(Name, Box<Statement>),
    /// Gives "this" a field. Only in the functions that classes have for that.
    Field(Key, Option<Expression>),
}

pub struct For {
    pub scope: ScopeId,
    pub start: Option<Statement>,
    pub test: Option<Expression>,
    pub step: Option<Expression>,
    pub body: Statement,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Each {
    /// The names of what is in an object.
    In,
    Of,
    AwaitOf,
}

pub struct ForEach {
    pub scope: ScopeId,
    pub kind: Each,
    pub variable: Option<VariableKind>,
    pub target: Pattern,
    pub over: Expression,
    pub body: Statement,
}

pub struct Try {
    pub scope: ScopeId,
    pub body: Vec<Statement>,
    /// The scope with the error, where it goes, and what happens then.
    pub catch: Option<(ScopeId, Option<Pattern>, Vec<Statement>)>,
    pub finally: Option<(ScopeId, Vec<Statement>)>,
}

pub struct Switch {
    pub scope: ScopeId,
    pub value: Expression,
    /// No value means "default".
    pub cases: Vec<(Option<Expression>, Vec<Statement>)>,
}

/// A whole script or module.
pub struct Script {
    pub body: Vec<Statement>,
    pub scope: ScopeId,
    pub scopes: Scopes,
    pub names: Names,
    pub is_strict: bool,
    pub imports: Vec<Import>,
    pub passed_on: Vec<PassedOn>,
    /// Variables that others can get, and their names for them.
    pub exports: Vec<(Name, Name)>,
}

/// Something that a module wants from another one.
#[derive(Clone)]
pub struct Import {
    /// The address, as it is written.
    pub from: Name,
    /// The hidden variable that gets everything of that module.
    pub all: Name,
    /// The name over there (nothing for all of it), and the variable here.
    pub names: Vec<(Option<Name>, Name)>,
}

/// Something that a module only passes on.
#[derive(Clone)]
pub struct PassedOn {
    pub from: Name,
    /// The name over there and the new one. Nothing stands for everything.
    pub names: Vec<(Option<Name>, Option<Name>)>,
}
