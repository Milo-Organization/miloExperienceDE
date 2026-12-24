//! The keys of the calculator, and what characters mean.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Text(char),
    /// Opens a bracket, or closes one.
    Brackets,
    Back,
    Clear,
    Result,
}

/// The first four are smaller, and the others are rows of four below them.
pub const SMALL: usize = 4;
pub const KEYS: [Key; 24] = [
    Key::Text('√'),
    Key::Text('π'),
    Key::Text('^'),
    Key::Text('²'),
    Key::Clear,
    Key::Brackets,
    Key::Text('%'),
    Key::Text('÷'),
    Key::Text('7'),
    Key::Text('8'),
    Key::Text('9'),
    Key::Text('×'),
    Key::Text('4'),
    Key::Text('5'),
    Key::Text('6'),
    Key::Text('−'),
    Key::Text('1'),
    Key::Text('2'),
    Key::Text('3'),
    Key::Text('+'),
    Key::Text('0'),
    Key::Text('.'),
    Key::Back,
    Key::Result,
];

/// What a typed character is in a sum, if it can be in one.
pub fn meaning(character: char) -> Option<char> {
    Some(match character {
        '0'..='9' | '+' | '.' | '(' | ')' | '%' | '^' | '²' | '×' | '÷' | '−' | '√' | 'π' => {
            character
        }
        ',' => '.',
        '-' | '–' => '−',
        '*' | 'x' => '×',
        '/' | ':' => '÷',
        'p' => 'π',
        'r' => '√',
        _ => return None,
    })
}

/// Stands between two numbers.
pub fn is_sign(character: char) -> bool {
    matches!(character, '+' | '−' | '×' | '÷')
}

/// Needs something before it, so it goes on with a result.
pub fn goes_on(character: char) -> bool {
    is_sign(character) || matches!(character, '%' | '^' | '²')
}

/// A bracket can close after this.
pub fn ends_number(character: char) -> bool {
    character.is_ascii_digit() || matches!(character, '.' | '%' | '²' | 'π' | ')')
}
