//! Sound on pages: reads files, and plays them.
//!
//! - `bytes` is what is there of a file, and `guide` finds out what it is.
//! - `reader` makes samples from it, with `wav`, `mp3` or `aac`. `movie` does that for films.
//! - `pace` gives them the speed that the sound card wants.
//! - `file` loads all of that in a thread, and `track` plays it in another.
//! - `player` is what an element of a page has, and `store` has all of them.

mod aac;
mod bits;
pub mod bytes;
pub mod file;
pub mod guide;
mod movie;
mod mp3;
mod pace;
pub mod player;
mod reader;
pub mod store;
pub mod track;
mod tree;
mod wav;
mod waves;

/// For the left and the right speaker.
type Sample = [i16; 2];

/// The kinds of files that can play, as servers call them.
const KINDS: [&str; 15] = [
    "audio/mpeg",
    "audio/mp3",
    "audio/mpeg3",
    "audio/x-mpeg",
    "audio/x-mp3",
    "audio/wav",
    "audio/wave",
    "audio/x-wav",
    "audio/vnd.wave",
    "audio/mp4",
    "audio/x-m4a",
    "audio/m4a",
    "video/mp4",
    "video/x-m4v",
    "video/quicktime",
];

/// Can files of a kind like "audio/mpeg; codecs=mp3" play?
pub fn can_play(kind: &str) -> bool {
    let (kind, more) = kind.split_once(';').unwrap_or((kind, ""));
    let kind = kind.trim().to_ascii_lowercase();
    let codecs = more.split_once('=').map_or("", |(_, codecs)| codecs);
    let codecs = codecs.trim().trim_matches(['"', '\'']);
    KINDS.contains(&kind.as_str()) && codecs.split(',').all(|codec| knows(codec.trim()))
}

/// Can scripts put something of this kind together? Players ask this to find out what they
/// should get, so what would be too much for the processor does not count.
pub fn can_stream(kind: &str) -> bool {
    let kind = kind.to_ascii_lowercase();
    let is_kind = ["video/mp4", "audio/mp4"]
        .iter()
        .any(|known| kind.starts_with(known));
    let mut codecs = kind.split(['"', '\'', '=', ',', ' ', ';']);
    let is_too_much = codecs.any(|codec| {
        // The last part is ten times the level.
        let level = codec
            .strip_prefix("avc1.")
            .and_then(|numbers| numbers.get(4..6));
        level.is_some_and(|level| u32::from_str_radix(level, 16).is_ok_and(|level| level > 42))
    });
    is_kind && can_play(without_details(&kind)) && !is_too_much && fits(&kind)
}

/// Leaves out what players add after the codecs, such as the size of the pictures.
fn without_details(kind: &str) -> &str {
    let start = kind.find("codecs=").map_or(0, |at| at + 7);
    let rest = &kind[start..];
    // The first semicolon after the codecs, which can be in quotes.
    let quoted = rest.strip_prefix('"').and_then(|rest| rest.find('"'));
    let from = quoted.map_or(0, |end| end + 2);
    let end = rest[from..].find(';');
    end.map_or(kind, |end| kind[..start + from + end].trim_end())
}

/// Are the details something that works? Some players ask for nonsense first, to find
/// out whether anything looks at them.
fn fits(kind: &str) -> bool {
    kind.split(';').skip(1).all(|detail| {
        let Some((name, value)) = detail.trim().split_once('=') else {
            return true;
        };
        let most = match name {
            "width" => 2048,
            "height" => 2048,
            "framerate" => 120,
            "bitrate" => 100_000_000,
            "channels" => 8,
            "eotf" => return value == "bt709",
            _ => return true,
        };
        // Only the whole part, as in 29.97.
        let whole = value.trim_matches('"').split('.').next();
        let whole = whole.and_then(|whole| whole.parse::<u64>().ok());
        whole.is_some_and(|whole| whole <= most)
    })
}

/// Can this decode something with such a short name?
fn knows(codec: &str) -> bool {
    let codec = codec.to_ascii_lowercase();
    match codec.split_once('.') {
        // The number starts with the profile. These have what most films need.
        Some(("avc1" | "avc3", profile)) => {
            profile.len() != 6 || ["42", "4d", "64"].contains(&&profile[..2])
        }
        Some(("mp4a", kind)) => ["40.2", "40.5", "40.29", "67", "6b", "69"].contains(&kind),
        _ => ["", "mp3", "1", "avc1", "avc3", "mp4a"].contains(&codec.as_str()),
    }
}
