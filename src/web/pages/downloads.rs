//! Saves files from servers, each in a thread of its own.

use super::address::Address;
use super::fetch::{self, Answer, Purpose};
use super::load;
use super::names;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use uno::sync::Mutex;
use uno::threads::{self, Thread};
use uno::{Error, files, users};

/// Where everything goes.
const FOLDER: &str = "/Downloads";

/// The folder for them, which belongs to the user.
pub fn folder() -> String {
    String::from(users::home().as_str()) + FOLDER
}

/// How much goes to the disk at once.
const STEP: usize = 256 << 10;
/// One of this many parts of the disk stays free, so that everything else can
/// still work.
const SPARE: u64 = 20;

/// Where a file comes from.
pub enum Source {
    /// The page with the link to it is behind it.
    Address(Address, Address),
    /// It has been asked for already.
    Answer(Box<Answer>),
}

/// What the thread and the window both know.
struct Shared {
    done: AtomicU64,
    /// Zero while nobody knows.
    total: AtomicU64,
    must_stop: AtomicBool,
    /// The file while it is not whole.
    part: Mutex<Option<String>>,
}

/// It ends with the name that the file has, or with why there is none.
pub type SaveThread = Thread<Result<String, String>>;

enum State {
    Running(SaveThread, Arc<Shared>),
    Saved,
    Failed,
}

pub struct Download {
    pub name: String,
    pub status: String,
    state: State,
}

impl Download {
    pub fn new(source: Source) -> Self {
        let name = match &source {
            Source::Address(address, _) => names::choose("", &address.path, ""),
            Source::Answer(answer) => name_of(answer),
        };
        let shared = Arc::new(Shared {
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            must_stop: AtomicBool::new(false),
            part: Mutex::new(None),
        });
        let copy = shared.clone();
        let thread = threads::start_with_stack(load::STACK, move || save(source, &copy));
        let (state, status) = match thread {
            Ok(thread) => (State::Running(thread, shared), "Starting…".to_string()),
            Err(error) => (State::Failed, format!("Not saved: {error}")),
        };
        Self {
            name,
            status,
            state,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, State::Running(..))
    }

    pub fn is_saved(&self) -> bool {
        matches!(self.state, State::Saved)
    }

    /// How far it is, of 256, if anyone knows.
    pub fn progress(&self) -> Option<i32> {
        let State::Running(_, shared) = &self.state else {
            return None;
        };
        let (done, total) = (shared.done.load(Relaxed), shared.total.load(Relaxed));
        let part = u128::from(done.min(total)) * 256;
        part.checked_div(total.into()).map(|part| part as i32)
    }

    /// Looks how far it is. Returns whether something changed.
    pub fn look(&mut self) -> bool {
        let State::Running(thread, shared) = &self.state else {
            return false;
        };
        if !thread.is_done() {
            let (done, total) = (shared.done.load(Relaxed), shared.total.load(Relaxed));
            let status = match (done, total) {
                (0, _) => "Starting…".to_string(),
                (_, 0) => size_text(done),
                _ => format!("{} of {}", size_text(done), size_text(total)),
            };
            let is_new = self.status != status;
            self.status = status;
            return is_new;
        }
        let size = size_text(shared.done.load(Relaxed));
        if let State::Running(thread, _) = core::mem::replace(&mut self.state, State::Saved) {
            match thread.wait() {
                Ok(name) => {
                    self.name = name;
                    self.status = format!("Saved in Downloads, {size}");
                }
                Err(problem) => {
                    self.state = State::Failed;
                    self.status = format!("Not saved: {problem}");
                }
            }
        }
        true
    }

    /// Stops it, and returns the thread, which still has to end.
    pub fn stop(self) -> Option<SaveThread> {
        let State::Running(thread, shared) = self.state else {
            return None;
        };
        shared.must_stop.store(true, Relaxed);
        Some(thread)
    }

    /// Takes away what is there so far, because the program ends now.
    pub fn give_up(&self) {
        if let State::Running(_, shared) = &self.state {
            shared.must_stop.store(true, Relaxed);
            if let Some(part) = shared.part.lock().take() {
                let _ = files::remove(&part);
            }
        }
    }
}

fn name_of(answer: &Answer) -> String {
    names::choose(answer.disposition(), &answer.address.path, &answer.kind())
}

fn save(source: Source, shared: &Shared) -> Result<String, String> {
    let answer = match source {
        Source::Address(address, page) => {
            fetch::get(&address, None, "*/*", Purpose::Visit(Some(page)))?
        }
        Source::Answer(answer) => *answer,
    };
    if let Some(problem) = answer.problem {
        return Err(format!("the server says {problem}"));
    }
    let name = name_of(&answer);
    let text = |error: Error| error.to_string();
    let folder = folder();
    match files::make_folder(&folder) {
        Ok(()) | Err(Error::AlreadyExists) => {}
        Err(error) => return Err(text(error)),
    }
    let total = answer.length().unwrap_or(0);
    shared.total.store(total, Relaxed);
    check_room(total)?;
    // Until it is whole, it has a name that says so.
    let random = uno::random_number() as u16;
    let part = format!("{folder}/{name}.{random:04x}.part");
    *shared.part.lock() = Some(part.clone());
    let result = files::write(&part, &[]).map_err(text);
    let result = result.and_then(|()| receive(answer, &part, shared));
    let result = result.and_then(|()| settle(&part, &name).map_err(text));
    if result.is_err() {
        let _ = files::remove(&part);
    }
    *shared.part.lock() = None;
    result
}

/// Is there room for this much more?
fn check_room(size: u64) -> Result<(), String> {
    let (total, free) = files::space_at(&folder()).map_err(|error| error.to_string())?;
    if size > free.saturating_sub(total / SPARE) {
        return Err("there is not enough room on the disk".to_string());
    }
    Ok(())
}

fn receive(mut answer: Answer, part: &str, shared: &Shared) -> Result<(), String> {
    if answer.body.is_packed {
        let data = answer.body.read_all()?;
        check_room(data.len() as u64)?;
        shared.done.store(data.len() as u64, Relaxed);
        return files::write(part, &data).map_err(|error| error.to_string());
    }
    let mut data = Vec::new();
    let mut written = 0;
    loop {
        let is_over = !answer.body.read(&mut data)?;
        shared.done.store(written + data.len() as u64, Relaxed);
        if shared.must_stop.load(Relaxed) {
            return Err("it was stopped".to_string());
        }
        if data.len() >= STEP || is_over && !data.is_empty() {
            check_room(data.len() as u64)?;
            files::write_at(part, written, &data).map_err(|error| error.to_string())?;
            written += data.len() as u64;
            data.clear();
        }
        if is_over {
            return Ok(());
        }
    }
}

/// Gives the whole file its name, or the first one with a number that is free.
fn settle(part: &str, name: &str) -> Result<String, Error> {
    let folder = folder();
    for number in 1..1000 {
        let name = names::with_number(name, number);
        match files::move_to(part, &format!("{folder}/{name}")) {
            Err(Error::AlreadyExists) => {}
            result => return result.map(|()| name),
        }
    }
    Err(Error::AlreadyExists)
}

fn size_text(size: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if size < 1000 {
        return format!("{size} bytes");
    }
    // In tenths.
    let mut value = size / 100;
    let mut unit = 0;
    while value >= 10_000 && unit + 1 < UNITS.len() {
        value /= 1000;
        unit += 1;
    }
    format!("{}.{} {}", value / 10, value % 10, UNITS[unit])
}
