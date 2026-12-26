//! Plays a file in a thread of its own.

use super::file::File;
use super::pace::{self, Pace};
use super::reader::{Reader, Step};
use super::{Sample, guide::Guide};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use uno::threads::{self, Thread};
use uno::{Error, sound};

/// How many samples are on their way to the speakers. With fewer, there could be gaps,
/// and with more, it takes longer until someone hears that something changed.
const AHEAD: usize = 7200;
/// How long it takes to get as loud as it should be, in samples. Without that, there
/// would be a click.
const FADE: i32 = 480;
/// What stands for the usual loudness, and the usual speed.
const ONE: i32 = 1 << 16;
pub const SPEED: u32 = 1000;
/// Nobody wants to go anywhere.
const NOWHERE: u64 = u64::MAX;
/// A sample in milliseconds.
const PER_MILLISECOND: usize = pace::RATE as usize / 1000;

/// What the window and the thread both know.
pub struct Track {
    pub file: Arc<File>,
    /// The number of the thread that plays, or 0.
    run: AtomicU32,
    /// How many threads there were.
    runs: AtomicU32,
    /// Where it is and where it should go, in milliseconds.
    place: AtomicU64,
    goal: AtomicU64,
    /// Up to `ONE`.
    volume: AtomicU32,
    speed: AtomicU32,
    pub repeats: AtomicBool,
    has_ended: AtomicBool,
    /// It would play, but the rest of the file is not there yet.
    is_waiting: AtomicBool,
}

impl Track {
    pub fn new(file: Arc<File>) -> Self {
        Self {
            file,
            run: AtomicU32::new(0),
            runs: AtomicU32::new(0),
            place: AtomicU64::new(0),
            goal: AtomicU64::new(NOWHERE),
            volume: AtomicU32::new(ONE as u32),
            speed: AtomicU32::new(SPEED),
            repeats: AtomicBool::new(false),
            has_ended: AtomicBool::new(false),
            is_waiting: AtomicBool::new(false),
        }
    }

    pub fn place(&self) -> u64 {
        match self.goal.load(Relaxed) {
            NOWHERE => self.place.load(Relaxed),
            goal => goal,
        }
    }

    pub fn has_ended(&self) -> bool {
        self.has_ended.load(Relaxed)
    }

    pub fn is_playing(&self) -> bool {
        self.run.load(Relaxed) != 0
    }

    pub fn is_waiting(&self) -> bool {
        self.is_waiting.load(Relaxed)
    }

    /// Is it on its way to another place?
    pub fn is_going(&self) -> bool {
        self.goal.load(Relaxed) != NOWHERE
    }

    fn take_goal(&self) -> Option<u64> {
        let goal = self.goal.swap(NOWHERE, Relaxed);
        (goal != NOWHERE).then_some(goal)
    }

    /// Of 1000 each.
    pub fn set(&self, volume: u32, speed: u32) {
        self.volume
            .store(volume.min(1000) * ONE as u32 / 1000, Relaxed);
        self.speed.store(speed, Relaxed);
    }

    /// `place` is in milliseconds.
    pub fn go_to(&self, place: u64) {
        let time = self.file.content.lock().time();
        let place = place.min(time.unwrap_or(u64::MAX - 1));
        if self.is_playing() {
            self.goal.store(place, Relaxed);
            self.file.tell();
        } else {
            self.place.store(place, Relaxed);
        }
        self.has_ended.store(false, Relaxed);
    }

    /// Starts the thread, if it does not play already.
    pub fn play(self: &Arc<Self>) -> Result<Option<Thread<()>>, Error> {
        if self.is_playing() {
            return Ok(None);
        }
        if self.has_ended.swap(false, Relaxed) {
            self.place.store(0, Relaxed);
        }
        let run = self.runs.fetch_add(1, Relaxed) + 1;
        self.run.store(run, Relaxed);
        self.is_waiting.store(true, Relaxed);
        let (track, start) = (self.clone(), self.place());
        self.goal.store(NOWHERE, Relaxed);
        let thread = threads::start(move || track.run(run, start));
        if thread.is_err() {
            self.pause();
        }
        thread.map(Some)
    }

    pub fn pause(&self) {
        if let Some(goal) = self.take_goal() {
            self.place.store(goal, Relaxed);
        }
        self.run.store(0, Relaxed);
        self.is_waiting.store(false, Relaxed);
        self.file.tell();
    }

    fn run(&self, run: u32, start: u64) {
        let is_on = || self.run.load(Relaxed) == run;
        let mut reader = Reader::default();
        let mut speaker = Speaker::default();
        let (mut samples, mut goal) = (Vec::new(), Some(start));
        // Sound from before a jump can still be on its way, but time starts here.
        let mut first = start;
        let tell_place = |reader: &Reader, speaker: &Speaker, rate: u32, first: u64| {
            let ahead = (speaker.ahead() / PER_MILLISECOND) as u64;
            let ahead = ahead * u64::from(self.speed.load(Relaxed)) / u64::from(SPEED);
            let place = reader.now * 1000 / u64::from(rate);
            if is_on() {
                self.place
                    .store(place.saturating_sub(ahead).max(first), Relaxed);
            }
        };
        // Is what is on its way to the speakers from here?
        let mut is_flowing = false;
        while is_on() {
            if speaker.waits() {
                continue;
            }
            if let Some(new) = self.take_goal() {
                (goal, first) = (Some(new), new);
                self.place.store(new, Relaxed);
            }
            let known = self.file.news.load(Relaxed);
            samples.clear();
            let mut content = self.file.content.lock();
            let rate = content.rate();
            let step = match rate {
                Some(rate) => {
                    if let Some(goal) = goal.take() {
                        drop(content);
                        self.fade(&mut reader, &mut speaker, rate);
                        reader.go_to(goal * u64::from(rate) / 1000);
                        speaker.forget();
                        is_flowing = false;
                        content = self.file.content.lock();
                    }
                    let (bytes, guide) = (&content.bytes, &content.guide);
                    let (length, is_over) = (content.length(), content.is_over());
                    reader.read(bytes, guide, length, is_over, &mut samples)
                }
                None if content.is_over() || matches!(content.guide, Guide::Nothing) => Step::End,
                None => Step::Later,
            };
            drop(content);
            let rate = rate.unwrap_or(pace::RATE);
            match step {
                Step::Some => {
                    let speed = self.speed.load(Relaxed);
                    let volume = self.volume.load(Relaxed) as i32;
                    speaker.play(&samples, rate, speed, volume);
                    self.is_waiting.store(false, Relaxed);
                    tell_place(&reader, &speaker, rate, first);
                    is_flowing = true;
                }
                // The last bit before a gap is still on its way.
                Step::Later if is_flowing => {
                    tell_place(&reader, &speaker, rate, first);
                    is_flowing = speaker.ahead() > 0;
                    uno::sleep(10);
                }
                Step::Later => {
                    self.is_waiting.store(is_on(), Relaxed);
                    self.file.wait(known);
                }
                // Without a gap, because some sounds are made for that.
                Step::End if self.repeats.load(Relaxed) && reader.now > 0 => {
                    first = 0;
                    reader.go_to(0);
                }
                Step::End => {
                    // The last bit is still on its way.
                    while speaker.ahead() > 0 && is_on() && !self.is_going() {
                        uno::sleep(10);
                    }
                    if is_on() && !self.is_going() {
                        let time = self.file.content.lock().time();
                        self.place.store(time.unwrap_or(0), Relaxed);
                        self.is_waiting.store(false, Relaxed);
                        self.has_ended.store(true, Relaxed);
                        self.run.store(0, Relaxed);
                        return;
                    }
                }
            }
        }
        let rate = self.file.content.lock().rate();
        self.fade(&mut reader, &mut speaker, rate.unwrap_or(pace::RATE));
    }

    /// Plays a tiny bit more that gets quiet, because sound that just stops clicks.
    fn fade(&self, reader: &mut Reader, speaker: &mut Speaker, rate: u32) {
        if speaker.volume == 0 {
            return;
        }
        let mut samples = Vec::new();
        let content = self.file.content.lock();
        let (length, is_over) = (content.length(), content.is_over());
        let (bytes, guide) = (&content.bytes, &content.guide);
        let step = reader.read(bytes, guide, length, is_over, &mut samples);
        drop(content);
        if step == Step::Some {
            speaker.play(&samples, rate, SPEED, 0);
        }
    }
}

/// What goes to the speakers of the device.
#[derive(Default)]
struct Speaker {
    /// Changes the rate, which this is for.
    pace: Option<(u32, Pace)>,
    new: Vec<Sample>,
    /// How loud the last sample was.
    volume: i32,
    /// There are no speakers, so time just passes until then.
    until: Option<u64>,
}

impl Speaker {
    /// How many samples are still to be heard.
    fn ahead(&self) -> usize {
        match self.until {
            Some(until) => until.saturating_sub(uno::uptime()) as usize * PER_MILLISECOND,
            None => sound::waiting().unwrap_or(0),
        }
    }

    /// Rests if there is enough on its way. Returns whether it did.
    fn waits(&self) -> bool {
        let more = self.ahead().saturating_sub(AHEAD);
        if more > 0 {
            uno::sleep((more / PER_MILLISECOND + 1).min(50) as u64);
        }
        more > 0
    }

    /// Something else comes next.
    fn forget(&mut self) {
        self.volume = 0;
        if let Some((_, pace)) = &mut self.pace {
            pace.forget();
        }
    }

    fn play(&mut self, samples: &[Sample], rate: u32, speed: u32, volume: i32) {
        let rate = (rate * (speed / 10) / (SPEED / 10)).clamp(1000, 4 * pace::RATE);
        let pace = match &mut self.pace {
            Some((known, pace)) if *known == rate => pace,
            pace => &mut pace.insert((rate, Pace::new(rate))).1,
        };
        self.new.clear();
        pace.change(samples, &mut self.new);
        for sample in &mut self.new {
            let step = (volume - self.volume).clamp(-ONE / FADE, ONE / FADE);
            self.volume += step;
            *sample = sample.map(|side| ((i32::from(side) * (self.volume >> 1)) >> 15) as i16);
        }
        if self.until.is_none() && sound::play(&self.new).is_err() {
            self.until = Some(0);
        }
        if let Some(until) = &mut self.until {
            let time = self.new.len() / PER_MILLISECOND;
            *until = uno::uptime().max(*until) + time as u64;
        }
    }
}
