//! What rules say about grids.

use super::apply::Applier;
use super::names::Property;
use super::style::{GridLine, GridStyle, Track, TrackSize, Tracks};
use super::token::{Token, Unit};
use super::values::{Length, number_of};
use crate::pages::tree::{Atom, atom};
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// No grid needs more columns or rows than this.
const MOST: i32 = 1000;

pub fn apply(to: &mut Applier, property: Property, tokens: &[Token]) -> Option<()> {
    use Property as P;
    let place = match property {
        P::GridRowStart => 0,
        P::GridColumnStart => 1,
        P::GridRowEnd => 2,
        P::GridColumnEnd => 3,
        P::GridRow | P::GridColumn => {
            let first = usize::from(property == P::GridColumn);
            let mut parts = tokens.split(|token| token.is_mark('/'));
            let (start, end) = (parts.next()?, parts.next());
            to.style.lines[first] = line(start, false)?;
            to.style.lines[first + 2] = line(other(start, end), true)?;
            return Some(());
        }
        P::GridArea => {
            let mut parts = tokens.split(|token| token.is_mark('/'));
            let row = parts.next()?;
            let column = other(row, parts.next());
            let row_end = other(row, parts.next());
            let column_end = other(column, parts.next());
            to.style.lines = [
                line(row, false)?,
                line(column, false)?,
                line(row_end, true)?,
                line(column_end, true)?,
            ];
            return Some(());
        }
        _ => return template(to, property, tokens),
    };
    to.style.lines[place] = line(tokens, place >= 2)?;
    Some(())
}

/// Without an end, a name counts for both sides. Anything else means nothing.
fn other<'a>(start: &'a [Token], end: Option<&'a [Token]>) -> &'a [Token] {
    match (end, start) {
        (Some(end), _) => end,
        (None, [Token::Word(_)]) => start,
        _ => &[],
    }
}

fn line(tokens: &[Token], is_end: bool) -> Option<GridLine> {
    let mut number = None;
    let mut name = None;
    let mut is_span = false;
    for token in tokens {
        match token {
            Token::Word(word) if &**word == "auto" => return Some(GridLine::Auto),
            Token::Word(word) if &**word == "span" => is_span = true,
            Token::Word(word) => name = Some(word),
            _ => number = Some(number_of(token)? as i32),
        }
    }
    let number = number.map(|number: i32| number.clamp(-MOST, MOST));
    Some(match (name, number) {
        _ if is_span => GridLine::Span(number.unwrap_or(1).max(1)),
        (Some(name), number) => {
            let side = if is_end { "end" } else { "start" };
            let sided = atom(&format!("{name}-{side}"));
            GridLine::Name(atom(name), sided, number.unwrap_or(1))
        }
        (None, Some(0)) => return None,
        (None, Some(number)) => GridLine::Number(number),
        (None, None) => GridLine::Auto,
    })
}

fn template(to: &mut Applier, property: Property, tokens: &[Token]) -> Option<()> {
    use Property as P;
    let mut grid: GridStyle = to.style.grid.as_deref().cloned().unwrap_or_default();
    match property {
        P::GridTemplateColumns => grid.columns = tracks(to, tokens)?,
        P::GridTemplateRows => grid.rows = tracks(to, tokens)?,
        P::GridTemplateAreas => grid.areas = areas(tokens),
        P::GridAutoColumns => grid.auto_columns = plain_tracks(to, tokens)?,
        P::GridAutoRows => grid.auto_rows = plain_tracks(to, tokens)?,
        P::GridAutoFlow => flow(&mut grid, tokens),
        P::GridTemplate | P::Grid => {
            grid = GridStyle::default();
            let mut parts = tokens.split(|token| token.is_mark('/'));
            let (rows, columns) = (parts.next()?, parts.next().unwrap_or(&[]));
            let is_flow = |part: &[Token]| part.iter().any(|token| token.is_word("auto-flow"));
            let without = |part: &[Token]| -> Vec<Token> {
                let words = ["auto-flow", "dense"];
                let rest = part.iter();
                let rest = rest.filter(|token| !words.iter().any(|word| token.is_word(word)));
                rest.cloned().collect()
            };
            if is_flow(rows) {
                flow(&mut grid, rows);
                grid.auto_rows = plain_tracks(to, &without(rows))?;
                grid.columns = tracks(to, columns)?;
            } else if is_flow(columns) {
                flow(&mut grid, columns);
                grid.goes_down = true;
                grid.auto_columns = plain_tracks(to, &without(columns))?;
                grid.rows = tracks(to, rows)?;
            } else {
                grid.areas = areas(rows);
                grid.columns = tracks(to, columns)?;
                grid.rows = rows_with_areas(to, rows)?;
            }
        }
        _ => return None,
    }
    to.style.grid = Some(Arc::new(grid));
    Some(())
}

fn flow(grid: &mut GridStyle, tokens: &[Token]) {
    grid.goes_down = tokens.iter().any(|token| token.is_word("column"));
    grid.is_dense = tokens.iter().any(|token| token.is_word("dense"));
}

/// Each text is a row, with a name for each column.
fn areas(tokens: &[Token]) -> Vec<Vec<Atom>> {
    let row = |token: &Token| {
        let Token::Text(text) = token else {
            return None;
        };
        let name = |word: &str| if word.starts_with('.') { 0 } else { atom(word) };
        Some(text.split_ascii_whitespace().map(name).collect())
    };
    tokens.iter().filter_map(row).collect()
}

/// The heights of rows can be written after their areas.
fn rows_with_areas(to: &Applier, tokens: &[Token]) -> Option<Vec<Tracks>> {
    if !tokens.iter().any(|token| matches!(token, Token::Text(_))) {
        return tracks(to, tokens);
    }
    let mut result = Vec::new();
    let mut needs_track = false;
    let auto = || Tracks::One(single(TrackSize::Length(Length::Auto)));
    for token in tokens {
        if let Token::Text(_) = token {
            if needs_track {
                result.push(auto());
            }
            needs_track = true;
        } else if let Token::Block('[', _) = token {
            result.extend(tracks(to, core::slice::from_ref(token))?);
        } else {
            result.push(Tracks::One(track(to, token)?));
            needs_track = false;
        }
    }
    if needs_track {
        result.push(auto());
    }
    Some(result)
}

fn single(size: TrackSize) -> Track {
    // A share can always get smaller than its content only if that is said.
    let least = match &size {
        TrackSize::Share(_) => TrackSize::Length(Length::Auto),
        size => size.clone(),
    };
    Track { least, most: size }
}

fn track_size(to: &Applier, token: &Token) -> Option<TrackSize> {
    if let Token::Size(share, Unit::Fr) = token {
        return Some(TrackSize::Share(share.max(0.0)));
    }
    to.measure.length(token).map(TrackSize::Length)
}

fn track(to: &Applier, token: &Token) -> Option<Track> {
    if let Token::Function(name, content) = token {
        let mut parts = content.split(|token| token.is_mark(','));
        if &**name == "minmax" {
            let mut size = || track_size(to, parts.next()?.first()?);
            let (least, most) = (size()?, size()?);
            return Some(Track { least, most });
        }
        if &**name == "fit-content" {
            return Some(Track {
                least: TrackSize::Length(Length::Auto),
                most: track_size(to, content.first()?)?,
            });
        }
    }
    track_size(to, token).map(single)
}

fn plain_tracks(to: &Applier, tokens: &[Token]) -> Option<Vec<Track>> {
    tokens.iter().map(|token| track(to, token)).collect()
}

fn tracks(to: &Applier, tokens: &[Token]) -> Option<Vec<Tracks>> {
    let mut result = Vec::new();
    if tokens.first().is_some_and(|token| token.is_word("none")) {
        return Some(result);
    }
    for token in tokens {
        match token {
            Token::Block('[', names) => {
                let name = |token: &Token| match token {
                    Token::Word(word) => Some(atom(word)),
                    _ => None,
                };
                result.push(Tracks::Names(names.iter().filter_map(name).collect()));
            }
            Token::Function(name, content) if &**name == "repeat" => {
                let comma = content.iter().position(|token| token.is_mark(','))?;
                let (count, what) = (content.first()?, tracks(to, &content[comma + 1..])?);
                if count.is_word("auto-fill") || count.is_word("auto-fit") {
                    result.push(Tracks::Repeat(what, count.is_word("auto-fit")));
                    continue;
                }
                let count = (number_of(count)? as i32).clamp(0, MOST / what.len().max(1) as i32);
                for _ in 0..count {
                    result.extend(what.iter().cloned());
                }
            }
            _ => result.push(Tracks::One(track(to, token)?)),
        }
    }
    Some(result)
}
