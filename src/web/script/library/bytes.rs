//! "ArrayBuffer", the lists with numbers of one size, and "DataView".

use crate::script::run::objects::{Call, Kind};
use crate::script::run::values::{Fallible, Id, Key, Value, symbols};
use crate::script::run::{Basic, Engine};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// What numbers a list has.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Size {
    I8,
    U8,
    Clamped,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
    I64,
    U64,
}

pub const SIZES: [(Size, &str); 11] = [
    (Size::I8, "Int8Array"),
    (Size::U8, "Uint8Array"),
    (Size::Clamped, "Uint8ClampedArray"),
    (Size::I16, "Int16Array"),
    (Size::U16, "Uint16Array"),
    (Size::I32, "Int32Array"),
    (Size::U32, "Uint32Array"),
    (Size::F32, "Float32Array"),
    (Size::F64, "Float64Array"),
    (Size::I64, "BigInt64Array"),
    (Size::U64, "BigUint64Array"),
];

/// Most bytes that one of them can have.
const MOST: usize = 256 << 20;

impl Size {
    pub fn bytes(self) -> usize {
        match self {
            Self::I8 | Self::U8 | Self::Clamped => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::F64 | Self::I64 | Self::U64 => 8,
        }
    }

    /// Reads a number. The bytes are in the order of the device.
    fn read(self, bytes: &[u8]) -> Value {
        let mut all = [0; 8];
        all[..bytes.len()].copy_from_slice(bytes);
        let whole = u64::from_le_bytes(all);
        match self {
            Self::I8 => Value::Int(i32::from(whole as i8)),
            Self::U8 | Self::Clamped | Self::U16 => Value::Int(whole as i32),
            Self::I16 => Value::Int(i32::from(whole as i16)),
            Self::I32 => Value::Int(whole as i32),
            Self::U32 => match i32::try_from(whole) {
                Ok(whole) => Value::Int(whole),
                Err(_) => Value::Number(whole as f64),
            },
            Self::F32 => Value::number(f64::from(f32::from_bits(whole as u32))),
            Self::F64 => Value::number(f64::from_bits(whole)),
            Self::I64 => Value::number(whole as i64 as f64),
            Self::U64 => Value::number(whole as f64),
        }
    }
}

/// A list that shows a part of some bytes.
#[derive(Clone, Copy)]
pub struct View {
    pub bytes: Id,
    /// The byte where it starts.
    pub start: usize,
    pub length: usize,
    pub size: Size,
}

impl Engine {
    pub(super) fn install_bytes(&mut self) {
        let buffer = self.basic(Basic::ArrayBuffer);
        let class = self.class("ArrayBuffer", 1, new_buffer, Basic::ArrayBuffer);
        self.methods(class, &[("isView", 1, is_view)]);
        self.methods(buffer, &[("slice", 2, slice_buffer)]);
        let key = self.str_key("byteLength");
        self.getter(buffer, key, "byteLength", buffer_length);
        self.tag(buffer, "ArrayBuffer");
        // What all kinds have together.
        let shared = self.plain();
        let parent = self.class_for("TypedArray", 0, no_view, shared);
        let global = self.global;
        let key = self.str_key("TypedArray");
        self.object_mut(global).table.remove(key);
        self.methods(
            shared,
            &[
                ("set", 1, set_many),
                ("subarray", 2, sub_view),
                ("slice", 2, slice_view),
            ],
        );
        for (name, function) in [
            ("length", view_length as super::NativeFunction),
            ("byteLength", view_bytes),
            ("byteOffset", view_start),
            ("buffer", view_buffer),
        ] {
            let key = self.str_key(name);
            self.getter(shared, key, name, function);
        }
        let tag = Key::Symbol(symbols::TO_STRING_TAG);
        self.getter(shared, tag, "[Symbol.toStringTag]", view_name);
        const NEW: [super::NativeFunction; 11] = [
            new_view::<0>,
            new_view::<1>,
            new_view::<2>,
            new_view::<3>,
            new_view::<4>,
            new_view::<5>,
            new_view::<6>,
            new_view::<7>,
            new_view::<8>,
            new_view::<9>,
            new_view::<10>,
        ];
        for (at, (size, name)) in SIZES.into_iter().enumerate() {
            let prototype = self.view_basic(size);
            let class = self.class_for(name, 3, NEW[at], prototype);
            self.object_mut(prototype).prototype = Some(shared);
            self.object_mut(class).prototype = Some(parent);
            let key = self.str_key("BYTES_PER_ELEMENT");
            let count = Value::count(size.bytes());
            self.define(class, key, count, 0);
            self.define(prototype, key, count, 0);
        }
        self.install_data_view();
    }

    fn install_data_view(&mut self) {
        let prototype = self.basic(Basic::DataView);
        self.class("DataView", 1, new_data_view, Basic::DataView);
        self.tag(prototype, "DataView");
        for (name, function) in [
            ("byteLength", view_bytes as super::NativeFunction),
            ("byteOffset", view_start),
            ("buffer", view_buffer),
        ] {
            let key = self.str_key(name);
            self.getter(prototype, key, name, function);
        }
        const BOTH: [(super::NativeFunction, super::NativeFunction); 11] = [
            (data_get::<0>, data_set::<0>),
            (data_get::<1>, data_set::<1>),
            (data_get::<2>, data_set::<2>),
            (data_get::<3>, data_set::<3>),
            (data_get::<4>, data_set::<4>),
            (data_get::<5>, data_set::<5>),
            (data_get::<6>, data_set::<6>),
            (data_get::<7>, data_set::<7>),
            (data_get::<8>, data_set::<8>),
            (data_get::<9>, data_set::<9>),
            (data_get::<10>, data_set::<10>),
        ];
        for ((_, name), (get, set)) in SIZES.into_iter().zip(BOTH) {
            let name = name.trim_end_matches("Array");
            self.methods(prototype, &[(&format!("get{name}"), 1, get)]);
            self.methods(prototype, &[(&format!("set{name}"), 2, set)]);
        }
    }

    fn view_basic(&self, size: Size) -> Id {
        self.basics[Basic::Views as usize + size as usize]
    }

    pub fn bytes(&self, id: Id) -> &[u8] {
        match &self.object(id).kind {
            Kind::Bytes(bytes) => bytes,
            _ => &[],
        }
    }

    fn bytes_mut(&mut self, id: Id) -> &mut [u8] {
        match &mut self.object_mut(id).kind {
            Kind::Bytes(bytes) => bytes,
            _ => &mut [],
        }
    }

    pub fn new_bytes(&mut self, bytes: Vec<u8>) -> Id {
        self.heap.new += bytes.len();
        let prototype = self.basic(Basic::ArrayBuffer);
        self.new_object(Kind::Bytes(bytes), prototype)
    }

    /// A list of bytes for scripts.
    pub fn new_byte_list(&mut self, bytes: Vec<u8>) -> Value {
        let length = bytes.len();
        let view = View {
            bytes: self.new_bytes(bytes),
            start: 0,
            length,
            size: Size::U8,
        };
        let prototype = self.view_basic(Size::U8);
        Value::Object(self.new_object(Kind::View(Box::new(view)), prototype))
    }

    /// The bytes that a list or a buffer shows.
    pub fn bytes_of(&self, value: Value) -> Option<&[u8]> {
        match self.kind(value) {
            Kind::Bytes(bytes) => Some(bytes),
            Kind::View(view) => {
                let end = view.start + view.length * view.size.bytes();
                self.bytes(view.bytes).get(view.start..end)
            }
            _ => None,
        }
    }

    pub fn view_get(&self, id: Id, at: usize) -> Option<Value> {
        let Kind::View(view) = &self.object(id).kind else {
            return None;
        };
        if at >= view.length {
            return None;
        }
        let count = view.size.bytes();
        let start = view.start + at * count;
        let bytes = self.bytes(view.bytes).get(start..start + count)?;
        Some(view.size.read(bytes))
    }

    /// The bytes for a number.
    fn encode(&mut self, size: Size, value: Value) -> Fallible<[u8; 8]> {
        let whole = match size {
            Size::F64 => self.to_number(value)?.to_bits(),
            Size::F32 => u64::from((self.to_number(value)? as f32).to_bits()),
            Size::Clamped => {
                if let Value::Int(number) = value {
                    number.clamp(0, 255) as u64
                } else {
                    let number = self.to_number(value)?;
                    let floor = super::math::floor(number);
                    let is_up =
                        number - floor > 0.5 || (number - floor == 0.5 && floor % 2.0 != 0.0);
                    (floor + if is_up { 1.0 } else { 0.0 }).clamp(0.0, 255.0) as u64
                }
            }
            Size::I64 | Size::U64 => {
                let number = self.to_whole(value)?;
                if number < 0.0 {
                    number as i64 as u64
                } else {
                    number as u64
                }
            }
            _ => self.to_bits(value)? as u32 as u64,
        };
        Ok(whole.to_le_bytes())
    }

    pub fn view_set(&mut self, id: Id, at: usize, value: Value) -> Fallible<()> {
        let Kind::View(view) = &self.object(id).kind else {
            return Ok(());
        };
        let view = **view;
        let bytes = self.encode(view.size, value)?;
        if at < view.length {
            let count = view.size.bytes();
            let start = view.start + at * count;
            if let Some(to) = self.bytes_mut(view.bytes).get_mut(start..start + count) {
                to.copy_from_slice(&bytes[..count]);
            }
        }
        Ok(())
    }

    pub fn view(&mut self, value: Value) -> Fallible<View> {
        match self.kind(value) {
            Kind::View(view) => Ok(**view),
            _ => self.type_error("this is not a typed array."),
        }
    }

    /// How many things a script asks for.
    fn count_for(&mut self, value: Value, size: usize) -> Fallible<usize> {
        let count = self.to_whole(value)?;
        if count < 0.0 || count > (MOST / size) as f64 {
            return self.fail(Basic::RangeError, "Invalid typed array length");
        }
        Ok(count as usize)
    }

    /// A list of the same kind as another one, over new bytes.
    fn view_like(&mut self, like: Value, view: View) -> Fallible {
        let prototype = match like {
            Value::Object(id) => self.prototype_of(id)?,
            _ => None,
        };
        let prototype = prototype.unwrap_or(self.view_basic(view.size));
        let id = self.new_object(Kind::View(Box::new(view)), prototype);
        Ok(Value::Object(id))
    }
}

fn no_view(engine: &mut Engine, _: Call) -> Fallible {
    engine.type_error("Abstract class TypedArray not directly constructable")
}

fn new_buffer(engine: &mut Engine, call: Call) -> Fallible {
    if !call.is_new() {
        return engine.type_error("Constructor ArrayBuffer requires 'new'");
    }
    let count = engine.count_for(call.get(engine, 0), 1)?;
    engine.heap.new += count;
    let kind = Kind::Bytes(alloc::vec![0; count]);
    engine.new_for(call.new_target, Basic::ArrayBuffer, kind)
}

fn is_view(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    Ok(Value::Bool(matches!(engine.kind(value), Kind::View(_))))
}

fn buffer_length(engine: &mut Engine, call: Call) -> Fallible {
    match engine.kind(call.this) {
        Kind::Bytes(bytes) => Ok(Value::count(bytes.len())),
        _ => engine.type_error("this is not an ArrayBuffer"),
    }
}

fn slice_buffer(engine: &mut Engine, call: Call) -> Fallible {
    let Kind::Bytes(bytes) = engine.kind(call.this) else {
        return engine.type_error("this is not an ArrayBuffer");
    };
    let bytes = bytes.clone();
    let start = engine.to_place(call.get(engine, 0), bytes.len(), 0)?;
    let end = engine.to_place(call.get(engine, 1), bytes.len(), bytes.len())?;
    let part = bytes.get(start..end).unwrap_or(&[]).to_vec();
    Ok(Value::Object(engine.new_bytes(part)))
}

fn new_view<const SIZE: usize>(engine: &mut Engine, call: Call) -> Fallible {
    let (size, name) = SIZES[SIZE];
    if !call.is_new() {
        return engine.type_error(&format!("Constructor {name} requires 'new'"));
    }
    let count = size.bytes();
    let from = call.get(engine, 0);
    let prototype = match engine.get_str(call.new_target, "prototype")? {
        Value::Object(id) => id,
        _ => engine.view_basic(size),
    };
    let mut fill = Vec::new();
    let view = match engine.kind(from) {
        Kind::Bytes(bytes) => {
            let all = bytes.len();
            let start = engine.count_for(call.get(engine, 1), 1)?;
            if start % count != 0 || start > all {
                let text = format!("start offset of {name} should be a multiple of {count}");
                return engine.fail(Basic::RangeError, &text);
            }
            let length = match call.get(engine, 2) {
                Value::Undefined => (all - start) / count,
                length => engine.count_for(length, count)?,
            };
            if start + length * count > all {
                return engine.fail(Basic::RangeError, "Invalid typed array length");
            }
            View {
                bytes: from.object().unwrap_or(prototype),
                start,
                length,
                size,
            }
        }
        _ => {
            let length = if let Value::Object(_) = from {
                fill = many(engine, from)?;
                fill.len()
            } else {
                engine.count_for(from, count)?
            };
            View {
                bytes: engine.new_bytes(alloc::vec![0; length * count]),
                start: 0,
                length,
                size,
            }
        }
    };
    let id = engine.new_object(Kind::View(Box::new(view)), prototype);
    for (at, value) in fill.into_iter().enumerate() {
        engine.view_set(id, at, value)?;
    }
    Ok(Value::Object(id))
}

/// Everything in a list, or in anything else that has things in it.
fn many(engine: &mut Engine, from: Value) -> Fallible<Vec<Value>> {
    if let Kind::View(view) = engine.kind(from) {
        let length = view.length;
        let id = from.object().unwrap_or(engine.global);
        let values = (0..length).filter_map(|at| engine.view_get(id, at));
        return Ok(values.collect());
    }
    let method = engine.method(from, Key::Symbol(symbols::ITERATOR))?;
    if method.is_some() {
        return engine.items_of(from);
    }
    engine.list_of(from)
}

fn view_length(engine: &mut Engine, call: Call) -> Fallible {
    Ok(Value::count(engine.view(call.this)?.length))
}

fn view_bytes(engine: &mut Engine, call: Call) -> Fallible {
    let view = engine.view(call.this)?;
    Ok(Value::count(view.length * view.size.bytes()))
}

fn view_start(engine: &mut Engine, call: Call) -> Fallible {
    Ok(Value::count(engine.view(call.this)?.start))
}

fn view_buffer(engine: &mut Engine, call: Call) -> Fallible {
    Ok(Value::Object(engine.view(call.this)?.bytes))
}

fn view_name(engine: &mut Engine, call: Call) -> Fallible {
    let Kind::View(view) = engine.kind(call.this) else {
        return Ok(Value::Undefined);
    };
    let size = view.size;
    let name = SIZES.iter().find(|(known, _)| *known == size);
    Ok(engine.text(name.map_or("", |(_, name)| name)))
}

fn set_many(engine: &mut Engine, call: Call) -> Fallible {
    let view = engine.view(call.this)?;
    let from = call.get(engine, 0);
    let to = engine.count_for(call.get(engine, 1), 1)?;
    let too_long = "offset is out of bounds";
    if let Kind::View(other) = engine.kind(from) {
        let other = **other;
        if other.size == view.size {
            // The same bytes, so there is nothing to change.
            if to + other.length > view.length {
                return engine.fail(Basic::RangeError, too_long);
            }
            let count = view.size.bytes();
            let bytes = engine.bytes_of(from).unwrap_or(&[]).to_vec();
            let start = view.start + to * count;
            engine.bytes_mut(view.bytes)[start..start + bytes.len()].copy_from_slice(&bytes);
            return Ok(Value::Undefined);
        }
    }
    let values = many(engine, from)?;
    if to + values.len() > view.length {
        return engine.fail(Basic::RangeError, too_long);
    }
    if let Value::Object(id) = call.this {
        for (at, value) in values.into_iter().enumerate() {
            engine.view_set(id, to + at, value.filled())?;
        }
    }
    Ok(Value::Undefined)
}

fn range(engine: &mut Engine, call: Call, length: usize) -> Fallible<(usize, usize)> {
    let start = engine.to_place(call.get(engine, 0), length, 0)?;
    let end = engine.to_place(call.get(engine, 1), length, length)?;
    Ok((start, end.max(start)))
}

fn sub_view(engine: &mut Engine, call: Call) -> Fallible {
    let mut view = engine.view(call.this)?;
    let (start, end) = range(engine, call, view.length)?;
    view.start += start * view.size.bytes();
    view.length = end - start;
    engine.view_like(call.this, view)
}

fn slice_view(engine: &mut Engine, call: Call) -> Fallible {
    let mut view = engine.view(call.this)?;
    let (start, end) = range(engine, call, view.length)?;
    let count = view.size.bytes();
    let bytes = engine.bytes_of(call.this).unwrap_or(&[]);
    let part = bytes
        .get(start * count..end * count)
        .unwrap_or(&[])
        .to_vec();
    view.bytes = engine.new_bytes(part);
    view.start = 0;
    view.length = end - start;
    engine.view_like(call.this, view)
}

fn new_data_view(engine: &mut Engine, call: Call) -> Fallible {
    let from = call.get(engine, 0);
    let (Value::Object(id), Kind::Bytes(bytes)) = (from, engine.kind(from)) else {
        return engine.type_error("First argument to DataView constructor must be an ArrayBuffer");
    };
    let all = bytes.len();
    let start = engine.count_for(call.get(engine, 1), 1)?;
    let length = match call.get(engine, 2) {
        Value::Undefined => all.saturating_sub(start),
        length => engine.count_for(length, 1)?,
    };
    if start + length > all {
        return engine.fail(Basic::RangeError, "Start offset is outside the bounds");
    }
    let view = View {
        bytes: id,
        start,
        length,
        size: Size::U8,
    };
    engine.new_for(call.new_target, Basic::DataView, Kind::View(Box::new(view)))
}

/// Where in the bytes a number is.
fn data_place(engine: &mut Engine, call: Call, size: Size) -> Fallible<(Id, usize)> {
    let view = engine.view(call.this)?;
    let at = engine.to_whole(call.get(engine, 0))?;
    if at < 0.0 || at + size.bytes() as f64 > view.length as f64 {
        return engine.fail(
            Basic::RangeError,
            "Offset is outside the bounds of the DataView",
        );
    }
    Ok((view.bytes, view.start + at as usize))
}

fn data_get<const SIZE: usize>(engine: &mut Engine, call: Call) -> Fallible {
    let (size, _) = SIZES[SIZE];
    let (id, start) = data_place(engine, call, size)?;
    let is_little = engine.is_true(call.get(engine, 1));
    let mut bytes = engine.bytes(id)[start..start + size.bytes()].to_vec();
    if !is_little {
        bytes.reverse();
    }
    Ok(size.read(&bytes))
}

fn data_set<const SIZE: usize>(engine: &mut Engine, call: Call) -> Fallible {
    let (size, _) = SIZES[SIZE];
    let (id, start) = data_place(engine, call, size)?;
    let is_little = engine.is_true(call.get(engine, 2));
    let bytes = engine.encode(size, call.get(engine, 1))?;
    let mut bytes = bytes[..size.bytes()].to_vec();
    if !is_little {
        bytes.reverse();
    }
    engine.bytes_mut(id)[start..start + bytes.len()].copy_from_slice(&bytes);
    Ok(Value::Undefined)
}

/// Letters for bytes, as most of the web writes them.
pub fn plain(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
