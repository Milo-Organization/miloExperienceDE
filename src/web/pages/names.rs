//! What a saved file is called. Servers can say anything, so what they say never
//! chooses the folder, and the name looks like what it is.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// The most bytes in a name. There is still room for an ending, for a number, and
/// for what is after it while the file is not whole.
const MOST: usize = 72;
/// The longest ending that stays when the rest gets shorter.
const MOST_ENDING: usize = 12;

/// Finds a name: what the server says, or the last part of the path. `kind` is
/// like "image/png".
pub fn choose(disposition: &str, path: &str, kind: &str) -> String {
    let said = from_disposition(disposition).map(|name| clean(&name));
    let name = said.filter(|name| !name.is_empty()).unwrap_or_else(|| {
        let path = path.split(['?', '#']).next().unwrap_or("");
        let last = path.rsplit('/').next().unwrap_or("");
        clean(&decode(last))
    });
    let name = if name.is_empty() {
        "download".to_string()
    } else {
        name
    };
    if split(&name).1.is_empty() {
        return name + ending_for(kind);
    }
    name
}

/// The same name with a number before the ending: "photo 2.jpg".
pub fn with_number(name: &str, number: u32) -> String {
    if number < 2 {
        return name.to_string();
    }
    let (base, ending) = split(name);
    format!("{base} {number}{ending}")
}

/// The ending has its dot.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 && name.len() - at <= MOST_ENDING => name.split_at(at),
        _ => (name, ""),
    }
}

fn ending_for(kind: &str) -> &'static str {
    const ENDINGS: [(&str, &str); 16] = [
        ("audio/mpeg", ".mp3"),
        ("audio/wav", ".wav"),
        ("text/html", ".html"),
        ("text/plain", ".txt"),
        ("text/css", ".css"),
        ("text/csv", ".csv"),
        ("application/json", ".json"),
        ("application/pdf", ".pdf"),
        ("application/zip", ".zip"),
        ("application/gzip", ".gz"),
        ("image/jpeg", ".jpg"),
        ("image/png", ".png"),
        ("image/webp", ".webp"),
        ("image/gif", ".gif"),
        ("image/svg+xml", ".svg"),
        ("audio/mpeg", ".mp3"),
    ];
    let kind = kind.split(';').next().unwrap_or("").trim();
    let found = ENDINGS.iter().find(|(known, _)| *known == kind);
    found.map_or("", |(_, ending)| ending)
}

/// Leaves only what is good in a name, also on sticks for other systems.
fn clean(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let is_bad = |c: char| c.is_control() || "\"*:<>?|\u{FFFD}".contains(c);
    // Some turn the direction of the text around, so that "exe.txt" could be the
    // other way round. Others just cannot be seen.
    let is_hidden = |c: char| {
        matches!(c, '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{FEFF}')
            || ('\u{200B}'..='\u{200F}').contains(&c)
            || ('\u{2028}'..='\u{202E}').contains(&c)
            || ('\u{2060}'..='\u{206F}').contains(&c)
    };
    let fine = last.chars().filter(|&c| !is_hidden(c));
    let fine: String = fine.map(|c| if is_bad(c) { '_' } else { c }).collect();
    // A dot at the start would hide the file.
    let is_edge = |c: char| c == '.' || c.is_whitespace();
    let name = fine.trim_matches(is_edge);
    if name.len() <= MOST {
        return name.to_string();
    }
    let (base, ending) = split(name);
    let base = &base[..base.floor_char_boundary(MOST - ending.len())];
    format!("{}{ending}", base.trim_end_matches(is_edge))
}

/// Turns "%20" and the like into what they stand for.
fn decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let digit = |place: usize| char::from(*after.get(place)?).to_digit(16);
        rest = match (first, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high * 16 + low) as u8);
                &after[2..]
            }
            _ => {
                bytes.push(first);
                after
            }
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Takes the name out of `attachment; filename="photo.jpg"`.
fn from_disposition(text: &str) -> Option<String> {
    let mut plain = None;
    let mut rest = text.split_once(';')?.1;
    while !rest.trim().is_empty() {
        let (name, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let (value, after) = match after.strip_prefix('"') {
            Some(quoted) => unquote(quoted),
            None => {
                let end = after.find(';').unwrap_or(after.len());
                (after[..end].trim().to_string(), &after[end..])
            }
        };
        rest = after.split_once(';').map_or("", |(_, after)| after);
        match name.trim().to_ascii_lowercase().as_str() {
            // This one can have all letters, so it is the better one.
            "filename*" => {
                let mut parts = value.splitn(3, '\'');
                let letters = parts.next().unwrap_or("");
                let name = parts.nth(1);
                if let Some(name) = name.filter(|_| letters.eq_ignore_ascii_case("utf-8")) {
                    return Some(decode(name));
                }
            }
            "filename" => plain = plain.or(Some(value)),
            _ => {}
        }
    }
    plain
}

/// Reads until the closing quote. Returns what comes after it, too.
fn unquote(text: &str) -> (String, &str) {
    let mut result = String::new();
    let mut letters = text.char_indices();
    while let Some((place, letter)) = letters.next() {
        match letter {
            '"' => return (result, &text[place + 1..]),
            '\\' => result.extend(letters.next().map(|(_, letter)| letter)),
            _ => result.push(letter),
        }
    }
    (result, "")
}
