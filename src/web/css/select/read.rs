//! Reads selectors.

use super::{Bits, How, NAME, Part, Selector, Simple, Step, Test, add_bit};
use crate::css::token::{is_name, name, number, quoted};
use crate::pages::tree::{atom, small_atom};
use alloc::vec::Vec;

/// Reads several selectors with commas in between. If one of them makes no sense,
/// none of them counts. `parent` has the ones of the rule around this one.
pub fn read(text: &str, parent: Option<&[Selector]>) -> Option<Vec<Selector>> {
    split(text, ',')
        .into_iter()
        .map(|one| read_one(one, parent))
        .collect()
}

/// Splits a text where a character is not in brackets or quotes.
pub fn split(text: &str, at: char) -> Vec<&str> {
    let mut result = Vec::new();
    let mut depth = 0;
    let mut quote = None;
    let mut start = 0;
    let mut characters = text.char_indices();
    while let Some((place, c)) = characters.next() {
        match (c, quote) {
            ('\\', _) => {
                characters.next();
            }
            (_, Some(open)) => quote = quote.filter(|_| c != open),
            ('"' | '\'', None) => quote = Some(c),
            _ if c == at && depth <= 0 => {
                result.push(&text[start..place]);
                start = place + c.len_utf8();
            }
            ('(' | '[' | '{', None) => depth += 1,
            (')' | ']' | '}', None) => depth -= 1,
            _ => {}
        }
    }
    result.push(&text[start..]);
    result
}

pub(super) fn read_one(text: &str, parent: Option<&[Selector]>) -> Option<Selector> {
    let mut rest = text.trim_ascii();
    // From left to right at first.
    let mut parts: Vec<(Simple, Step)> = Vec::new();
    let mut part = Part::Whole;
    let mut step = Step::Inside;
    if let Some(parent) = parent
        && !split_has(text, '&')
    {
        // It is about something in the elements of the rule around it.
        let around = Simple {
            tests: Vec::from([Test::Is(parent.to_vec())]),
            ..Simple::default()
        };
        parts.push((around, Step::Inside));
        (step, rest) = read_step(rest).unwrap_or((Step::Inside, rest));
    }
    loop {
        let (simple, found, after) = read_simple(rest, parent)?;
        part = found.unwrap_or(part);
        parts.push((simple, step));
        if after.trim_ascii().is_empty() {
            break;
        }
        (step, rest) = read_step(after)?;
        if found.is_some() {
            // Nothing can be in a part of an element.
            return None;
        }
    }
    if part == Part::Given {
        // Only what goes into the slot counts, wherever that is.
        parts.drain(..parts.len() - 1);
    }
    let weight = parts.iter().map(|(simple, _)| simple.weight()).sum::<u32>();
    let weight = weight + u32::from(part != Part::Whole) * NAME;
    let mut around = Bits::default();
    // Each step is stored with the part on its left side.
    let steps: Vec<Step> = parts.iter().skip(1).map(|&(_, step)| step).collect();
    for (place, (simple, _)) in parts.iter().enumerate() {
        let is_around = steps
            .get(place)
            .is_some_and(|step| matches!(step, Step::Inside | Step::Child));
        if is_around {
            simple
                .name
                .iter()
                .for_each(|&name| add_bit(&mut around, name));
            if simple.id != 0 {
                add_bit(&mut around, simple.id);
            }
            simple
                .classes
                .iter()
                .for_each(|&class| add_bit(&mut around, class));
        }
    }
    let mut parts: Vec<(Simple, Step)> = parts
        .into_iter()
        .enumerate()
        .map(|(place, (simple, _))| {
            let before = place.checked_sub(1).map(|before| steps[before]);
            (simple, before.unwrap_or(Step::Inside))
        })
        .collect();
    parts.reverse();
    Some(Selector {
        parts,
        weight,
        part,
        around,
    })
}

pub(super) fn split_has(text: &str, wanted: char) -> bool {
    let mut quote = None;
    text.chars().any(|c| {
        match (c, quote) {
            (_, Some(open)) if c == open => quote = None,
            ('"' | '\'', None) => quote = Some(c),
            _ => {}
        }
        c == wanted && quote.is_none()
    })
}

/// Reads what is between two parts of a selector.
pub(super) fn read_step(text: &str) -> Option<(Step, &str)> {
    let rest = text.trim_ascii_start();
    let has_space = rest.len() < text.len();
    let step = match rest.chars().next()? {
        '>' => Step::Child,
        '+' => Step::Next,
        '~' => Step::Later,
        _ if has_space => return Some((Step::Inside, rest)),
        _ => return None,
    };
    Some((step, rest[1..].trim_ascii_start()))
}

/// Reads everything about one element.
pub(super) fn read_simple<'a>(
    text: &'a str,
    parent: Option<&[Selector]>,
) -> Option<(Simple, Option<Part>, &'a str)> {
    let mut simple = Simple::default();
    let mut part = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        match c {
            '*' => rest = after,
            // Names of other kinds of documents, which do not matter.
            '|' if !after.starts_with('=') => rest = after,
            '&' => {
                simple.tests.push(match parent {
                    Some(parent) => Test::Is(parent.to_vec()),
                    None => Test::Root,
                });
                rest = after;
            }
            '.' => {
                let (name, after) = some_name(after)?;
                simple.classes.push(atom(&name));
                rest = after;
            }
            '#' => {
                let (name, after) = some_name(after)?;
                simple.id = atom(&name);
                rest = after;
            }
            '[' => {
                let end = end_of(after, ']')?;
                simple.tests.push(read_attribute(&after[..end])?);
                rest = &after[end + 1..];
            }
            ':' => {
                let (found, after) = read_state(after, &mut simple, parent)?;
                part = found.or(part);
                rest = after;
            }
            _ if is_name(c) => {
                let (name, after) = some_name(rest)?;
                simple.name = Some(small_atom(&name));
                rest = after;
            }
            _ => break,
        }
    }
    (rest.len() < text.len()).then_some((simple, part, rest))
}

pub(super) fn some_name(text: &str) -> Option<(alloc::string::String, &str)> {
    Some(name(text)).filter(|(name, _)| !name.is_empty())
}

/// Where the bracket is that ends this.
pub(super) fn end_of(text: &str, wanted: char) -> Option<usize> {
    let first = split(text, wanted)[0].len();
    (first < text.len()).then_some(first)
}

pub(super) fn read_attribute(text: &str) -> Option<Test> {
    let text = text.trim_ascii();
    let (attribute, rest) = some_name(text)?;
    let name = small_atom(&attribute);
    let rest = rest.trim_ascii();
    if rest.is_empty() {
        return Some(Test::Attribute {
            name,
            how: How::IsThere,
            value: "".into(),
            any_case: false,
        });
    }
    let (sign, rest) = rest.split_once('=')?;
    let how = match sign {
        "" => How::Equal,
        "~" => How::Word,
        "|" => How::Dash,
        "^" => How::Start,
        "$" => How::End,
        "*" => How::Somewhere,
        _ => return None,
    };
    let rest = rest.trim_ascii();
    let (value, rest) = if rest.starts_with(['"', '\'']) {
        quoted(rest)
    } else {
        let end = rest.find(|c: char| c.is_ascii_whitespace());
        let (value, rest) = rest.split_at(end.unwrap_or(rest.len()));
        (value.into(), rest)
    };
    // The values of these are the same in large and small letters.
    let is_loose = attribute.eq_ignore_ascii_case("type");
    Some(Test::Attribute {
        name,
        how,
        value: value.into(),
        any_case: is_loose || rest.trim_ascii().eq_ignore_ascii_case("i"),
    })
}

/// Reads "odd", "3" or "2n + 1".
pub(super) fn read_steps(text: &str) -> Option<(i32, i32)> {
    let text = text.to_ascii_lowercase().replace(' ', "");
    match text.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let whole = |text: &str| Some(number(text)?.0 as i32);
    let Some((every, first)) = text.split_once('n') else {
        return Some((0, whole(&text)?));
    };
    let every = match every {
        "" | "+" => 1,
        "-" => -1,
        every => whole(every)?,
    };
    Some((every, if first.is_empty() { 0 } else { whole(first)? }))
}

/// Reads what comes after a ":".
pub(super) fn read_state<'a>(
    text: &'a str,
    simple: &mut Simple,
    parent: Option<&[Selector]>,
) -> Option<(Option<Part>, &'a str)> {
    let is_double = text.starts_with(':');
    let (state, rest) = some_name(text.strip_prefix(':').unwrap_or(text))?;
    let state = state.to_ascii_lowercase();
    let (content, rest) = match rest.strip_prefix('(') {
        Some(inside) => {
            let end = end_of(inside, ')')?;
            (Some(&inside[..end]), &inside[end + 1..])
        }
        None => (None, rest),
    };
    let part = match state.as_str() {
        "before" => Some(Part::Before),
        "after" => Some(Part::After),
        "placeholder" | "-webkit-input-placeholder" => Some(Part::Placeholder),
        "first-line" | "first-letter" => Some(Part::Other),
        _ if is_double => Some(Part::Other),
        _ => None,
    };
    if state == "slotted" {
        let inner = read_simple(content?.trim_ascii(), None)?.0;
        // What the slot itself has to be like does not matter here.
        *simple = inner;
        return Some((Some(Part::Given), rest));
    }
    if part.is_some() {
        return Some((part, rest));
    }
    let position = |every, first, from_end, same_name| Test::Number {
        every,
        first,
        from_end,
        same_name,
    };
    // Lists in these leave out what makes no sense.
    let list = |content: Option<&str>| {
        let list = split(content?, ',').into_iter();
        Some(
            list.filter_map(|one| read_one(one, parent))
                .collect::<Vec<_>>(),
        )
    };
    let test = match state.as_str() {
        "is" | "matches" | "-webkit-any" | "-moz-any" => Test::Is(list(content)?),
        "where" => {
            let mut list = list(content)?;
            list.iter_mut().for_each(|one| one.weight = 0);
            Test::Is(list)
        }
        "not" => Test::Not(read(content?, parent)?),
        "has" => {
            let one = |text: &str| {
                let text = text.trim_ascii();
                let (step, rest) = match text.chars().next()? {
                    '>' | '+' | '~' => read_step(text)?,
                    _ => (Step::Inside, text),
                };
                Some((step, read_one(rest, None)?))
            };
            Test::Has(split(content?, ',').into_iter().filter_map(one).collect())
        }
        "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
            let content = content?;
            let content = content.split(" of ").next().unwrap_or(content);
            let (every, first) = read_steps(content)?;
            let from_end = state.starts_with("nth-last");
            position(every, first, from_end, state.ends_with("type"))
        }
        "first-child" => position(0, 1, false, false),
        "last-child" => position(0, 1, true, false),
        "first-of-type" => position(0, 1, false, true),
        "last-of-type" => position(0, 1, true, true),
        "only-child" | "only-of-type" => {
            let same_name = state == "only-of-type";
            simple.tests.push(position(0, 1, false, same_name));
            position(0, 1, true, same_name)
        }
        "root" => Test::Root,
        "scope" => Test::Scope,
        "host" => Test::Host(match content {
            Some(content) => Some(read(content, None)?),
            None => None,
        }),
        "popover-open" => read_attribute("popover-open")?,
        "modal" => read_attribute("modal-open")?,
        "open" => read_attribute("open")?,
        "indeterminate" => read_attribute("indeterminate")?,
        "empty" => Test::Empty,
        "link" | "any-link" | "-webkit-any-link" => Test::Link,
        "hover" => Test::Hover,
        "active" => Test::Active,
        "focus" | "focus-visible" | "-moz-focusring" => Test::Focus,
        "focus-within" => Test::FocusInside,
        "checked" => Test::Checked,
        "disabled" => Test::Off,
        "enabled" => Test::On,
        "required" => Test::Needed,
        "optional" => Test::NotNeeded,
        "placeholder-shown" => Test::HintShown,
        // Every element of a page is one that browsers know.
        "defined" => Test::Not(Vec::new()),
        "lang"
        | "dir"
        | "host-context"
        | "visited"
        | "target"
        | "fullscreen"
        | "invalid"
        | "valid"
        | "user-invalid"
        | "user-valid"
        | "in-range"
        | "out-of-range"
        | "default"
        | "read-only"
        | "read-write"
        | "autofill"
        | "target-within"
        | "playing"
        | "paused"
        | "state"
        | "picture-in-picture"
        | "blank"
        | "active-view-transition"
        | "-webkit-autofill"
        | "-webkit-full-screen" => Test::Never,
        _ => return None,
    };
    simple.tests.push(test);
    Some((None, rest))
}
