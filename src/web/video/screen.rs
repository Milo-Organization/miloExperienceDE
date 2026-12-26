//! Shows the pictures of a film in a thread of its own.

use super::colors;
use super::h264::frame::Frame;
use super::h264::{Decoder, Look};
use super::movie::{Movie, time};
use crate::pages::load::STACK;
use crate::pictures::Picture;
use crate::sound::file::{File, State};
use crate::sound::guide::Guide;
use crate::sound::track::Track;
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use uno::sync::Mutex;
use uno::threads::{self, Thread};

/// How many pictures are decoded before it is their turn.
const AHEAD: usize = 4;
/// Pictures that are so late do not have to be there at all, in milliseconds.
const LATE: i64 = 120;
/// Steps back in time that are so small are not real, in milliseconds.
const UNEVEN: u64 = 300;
/// How often to show pictures on the way to the right one, in milliseconds.
const GLIMPSE: u64 = 100;
/// A picture cannot need more bytes than that.
const LARGEST: u32 = 16 << 20;
/// How long to rest at most.
const REST: u64 = 100;

/// What the window and the thread both know.
pub struct Screen {
    file: Arc<File>,
    /// Says what time it is.
    track: Arc<Track>,
    is_running: AtomicBool,
    /// Goes up with every picture.
    pub count: AtomicU32,
    shared: Mutex<Shared>,
    /// What the thread knows, for the next one.
    work: Mutex<Option<Box<Work>>>,
}

#[derive(Default)]
struct Shared {
    picture: Option<Arc<Picture>>,
    /// The size that is wanted, or nothing if nobody looks.
    size: Option<(i32, i32)>,
    /// The name of the piece that can be seen.
    piece: Option<u64>,
    /// Pictures cannot be decoded.
    has_failed: bool,
}

/// A picture that waits for its turn. It has no frame if there is something wrong with it,
/// or if there was no time for it.
struct Ready {
    time: i64,
    piece: u64,
    frame: Option<(Arc<Frame>, Look)>,
}

/// A picture that can be seen, or that should be seen now but is not there.
struct Shown {
    time: i64,
    piece: u64,
    frame: Option<(Arc<Frame>, Look)>,
}

struct Work {
    /// The decoder, and which format of the track it is for. There is none if that one is
    /// too much for it.
    decoder: Option<Decoder>,
    format: Option<u16>,
    /// The next piece to decode, and the name of the last one.
    next: usize,
    last: Option<u64>,
    /// The version of the track that these are for.
    version: u32,
    ready: Vec<Ready>,
    /// What can be seen now.
    shown: Option<Shown>,
    /// Nothing before this time should be seen, as it only leads to it.
    aim: i64,
    data: Vec<u8>,
    /// The time of the last step, in milliseconds.
    now: u64,
    /// The piece that the window has, and since when.
    painted: Option<(u64, u64)>,
}

impl Screen {
    pub fn new(track: Arc<Track>) -> Self {
        Self {
            file: track.file.clone(),
            track,
            is_running: AtomicBool::new(false),
            count: AtomicU32::new(0),
            shared: Mutex::new(Shared::default()),
            work: Mutex::new(None),
        }
    }

    /// The picture for now. `size` is the one it should have, and that comes a bit later.
    pub fn picture(&self, size: (i32, i32)) -> Option<Arc<Picture>> {
        let mut shared = self.shared.lock();
        shared.size = Some(size);
        shared.picture.clone()
    }

    /// Is there something for the thread to do?
    pub fn is_needed(&self) -> bool {
        if self.is_running.load(Relaxed) {
            return false;
        }
        let shared = self.shared.lock();
        let (piece, size) = (shared.piece, shared.size);
        let has_size = shared
            .picture
            .as_ref()
            .map(|picture| (picture.width, picture.height));
        if shared.has_failed || size.is_none() {
            return false;
        }
        drop(shared);
        let content = self.file.content.lock();
        let Guide::Movie(movie) = &content.guide else {
            return false;
        };
        let Some(pictures) = &movie.pictures else {
            return false;
        };
        let Some(wanted) = pictures.at(self.track.place()) else {
            return false;
        };
        let name = pictures.track.pieces[wanted].place;
        let is_right = piece == Some(name) && has_size.is_none_or(|has| Some(has) == size);
        // While nothing loads, the picture will not come.
        let is_there = is_there(movie, wanted, content.bytes.len());
        !is_right && (is_there || content.state == State::Loading) || self.track.is_playing()
    }

    /// Starts the thread, if it does not run already.
    pub fn start(self: &Arc<Self>) -> Option<Thread<()>> {
        self.is_running.store(true, Relaxed);
        let screen = self.clone();
        let thread = threads::start_with_stack(STACK, move || {
            screen.run();
            screen.is_running.store(false, Relaxed);
        });
        if thread.is_err() {
            self.is_running.store(false, Relaxed);
        }
        thread.ok()
    }

    /// Nobody can see it now. The last picture stays.
    pub fn look_away(&self) {
        self.shared.lock().size = None;
    }

    fn is_seen(&self) -> bool {
        self.shared.lock().size.is_some()
    }

    fn run(&self) {
        let work = self.work.lock().take();
        let work = work.or_else(|| {
            let content = self.file.content.lock();
            let Guide::Movie(movie) = &content.guide else {
                return None;
            };
            let track = &movie.pictures.as_ref()?.track;
            Some(Box::new(Work {
                decoder: Some(Decoder::new(&track.formats.first()?.setup).ok()?),
                format: Some(0),
                next: 0,
                last: None,
                version: track.version,
                ready: Vec::new(),
                shown: None,
                aim: i64::MIN,
                data: Vec::new(),
                now: 0,
                painted: None,
            }))
        });
        let Some(mut work) = work else {
            self.shared.lock().has_failed = true;
            return;
        };
        while self.is_seen() && self.step(&mut work) {}
        *self.work.lock() = Some(work);
    }

    /// Does one thing. Returns whether there is more to do.
    fn step(&self, work: &mut Work) -> bool {
        let known = self.file.news.load(Relaxed);
        let mut now = self.track.place();
        // The sound can be a bit uneven, but time does not go back.
        if self.track.is_playing() && now < work.now && work.now - now < UNEVEN {
            now = work.now;
        }
        work.now = now;
        let content = self.file.content.lock();
        let Guide::Movie(movie) = &content.guide else {
            return false;
        };
        let Some(pictures) = &movie.pictures else {
            return false;
        };
        let pieces = &pictures.track.pieces;
        if work.version != pictures.track.version {
            // The numbers are others now, but the last piece may still be there.
            let last = pieces
                .iter()
                .position(|piece| Some(piece.place) == work.last);
            work.version = pictures.track.version;
            work.next = last.map_or(usize::MAX, |last| last + 1);
        }
        let Some(wanted) = pictures.at(now) else {
            drop(content);
            self.file.wait(known);
            return self.track.is_playing();
        };
        let name = pieces[wanted].place;
        let wanted_time = time(&pictures.track, &pieces[wanted]);
        if work.is_missing(name) {
            let start = pictures.start_for(wanted);
            let start_time = time(&pictures.track, &pieces[start]);
            work.go_to(wanted, wanted_time, start, start_time);
        }
        let next_turn = pictures.next_after(now);
        let is_last = work.next >= pieces.len();

        // Other pictures come first if this one is not ready, or if there is time.
        let is_missing = work.is_missing(name);
        let later = work.ready.iter().filter(|ready| ready.time > wanted_time);
        let must_decode = is_missing || later.count() < AHEAD;
        let mut is_waiting = false;
        if let Some(piece) = pieces.get(work.next).filter(|_| must_decode) {
            let end = piece.place + u64::from(piece.length);
            let is_there = end <= content.bytes.len() as u64;
            let is_over = content.is_over();
            let own_time = time(&pictures.track, piece);
            let length = if is_there {
                piece.length.min(LARGEST)
            } else {
                0
            };
            work.data.resize(length as usize, 0);
            content.bytes.read(piece.place as usize, &mut work.data);
            if work.format != Some(piece.format) {
                let format = pictures.track.formats.get(usize::from(piece.format));
                work.decoder = format.and_then(|format| Decoder::new(&format.setup).ok());
                work.format = Some(piece.format);
            }
            let own_name = piece.place;
            drop(content);
            if is_there || is_over {
                let is_late = own_time < wanted_time.saturating_sub(LATE);
                work.decode(own_time, own_name, is_late);
            } else {
                is_waiting = true;
            }
        } else {
            drop(content);
            is_waiting = true;
        }

        work.choose(wanted_time);
        // At the end, nothing more comes.
        let is_right = !work.is_missing(name) || is_last;
        self.show(work, is_right.then_some(name));
        if !self.track.is_playing() && is_right {
            return false;
        }
        if is_waiting {
            if is_right {
                let rest = next_turn.map_or(REST, |next| next.saturating_sub(self.track.place()));
                uno::sleep(rest.clamp(1, REST));
            } else {
                if !matches!(self.file.content.lock().state, State::Loading) {
                    return false;
                }
                self.file.wait(known);
            }
        }
        true
    }

    /// Gives the window a picture, if it is another one or has to have another size.
    /// `right` is the piece that has its turn, if this is it.
    fn show(&self, work: &mut Work, right: Option<u64>) {
        let mut shared = self.shared.lock();
        shared.piece = right;
        let Some(shown) = &work.shown else {
            return;
        };
        let Some((frame, look)) = &shown.frame else {
            return;
        };
        let is_new = work.painted.is_none_or(|(piece, since)| {
            piece != shown.piece && (right.is_some() || uno::uptime() >= since + GLIMPSE)
        });
        let Some(size) = shared.size.filter(|size| size.0 > 0 && size.1 > 0) else {
            return;
        };
        let has_size = shared
            .picture
            .as_ref()
            .map(|picture| (picture.width, picture.height));
        drop(shared);
        if !is_new && has_size == Some(size) {
            return;
        }
        work.painted = Some((shown.piece, uno::uptime()));
        let picture = colors::picture(frame, look, size.0 as usize, size.1 as usize);
        let mut shared = self.shared.lock();
        if let Some(picture) = picture {
            shared.picture = Some(Arc::new(picture));
            self.count.fetch_add(1, Relaxed);
        }
    }
}

/// Is everything there that a piece needs?
fn is_there(movie: &Movie, piece: usize, length: usize) -> bool {
    let Some(pictures) = &movie.pictures else {
        return false;
    };
    let pieces = &pictures.track.pieces[pictures.start_for(piece)..=piece];
    let mut ends = pieces
        .iter()
        .map(|piece| piece.place + u64::from(piece.length));
    ends.all(|end| end <= length as u64)
}

impl Work {
    /// Is a picture neither ready nor shown?
    fn is_missing(&self, piece: u64) -> bool {
        self.shown.as_ref().is_none_or(|shown| shown.piece != piece)
            && self.ready.iter().all(|ready| ready.piece != piece)
    }

    /// Starts at another place if that is the way to a picture. `start` is the piece
    /// before it where decoding can start.
    fn go_to(&mut self, wanted: usize, wanted_time: i64, start: usize, start_time: i64) {
        let is_behind = self.next > wanted;
        if !is_behind && start <= self.next {
            return;
        }
        if let Some(decoder) = &mut self.decoder {
            decoder.restart();
        }
        self.ready.clear();
        self.next = start;
        // Without that, a film that is too slow would never show anything.
        self.aim = if is_behind { wanted_time } else { start_time };
        self.shown = None;
    }

    /// Decodes the piece in `data`, unless nobody would see it.
    fn decode(&mut self, time: i64, piece: u64, is_late: bool) {
        let frame = self.decoder.as_mut().and_then(|decoder| {
            if is_late && decoder.is_for_nobody(&self.data) {
                return None;
            }
            let frame = decoder.decode(&self.data).ok()?;
            Some((frame, decoder.look()))
        });
        self.ready.push(Ready { time, piece, frame });
        self.last = Some(piece);
        self.next += 1;
    }

    /// Chooses the picture for a time.
    fn choose(&mut self, now: i64) {
        if now < self.aim {
            return;
        }
        let old = self.shown.as_ref().map(|shown| shown.time);
        let turn = self
            .ready
            .iter()
            .filter(|ready| ready.time <= now && ready.time >= self.aim);
        let best = turn.max_by_key(|ready| ready.time);
        let Some(best) = best.filter(|best| old.is_none_or(|old| best.time > old)) else {
            return;
        };
        let (time, piece, frame) = (best.time, best.piece, best.frame.clone());
        self.ready.retain(|ready| ready.time > time);
        // Without a picture, the last one stays, but this one is not missing.
        let frame = frame.or_else(|| self.shown.take()?.frame);
        self.shown = Some(Shown { time, piece, frame });
    }
}
