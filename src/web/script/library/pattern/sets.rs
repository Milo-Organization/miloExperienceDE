//! Sets of characters, such as "[a-z]" and "\d".

use alloc::vec::Vec;

/// The last character there is.
pub const LAST: u32 = 0x10_FFFF;

#[derive(Default, Clone, Debug)]
pub struct Set {
    /// First and last characters, in order and with space between them.
    ranges: Vec<(u32, u32)>,
}

impl Set {
    pub fn add(&mut self, first: u32, last: u32) {
        self.ranges.push((first, last));
    }

    pub fn add_all(&mut self, other: &Self) {
        self.ranges.extend_from_slice(&other.ranges);
    }

    /// Puts the ranges in order. This has to happen before it can be used.
    pub fn finish(&mut self) {
        self.ranges.sort_unstable();
        let mut new: Vec<(u32, u32)> = Vec::new();
        for &(first, last) in &self.ranges {
            match new.last_mut() {
                Some(before) if first <= before.1.saturating_add(1) => {
                    before.1 = before.1.max(last);
                }
                _ => new.push((first, last)),
            }
        }
        self.ranges = new;
    }

    /// Everything that is not in it.
    pub fn others(&self) -> Self {
        let mut set = Self::default();
        let mut next = 0;
        for &(first, last) in &self.ranges {
            if first > next {
                set.add(next, first - 1);
            }
            next = last + 1;
        }
        if next <= LAST {
            set.add(next, LAST);
        }
        set
    }

    /// Only what is in both, or only in this one.
    pub fn cut(&self, other: &Self, keeps_same: bool) -> Self {
        let other = if keeps_same {
            other.clone()
        } else {
            other.others()
        };
        let mut set = Self::default();
        for &(a, b) in &self.ranges {
            for &(c, d) in &other.ranges {
                if a.max(c) <= b.min(d) {
                    set.add(a.max(c), b.min(d));
                }
            }
        }
        set.finish();
        set
    }

    pub fn has(&self, c: u32) -> bool {
        if self.ranges.len() < 8 {
            return self.ranges.iter().any(|&(a, b)| a <= c && c <= b);
        }
        let next = self.ranges.partition_point(|&(first, _)| first <= c);
        next > 0 && self.ranges[next - 1].1 >= c
    }

    /// Adds the big letters of small ones and the other way round.
    pub fn add_cases(&mut self) {
        let mut more = Vec::new();
        for &(first, last) in &self.ranges {
            // Bigger ranges than this have both already, or are no letters.
            if last - first > 0x600 {
                continue;
            }
            for c in (first..=last).filter_map(char::from_u32) {
                more.extend(c.to_lowercase().map(u32::from));
                more.extend(c.to_uppercase().map(u32::from));
            }
        }
        self.ranges.extend(more.into_iter().map(|c| (c, c)));
        self.finish();
    }
}

fn of(ranges: &[(u32, u32)]) -> Set {
    let mut set = Set {
        ranges: ranges.to_vec(),
    };
    set.finish();
    set
}

/// What "\d", "\w" and "\s" stand for.
pub fn class(letter: char) -> Option<Set> {
    let set = match letter.to_ascii_lowercase() {
        'd' => of(&[(48, 57)]),
        'w' => of(&[(48, 57), (65, 90), (95, 95), (97, 122)]),
        's' => of(&[
            (9, 13),
            (32, 32),
            (0xA0, 0xA0),
            (0x1680, 0x1680),
            (0x2000, 0x200A),
            (0x2028, 0x2029),
            (0x202F, 0x202F),
            (0x205F, 0x205F),
            (0x3000, 0x3000),
            (0xFEFF, 0xFEFF),
        ]),
        _ => return None,
    };
    Some(if letter.is_ascii_uppercase() {
        set.others()
    } else {
        set
    })
}

/// The kind of every letter of Unicode 17, from the first one to the last. Each number
/// is a place in `KINDS` plus 32 times how many more letters of that kind follow, with
/// seven bits in a byte and the lowest ones first.
static LETTERS: &[u8] = include_bytes!("kinds.bin");

/// The short and the long names of all kinds.
const KINDS: [(&str, &str); 30] = [
    ("Lu", "Uppercase_Letter"),
    ("Ll", "Lowercase_Letter"),
    ("Lt", "Titlecase_Letter"),
    ("Lm", "Modifier_Letter"),
    ("Lo", "Other_Letter"),
    ("Mn", "Nonspacing_Mark"),
    ("Mc", "Spacing_Mark"),
    ("Me", "Enclosing_Mark"),
    ("Nd", "Decimal_Number"),
    ("Nl", "Letter_Number"),
    ("No", "Other_Number"),
    ("Pc", "Connector_Punctuation"),
    ("Pd", "Dash_Punctuation"),
    ("Ps", "Open_Punctuation"),
    ("Pe", "Close_Punctuation"),
    ("Pi", "Initial_Punctuation"),
    ("Pf", "Final_Punctuation"),
    ("Po", "Other_Punctuation"),
    ("Sm", "Math_Symbol"),
    ("Sc", "Currency_Symbol"),
    ("Sk", "Modifier_Symbol"),
    ("So", "Other_Symbol"),
    ("Zs", "Space_Separator"),
    ("Zl", "Line_Separator"),
    ("Zp", "Paragraph_Separator"),
    ("Cc", "Control"),
    ("Cf", "Format"),
    ("Cs", "Surrogate"),
    ("Co", "Private_Use"),
    ("Cn", "Unassigned"),
];

/// The alphabet of every letter, in the same way. A number is a line of the names
/// plus 256 times how many more letters follow.
static ALPHABETS: &[u8] = include_bytes!("alphabets.bin");
static ALPHABET_NAMES: &str = include_str!("alphabets.txt");

/// All letters with a wanted number in one of the tables.
fn wanted(table: &[u8], count: u32, is_wanted: impl Fn(u32) -> bool) -> Set {
    let mut set = Set::default();
    let (mut code, mut number, mut shift) = (0, 0u32, 0);
    for &byte in table {
        number |= u32::from(byte & 127) << shift;
        shift += 7;
        if byte & 128 != 0 {
            continue;
        }
        let last = code + number / count;
        if is_wanted(number % count) {
            set.add(code, last);
        }
        (code, number, shift) = (last + 1, 0, 0);
    }
    set.finish();
    set
}

fn alphabet(name: &str) -> Option<Set> {
    let mut names = ALPHABET_NAMES.lines();
    let place = names.position(|names| names.split(' ').any(|known| known == name))? as u32;
    Some(wanted(ALPHABETS, 256, |number| number == place))
}

/// All letters of one kind, or of several that start the same, such as "L".
fn kind(name: &str) -> Option<Set> {
    let short = match name {
        "Letter" => "L",
        "Mark" | "Combining_Mark" => "M",
        "Number" => "N",
        "Punctuation" | "punct" => "P",
        "Symbol" => "S",
        "Separator" => "Z",
        "Other" => "C",
        "digit" => "Nd",
        "cntrl" => "Cc",
        name => name,
    };
    let is_wanted = |&(kind, long): &(&str, &str)| {
        kind == short || long == name || short.len() == 1 && kind.starts_with(short)
    };
    let found = KINDS.each_ref().map(is_wanted);
    let is_found = |number| found.get(number as usize) == Some(&true);
    found.contains(&true).then(|| wanted(LETTERS, 32, is_found))
}

/// What "\p{...}" stands for.
pub fn property(name: &str) -> Option<Set> {
    let value = name.rsplit('=').next().unwrap_or(name);
    if let Some(set) = kind(value).or_else(|| alphabet(value)) {
        return Some(set);
    }
    let by = |is_good: fn(char) -> bool| {
        let mut set = Set::default();
        let mut start = None;
        // Nothing beyond this is in fonts anyway.
        for code in 0..0x3_2000 {
            let is_in = char::from_u32(code).is_some_and(is_good);
            match (start, is_in) {
                (None, true) => start = Some(code),
                (Some(first), false) => {
                    set.add(first, code - 1);
                    start = None;
                }
                _ => {}
            }
        }
        set.finish();
        set
    };
    Some(match value {
        "Alphabetic" | "Alpha" | "ID_Start" | "IDS" | "XID_Start" => by(char::is_alphabetic),
        "ID_Continue" | "IDC" | "XID_Continue" => by(|c| c.is_alphanumeric() || c == '_'),
        "Uppercase" | "Upper" => by(char::is_uppercase),
        "Lowercase" | "Lower" => by(char::is_lowercase),
        "Assigned" => kind("Cn")?.others(),
        "White_Space" | "space" => by(char::is_whitespace),
        "Emoji_Presentation" | "EPres" | "ExtPict" | "Extended_Pictographic" | "RGI_Emoji" => {
            of(&[
                (0x231A, 0x231B),
                (0x2600, 0x27BF),
                (0x2B50, 0x2B55),
                (0x1F300, 0x1FAFF),
            ])
        }
        "Emoji" => of(&[
            (0x23, 0x23),
            (0x2A, 0x2A),
            (0x30, 0x39),
            (0x2600, 0x27BF),
            (0x1F1E6, 0x1FAFF),
        ]),
        "Regional_Indicator" | "RI" => of(&[(0x1F1E6, 0x1F1FF)]),
        "Emoji_Modifier" | "EMod" => of(&[(0x1F3FB, 0x1F3FF)]),
        "Emoji_Modifier_Base" | "EBase" => of(&[
            (0x261D, 0x261D),
            (0x26F9, 0x26F9),
            (0x270A, 0x270D),
            (0x1F385, 0x1F385),
            (0x1F3C2, 0x1F3CC),
            (0x1F442, 0x1F4AA),
            (0x1F574, 0x1F596),
            (0x1F645, 0x1F6CC),
            (0x1F90C, 0x1F9DD),
            (0x1FAC3, 0x1FAF8),
        ]),
        "Emoji_Component" | "EComp" => of(&[
            (0x23, 0x23),
            (0x2A, 0x2A),
            (0x30, 0x39),
            (0x200D, 0x200D),
            (0x20E3, 0x20E3),
            (0xFE0F, 0xFE0F),
            (0x1F1E6, 0x1F1FF),
            (0x1F3FB, 0x1F3FF),
            (0x1F9B0, 0x1F9B3),
            (0xE0020, 0xE007F),
        ]),
        "Default_Ignorable_Code_Point" | "DI" => of(&[
            (0xAD, 0xAD),
            (0x34F, 0x34F),
            (0x61C, 0x61C),
            (0x115F, 0x1160),
            (0x17B4, 0x17B5),
            (0x180B, 0x180F),
            (0x200B, 0x200F),
            (0x202A, 0x202E),
            (0x2060, 0x206F),
            (0x3164, 0x3164),
            (0xFE00, 0xFE0F),
            (0xFEFF, 0xFEFF),
            (0xFFA0, 0xFFA0),
            (0xFFF0, 0xFFF8),
            (0xE0000, 0xE0FFF),
        ]),
        "ASCII_Hex_Digit" | "AHex" | "Hex_Digit" => of(&[(48, 57), (65, 70), (97, 102)]),
        "Any" => of(&[(0, LAST)]),
        "ASCII" => of(&[(0, 127)]),
        _ => return None,
    })
}
