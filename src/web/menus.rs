//! Makes menus small.

use super::page::{Block, Kind, Page, Span};
use alloc::string::ToString;
use alloc::vec::Vec;

/// Puts lists that only have short links into one paragraph, because the menus
/// of many pages would fill the window otherwise.
pub fn join_menus(page: &mut Page) {
    const FEWEST: usize = 4;
    const LONGEST: usize = 32;
    let is_entry = |block: &Block| {
        let length: usize = block.spans.iter().map(|span| span.text.trim().len()).sum();
        block.kind == Kind::Text(0)
            && block.spans.iter().all(|span| span.field.is_none())
            && block.mark == "•"
            && length <= LONGEST
            && block
                .spans
                .iter()
                .all(|span| span.link.is_some() || span.text.trim().is_empty())
    };
    let mut result: Vec<Block> = Vec::with_capacity(page.blocks.len());
    // Where each block is afterwards.
    let mut places = Vec::with_capacity(page.blocks.len() + 1);
    let mut blocks = core::mem::take(&mut page.blocks).into_iter().peekable();
    while let Some(first) = blocks.next() {
        places.push(result.len());
        if !is_entry(&first) {
            result.push(first);
            continue;
        }
        let mut run = Vec::from([first]);
        while let Some(next) = blocks.next_if(|next| is_entry(next) && next.indent == run[0].indent)
        {
            run.push(next);
        }
        let is_menu = run.len() >= FEWEST;
        for (place, mut block) in run.into_iter().enumerate() {
            if place > 0 && !is_menu {
                places.push(result.len());
            } else if place > 0 {
                places.push(result.len() - 1);
                if let Some(menu) = result.last_mut() {
                    menu.spans.push(Span {
                        text: "  ·  ".to_string(),
                        is_bold: false,
                        is_mono: false,
                        link: None,
                        field: None,
                    });
                    menu.spans.append(&mut block.spans);
                }
                continue;
            } else if is_menu {
                block.mark.clear();
                block.indent = (block.indent - 1).max(0);
            }
            result.push(block);
        }
    }
    places.push(result.len());
    page.blocks = result;
    for (_, place) in &mut page.parts {
        *place = places[*place];
    }
    page.main = page.main.map(|main| places[main]);
}
