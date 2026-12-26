//! Steps for classes.

use super::Builder;
use super::expressions::number_of;
use crate::script::code::Op;
use crate::script::names::{Name, words};
use crate::script::read::tree::{Class, Function, Key, Statement};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

impl Builder {
    /// Private names get another name in every class, so that classes that extend
    /// each other do not mix them up.
    pub(super) fn private(&self, name: Name) -> Name {
        let mut classes = self.privates.iter().rev();
        let found = classes.find_map(|names| names.iter().find(|&&(old, _)| old == name));
        found.map_or(name, |&(_, new)| new)
    }

    fn open_privates(&mut self, class: &Class) {
        let mut names: Vec<Name> = Vec::new();
        let mut add = |key: &Key| {
            if let Key::Name(name) = key
                && !names.contains(name)
            {
                names.push(*name);
            }
        };
        class.methods.iter().for_each(|method| add(&method.key));
        for function in [&class.fields, &class.start].into_iter().flatten() {
            for statement in &function.body {
                if let Statement::Field(key, _) = statement {
                    add(key);
                }
            }
        }
        self.classes += 1;
        let mut private = Vec::new();
        for name in names {
            let text = self.names.text(name);
            if text.starts_with(&[0, u16::from(b'#')]) {
                let text = String::from_utf16_lossy(text);
                let text = format!("{text}:{}:{}", self.script, self.classes);
                private.push((name, self.names.add_str(&text)));
            }
        }
        self.privates.push(private);
    }

    /// Leaves the class on the stack.
    pub(super) fn class(&mut self, class: &Class) {
        self.open_privates(class);
        self.in_scope(class.scope, |builder| {
            match &class.parent {
                Some(parent) => builder.value(parent),
                None => {
                    builder.add(Op::Hole);
                }
            }
            let has_fields = class.fields.is_some();
            let constructor = match &class.constructor {
                Some(function) => builder.build_function(function, has_fields),
                None => builder.default_constructor(class.parent.is_some(), has_fields),
            };
            let code = &mut builder.codes[constructor as usize];
            code.name = class.name;
            code.text = class.text;
            builder.add(Op::Function(constructor));
            builder.add(Op::Class(class.parent.is_some()));
            for method in &class.methods {
                if method.is_static {
                    builder.add(Op::Swap);
                }
                builder.key(&method.key);
                builder.function(&method.function);
                builder.add(Op::PutMethod(number_of(method.access), false));
                if method.is_static {
                    builder.add(Op::Swap);
                }
            }
            for (name, key) in &class.keys {
                builder.value(key);
                builder.add(Op::ToKey);
                builder.start(*name);
            }
            if let Some(fields) = &class.fields {
                builder.function(fields);
                builder.add(Op::Fields);
            }
            builder.add(Op::Pop);
            if class.name != words::EMPTY_TEXT && builder.has_inner(class.name) {
                builder.add(Op::Copy);
                builder.start(class.name);
            }
            if let Some(start) = &class.start {
                builder.run_start(start);
            }
        });
        self.privates.pop();
    }

    /// Runs the parts of a class that are only for the class itself.
    fn run_start(&mut self, start: &Function) {
        self.add(Op::Copy);
        self.function(start);
        self.add(Op::Home);
        self.add(Op::Call(0));
        self.add(Op::Pop);
    }
}
