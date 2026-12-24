//! What the desktop and its apps have to tell, and the last of it.

use alloc::string::String;
use alloc::vec::Vec;

/// How many are kept.
const MOST: usize = 50;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Message {
    /// The place in `apps::ALL`, if it is about an app.
    pub app: Option<usize>,
    pub text: String,
    /// When it came, as uptime in milliseconds.
    pub time: u64,
    /// Nobody has looked at the notifications since it came.
    pub is_new: bool,
}

/// The newest is last.
#[derive(Default)]
pub struct Messages {
    list: Vec<Message>,
}

impl Messages {
    pub fn all(&self) -> &[Message] {
        &self.list
    }

    pub fn add(&mut self, app: Option<usize>, text: String, time: u64) {
        if self.list.len() >= MOST {
            self.list.remove(0);
        }
        self.list.push(Message {
            app,
            text,
            time,
            is_new: true,
        });
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn mark_seen(&mut self) {
        for message in &mut self.list {
            message.is_new = false;
        }
    }

    pub fn new_count(&self) -> usize {
        self.list.iter().filter(|message| message.is_new).count()
    }
}
