//! Everything that a page can play.

use super::file::File;
use super::player::Player;
use crate::pages::address::Address;
use crate::pages::tree::Id;
use crate::video::stream::Stream;
use crate::window::controls::Part;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use uno::threads::Thread;

/// How many files load at once, only to know how long they are.
const MOST_AT_ONCE: usize = 3;
/// How many files do that before someone wants to hear them. Some pages have hundreds.
const MOST_EARLY: usize = 24;
/// How many files stay that nothing plays any more.
const MOST_KEPT: usize = 32;
/// How many can play at the same time.
const MOST_PLAYING: usize = 24;

#[derive(Default)]
pub struct Store {
    pub players: BTreeMap<Id, Player>,
    /// Players with the same address share their file.
    files: BTreeMap<Arc<str>, Arc<File>>,
    /// Files that the page made itself.
    made: BTreeMap<Arc<str>, Arc<File>>,
    /// Films that scripts of the page put together, with a number for each.
    pub streams: BTreeMap<i32, Stream>,
    threads: Vec<Thread<()>>,
    early: usize,
    /// The version of the page that all of this is about.
    pub seen: Option<u64>,
    /// The controls that someone holds with the mouse, and those that get the keys.
    pub held: Option<(Id, Part)>,
    pub chosen: Option<Id>,
    /// What happened before the scripts of the page could hear of it.
    pub untold: Vec<News>,
}

/// An element, and the events that it should hear of.
pub type News = (Id, Vec<&'static str>);

impl Store {
    pub fn is_playing(&self) -> bool {
        self.players.values().any(Player::is_on)
    }

    /// Does a film play?
    pub fn is_showing(&self) -> bool {
        let mut players = self.players.values();
        players.any(|player| player.is_film && player.is_on())
    }

    /// Will something change soon?
    pub fn is_busy(&self) -> bool {
        !self.threads.is_empty()
    }

    /// The page gives something that it made an address.
    pub fn keep(&mut self, address: &str, data: &[u8]) {
        self.made.insert(address.into(), Arc::new(File::made(data)));
    }

    /// Gives a stream an address.
    pub fn keep_stream(&mut self, address: &str, stream: i32) {
        if let Some(stream) = self.streams.get(&stream) {
            self.made.insert(address.into(), stream.file.clone());
        }
    }

    pub fn forget(&mut self, address: &str) {
        self.made.remove(address);
    }

    /// Files that did not come can come another time.
    pub fn forget_failed(&mut self) {
        self.files.retain(|_, file| !file.has_failed());
    }

    fn file(&mut self, address: &Arc<str>) -> Arc<File> {
        if let Some(file) = self.made.get(address) {
            return file.clone();
        }
        if self.files.len() >= MOST_KEPT {
            self.files.retain(|_, file| Arc::strong_count(file) > 1);
        }
        let file = self.files.entry(address.clone());
        file.or_insert_with(|| Arc::new(File::new(address))).clone()
    }

    /// Starts to play, if not too much does already.
    pub fn play(&mut self, id: Id) {
        let count = self.players.values().filter(|player| player.is_on());
        if count.count() < MOST_PLAYING
            && let Some(player) = self.players.get_mut(&id)
        {
            player.play();
        }
    }

    /// Goes on with everything. `wants_early` says for which elements to find out how
    /// long they are.
    pub fn step(&mut self, page: &Address, wants_early: impl Fn(Id) -> bool) -> Vec<News> {
        crate::end_threads(&mut self.threads);
        let mut news = Vec::new();
        let ids: Vec<Id> = self.players.keys().copied().collect();
        for id in ids {
            let Some(player) = self.players.get(&id) else {
                continue;
            };
            let is_early = !player.is_on();
            if let Some(address) = player.wanted().cloned()
                && (!is_early || wants_early(id) || self.made.contains_key(&address))
            {
                let file = self.file(&address);
                if let Some(player) = self.players.get_mut(&id) {
                    player.use_file(file);
                }
            }
            let Some(player) = self.players.get_mut(&id) else {
                continue;
            };
            if is_early
                && self.early < MOST_EARLY
                && self.threads.len() < MOST_AT_ONCE
                && wants_early(id)
                && let Some((address, file)) = player.file()
                && let Some(thread) = file.load(address, page, false)
            {
                self.early += 1;
                self.threads.push(thread);
            }
            let own = player.step(page, &mut self.threads);
            if !own.is_empty() {
                news.push((id, own));
            }
        }
        news
    }

    /// Is quiet from now on. Threads that still run are for someone else to end.
    pub fn put_away(&mut self) -> Vec<Thread<()>> {
        self.players.values_mut().for_each(Player::put_away);
        self.files.values().for_each(|file| file.stop());
        self.held = None;
        self.streams.clear();
        core::mem::take(&mut self.threads)
    }
}
