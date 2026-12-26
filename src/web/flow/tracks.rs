//! How wide the columns of a grid are, and how high its rows.

use super::flex::spread;
use crate::css::style::{Align, Track, TrackSize, Tracks};
use crate::css::values::Length;
use crate::pages::tree::Atom;
use alloc::vec::Vec;

/// The columns or rows of a grid with the names of the lines between them.
#[derive(Default)]
pub struct Lines {
    pub tracks: Vec<Track>,
    /// One more than there are tracks.
    pub names: Vec<Vec<Atom>>,
    /// Which tracks go away if nothing is in them.
    pub can_vanish: Vec<bool>,
}

const MOST: usize = 200;

impl Lines {
    pub fn new(tracks: &[Tracks], room: Option<i32>, gap: i32) -> Self {
        let mut lines = Self {
            names: Vec::from([Vec::new()]),
            ..Self::default()
        };
        for one in tracks {
            match one {
                Tracks::Repeat(parts, vanishes) => {
                    let count = repeats(tracks, parts, room, gap);
                    for _ in 0..count {
                        for part in parts {
                            lines.add(part, *vanishes);
                        }
                    }
                }
                one => lines.add(one, false),
            }
        }
        lines
    }

    fn add(&mut self, one: &Tracks, vanishes: bool) {
        match one {
            Tracks::One(track) if self.tracks.len() < MOST => {
                self.tracks.push(track.clone());
                self.can_vanish.push(vanishes);
                self.names.push(Vec::new());
            }
            Tracks::Names(names) => {
                if let Some(last) = self.names.last_mut() {
                    last.extend(names);
                }
            }
            _ => {}
        }
    }

    /// Finds the line with a name, counted from zero.
    pub fn find(&self, names: (Atom, Atom), number: i32) -> Option<i32> {
        let mut places = (0..self.names.len()).filter(|&place| {
            let here = &self.names[place];
            here.contains(&names.0) || here.contains(&names.1)
        });
        let skip = if number > 0 { number as usize - 1 } else { 0 };
        places.nth(skip).map(|place| place as i32)
    }
}

/// How often some columns fit next to each other.
fn repeats(all: &[Tracks], parts: &[Tracks], room: Option<i32>, gap: i32) -> usize {
    let Some(room) = room else { return 1 };
    let size = |track: &Track| {
        let of = |size: &TrackSize| match size {
            TrackSize::Length(length) => length.get(Some(room)),
            TrackSize::Share(_) => None,
        };
        of(&track.most).max(of(&track.least)).unwrap_or(0)
    };
    let sum = |tracks: &[Tracks]| {
        let sizes = tracks.iter().filter_map(|one| match one {
            Tracks::One(track) => Some(size(track) + gap),
            _ => None,
        });
        sizes.sum::<i32>()
    };
    let one = sum(parts).max(1);
    (((room + gap - sum(all)) / one).max(1) as usize).min(MOST)
}

/// How much something in a grid needs, from which track on and over how many.
pub struct Need {
    pub start: usize,
    pub count: usize,
    pub least: i32,
    pub most: i32,
}

fn is_shared(track: &Track) -> Option<f32> {
    match track.most {
        TrackSize::Share(share) => Some(share),
        TrackSize::Length(_) => None,
    }
}

/// Finds the sizes of tracks. Without a known room, everything is as large as its
/// content wants.
pub fn sizes(
    tracks: &[Track],
    needs: &[Need],
    room: Option<i32>,
    gap: i32,
    align: Align,
) -> Vec<i32> {
    let exact = |size: &TrackSize| match size {
        TrackSize::Length(length) => length.get(room),
        TrackSize::Share(_) => None,
    };
    // What a track has for sure, and what it could use.
    let mut base: Vec<i32> = Vec::new();
    let mut limit: Vec<i32> = Vec::new();
    let mut is_open: Vec<bool> = Vec::new();
    for (place, track) in tracks.iter().enumerate() {
        let own = || {
            needs
                .iter()
                .filter(|need| need.start == place && need.count == 1)
        };
        let least = || own().map(|need| need.least).max().unwrap_or(0);
        let most = || own().map(|need| need.most).max().unwrap_or(0);
        let size = exact(&track.least).unwrap_or_else(|| match track.least {
            TrackSize::Length(Length::Most) => most(),
            _ => least(),
        });
        base.push(size);
        limit.push(match &track.most {
            TrackSize::Share(_) => size,
            most_size => exact(most_size).unwrap_or_else(|| match most_size {
                TrackSize::Length(Length::Least) => least(),
                _ => most(),
            }),
        });
        is_open.push(exact(&track.most).is_none() || exact(&track.least).is_none());
    }
    for (one, other) in base.iter().zip(&mut limit) {
        *other = (*other).max(*one);
    }
    // Now those that need several tracks together.
    let mut wide: Vec<&Need> = needs.iter().filter(|need| need.count > 1).collect();
    wide.sort_by_key(|need| need.count);
    for need in wide {
        let range = need.start..(need.start + need.count).min(tracks.len());
        let gaps = gap * (range.len() as i32 - 1);
        let shares: Vec<usize> = range
            .clone()
            .filter(|&place| is_shared(&tracks[place]).is_some())
            .collect();
        if !shares.is_empty() && room.is_some() {
            continue;
        }
        let open: Vec<usize> = range.clone().filter(|&place| is_open[place]).collect();
        if open.is_empty() {
            continue;
        }
        for (sizes, wanted) in [(&mut base, need.least), (&mut limit, need.most)] {
            let missing = wanted - gaps - sizes[range.clone()].iter().sum::<i32>();
            if missing > 0 {
                for (order, &place) in open.iter().enumerate() {
                    let count = open.len() as i32;
                    sizes[place] += missing / count + i32::from((order as i32) < missing % count);
                }
            }
        }
        for place in range {
            limit[place] = limit[place].max(base[place]);
        }
    }
    let gaps = gap * (tracks.len() as i32 - 1).max(0);
    let Some(room) = room else {
        // Shares get as large as the one that needs the most.
        let mut unit: f32 = 0.0;
        for (place, track) in tracks.iter().enumerate() {
            if let Some(share) = is_shared(track) {
                let needs = needs
                    .iter()
                    .filter(|need| need.start == place && need.count == 1);
                let most = needs
                    .map(|need| need.most)
                    .max()
                    .unwrap_or(0)
                    .max(base[place]);
                unit = unit.max(most as f32 / share.max(1.0));
            }
        }
        for (place, track) in tracks.iter().enumerate() {
            if let Some(share) = is_shared(track) {
                limit[place] = limit[place].max((unit * share) as i32);
            }
        }
        return limit;
    };
    let mut free = room - gaps - base.iter().sum::<i32>();
    // Everyone grows by the same amount, until its limit.
    while free > 0 {
        let open: Vec<usize> = (0..base.len())
            .filter(|&place| base[place] < limit[place])
            .collect();
        if open.is_empty() {
            break;
        }
        let each = (free / open.len() as i32).max(1);
        for place in open {
            let more = each.min(limit[place] - base[place]).min(free);
            base[place] += more;
            free -= more;
        }
    }
    let shares: Vec<(usize, f32)> = (0..tracks.len())
        .filter_map(|place| Some((place, is_shared(&tracks[place])?)))
        .collect();
    if !shares.is_empty() {
        let mut flexible = shares;
        loop {
            let used: i32 = (0..base.len())
                .filter(|place| !flexible.iter().any(|(other, _)| other == place))
                .map(|place| base[place])
                .sum();
            let sum: f32 = flexible.iter().map(|(_, share)| share).sum();
            let unit = (room - gaps - used).max(0) as f32 / sum.max(1.0);
            let before = flexible.len();
            flexible.retain(|(place, share)| unit * share >= base[*place] as f32);
            if flexible.len() == before {
                let mut rest = 0.0;
                for (place, share) in flexible {
                    let size = unit * share + rest;
                    base[place] = size as i32;
                    rest = size - base[place] as f32;
                }
                break;
            }
        }
    } else if free > 0 && matches!(align, Align::Normal | Align::Stretch) {
        let open: Vec<usize> = (0..tracks.len())
            .filter(|&place| matches!(tracks[place].most, TrackSize::Length(Length::Auto)))
            .collect();
        for &place in &open {
            base[place] += free / open.len() as i32;
        }
    }
    base
}

/// Where each track starts.
pub fn starts(sizes: &[i32], room: Option<i32>, gap: i32, align: Align) -> Vec<i32> {
    let used = sizes.iter().sum::<i32>() + gap * (sizes.len() as i32 - 1).max(0);
    let free = room.map_or(0, |room| room - used);
    let (mut place, between) = spread(align, free, sizes.len() as i32);
    let mut starts = Vec::new();
    for size in sizes {
        starts.push(place);
        place += size + gap + between;
    }
    starts
}
