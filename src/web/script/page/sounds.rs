//! Lets scripts play sound and films.

use super::Tool;
use crate::pages::tree::Id;
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use crate::sound;
use crate::sound::player::Player;
use crate::video::movie::ENDLESS;
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("sound", 0, sound),
    ("soundFile", 0, sound_file),
    ("playSound", 0, play_sound),
    ("isHeard", 0, is_heard),
    ("filmSize", 0, film_size),
    ("stopSound", 0, stop_sound),
    ("moveSound", 1, move_sound),
    ("setSound", 3, set_sound),
    ("loadSound", 0, load_sound),
    ("keepSound", 2, keep_sound),
    ("canPlay", 1, can_play),
];

fn player(engine: &mut Engine, call: Call) -> Fallible<(Id, &mut Player)> {
    let id = engine.node_of(call.this)?;
    Ok((id, engine.page.view.know_sound(id)))
}

/// How an element is doing: whether it plays, whether it is at its end, where it is and
/// how long it is in seconds, how much of that is loaded, how loud and how fast it is,
/// whether it is quiet, waits, loads, or has failed, and whether there is a file. The
/// length is below zero if nobody knows it.
fn sound(engine: &mut Engine, call: Call) -> Fallible {
    let (_, player) = player(engine, call)?;
    let now = player.condition();
    let seconds = |time: u64| Value::number(time as f64 / 1000.0);
    let list = Vec::from([
        Value::Bool(now.is_playing),
        Value::Bool(now.has_ended),
        seconds(now.place),
        now.time.map_or(Value::Int(-1), |time| match time {
            ENDLESS.. => Value::number(f64::INFINITY),
            _ => seconds(time),
        }),
        seconds(now.loaded),
        seconds(player.volume.into()),
        seconds(player.speed.into()),
        Value::Bool(player.is_muted),
        Value::Bool(now.is_waiting),
        Value::Bool(now.is_loading),
        Value::Bool(now.has_failed),
        Value::Bool(!player.choices().is_empty()),
    ]);
    Ok(engine.list(list))
}

/// The address of the file that an element plays.
fn sound_file(engine: &mut Engine, call: Call) -> Fallible {
    let (_, player) = player(engine, call)?;
    let address = player.file().map(|(address, _)| address.clone());
    Ok(engine.text(address.as_deref().unwrap_or("")))
}

/// Returns 1 if the page may not make noise by itself, and 2 if there is nothing to play.
fn play_sound(engine: &mut Engine, call: Call) -> Fallible {
    let (id, player) = player(engine, call)?;
    let (is_quiet, is_on) = (player.is_muted || player.volume == 0, player.is_on());
    if player.choices().is_empty() || player.condition().has_failed {
        return Ok(Value::Int(2));
    }
    let page = &mut engine.page;
    if !page.view.has_acted && !is_quiet && !is_on {
        return Ok(Value::Int(1));
    }
    page.view.sounds.play(id);
    Ok(Value::Int(0))
}

/// The width and height of the pictures. They are zero until someone knows them.
fn film_size(engine: &mut Engine, call: Call) -> Fallible {
    let (width, height) = player(engine, call)?.1.film_size().unwrap_or((0, 0));
    let list = Vec::from([Value::Int(width), Value::Int(height)]);
    Ok(engine.list(list))
}

/// Do scripts know already that it can be heard?
fn is_heard(engine: &mut Engine, call: Call) -> Fallible {
    Ok(player(engine, call)?.1.is_heard().into())
}

fn stop_sound(engine: &mut Engine, call: Call) -> Fallible {
    player(engine, call)?.1.stop();
    Ok(Value::Undefined)
}

/// Goes to a time in seconds. Returns whether there is something to go to.
fn move_sound(engine: &mut Engine, call: Call) -> Fallible {
    let time = engine.to_number(call.get(engine, 0))?;
    // The half makes up for what is not exact.
    let time = (time * 1000.0 + 0.5).clamp(0.0, 1e12) as u64;
    Ok(player(engine, call)?.1.go_to(time).into())
}

/// setSound(volume, speed, isMuted)
fn set_sound(engine: &mut Engine, call: Call) -> Fallible {
    let volume = engine.to_number(call.get(engine, 0))?;
    let speed = engine.to_number(call.get(engine, 1))?;
    let is_muted = engine.is_true(call.get(engine, 2));
    let (_, player) = player(engine, call)?;
    // The halves make up for what is not exact.
    player.volume = (volume * 1000.0 + 0.5).clamp(0.0, 1000.0) as u32;
    player.speed = (speed * 1000.0 + 0.5).clamp(0.0, 16_000.0) as u32;
    player.is_muted = is_muted;
    player.apply();
    Ok(Value::Undefined)
}

/// Starts over from nothing.
fn load_sound(engine: &mut Engine, call: Call) -> Fallible {
    let (_, player) = player(engine, call)?;
    let choices = player.choices().to_vec();
    player.set_choices(choices);
    engine.page.view.sounds.forget_failed();
    Ok(Value::Undefined)
}

/// keepSound(address, bytes): a file that a page made itself. Without bytes, nobody needs
/// it any more.
fn keep_sound(engine: &mut Engine, call: Call) -> Fallible {
    let address = engine.to_string(call.get(engine, 0))?;
    let bytes = engine.bytes_of(call.get(engine, 1)).map(Vec::from);
    let sounds = &mut engine.page.view.sounds;
    match bytes {
        Some(bytes) => sounds.keep(&address, &bytes),
        None => sounds.forget(&address),
    }
    Ok(Value::Undefined)
}

fn can_play(engine: &mut Engine, call: Call) -> Fallible {
    let kind = engine.to_string(call.get(engine, 0))?;
    Ok(sound::can_play(&kind).into())
}
