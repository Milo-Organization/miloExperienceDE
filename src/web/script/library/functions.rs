//! "Function", "Symbol", "Error" and their relatives.

use crate::script::build::build;
use crate::script::names::words;
use crate::script::read::parse::STACK;
use crate::script::read::tokens::Problem;
use crate::script::run::generators::How;
use crate::script::run::objects::{Call, HIDDEN, Kind, Native};
use crate::script::run::values::{Fallible, Key, SymbolId, Value, symbols};
use crate::script::run::{Basic, Engine};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

impl Engine {
    pub(super) fn install_functions(&mut self) {
        let prototype = self.basic(Basic::Function);
        self.object_mut(prototype).kind = Kind::Native(Native::Function(nothing), false);
        self.class("Function", 1, new_function, Basic::Function);
        for (name, length, native) in [("call", 1, Native::Call), ("apply", 2, Native::Apply)] {
            let function = self.native(name, length, native, false);
            self.set_hidden(prototype, name, function);
        }
        let list: &[(&str, i32, super::NativeFunction)] =
            &[("bind", 1, bind), ("toString", 0, function_text)];
        self.methods(prototype, list);
        let is_instance = self.function("[Symbol.hasInstance]", 1, is_instance);
        self.define(
            prototype,
            Key::Symbol(symbols::HAS_INSTANCE),
            is_instance,
            0,
        );
        self.helpers.insert("isInstance", is_instance);
        self.install_symbols();
        self.install_errors();
        let generator = self.basic(Basic::Generator);
        for (name, how) in [
            ("next", How::Next),
            ("throw", How::Throw),
            ("return", How::Return),
        ] {
            let function = self.native(name, 1, Native::Resume(how), false);
            self.set_hidden(generator, name, function);
        }
        self.tag(generator, "Generator");
        self.methods(self.global, &[("eval", 1, evaluate)]);
    }

    fn install_symbols(&mut self) {
        let prototype = self.basic(Basic::Symbol);
        let class = self.class("Symbol", 0, new_symbol, Basic::Symbol);
        for (at, name) in symbols::NAMES.iter().enumerate() {
            let key = self.str_key(name);
            self.define(class, key, Value::Symbol(SymbolId(at as u32)), 0);
        }
        self.methods(class, &[("for", 1, symbol_for), ("keyFor", 1, key_for)]);
        self.methods(
            prototype,
            &[("toString", 0, symbol_text), ("valueOf", 0, symbol_value)],
        );
        let key = self.str_key("description");
        self.getter(prototype, key, "description", symbol_description);
        self.tag(prototype, "Symbol");
    }

    fn install_errors(&mut self) {
        let base = self.basic(Basic::Error);
        let classes: [(&str, super::NativeFunction, Basic); 5] = [
            (
                "Error",
                new_error::<{ Basic::Error as usize }>,
                Basic::Error,
            ),
            (
                "TypeError",
                new_error::<{ Basic::TypeError as usize }>,
                Basic::TypeError,
            ),
            (
                "RangeError",
                new_error::<{ Basic::RangeError as usize }>,
                Basic::RangeError,
            ),
            (
                "SyntaxError",
                new_error::<{ Basic::SyntaxError as usize }>,
                Basic::SyntaxError,
            ),
            (
                "ReferenceError",
                new_error::<{ Basic::ReferenceError as usize }>,
                Basic::ReferenceError,
            ),
        ];
        let mut first = None;
        for (name, new, basic) in classes {
            let class = self.class(name, 1, new, basic);
            let prototype = self.basic(basic);
            let text = self.text(name);
            self.define(prototype, Key::Name(words::NAME), text, HIDDEN);
            let empty = self.text("");
            self.define(prototype, Key::Name(words::MESSAGE), empty, HIDDEN);
            if let Some(first) = first {
                self.object_mut(prototype).prototype = Some(base);
                self.object_mut(class).prototype = Some(first);
            } else {
                first = Some(class);
                self.methods(class, &[("captureStackTrace", 1, capture)]);
            }
        }
        self.methods(base, &[("toString", 0, error_text)]);
    }

    /// Reads a script in a thread of its own, because that can need much stack.
    pub fn build_now(&mut self, text: String, address: &str) -> Fallible<u32> {
        let number = self.units.len() as u32 + 1000;
        let text_size = text.len();
        let reader = move || build(text, false, number);
        // Every letter can only go one step deeper.
        let stack = (text_size * 16 + 256) << 10;
        let built = match uno::threads::start_with_stack(stack.min(STACK), reader) {
            Ok(thread) => thread.wait(),
            Err(_) => Err(Problem {
                text: "there is no memory to read this script".into(),
                place: 0,
            }),
        };
        match built {
            Ok(built) => Ok(self.link(built, address.into(), false)),
            Err(problem) => self.fail(Basic::SyntaxError, &problem.text),
        }
    }
}

fn nothing(_: &mut Engine, _: Call) -> Fallible {
    Ok(Value::Undefined)
}

fn is_instance(engine: &mut Engine, call: Call) -> Fallible {
    if !engine.is_function(call.this) {
        return Ok(Value::Bool(false));
    }
    let value = call.get(engine, 0);
    engine.is_made_by(value, call.this).map(Value::Bool)
}

fn new_function(engine: &mut Engine, call: Call) -> Fallible {
    let mut parts = Vec::new();
    for at in 0..call.count {
        parts.push(engine.to_string(call.get(engine, at))?);
    }
    let body = parts.pop().unwrap_or_default();
    let text = format!("(function anonymous({}\n) {{\n{body}\n}})", parts.join(","));
    let first = engine.build_now(text, "Function")?;
    let main = engine.closure(first, None, None);
    engine.call(main, Value::Undefined, &[])
}

fn evaluate(engine: &mut Engine, call: Call) -> Fallible {
    let text = call.get(engine, 0);
    if !matches!(text, Value::Text(_)) {
        return Ok(text);
    }
    let text = engine.string(text);
    let first = engine.build_now(text, "eval")?;
    let main = engine.closure(first, None, None);
    engine.call(main, Value::Undefined, &[])
}

fn bind(engine: &mut Engine, call: Call) -> Fallible {
    if !engine.is_function(call.this) {
        return engine.type_error("Bind must be called on a function");
    }
    let given = (1..call.count).map(|at| call.get(engine, at)).collect();
    let bound = engine.bind(call.this, call.get(engine, 0), given);
    let name = engine.get_name(call.this, words::NAME)?;
    let name = engine.string(name);
    let name = engine.text(&format!("bound {name}"));
    let length = engine.get_name(call.this, words::LENGTH)?;
    let length = engine.to_whole(length)? as i32;
    let length = (length - call.count.saturating_sub(1) as i32).max(0);
    if let Value::Object(id) = bound {
        let flags = crate::script::run::objects::CONFIGURABLE;
        engine.define(id, Key::Name(words::LENGTH), Value::Int(length), flags);
        engine.define(id, Key::Name(words::NAME), name, flags);
    }
    Ok(bound)
}

fn function_text(engine: &mut Engine, call: Call) -> Fallible {
    if !engine.is_function(call.this) {
        return engine.type_error("Function.prototype.toString requires a function");
    }
    if let Kind::Function(closure) = engine.kind(call.this) {
        let unit = engine.units[closure.unit as usize].clone();
        if !unit.source.is_hidden {
            let (start, end) = unit.code.text;
            let text = unit.source.text.get(start as usize..end as usize);
            return Ok(engine.text(text.unwrap_or("")));
        }
    }
    let name = engine.get_name(call.this, words::NAME)?;
    let name = engine.string(name);
    Ok(engine.text(&format!("function {name}() {{ [native code] }}")))
}

fn new_symbol(engine: &mut Engine, call: Call) -> Fallible {
    if call.is_new() {
        return engine.type_error("Symbol is not a constructor");
    }
    let name = match call.get(engine, 0) {
        Value::Undefined => String::new(),
        name => engine.to_string(name)?,
    };
    Ok(Value::Symbol(engine.new_symbol(&name)))
}

fn symbol_for(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    let name = engine.names.add_str(&text);
    if let Some(&symbol) = engine.known_symbols.get(&name) {
        return Ok(Value::Symbol(symbol));
    }
    let symbol = engine.new_symbol(&text);
    engine.known_symbols.insert(name, symbol);
    Ok(Value::Symbol(symbol))
}

fn key_for(engine: &mut Engine, call: Call) -> Fallible {
    let symbol = call.get(engine, 0);
    let mut known = engine.known_symbols.iter();
    let name = known.find(|&(_, &known)| matches!(symbol, Value::Symbol(s) if s == known));
    let name = name.map(|(&name, _)| name);
    Ok(name.map_or(Value::Undefined, |name| engine.name_text(name)))
}

fn symbol_of(engine: &mut Engine, value: Value) -> Fallible<SymbolId> {
    match (value, engine.kind(value)) {
        (Value::Symbol(symbol), _) | (_, &Kind::Wrapped(Value::Symbol(symbol))) => Ok(symbol),
        _ => engine.type_error("this is not a symbol"),
    }
}

fn symbol_text(engine: &mut Engine, call: Call) -> Fallible {
    let symbol = symbol_of(engine, call.this)?;
    let text = engine.key_string(Key::Symbol(symbol));
    Ok(engine.text(&text))
}

fn symbol_value(engine: &mut Engine, call: Call) -> Fallible {
    symbol_of(engine, call.this).map(Value::Symbol)
}

fn symbol_description(engine: &mut Engine, call: Call) -> Fallible {
    let symbol = symbol_of(engine, call.this)?;
    Ok(engine.symbols[symbol.0 as usize])
}

fn new_error<const BASIC: usize>(engine: &mut Engine, call: Call) -> Fallible {
    let prototype = match call.new_target {
        Value::Undefined => engine.basics[BASIC],
        target => match engine.get_name(target, words::PROTOTYPE)? {
            Value::Object(prototype) => prototype,
            _ => engine.basics[BASIC],
        },
    };
    let error = engine.new_object(Kind::Error, prototype);
    let message = call.get(engine, 0);
    if !matches!(message, Value::Undefined) {
        let text = engine.to_text(message)?;
        engine.define(error, Key::Name(words::MESSAGE), Value::Text(text), HIDDEN);
    }
    let options = call.get(engine, 1);
    if let Value::Object(id) = options
        && engine.has(id, Key::Name(words::CAUSE))?
    {
        let cause = engine.get_name(options, words::CAUSE)?;
        engine.define(error, Key::Name(words::CAUSE), cause, HIDDEN);
    }
    engine.add_stack(error);
    Ok(Value::Object(error))
}

fn capture(engine: &mut Engine, call: Call) -> Fallible {
    if let Value::Object(id) = call.get(engine, 0) {
        engine.add_stack(id);
    }
    Ok(Value::Undefined)
}

fn error_text(engine: &mut Engine, call: Call) -> Fallible {
    let name = match engine.get_name(call.this, words::NAME)? {
        Value::Undefined => String::from("Error"),
        name => engine.to_string(name)?,
    };
    let message = match engine.get_name(call.this, words::MESSAGE)? {
        Value::Undefined => String::new(),
        message => engine.to_string(message)?,
    };
    let text = match (name.is_empty(), message.is_empty()) {
        (true, _) => message,
        (_, true) => name,
        _ => format!("{name}: {message}"),
    };
    Ok(engine.text(&text))
}
