//! Selectors: which elements a rule is for.

mod fit;
mod read;
pub use fit::Key;
pub use read::read;

use crate::pages::tree::{Atom, Element, Id, Tree};
use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

/// How the element of one part has to be related to the one of the part before.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Somewhere in it.
    Inside,
    Child,
    /// Right after it.
    Next,
    /// Somewhere after it.
    Later,
}

/// Something that is not an element but a part of one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Part {
    #[default]
    Whole,
    Before,
    After,
    Placeholder,
    /// What goes into a slot, which is a whole element, but from elsewhere.
    Given,
    /// One that this browser does not have.
    Other,
}

#[derive(Clone, Debug)]
pub struct Selector {
    /// From the element that it is for to the ones around it. The step says how
    /// the next one is related to this one.
    parts: Vec<(Simple, Step)>,
    /// Which rule is more important: names for one element count most, then
    /// classes, then names of tags.
    pub weight: u32,
    pub part: Part,
    /// What has to be somewhere around the element.
    around: Bits,
}

/// Everything that one element has to have.
#[derive(Clone, Default, Debug)]
struct Simple {
    name: Option<Atom>,
    id: Atom,
    classes: Vec<Atom>,
    tests: Vec<Test>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum How {
    IsThere,
    Equal,
    /// One of the words.
    Word,
    /// It, or it with a "-" after it.
    Dash,
    Start,
    End,
    Somewhere,
}

#[derive(Clone, Debug)]
enum Test {
    Attribute {
        name: Atom,
        how: How,
        value: Box<str>,
        any_case: bool,
    },
    Is(Vec<Selector>),
    Not(Vec<Selector>),
    Has(Vec<(Step, Selector)>),
    /// Its number is `every` times something plus `first`.
    Number {
        every: i32,
        first: i32,
        from_end: bool,
        same_name: bool,
    },
    Root,
    /// The element that a script searches in, or else the whole page.
    Scope,
    Empty,
    Link,
    Hover,
    Active,
    Focus,
    FocusInside,
    Checked,
    Off,
    On,
    Needed,
    NotNeeded,
    HintShown,
    /// Shows the fragment that the rule is in, and fits one of these.
    Host(Option<Vec<Selector>>),
    Never,
}

/// A few bits of every name around an element. If one is missing, nothing around
/// it has that name.
pub type Bits = [u64; 4];

fn add_bit(bits: &mut Bits, atom: Atom) {
    bits[(atom >> 6 & 3) as usize] |= 1 << (atom & 63);
}

/// Adds the names of an element.
pub fn add_names(bits: &mut Bits, element: &Element) {
    add_bit(bits, element.name);
    if element.id != 0 {
        add_bit(bits, element.id);
    }
    element
        .classes
        .iter()
        .for_each(|&class| add_bit(bits, class));
}

/// What someone does with the page.
#[derive(Default)]
pub struct States {
    /// What the mouse is over, and everything around that.
    pub hovered: Vec<Id>,
    pub is_pressed: bool,
    pub focused: Option<Id>,
    /// Boxes that someone has checked, or not any more.
    pub changed: BTreeSet<Id>,
    /// Elements that may look different with other states.
    pub watched: RefCell<BTreeSet<Id>>,
    /// What a script searches in right now.
    pub scope: Cell<Option<Id>>,
}

impl States {
    fn watch(&self, id: Id) {
        self.watched.borrow_mut().insert(id);
    }
}

const CLASS: u32 = 1 << 10;
const NAME: u32 = 1;

impl Simple {
    fn weight(&self) -> u32 {
        let mut weight = u32::from(self.name.is_some()) * NAME;
        weight += u32::from(self.id != 0) * CLASS * CLASS;
        weight += self.classes.len() as u32 * CLASS;
        for test in &self.tests {
            weight += match test {
                Test::Is(list) | Test::Not(list) => heaviest(list),
                Test::Has(list) => list.iter().map(|(_, one)| one.weight).max().unwrap_or(0),
                Test::Host(Some(list)) => heaviest(list) + CLASS,
                Test::Never => 0,
                _ => CLASS,
            };
        }
        weight
    }
}

impl Selector {
    /// Is it about the element that shows the fragment with the rule?
    pub fn is_for_host(&self) -> bool {
        self.parts[0].0.is_host()
    }
}

impl Simple {
    fn is_host(&self) -> bool {
        self.tests.iter().any(|test| matches!(test, Test::Host(_)))
    }
}

fn heaviest(list: &[Selector]) -> u32 {
    list.iter().map(|one| one.weight).max().unwrap_or(0)
}

impl Simple {
    fn fits(&self, tree: &Tree, id: Id, element: &Element, states: &States) -> bool {
        self.name.is_none_or(|name| name == element.name)
            && (self.id == 0 || self.id == element.id)
            && self
                .classes
                .iter()
                .all(|class| element.classes.contains(class))
            && self
                .tests
                .iter()
                .all(|test| test.fits(tree, id, element, states))
    }
}
