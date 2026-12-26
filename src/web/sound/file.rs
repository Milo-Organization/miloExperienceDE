//! Loads the files of sounds in threads. They can play while they load.

use super::bytes::Bytes;
use super::guide::Guide;
use crate::pages::address::Address;
use crate::pages::fetch::{self, Answer, Purpose, Question};
use crate::pages::load::{STACK, data_of};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use uno::sync::{self, Mutex};
use uno::threads::{self, Thread};

/// So much of a file is enough to know how long it is. Short sounds are whole then.
const START: usize = 192 << 10;
/// More than this does not get into the memory. It is more than two hours of music.
const MOST: usize = 160 << 20;
/// Films can say late what is in them. This much loads for that before someone plays them.
const LONGEST_START: usize = 6 << 20;
/// How often to try again when a connection ends too early.
const TRIES: usize = 4;
/// What to ask servers for.
const WANTED: &str = "audio/mpeg,video/mp4,audio/mp4,audio/wav;q=0.9,*/*;q=0.5";

#[derive(Clone, PartialEq, Eq)]
pub enum State {
    /// Nobody is loading it now, and there is more.
    Resting,
    Loading,
    Whole,
    /// There will not be more of it, and why.
    Failed(String),
}

pub struct Content {
    pub bytes: Bytes,
    pub guide: Guide,
    /// How large it will be, if the server says so.
    size: Option<usize>,
    pub state: State,
}

impl Content {
    /// Nothing else will come.
    pub fn is_over(&self) -> bool {
        matches!(self.state, State::Whole | State::Failed(_))
    }

    /// Is enough there to say how long it is, and to show what it looks like?
    fn has_start(&self) -> bool {
        let count = self.bytes.len();
        count >= LONGEST_START || count >= START && self.guide.has_start(&self.bytes)
    }

    /// How many samples it has. This can be a guess.
    pub fn length(&self) -> Option<u64> {
        self.guide.length(&self.bytes, self.size, self.is_over())
    }

    /// How many samples a second has.
    pub fn rate(&self) -> Option<u32> {
        self.guide.rate(&self.bytes)
    }

    /// The same in milliseconds.
    pub fn time(&self) -> Option<u64> {
        Some(self.length()? * 1000 / u64::from(self.rate()?))
    }

    /// The parts of the time that are there, in milliseconds.
    pub fn ranges(&self) -> Vec<(u64, u64)> {
        let stream = match &self.guide {
            Guide::Movie(movie) => movie.ranges(),
            _ => None,
        };
        if let Some(ranges) = stream {
            let whole = |time: i64| time.max(0) as u64;
            let parts = ranges.iter();
            return parts
                .map(|part| (whole(part.0) / 1000, whole(part.1) / 1000))
                .collect();
        }
        let loaded = self.loaded();
        (loaded > 0).then_some((0, loaded)).into_iter().collect()
    }

    /// Is there enough to go on from a time in milliseconds?
    pub fn has(&self, place: u64) -> bool {
        match &self.guide {
            Guide::Movie(movie) => movie.has(place),
            guide => guide.rate(&self.bytes).is_some(),
        }
    }

    /// How much of the time is there already.
    pub fn loaded(&self) -> u64 {
        let time = self.time().unwrap_or(0);
        match self.size {
            Some(size) if !self.is_over() => time * self.bytes.len() as u64 / size.max(1) as u64,
            _ if self.is_over() => time,
            _ => 0,
        }
    }
}

pub struct File {
    pub content: Mutex<Content>,
    /// Goes up when there is something new.
    pub news: AtomicU32,
    /// Someone plays it, so the start is not enough.
    is_wanted: AtomicBool,
    must_stop: AtomicBool,
}

impl File {
    fn with(bytes: Bytes, state: State) -> Self {
        let mut guide = Guide::default();
        guide.look(&bytes, state == State::Whole);
        Self {
            content: Mutex::new(Content {
                bytes,
                guide,
                size: None,
                state,
            }),
            news: AtomicU32::new(0),
            is_wanted: AtomicBool::new(false),
            must_stop: AtomicBool::new(false),
        }
    }

    pub fn new(address: &str) -> Self {
        match data_of(address) {
            Some(data) => Self::made(&data),
            None => Self::with(Bytes::default(), State::Resting),
        }
    }

    /// One that a script puts together, bit by bit.
    pub fn stream() -> Self {
        Self::with(Bytes::default(), State::Loading)
    }

    /// One that is all there.
    pub fn made(data: &[u8]) -> Self {
        let mut bytes = Bytes::default();
        let state = match bytes.add(data) {
            true => State::Whole,
            false => State::Failed("there is not enough memory".to_string()),
        };
        Self::with(bytes, state)
    }

    /// Waits until something is new, or for a moment.
    pub fn wait(&self, known: u32) {
        let _ = sync::wait_on(&self.news, known, 100);
    }

    pub fn tell(&self) {
        self.news.fetch_add(1, Relaxed);
        sync::wake(&self.news, u64::MAX);
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.content.lock().state, State::Failed(_))
    }

    /// Goes on with loading: everything if it is wanted, and the start otherwise.
    pub fn load(self: &Arc<Self>, address: &str, page: &Address, all: bool) -> Option<Thread<()>> {
        if all {
            self.is_wanted.store(true, Relaxed);
        }
        let mut content = self.content.lock();
        if content.state != State::Resting || (!all && content.has_start()) {
            return None;
        }
        let Some(address) = Address::parse(address) else {
            content.state = State::Failed("this is not an address".to_string());
            return None;
        };
        self.must_stop.store(false, Relaxed);
        let (file, page) = (self.clone(), page.clone());
        let thread = threads::start_with_stack(STACK, move || file.run(&address, &page));
        content.state = match &thread {
            Ok(_) => State::Loading,
            Err(error) => State::Failed(error.to_string()),
        };
        thread.ok()
    }

    /// Nobody needs more of it now.
    pub fn stop(&self) {
        self.must_stop.store(true, Relaxed);
        self.is_wanted.store(false, Relaxed);
    }

    /// The thread that loads it.
    fn run(&self, address: &Address, page: &Address) {
        let mut problem = String::new();
        for _ in 0..TRIES {
            match self.get(address, page) {
                Ok(()) => return,
                Err(reason) => problem = reason,
            }
            if self.must_stop.load(Relaxed) {
                break;
            }
        }
        let must_stop = self.must_stop.load(Relaxed);
        self.end(if must_stop {
            State::Resting
        } else {
            State::Failed(problem)
        });
    }

    fn end(&self, state: State) {
        let mut content = self.content.lock();
        content.state = state;
        let content = &mut *content;
        content
            .guide
            .look(&content.bytes, content.state != State::Resting);
        self.tell();
    }

    /// Asks for everything that is not there yet. Fails if it can go on from there.
    fn get(&self, address: &Address, page: &Address) -> Result<(), String> {
        let there = self.content.lock().bytes.len();
        let purpose = Purpose::Part(page.clone());
        let mut question = Question::new(address.clone(), WANTED, purpose);
        let mut add = |name: &str, value: String| question.headers.push((name.into(), value));
        // These do not get smaller, and only parts of the real file make sense.
        add("Accept-Encoding", "identity".to_string());
        if there > 0 {
            add("Range", format!("bytes={there}-"));
        }
        let answer = fetch::send(question)?;
        if let Some(problem) = answer.problem {
            self.end(State::Failed(format!("the server says: {problem}")));
            return Ok(());
        }
        // Not every server can start in the middle.
        let is_rest = answer.status.starts_with("206");
        self.take(answer, if is_rest { 0 } else { there })
    }

    /// Reads an answer, without so many bytes at its start.
    fn take(&self, answer: Answer, mut skip: usize) -> Result<(), String> {
        let length = answer.length().map(|length| length as usize);
        let mut body = answer.body;
        if body.is_packed {
            let data = body.read_all()?;
            let is_fine = self.add(&data[skip.min(data.len())..]);
            self.end(if is_fine { State::Whole } else { full() });
            return Ok(());
        }
        {
            let mut content = self.content.lock();
            let there = content.bytes.len();
            content.size = length.map(|length| there + length.saturating_sub(skip));
        }
        let mut data = Vec::new();
        loop {
            data.clear();
            if !body.read(&mut data)? {
                self.end(State::Whole);
                return Ok(());
            }
            let old = skip.min(data.len());
            skip -= old;
            if !self.add(&data[old..]) {
                self.end(full());
                return Ok(());
            }
            let mut content = self.content.lock();
            let is_enough = !self.is_wanted.load(Relaxed) && content.has_start();
            if is_enough || self.must_stop.load(Relaxed) {
                content.state = State::Resting;
                self.tell();
                return Ok(());
            }
            if matches!(content.guide, Guide::Nothing) {
                content.state = State::Failed("this cannot play such files".to_string());
                self.tell();
                return Ok(());
            }
        }
    }

    /// Returns whether there was enough room.
    fn add(&self, data: &[u8]) -> bool {
        let mut content = self.content.lock();
        let content = &mut *content;
        if content.bytes.len() + data.len() > MOST || !content.bytes.add(data) {
            return false;
        }
        content.guide.look(&content.bytes, false);
        self.tell();
        true
    }
}

fn full() -> State {
    State::Failed("it is too large".to_string())
}
