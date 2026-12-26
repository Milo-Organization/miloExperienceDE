//! Keeps texts, objects and scopes, and clears away those that nothing knows.

use super::Engine;
use super::objects::{Kind, Object};
use super::values::{Id, ScopeId, TextId, Value};
use crate::script::names::Name;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::Cell;

/// Many things of one kind. They never move, so that growing is cheap.
pub struct Arena<T> {
    parts: Vec<Vec<T>>,
    free: Vec<u32>,
}

const PART: usize = 1024;

impl<T> Arena<T> {
    pub const fn new() -> Self {
        Self {
            parts: Vec::new(),
            free: Vec::new(),
        }
    }

    pub fn add(&mut self, thing: T) -> u32 {
        if let Some(at) = self.free.pop() {
            *self.get_mut(at) = thing;
            return at;
        }
        if self.parts.last().is_none_or(|part| part.len() == PART) {
            self.parts.push(Vec::with_capacity(PART));
        }
        let before = (self.parts.len() - 1) * PART;
        match self.parts.last_mut() {
            Some(part) => {
                part.push(thing);
                (before + part.len() - 1) as u32
            }
            None => 0,
        }
    }

    pub fn get(&self, at: u32) -> &T {
        &self.parts[at as usize / PART][at as usize % PART]
    }

    pub fn get_mut(&mut self, at: u32) -> &mut T {
        &mut self.parts[at as usize / PART][at as usize % PART]
    }

    /// Goes over all of them and frees those that the action says are not needed.
    fn sweep(&mut self, mut is_needed: impl FnMut(&mut T) -> bool) {
        self.free.clear();
        for (number, part) in self.parts.iter_mut().enumerate() {
            for (at, thing) in part.iter_mut().enumerate() {
                if !is_needed(thing) {
                    self.free.push((number * PART + at) as u32);
                }
            }
        }
    }
}

pub enum Letters {
    Free,
    Flat(Arc<[u16]>),
    /// Two texts that were put together. They become one when something looks.
    Joined(TextId, TextId),
}

/// How many bytes the letters need.
fn letters_of(letters: &Letters) -> usize {
    match letters {
        Letters::Flat(units) => units.len() * 2,
        Letters::Free | Letters::Joined(..) => 0,
    }
}

pub struct Text {
    pub letters: Letters,
    pub length: u32,
    /// Its number as a name, if something already asked. Zero if not, or one more.
    pub name: Cell<u32>,
    is_marked: bool,
}

/// Variables that functions inside use too.
pub struct Scope {
    pub parent: Option<ScopeId>,
    pub values: Vec<Value>,
    is_marked: bool,
}

pub struct Heap {
    pub texts: Arena<Text>,
    pub objects: Arena<Object>,
    pub scopes: Arena<Scope>,
    /// About how many bytes were added since the last cleaning.
    pub new: usize,
    /// How many of them are fine.
    pub limit: usize,
}

/// No page gets more than this.
pub const MOST: usize = 768 << 20;

impl Heap {
    pub const fn new() -> Self {
        Self {
            texts: Arena::new(),
            objects: Arena::new(),
            scopes: Arena::new(),
            new: 0,
            limit: 32 << 20,
        }
    }

    pub fn add_text(&mut self, letters: Letters, length: u32, name: u32) -> TextId {
        self.new += 56 + letters_of(&letters);
        TextId(self.texts.add(Text {
            letters,
            length,
            name: Cell::new(name),
            is_marked: false,
        }))
    }

    pub fn add_object(&mut self, object: Object) -> Id {
        self.new += 160;
        Id(self.objects.add(object))
    }

    pub fn add_scope(&mut self, parent: Option<ScopeId>, values: Vec<Value>) -> ScopeId {
        self.new += 48 + values.len() * 16;
        ScopeId(self.scopes.add(Scope {
            parent,
            values,
            is_marked: false,
        }))
    }
}

/// What still has to be looked at while cleaning.
#[derive(Default)]
struct Marks {
    values: Vec<Value>,
    scopes: Vec<ScopeId>,
    /// Weak maps, which only count if their keys do.
    weak: Vec<Id>,
}

impl Marks {
    fn add(&mut self, value: Value) {
        if matches!(value, Value::Object(_) | Value::Text(_)) {
            self.values.push(value);
        }
    }

    fn add_id(&mut self, id: Option<Id>) {
        self.values.extend(id.map(Value::Object));
    }
}

impl Engine {
    /// Clears away everything that no script can reach any more. Only safe while no
    /// function of the engine itself has values.
    pub fn collect(&mut self) {
        let mut marks = Marks::default();
        self.stack.iter().for_each(|&value| marks.add(value));
        for frame in &self.frames {
            marks.add(frame.new_target);
            marks.scopes.extend(frame.scope);
            marks.add_id(frame.promise);
        }
        let handlers = self.handlers.iter();
        marks
            .scopes
            .extend(handlers.filter_map(|handler| handler.scope));
        marks
            .scopes
            .extend(self.modules.iter().map(|module| module.scope));
        self.roots(&mut |value| marks.add(value));
        self.mark_all(&mut marks);
        // Weak maps can keep more things, which can again be keys.
        loop {
            let before = marks.weak.len();
            let mut has_more = false;
            for at in 0..before {
                let Kind::WeakMap(entries) = &self.heap.objects.get(marks.weak[at].0).kind else {
                    continue;
                };
                for (key, value) in entries.iter() {
                    if self.is_marked(key) && !self.is_marked(value) {
                        marks.values.push(value);
                        has_more = true;
                    }
                }
            }
            if !has_more {
                break;
            }
            self.mark_all(&mut marks);
        }
        self.forget_weak(&marks.weak);
        let mut size = 0;
        self.heap.texts.sweep(|text| {
            let is_needed = core::mem::take(&mut text.is_marked);
            if !is_needed {
                text.letters = Letters::Free;
            }
            // One that is made of two others has no letters of its own.
            size += 56 + letters_of(&text.letters);
            is_needed
        });
        self.heap.objects.sweep(|object| {
            let is_needed = core::mem::take(&mut object.is_marked);
            if is_needed {
                size += 160 + object.items().map_or(0, |items| items.len() * 16);
                if let Kind::Bytes(bytes) = &object.kind {
                    size += bytes.len();
                }
            } else if !matches!(object.kind, Kind::Free) {
                *object = Object::new(Kind::Free, None);
            }
            is_needed
        });
        self.heap.scopes.sweep(|scope| {
            let is_needed = core::mem::take(&mut scope.is_marked);
            if is_needed {
                size += 48 + scope.values.len() * 16;
            } else {
                scope.values = Vec::new();
            }
            is_needed
        });
        self.heap.new = 0;
        self.heap.limit = (size / 2).max(32 << 20);
        self.used = size;
    }

    fn is_marked(&self, value: Value) -> bool {
        match value {
            Value::Object(id) => self.heap.objects.get(id.0).is_marked,
            Value::Text(id) => self.heap.texts.get(id.0).is_marked,
            _ => true,
        }
    }

    /// Weak things lose what nothing else keeps.
    fn forget_weak(&mut self, weak: &[Id]) {
        for &id in weak {
            let kind = core::mem::replace(&mut self.heap.objects.get_mut(id.0).kind, Kind::Plain);
            let kind = match kind {
                Kind::WeakMap(mut entries) => {
                    entries.retain(|key| self.is_marked(key));
                    Kind::WeakMap(entries)
                }
                Kind::WeakSet(mut entries) => {
                    entries.retain(|key| self.is_marked(key));
                    Kind::WeakSet(entries)
                }
                Kind::WeakRef(value) if !self.is_marked(value) => Kind::WeakRef(Value::Undefined),
                kind => kind,
            };
            self.heap.objects.get_mut(id.0).kind = kind;
        }
        for at in 0..self.name_texts.len() {
            let text = self.name_texts[at];
            if text != 0 && !self.heap.texts.get(text - 1).is_marked {
                self.name_texts[at] = 0;
            }
        }
    }

    fn mark_all(&mut self, marks: &mut Marks) {
        loop {
            if let Some(scope) = marks.scopes.pop() {
                let scope = self.heap.scopes.get_mut(scope.0);
                if !core::mem::replace(&mut scope.is_marked, true) {
                    marks.scopes.extend(scope.parent);
                    scope.values.iter().for_each(|&value| marks.add(value));
                }
                continue;
            }
            match marks.values.pop() {
                Some(Value::Object(id)) => self.mark_object(id, marks),
                Some(Value::Text(id)) => {
                    let text = self.heap.texts.get_mut(id.0);
                    if !core::mem::replace(&mut text.is_marked, true)
                        && let Letters::Joined(left, right) = text.letters
                    {
                        marks.values.push(Value::Text(left));
                        marks.values.push(Value::Text(right));
                    }
                }
                Some(_) => {}
                None => return,
            }
        }
    }

    fn mark_object(&mut self, id: Id, marks: &mut Marks) {
        let object = self.heap.objects.get_mut(id.0);
        if core::mem::replace(&mut object.is_marked, true) {
            return;
        }
        marks.add_id(object.prototype);
        for property in object.table.iter() {
            marks.add(property.value);
        }
        match &object.kind {
            Kind::List(items) | Kind::Given(items) => items.iter().for_each(|&v| marks.add(v)),
            Kind::Function(closure) => {
                marks.scopes.extend(closure.scope);
                marks.add_id(closure.home);
                marks.add_id(closure.fields);
            }
            Kind::Bound(bound) => {
                marks.add(bound.function);
                marks.add(bound.this);
                bound.given.iter().for_each(|&value| marks.add(value));
            }
            Kind::Accessor(one, two) | Kind::Proxy(one, two) => {
                marks.add(*one);
                marks.add(*two);
            }
            Kind::Wrapped(value) => marks.add(*value),
            Kind::Map(entries) | Kind::Set(entries) => {
                for (key, value) in entries.iter() {
                    marks.add(key);
                    marks.add(value);
                }
            }
            Kind::WeakMap(_) | Kind::WeakSet(_) | Kind::WeakRef(_) => marks.weak.push(id),
            Kind::Promise(promise) => promise.roots(&mut |value| marks.add(value)),
            Kind::Cursor(cursor) => marks.add(cursor.over),
            Kind::Generator(generator) => {
                marks.scopes.extend(generator.scope());
                generator.roots(&mut |value| marks.add(value));
            }
            Kind::View(view) => marks.add(Value::Object(view.bytes)),
            Kind::Special(special) => special.roots(&mut |value| marks.add(value)),
            _ => {}
        }
    }

    /// The letters of a text.
    pub fn letters(&mut self, id: TextId) -> Arc<[u16]> {
        let text = self.heap.texts.get(id.0);
        if let Letters::Flat(units) = &text.letters {
            return units.clone();
        }
        let mut all = Vec::with_capacity(text.length as usize);
        let mut rest = Vec::from([id]);
        while let Some(id) = rest.pop() {
            match &self.heap.texts.get(id.0).letters {
                Letters::Flat(units) => all.extend_from_slice(units),
                Letters::Joined(left, right) => {
                    rest.push(*right);
                    rest.push(*left);
                }
                Letters::Free => {}
            }
        }
        let units: Arc<[u16]> = all.into();
        self.heap.new += units.len() * 2;
        self.heap.texts.get_mut(id.0).letters = Letters::Flat(units.clone());
        units
    }

    pub fn length_of(&self, id: TextId) -> usize {
        self.heap.texts.get(id.0).length as usize
    }

    /// The text of a name. The same one every time, while something uses it.
    pub fn name_text(&mut self, name: Name) -> Value {
        let at = name as usize;
        if self.name_texts.len() <= at {
            self.name_texts.resize(self.names.len(), 0);
        }
        if self.name_texts[at] == 0 {
            let units: Arc<[u16]> = self.names.shared(name);
            let length = units.len() as u32;
            let text = self.heap.add_text(Letters::Flat(units), length, name + 1);
            self.name_texts[at] = text.0 + 1;
        }
        Value::Text(TextId(self.name_texts[at] - 1))
    }
}
