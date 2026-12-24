//! Short sounds, played by a thread so that the game never waits for them.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use uno::sound::{self, RATE, Sample};
use uno::threads::{self, Thread};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Jump = 1,
    Bone,
    Hundred,
    Crash,
}

pub struct Speaker {
    /// The sound that should play next, or zero.
    wanted: Arc<AtomicU32>,
    /// There is none without memory for it. It ends together with the program.
    _thread: Option<Thread<()>>,
    pub is_off: bool,
}

impl Speaker {
    pub fn new() -> Self {
        let wanted = Arc::new(AtomicU32::new(0));
        let own = wanted.clone();
        let thread = threads::start(move || {
            loop {
                let _ = uno::sync::wait_on(&own, 0, uno::FOREVER);
                let samples = match own.swap(0, Ordering::Relaxed) {
                    1 => tones(&[(420, 820, 110)], 5),
                    2 => tones(&[(990, 990, 60), (1320, 1320, 130)], 6),
                    3 => tones(&[(660, 660, 70), (880, 880, 70), (1100, 1100, 140)], 6),
                    4 => tones(&[(300, 70, 320)], 3),
                    _ => continue,
                };
                // Without a sound card, it is just quiet.
                let _ = sound::play(&samples);
            }
        });
        Self {
            wanted,
            _thread: thread.ok(),
            is_off: false,
        }
    }

    pub fn play(&self, sound: Sound) {
        if !self.is_off {
            self.wanted.store(sound as u32, Ordering::Relaxed);
            uno::sync::wake(&self.wanted, 1);
        }
    }
}

/// Tones one after the other: the frequency at the start and at the end in hertz, and
/// how many milliseconds it takes. More `quieter` makes them quieter.
fn tones(tones: &[(u32, u32, u32)], quieter: i32) -> Vec<Sample> {
    let mut samples = Vec::new();
    let mut phase = 0u32;
    for &(from, to, milliseconds) in tones {
        let count = RATE / 1000 * milliseconds;
        for place in 0..count {
            let frequency = from as i32 + (to as i32 - from as i32) * place as i32 / count as i32;
            // A full turn is all of the 32 bits.
            phase = phase.wrapping_add((frequency as u32) * (u32::MAX / RATE));
            // Two parabolas, which sound almost like a sine.
            let part = (phase >> 16) as i32 % 32768;
            let height = part * (32768 - part) / 16384;
            let height = if phase >> 31 == 0 { height } else { -height };
            // It starts within 3 ms, and then gets quieter to the end.
            let start = place.min(RATE * 3 / 1000) as i32 * 256 / (RATE as i32 * 3 / 1000);
            let end = (count - place) as i32 * 256 / count as i32;
            let loudness = start.min(end);
            samples.push([(height / quieter * loudness / 256) as i16; 2]);
        }
    }
    samples
}
