//! All pictures of a page: those that are there, and those that still have to come.

use super::{Picture, Source};
use crate::pages::address::Address;
use crate::pages::load::{self, PictureThread};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// How many pictures load at once.
const MOST_AT_ONCE: usize = 4;
/// In how many sizes to keep each of them.
const MOST_SIZES: usize = 4;

enum State {
    Waiting,
    Loading(PictureThread),
    Ready(Source),
    Failed,
}

struct Slot {
    state: State,
    /// Stays known, even if the picture itself is not there any more.
    size: Option<(i32, i32)>,
    /// The picture in the sizes that the page needs.
    fitted: Vec<Picture>,
}

#[derive(Default)]
pub struct Store {
    slots: BTreeMap<Arc<str>, Slot>,
}

impl Store {
    pub fn put(&mut self, address: Arc<str>, source: Source) {
        let slot = Slot {
            size: Some(source.size()),
            state: State::Ready(source),
            fitted: Vec::new(),
        };
        self.slots.insert(address, slot);
    }

    pub fn size(&self, address: &str) -> Option<(i32, i32)> {
        self.slots.get(address)?.size
    }

    pub fn has_failed(&self, address: &str) -> bool {
        let slot = self.slots.get(address);
        slot.is_some_and(|slot| matches!(slot.state, State::Failed))
    }

    /// Asks for a picture of a page, if nobody has yet.
    pub fn want(&mut self, address: &Arc<str>, page: &Address) {
        let count = self.loading();
        let slot = self.slots.entry(address.clone()).or_insert(Slot {
            state: State::Waiting,
            size: None,
            fitted: Vec::new(),
        });
        if count >= MOST_AT_ONCE || !matches!(slot.state, State::Waiting) {
            return;
        }
        slot.state = if let Some(data) = load::data_of(address) {
            match super::read(&data) {
                Ok(source) => {
                    slot.size = Some(source.size());
                    State::Ready(source)
                }
                Err(_) => State::Failed,
            }
        } else {
            let thread =
                Address::parse(address).map(|address| load::picture(address, page.clone()));
            match thread {
                Some(Ok(thread)) => State::Loading(thread),
                _ => State::Failed,
            }
        };
    }

    fn loading(&self) -> usize {
        let is_loading = |slot: &&Slot| matches!(slot.state, State::Loading(_));
        self.slots.values().filter(is_loading).count()
    }

    pub fn is_loading(&self) -> bool {
        self.loading() > 0
    }

    /// Takes the pictures that are there now. Returns whether there are any.
    pub fn take(&mut self) -> bool {
        let mut is_changed = false;
        for slot in self.slots.values_mut() {
            if !matches!(&slot.state, State::Loading(thread) if thread.is_done()) {
                continue;
            }
            is_changed = true;
            if let State::Loading(thread) = core::mem::replace(&mut slot.state, State::Failed)
                && let Some(source) = thread.wait()
            {
                slot.size = Some(source.size());
                slot.state = State::Ready(source);
            }
        }
        is_changed
    }

    /// The picture in some size, if it is there.
    pub fn fitted(&mut self, address: &str, width: i32, height: i32) -> Option<&Picture> {
        let slot = self.slots.get_mut(address)?;
        let State::Ready(source) = &slot.state else {
            return None;
        };
        let size = (width, height);
        if let Source::Pixels(picture) = source
            && (picture.width, picture.height) == size
        {
            return Some(picture);
        }
        let is_it = |picture: &Picture| (picture.width, picture.height) == size;
        let place = match slot.fitted.iter().position(is_it) {
            Some(place) => place,
            None => {
                let picture = source.fitted(width, height)?;
                if slot.fitted.len() >= MOST_SIZES {
                    slot.fitted.remove(0);
                }
                slot.fitted.push(picture);
                slot.fitted.len() - 1
            }
        };
        slot.fitted.get(place)
    }

    /// Gives back the memory, while another page is open. The pictures load again
    /// later. Threads that still run are for someone else to end.
    pub fn put_away(&mut self) -> Vec<PictureThread> {
        let mut threads = Vec::new();
        for slot in self.slots.values_mut() {
            slot.fitted.clear();
            match core::mem::replace(&mut slot.state, State::Waiting) {
                State::Loading(thread) => threads.push(thread),
                State::Failed => slot.state = State::Failed,
                _ => {}
            }
        }
        threads
    }
}
