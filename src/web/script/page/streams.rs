//! Lets scripts put films together.

use super::Tool;
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use crate::sound;
use crate::video::movie::ENDLESS;
use crate::video::ranges::Ranges;
use crate::video::stream::{Stream, Wish};
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("makeStream", 0, make),
    ("keepStream", 2, keep),
    ("dropStream", 1, drop_stream),
    ("addSource", 1, add_source),
    ("endSource", 2, end_source),
    ("addToSource", 7, add),
    ("resetSource", 2, reset),
    ("takeOut", 4, take_out),
    ("sourceRanges", 2, source_ranges),
    ("streamTime", 1, time),
    ("setStreamTime", 2, set_time),
    ("endStream", 2, end),
    ("isStreamFull", 1, is_full),
    ("ranges", 0, ranges),
    ("canStream", 1, can_stream),
];

fn whole(engine: &mut Engine, call: Call, place: usize) -> Fallible<i32> {
    Ok(engine.to_number(call.get(engine, place))? as i32)
}

/// Seconds as microseconds. What is too large for that is as large as it gets.
fn moment(engine: &mut Engine, call: Call, place: usize) -> Fallible<i64> {
    Ok((engine.to_number(call.get(engine, place))? * 1e6) as i64)
}

fn seconds(time: i64) -> Value {
    Value::number(time as f64 / 1e6)
}

fn list(engine: &mut Engine, ranges: &Ranges) -> Value {
    let sides = ranges.iter().flat_map(|&(from, to)| [from.max(0), to]);
    let list: Vec<Value> = sides.map(seconds).collect();
    engine.list(list)
}

/// The stream whose number is the first thing that is given.
fn stream(engine: &mut Engine, call: Call) -> Fallible<Option<&mut Stream>> {
    let number = whole(engine, call, 0)?;
    Ok(engine.page.view.sounds.streams.get_mut(&number))
}

fn make(engine: &mut Engine, _: Call) -> Fallible {
    let streams = &mut engine.page.view.sounds.streams;
    let number = streams.last_key_value().map_or(1, |(last, _)| last + 1);
    streams.insert(number, Stream::default());
    Ok(Value::Int(number))
}

/// keepStream(address, stream)
fn keep(engine: &mut Engine, call: Call) -> Fallible {
    let address = engine.to_string(call.get(engine, 0))?;
    let number = whole(engine, call, 1)?;
    engine.page.view.sounds.keep_stream(&address, number);
    Ok(Value::Undefined)
}

fn drop_stream(engine: &mut Engine, call: Call) -> Fallible {
    let number = whole(engine, call, 0)?;
    engine.page.view.sounds.streams.remove(&number);
    Ok(Value::Undefined)
}

fn add_source(engine: &mut Engine, call: Call) -> Fallible {
    let stream = stream(engine, call)?;
    Ok(Value::Int(stream.map_or(0, Stream::add_source)))
}

fn end_source(engine: &mut Engine, call: Call) -> Fallible {
    let source = whole(engine, call, 1)?;
    if let Some(stream) = stream(engine, call)? {
        stream.end_source(source);
    }
    Ok(Value::Undefined)
}

/// addToSource(stream, source, bytes, offset, start, from, to): without a start, times are
/// as they say. Returns when the new parts start and end, or why there is a problem.
fn add(engine: &mut Engine, call: Call) -> Fallible {
    let source = whole(engine, call, 1)?;
    let start = call.get(engine, 4);
    let wish = Wish {
        offset: moment(engine, call, 3)?,
        start: match start {
            Value::Undefined | Value::Null => None,
            _ => Some(moment(engine, call, 4)?),
        },
        window: (moment(engine, call, 5)?, moment(engine, call, 6)?),
    };
    let Some(bytes) = engine.bytes_of(call.get(engine, 2)).map(Vec::from) else {
        return Ok(Value::Undefined);
    };
    let Some(stream) = stream(engine, call)? else {
        return Ok(Value::Undefined);
    };
    match stream.add(source, &bytes, wish) {
        Ok(None) => Ok(Value::Undefined),
        Ok(Some(range)) => Ok(list(engine, &Ranges::from([range]))),
        Err(problem) => Ok(engine.text(problem)),
    }
}

fn reset(engine: &mut Engine, call: Call) -> Fallible {
    let source = whole(engine, call, 1)?;
    if let Some(stream) = stream(engine, call)? {
        stream.reset(source);
    }
    Ok(Value::Undefined)
}

/// takeOut(stream, source, from, to)
fn take_out(engine: &mut Engine, call: Call) -> Fallible {
    let source = whole(engine, call, 1)?;
    let (from, to) = (moment(engine, call, 2)?, moment(engine, call, 3)?);
    if let Some(stream) = stream(engine, call)? {
        stream.take_out(source, from, to);
    }
    Ok(Value::Undefined)
}

fn source_ranges(engine: &mut Engine, call: Call) -> Fallible {
    let source = whole(engine, call, 1)?;
    let ranges = stream(engine, call)?.map(|stream| stream.ranges(source));
    Ok(list(engine, &ranges.unwrap_or_default()))
}

/// In seconds. It is below zero if nobody knows it.
fn time(engine: &mut Engine, call: Call) -> Fallible {
    let time = stream(engine, call)?.and_then(Stream::time);
    Ok(match time {
        None => Value::Int(-1),
        Some(time) if time >= ENDLESS => Value::number(f64::INFINITY),
        Some(time) => Value::number(time as f64 / 1000.0),
    })
}

fn set_time(engine: &mut Engine, call: Call) -> Fallible {
    let time = engine.to_number(call.get(engine, 1))? * 1000.0 + 0.5;
    if let Some(stream) = stream(engine, call)? {
        stream.set_time((time as u64).min(ENDLESS));
    }
    Ok(Value::Undefined)
}

/// endStream(stream, how): 0 if more comes after all, 1 if not, and 2 if it failed.
fn end(engine: &mut Engine, call: Call) -> Fallible {
    let how = whole(engine, call, 1)?;
    if let Some(stream) = stream(engine, call)? {
        match how {
            2 => stream.fail(),
            _ => stream.set_end(how == 1),
        }
    }
    Ok(Value::Undefined)
}

fn is_full(engine: &mut Engine, call: Call) -> Fallible {
    let stream = stream(engine, call)?;
    Ok(stream.is_some_and(|stream| stream.is_full()).into())
}

/// The parts of the time that an element has, in seconds.
fn ranges(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let player = engine.page.view.know_sound(id);
    let ranges = player.file().map(|(_, file)| file.content.lock().ranges());
    let ranges = ranges.unwrap_or_default().into_iter();
    let ranges = ranges.map(|(from, to)| (from as i64 * 1000, to as i64 * 1000));
    let ranges: Ranges = ranges.collect();
    Ok(list(engine, &ranges))
}

fn can_stream(engine: &mut Engine, call: Call) -> Fallible {
    let kind = engine.to_string(call.get(engine, 0))?;
    Ok(sound::can_stream(&kind).into())
}
