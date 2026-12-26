//! What an element that plays something has: its files, its settings and how it is doing.

use super::file::{File, State};
use super::guide::Guide;
use super::track::{SPEED, Track};
use crate::pages::address::Address;
use crate::pictures::Picture;
use crate::video::screen::Screen;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Relaxed;
use uno::threads::Thread;

/// How often scripts hear where it is, in milliseconds.
const TICK: u64 = 250;
/// Shorter waiting is none.
const SHORT: u64 = 200;

/// How it is doing, for scripts and for the controls.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Condition {
    pub is_playing: bool,
    pub has_ended: bool,
    pub is_waiting: bool,
    pub has_failed: bool,
    pub is_loading: bool,
    /// There is enough of it to go on from there.
    pub has_more: bool,
    /// It does not have to be a file.
    pub is_stream: bool,
    /// Both in milliseconds.
    pub place: u64,
    pub time: Option<u64>,
    pub loaded: u64,
}

pub struct Player {
    /// The files that it can play, in the order that the page wants.
    choices: Vec<Arc<str>>,
    /// Which of them it uses. After the last one, there is nothing to play.
    choice: usize,
    track: Option<Arc<Track>>,
    /// It has pictures too.
    pub is_film: bool,
    screen: Option<Arc<Screen>>,
    /// How large they are, once that is known.
    size: Option<(i32, i32)>,
    has_new_size: bool,
    /// The number of the picture that got drawn last.
    drawn: u32,
    /// The controls of a film are there until then.
    pub shown_until: u64,
    pub shows_controls: bool,
    /// Someone wants to hear it.
    is_on: bool,
    /// Of 1000 each.
    pub volume: u32,
    pub speed: u32,
    pub is_muted: bool,
    /// It was on the page before.
    pub was_shown: bool,
    /// The page may start it by itself, but only once.
    pub may_start: bool,
    /// The controls move to here while someone holds them.
    pub held: Option<u64>,
    told: Told,
    /// How the controls looked the last time.
    looked: Option<(Condition, u32, bool)>,
}

/// What scripts know already.
#[derive(Default)]
struct Told {
    has_files: bool,
    is_ready: bool,
    has_more: bool,
    size: Option<(i32, i32)>,
    is_on: bool,
    is_heard: bool,
    is_waiting: bool,
    /// It waits since then.
    waits_since: Option<u64>,
    has_failed: bool,
    time: Option<u64>,
    /// How loud it is, and how fast.
    settings: Option<(u32, bool, u32)>,
    is_going: bool,
    /// It went somewhere, or stopped, since scripts heard of it.
    has_moved: bool,
    has_stopped: bool,
    tick: u64,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            choices: Vec::new(),
            choice: 0,
            track: None,
            is_film: false,
            screen: None,
            size: None,
            has_new_size: false,
            drawn: 0,
            shown_until: 0,
            shows_controls: true,
            is_on: false,
            volume: 1000,
            speed: SPEED,
            is_muted: false,
            was_shown: false,
            may_start: true,
            held: None,
            told: Told::default(),
            looked: None,
        }
    }
}

impl Player {
    pub fn new(is_muted: bool, is_film: bool) -> Self {
        Self {
            is_muted,
            is_film,
            ..Self::default()
        }
    }

    pub fn choices(&self) -> &[Arc<str>] {
        &self.choices
    }

    /// Starts over with other files.
    pub fn set_choices(&mut self, choices: Vec<Arc<str>>) {
        self.put_away();
        let old = core::mem::take(&mut self.told);
        // These stay as they are.
        self.told.settings = old.settings;
        (self.choices, self.choice, self.track) = (choices, 0, None);
        (self.is_on, self.held, self.may_start) = (false, None, true);
        (self.screen, self.size) = (None, None);
    }

    /// The file that it needs, if it does not have it yet.
    pub fn wanted(&self) -> Option<&Arc<str>> {
        let choice = self.choices.get(self.choice)?;
        self.track.is_none().then_some(choice)
    }

    pub fn use_file(&mut self, file: Arc<File>) {
        let track = Arc::new(Track::new(file));
        self.screen = self.is_film.then(|| Arc::new(Screen::new(track.clone())));
        self.track = Some(track);
        self.apply();
    }

    /// Nobody can see or hear it any more.
    pub fn put_away(&mut self) {
        self.stop();
        if let Some(screen) = &self.screen {
            screen.look_away();
        }
    }

    /// Is the size of the pictures another one than the last time?
    pub fn takes_size(&mut self) -> bool {
        core::mem::take(&mut self.has_new_size)
    }

    /// Finds out how large the pictures are.
    fn find_size(&mut self) {
        if let Some(track) = self.track.as_ref().filter(|_| self.is_film)
            && let Guide::Movie(movie) = &track.file.content.lock().guide
            // Only streams can change it.
            && (self.size.is_none() || movie.is_stream())
            && let Some(size) = movie.size(track.place())
        {
            self.has_new_size |= self.size.replace(size) != Some(size);
        }
    }

    pub fn film_size(&self) -> Option<(i32, i32)> {
        self.size
    }

    /// What a film shows now. The size can be another one for a moment.
    pub fn picture(&self, size: (i32, i32)) -> Option<Arc<Picture>> {
        self.screen.as_ref()?.picture(size)
    }

    /// Is there another picture than the last time?
    pub fn has_new_picture(&mut self) -> bool {
        let count = self
            .screen
            .as_ref()
            .map_or(0, |screen| screen.count.load(Relaxed));
        core::mem::replace(&mut self.drawn, count) != count
    }

    /// Nobody can see it now, so it does not need pictures.
    pub fn look_away(&self) {
        if let Some(screen) = &self.screen {
            screen.look_away();
        }
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    /// The file that it uses, with its address.
    pub fn file(&self) -> Option<(&Arc<str>, &Arc<File>)> {
        let track = self.track.as_ref()?;
        Some((self.choices.get(self.choice)?, &track.file))
    }

    pub fn condition(&self) -> Condition {
        let mut condition = Condition {
            has_failed: !self.choices.is_empty() && self.choice >= self.choices.len(),
            is_playing: self.is_on,
            ..Condition::default()
        };
        let Some(track) = &self.track else {
            return condition;
        };
        condition.has_ended = track.has_ended();
        condition.is_waiting = track.is_waiting();
        condition.place = track.place();
        let content = track.file.content.lock();
        condition.time = content.time();
        condition.is_stream = matches!(&content.guide, Guide::Movie(movie) if movie.is_stream());
        condition.has_more = condition.has_ended || content.has(condition.place);
        let mut ranges = content.ranges().into_iter();
        let place = condition.place;
        let around = ranges.rfind(|range| range.0 <= place.max(1000));
        condition.loaded = around.map_or(0, |range| range.1);
        condition.is_loading = content.state == State::Loading;
        if let Some(time) = condition.time {
            condition.place = condition.place.min(time);
        }
        condition
    }

    /// Do the controls look different now?
    pub fn looks_new(&mut self) -> bool {
        let mut condition = self.condition();
        // It is enough to move a few times in a second.
        condition.place -= condition.place % TICK;
        condition.loaded -= condition.loaded % 1000;
        let look = Some((condition, self.volume, self.is_muted));
        core::mem::replace(&mut self.looked, look) != look
    }

    /// Uses the settings.
    pub fn apply(&self) {
        if let Some(track) = &self.track {
            let volume = if self.is_muted { 0 } else { self.volume };
            track.set(volume, self.speed);
        }
    }

    pub fn repeat(&self, repeats: bool) {
        if let Some(track) = &self.track {
            track.repeats.store(repeats, Relaxed);
        }
    }

    pub fn play(&mut self) {
        (self.is_on, self.may_start) = (true, false);
    }

    pub fn stop(&mut self) {
        (self.is_on, self.may_start) = (false, false);
        self.told.has_stopped = true;
        if let Some(track) = &self.track {
            track.pause();
        }
    }

    /// Did scripts hear that it plays, and nothing changed since then?
    pub fn is_heard(&self) -> bool {
        self.told.is_heard && !self.told.has_stopped
    }

    /// `place` is in milliseconds. Returns whether there is something to go to.
    pub fn go_to(&mut self, place: u64) -> bool {
        if let Some(track) = &self.track {
            track.go_to(place);
            self.told.has_moved = true;
        }
        self.track.is_some()
    }

    /// Goes on with everything. Adds threads that started, and says what happened, with
    /// the names that scripts know.
    pub fn step(&mut self, page: &Address, threads: &mut Vec<Thread<()>>) -> Vec<&'static str> {
        let mut news = Vec::new();
        if !self.told.has_files && !self.choices.is_empty() {
            self.told.has_files = true;
            news.push("loadstart");
        }
        if let Some(track) = &self.track {
            let content = track.file.content.lock();
            let has_failed = content.is_over() && content.rate().is_none();
            drop(content);
            if has_failed {
                // Maybe there is another one that works.
                self.choice += 1;
                (self.track, self.screen) = (None, None);
            }
        }
        if let Some(screen) = self.screen.as_ref().filter(|screen| screen.is_needed()) {
            threads.extend(screen.start());
        }
        if let Some(track) = self.track.clone().filter(|_| self.is_on) {
            if let Some(address) = self.choices.get(self.choice) {
                threads.extend(track.file.load(address, page, true));
            }
            if track.has_ended() && self.told.is_on {
                self.is_on = false;
            } else if !track.is_playing() {
                match track.play() {
                    Ok(thread) => threads.extend(thread),
                    Err(_) => self.is_on = false,
                }
            }
        }
        self.find_size();
        let condition = self.condition();
        if condition.has_failed {
            self.is_on = false;
        }
        self.tell(condition, &mut news);
        news
    }

    /// Compares how it is with what scripts know.
    fn tell(&mut self, now: Condition, news: &mut Vec<&'static str>) {
        let told = &mut self.told;
        if now.time.is_some() && told.time != now.time {
            told.time = now.time;
            news.push("durationchange");
        }
        if !told.is_ready && now.time.is_some() {
            told.is_ready = true;
            told.size = self.size;
            news.push("loadedmetadata");
        }
        if told.is_ready && told.size != self.size {
            told.size = self.size;
            news.push("resize");
        }
        if told.is_ready && now.has_more && !told.has_more {
            told.has_more = true;
            news.extend(["loadeddata", "canplay", "canplaythrough"]);
        }
        let settings = (self.volume, self.is_muted, self.speed);
        let old = told.settings.replace(settings).unwrap_or(settings);
        if (old.0, old.1) != (settings.0, settings.1) {
            news.push("volumechange");
        }
        if old.2 != settings.2 {
            news.push("ratechange");
        }
        let has_moved = core::mem::take(&mut told.has_moved);
        // Streams are only there once a script brought what belongs there.
        let is_going = self.track.as_ref().is_some_and(|track| track.is_going())
            || (has_moved || told.is_going) && now.is_stream && !now.has_more;
        if has_moved {
            news.push("seeking");
        }
        if (has_moved || told.is_going) && !is_going {
            news.extend(["timeupdate", "seeked"]);
        }
        told.is_going = is_going;
        if core::mem::take(&mut told.has_stopped) && self.is_on && told.is_on {
            // It goes on already.
            news.push("pause");
            (told.is_on, told.is_heard) = (false, false);
        }
        if self.is_on && !told.is_on {
            news.push("play");
        }
        let time = uno::uptime();
        let since = (self.is_on && now.is_waiting).then(|| *told.waits_since.get_or_insert(time));
        told.waits_since = since;
        // Everything needs a moment to start, but that is not worth mentioning.
        let is_waiting = since.is_some_and(|since| time >= since + SHORT);
        if is_waiting && !told.is_waiting {
            news.push("waiting");
        }
        told.is_waiting = is_waiting;
        let is_silent = if told.is_heard {
            is_waiting
        } else {
            now.is_waiting
        };
        let is_heard = self.is_on && !is_silent && now.time.is_some();
        if is_heard && !told.is_heard {
            news.push("playing");
        }
        told.is_heard = is_heard;
        if is_heard && time >= told.tick + TICK {
            told.tick = time;
            news.push("timeupdate");
        }
        if !self.is_on && told.is_on && !now.has_failed {
            if now.has_ended {
                news.push("timeupdate");
            }
            news.push("pause");
            if now.has_ended {
                news.push("ended");
            }
        }
        told.is_on = self.is_on;
        if now.has_failed && !told.has_failed {
            news.push("error");
        }
        told.has_failed = now.has_failed;
    }
}
