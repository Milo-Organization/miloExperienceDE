//! Whether an element is what a selector looks for.

use super::{Bits, How, Part, Selector, States, Step, Test};
use crate::pages::tree::{Atom, Content, Element, Id, TOP, Tree, atom};

impl Selector {
    /// The name that the element has to have, for finding rules quickly: the one
    /// for a single element, a class, or the name of the tag.
    pub fn key(&self) -> Option<Key> {
        let simple = &self.parts[0].0;
        if simple.id != 0 {
            return Some(Key::Id(simple.id));
        }
        if let Some(&class) = simple.classes.first() {
            return Some(Key::Class(class));
        }
        simple.name.map(Key::Name)
    }

    /// Does it mean this element? `around` has the names of everything around it.
    pub fn fits(&self, tree: &Tree, id: Id, around: &Bits, states: &States) -> bool {
        let needed = self.around.iter().zip(around);
        needed.into_iter().all(|(need, have)| need & !have == 0) && self.is_for(tree, id, states)
    }

    /// The same without knowing what is around it. Parts of elements never fit.
    pub fn is_on(&self, tree: &Tree, id: Id, states: &States) -> bool {
        self.part == Part::Whole && self.is_for(tree, id, states)
    }

    pub(super) fn is_for(&self, tree: &Tree, id: Id, states: &States) -> bool {
        self.fits_from(0, tree, id, states)
    }

    /// Looks at the parts from one of them on.
    pub(super) fn fits_from(&self, place: usize, tree: &Tree, id: Id, states: &States) -> bool {
        let Some(element) = tree.element(id) else {
            return false;
        };
        let (simple, step) = &self.parts[place];
        if !simple.fits(tree, id, element, states) {
            return false;
        }
        let next = place + 1;
        if next == self.parts.len() {
            return true;
        }
        match step {
            Step::Child => {
                let parent = match tree.nodes[id].parent {
                    Some(parent) if self.parts[next].0.is_host() => tree.nodes[parent].host,
                    parent => parent,
                };
                parent.is_some_and(|parent| self.fits_from(next, tree, parent, states))
            }
            Step::Inside if self.parts[next].0.is_host() => {
                let host = tree.nodes[tree.top_of(id)].host;
                host.is_some_and(|host| self.fits_from(next, tree, host, states))
            }
            Step::Inside => tree
                .around(id)
                .skip(1)
                .any(|node| self.fits_from(next, tree, node, states)),
            Step::Next => {
                let before = tree.element_before(id);
                before.is_some_and(|before| self.fits_from(next, tree, before, states))
            }
            Step::Later => {
                let before = |&node: &Id| tree.element_before(node);
                core::iter::successors(tree.element_before(id), before)
                    .any(|node| self.fits_from(next, tree, node, states))
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Id(Atom),
    Class(Atom),
    Name(Atom),
}

pub(super) fn compare(value: &str, how: How, wanted: &str) -> bool {
    match how {
        How::IsThere => true,
        How::Equal => value == wanted,
        How::Word => value.split_ascii_whitespace().any(|word| word == wanted),
        How::Dash => value
            .strip_prefix(wanted)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('-')),
        How::Start => !wanted.is_empty() && value.starts_with(wanted),
        How::End => !wanted.is_empty() && value.ends_with(wanted),
        How::Somewhere => !wanted.is_empty() && value.contains(wanted),
    }
}

pub(super) const FIELDS: [Atom; 4] = [
    atom("input"),
    atom("select"),
    atom("textarea"),
    atom("button"),
];

impl Test {
    pub(super) fn fits(&self, tree: &Tree, id: Id, element: &Element, states: &States) -> bool {
        let is_field = || FIELDS.contains(&element.name);
        match self {
            Self::Attribute {
                name,
                how,
                value: wanted,
                any_case,
            } => element.get_atom(*name).is_some_and(|value| {
                if *any_case {
                    let value = value.to_ascii_lowercase();
                    compare(&value, *how, &wanted.to_ascii_lowercase())
                } else {
                    compare(value, *how, wanted)
                }
            }),
            Self::Is(list) => list.iter().any(|one| one.is_for(tree, id, states)),
            Self::Not(list) => !list.iter().any(|one| one.is_for(tree, id, states)),
            Self::Has(list) => list
                .iter()
                .any(|(step, one)| has(tree, id, *step, one, states)),
            Self::Number {
                every,
                first,
                from_end,
                same_name,
            } => {
                // The top of the page is the first one, too.
                let number = number_of(tree, id, element, *from_end, *same_name);
                let far = number - first;
                if *every == 0 {
                    far == 0
                } else {
                    far % every == 0 && far / every >= 0
                }
            }
            Self::Root => tree.nodes[id].parent == Some(TOP),
            Self::Scope => match states.scope.get() {
                Some(scope) => scope == id,
                None => tree.nodes[id].parent == Some(TOP),
            },
            Self::Empty => tree
                .children(id)
                .all(|child| match &tree.nodes[child].content {
                    Content::Text(text) => text.is_empty(),
                    Content::Comment(_) => true,
                    _ => false,
                }),
            Self::Link => (element.is("a") || element.is("area")) && element.has("href"),
            Self::Hover => {
                states.watch(id);
                states.hovered.contains(&id)
            }
            Self::Active => {
                states.watch(id);
                states.is_pressed && states.hovered.contains(&id)
            }
            Self::Focus => {
                states.watch(id);
                states.focused == Some(id)
            }
            Self::FocusInside => {
                states.watch(id);
                let focused = states.focused;
                focused.is_some_and(|focused| tree.around(focused).any(|node| node == id))
            }
            Self::Checked => {
                states.watch(id);
                let is_on = element.has("checked") || element.has("selected");
                is_on != states.changed.contains(&id)
            }
            Self::Off => is_field() && element.has("disabled"),
            Self::On => is_field() && !element.has("disabled"),
            Self::Needed => element.has("required"),
            Self::NotNeeded => is_field() && !element.has("required"),
            Self::HintShown => {
                element.has("placeholder") && element.get("value").is_none_or(str::is_empty)
            }
            Self::Host(list) => {
                let own = tree.nodes[id].own;
                let is_host = own.is_some_and(|own| tree.nodes[own].host.is_some());
                let fits = |list: &alloc::vec::Vec<Selector>| {
                    list.iter().any(|one| one.is_for(tree, id, states))
                };
                is_host && list.as_ref().is_none_or(fits)
            }
            Self::Never => false,
        }
    }
}

/// Which child of its parent an element is, from one.
pub(super) fn number_of(
    tree: &Tree,
    id: Id,
    element: &Element,
    from_end: bool,
    same_name: bool,
) -> i32 {
    let step = |&node: &Id| {
        if from_end {
            tree.element_after(node)
        } else {
            tree.element_before(node)
        }
    };
    let others = core::iter::successors(step(&id), step);
    let counts = |&other: &Id| {
        !same_name
            || tree
                .element(other)
                .is_some_and(|other| other.name == element.name)
    };
    1 + others.filter(counts).count() as i32
}

pub(super) fn has(tree: &Tree, id: Id, step: Step, one: &Selector, states: &States) -> bool {
    match step {
        Step::Inside => tree.inside(id).any(|node| one.is_for(tree, node, states)),
        Step::Child => tree.children(id).any(|node| one.is_for(tree, node, states)),
        Step::Next => tree
            .element_after(id)
            .is_some_and(|node| one.is_for(tree, node, states)),
        Step::Later => core::iter::successors(tree.element_after(id), |&n| tree.element_after(n))
            .any(|node| one.is_for(tree, node, states)),
    }
}
