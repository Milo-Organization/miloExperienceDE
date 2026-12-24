//! Measures what is running.

use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::{system, users};

/// How many seconds the pictures of the past show.
pub const PAST: usize = 60;
/// Parts of the whole are in thousandths.
pub const WHOLE: u64 = 1000;

/// What the list is sorted by.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Name,
    User,
    Processor,
    Memory,
}

/// Something that is running.
pub struct Task {
    pub id: u64,
    pub name: String,
    pub user: String,
    pub is_program: bool,
    pub has_root: bool,
    pub memory: u64,
    /// How much of all processors together it uses, in thousandths.
    pub share: u64,
    /// The same, but it changes slowly, so that rows do not jump around.
    calm: u64,
    /// The time that it had used when it was measured last, in microseconds.
    used: u64,
}

pub struct Tasks {
    pub all: Vec<Task>,
    pub order: Order,
    /// From oldest to newest, in thousandths of all that there is.
    pub processor: VecDeque<u64>,
    pub memory: VecDeque<u64>,
    /// How much memory there is, and how much of that is free, in bytes.
    pub memory_now: (u64, u64),
    pub processors: usize,
    /// In microseconds.
    measured: u64,
}

impl Tasks {
    pub fn new() -> Self {
        Self {
            all: Vec::new(),
            order: Order::Processor,
            processor: VecDeque::new(),
            memory: VecDeque::new(),
            memory_now: uno::memory(),
            processors: system::processors(),
            measured: 0,
        }
    }

    pub fn find(&self, id: u64) -> Option<&Task> {
        self.all.iter().find(|task| task.id == id)
    }

    pub fn measure(&mut self) {
        let now = uno::uptime() * 1000;
        let is_first = self.measured == 0;
        // What all processors together could have done since the last time.
        let most = now.saturating_sub(self.measured).max(1) * self.processors as u64;
        self.measured = now;
        let accounts: Vec<_> = users::accounts().collect();
        let mut all = Vec::new();
        let mut total = 0;
        for task in system::tasks() {
            let old = self.find(task.id);
            let share = match old {
                Some(old) => task.used.saturating_sub(old.used) * WHOLE / most,
                // Not since the device started.
                None if is_first => 0,
                None => task.used * WHOLE / most,
            };
            total += share;
            let account = accounts.iter().find(|account| account.number == task.user);
            all.push(Task {
                id: task.id,
                name: task.name().to_string(),
                user: account.map_or(String::new(), |account| account.name().to_string()),
                is_program: task.is_program != 0,
                has_root: task.has_root != 0,
                memory: task.memory,
                share: share.min(WHOLE),
                calm: old.map_or(share, |old| (old.calm * 3 + share) / 4),
                used: task.used,
            });
        }
        self.all = all;
        self.sort_by(self.order);
        self.memory_now = uno::memory();
        let (size, free) = self.memory_now;
        add(&mut self.processor, if is_first { 0 } else { total });
        let used = size.saturating_sub(free);
        add(&mut self.memory, used * WHOLE / size.max(1));
    }

    pub fn sort_by(&mut self, order: Order) {
        self.order = order;
        // The number comes last, so that equal ones stay where they are.
        self.all.sort_by(|a, b| {
            let names = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
            let by_order = match order {
                Order::Name => core::cmp::Ordering::Equal,
                Order::User => a.user.cmp(&b.user),
                Order::Processor => (b.calm / 5).cmp(&(a.calm / 5)),
                Order::Memory => b.memory.cmp(&a.memory),
            };
            by_order.then_with(names).then(a.id.cmp(&b.id))
        });
    }
}

fn add(past: &mut VecDeque<u64>, value: u64) {
    past.push_back(value.min(WHOLE));
    while past.len() > PAST {
        past.pop_front();
    }
}
