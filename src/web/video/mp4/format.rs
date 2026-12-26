//! Finds out what kind of sound a track has.

use super::{Kind, find};
use alloc::vec::Vec;

/// What kind of sound it is, and its setup.
pub fn sound(name: &[u8; 4], format: &[u8]) -> Option<(Kind, Vec<u8>)> {
    if name == b".mp3" {
        return Some((Kind::Mp3, Vec::new()));
    }
    if name != b"mp4a" {
        return None;
    }
    // Files for QuickTime have more in front.
    let skipped = match format.get(8..10)? {
        [0, 1] => 44,
        [0, 2] => 64,
        _ => 28,
    };
    let inside = format.get(skipped..)?;
    let about = find(inside, &[b"esds"]).or_else(|| find(inside, &[b"wave", b"esds"]))?;
    let mut rest = about.get(4..)?;
    let mut kind = 0;
    // Parts are in each other: the track, the decoder, and then its setup.
    loop {
        let (&tag, mut after) = rest.split_first()?;
        let mut length = 0;
        loop {
            let (&byte, more) = after.split_first()?;
            length = length << 7 | usize::from(byte & 127);
            after = more;
            if byte < 128 {
                break;
            }
        }
        rest = match tag {
            3 => {
                let flags = *after.get(2)?;
                let mut skipped = 3;
                if flags & 128 != 0 {
                    skipped += 2;
                }
                if flags & 64 != 0 {
                    skipped += 1 + usize::from(*after.get(skipped)?);
                }
                if flags & 32 != 0 {
                    skipped += 2;
                }
                after.get(skipped..)?
            }
            4 => {
                kind = *after.first()?;
                if matches!(kind, 0x69 | 0x6B) {
                    return Some((Kind::Mp3, Vec::new()));
                }
                after.get(13..)?
            }
            5 if matches!(kind, 0x40 | 0x66..=0x68) => {
                return Some((Kind::Aac, after.get(..length)?.to_vec()));
            }
            _ => after.get(length..)?,
        };
    }
}
