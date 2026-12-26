//! Finds out what codes of different lengths mean.

use super::bits::Bits;
use alloc::vec::Vec;

/// A bit leads to another place in the tree, or to an end, which has this set.
const END: u16 = 1 << 15;

/// A tree of codes, with where a zero and a one lead to.
pub struct Tree(Vec<[u16; 2]>);

impl Tree {
    /// Reads one from the text of the tables, where each end has this many digits.
    pub fn new(text: &str, digits: usize) -> Self {
        fn add(tree: &mut Tree, text: &mut &str, digits: usize) -> u16 {
            if let Some(rest) = text.strip_prefix('-') {
                *text = rest;
                let place = tree.0.len();
                tree.0.push([0; 2]);
                for side in 0..2 {
                    tree.0[place][side] = add(tree, text, digits);
                }
                return place as u16;
            }
            let (value, rest) = text.split_at(digits);
            *text = rest;
            END | u16::from_str_radix(value, 16).unwrap_or(0)
        }
        let mut tree = Self(Vec::new());
        add(&mut tree, &mut { text }, digits);
        tree
    }

    pub fn read(&self, bits: &mut Bits) -> u16 {
        let mut place = 0;
        while place & END == 0 {
            place = self.0[usize::from(place)][bits.bit()];
        }
        place & !END
    }
}
