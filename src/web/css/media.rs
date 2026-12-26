//! Conditions of rules, such as how wide the window is.

use super::apply::Applier;
use super::names::Property;
use super::select;
use super::style::Style;
use super::token::{Token, Unit, tokens};
use super::values::{Measure, number_of};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// What a page gets shown in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Window {
    pub width: i32,
    pub height: i32,
    pub is_dark: bool,
}

#[derive(Clone, Debug)]
pub enum Condition {
    Is(bool),
    Not(Box<Condition>),
    All(Vec<Condition>),
    Any(Vec<Condition>),
    /// The width or height is not below and not above these.
    Width(f32, f32),
    Height(f32, f32),
    /// The width divided by the height.
    Shape(f32, f32),
    Dark(bool),
}

const FAR: f32 = 1e9;

impl Condition {
    pub fn fits(&self, window: &Window) -> bool {
        let (width, height) = (window.width as f32, window.height as f32);
        let within = |size: f32, least: f32, most: f32| size >= least && size <= most;
        match self {
            Self::Is(is) => *is,
            Self::Not(other) => !other.fits(window),
            Self::All(all) => all.iter().all(|one| one.fits(window)),
            Self::Any(all) => all.iter().any(|one| one.fits(window)),
            Self::Width(least, most) => within(width, *least, *most),
            Self::Height(least, most) => within(height, *least, *most),
            Self::Shape(least, most) => within(width / height.max(1.0), *least, *most),
            Self::Dark(is_dark) => window.is_dark == *is_dark,
        }
    }

    /// Reads what comes after "@media".
    pub fn media(text: &str) -> Self {
        let tokens = tokens(text);
        if tokens.is_empty() {
            return Self::Is(true);
        }
        let queries = tokens.split(|token| token.is_mark(','));
        Self::Any(queries.map(|query| logic(query, &feature)).collect())
    }

    /// Reads what comes after "@supports". The answer is always the same.
    pub fn supports(text: &str) -> Self {
        logic(&tokens(text), &is_supported)
    }
}

/// Reads parts with "and", "or" and "not" in between.
fn logic(tokens: &[Token], one: &dyn Fn(&Token) -> Condition) -> Condition {
    let mut parts = Vec::new();
    let mut is_any = false;
    let mut is_not = false;
    let mut is_all_not = false;
    for token in tokens {
        if token.is_word("and") || token.is_word("only") {
            continue;
        }
        if token.is_word("or") {
            is_any = true;
            continue;
        }
        if token.is_word("not") {
            is_not = true;
            continue;
        }
        let part = match token {
            // Another group, or a single feature.
            Token::Block('(', content)
                if matches!(
                    content.first(),
                    Some(Token::Block('(', _) | Token::Function(..))
                ) || content.first().is_some_and(|token| token.is_word("not")) =>
            {
                logic(content, one)
            }
            _ => one(token),
        };
        if is_not && matches!(token, Token::Word(_)) {
            // "not screen and ..." turns everything around.
            is_all_not = true;
            parts.push(part);
        } else if is_not {
            parts.push(Condition::Not(Box::new(part)));
        } else {
            parts.push(part);
        }
        is_not = false;
    }
    let result = if is_any {
        Condition::Any(parts)
    } else {
        Condition::All(parts)
    };
    if is_all_not {
        Condition::Not(Box::new(result))
    } else {
        result
    }
}

fn length(token: &Token) -> Option<f32> {
    let measure = Measure {
        em: 16.0,
        rem: 16.0,
        line: 20.0,
        window: (1000.0, 1000.0),
    };
    measure.size(token)
}

fn feature(token: &Token) -> Condition {
    use Condition::{Dark, Height, Is, Shape, Width};
    let content = match token {
        Token::Word(word) => {
            let word = word.to_ascii_lowercase();
            return Is(word == "all" || word == "screen");
        }
        Token::Block('(', content) => content,
        _ => return Is(false),
    };
    if content
        .iter()
        .any(|token| matches!(token, Token::Mark('<' | '>' | '=')))
    {
        return range(content);
    }
    let Some(Token::Word(name)) = content.first() else {
        return Is(false);
    };
    let value = content.get(2);
    let word = match value {
        Some(Token::Word(word)) => word.to_ascii_lowercase(),
        _ => Default::default(),
    };
    let size = value.and_then(length);
    let from = |size: Option<f32>| size.unwrap_or(FAR);
    // Shares such as "16/9".
    let share = value.and_then(number_of).map(|first| {
        let second = content.get(4).and_then(number_of);
        first / second.filter(|&second| second > 0.0).unwrap_or(1.0)
    });
    match name.to_ascii_lowercase().as_str() {
        "min-width" | "min-device-width" => Width(from(size), FAR),
        "max-width" | "max-device-width" => Width(-FAR, size.unwrap_or(-FAR)),
        "width" => size.map_or(Is(value.is_none()), |size| Width(size, size)),
        "min-height" | "min-device-height" => Height(from(size), FAR),
        "max-height" | "max-device-height" => Height(-FAR, size.unwrap_or(-FAR)),
        "height" => size.map_or(Is(value.is_none()), |size| Height(size, size)),
        "min-aspect-ratio" => Shape(from(share), FAR),
        "max-aspect-ratio" => Shape(-FAR, share.unwrap_or(-FAR)),
        "orientation" if word == "landscape" => Shape(1.000_01, FAR),
        "orientation" => Shape(-FAR, 1.0),
        "prefers-color-scheme" => Dark(word == "dark"),
        // Nothing moves here, so pages should show everything right away.
        "prefers-reduced-motion" => Is(word.is_empty() || word == "reduce"),
        "prefers-contrast" | "prefers-reduced-transparency" | "prefers-reduced-data" => {
            Is(word == "no-preference")
        }
        "forced-colors" | "inverted-colors" => Is(word == "none"),
        "hover" | "any-hover" => Is(word.is_empty() || word == "hover"),
        "pointer" | "any-pointer" => Is(word.is_empty() || word == "fine"),
        "scripting" => Is(word == "none"),
        "color" | "min-color" | "color-gamut" => Is(word != "p3" && word != "rec2020"),
        "display-mode" => Is(word == "browser"),
        "update" => Is(word == "fast"),
        "overflow-block" | "overflow-inline" => Is(word == "scroll"),
        "min-resolution"
        | "min-device-pixel-ratio"
        | "-webkit-min-device-pixel-ratio"
        | "min--moz-device-pixel-ratio" => Is(match value {
            Some(Token::Number(number) | Token::Size(number, Unit::Other)) => {
                // In dots for each inch or for each pixel.
                *number <= 1.0 || (*number > 10.0 && *number <= 96.0)
            }
            _ => false,
        }),
        "max-resolution" | "-webkit-max-device-pixel-ratio" => Is(true),
        _ => Is(false),
    }
}

/// Reads "400px <= width < 700px" and shorter ones.
fn range(content: &[Token]) -> Condition {
    let is_sign = |token: &Token| matches!(token, Token::Mark('<' | '>' | '='));
    let Some(place) = content
        .iter()
        .position(|token| matches!(token, Token::Word(_)))
    else {
        return Condition::Is(false);
    };
    let (mut least, mut most) = (-FAR, FAR);
    let mut limit = |sign: &[Token], value: Option<&Token>, is_before: bool| {
        let Some(size) = value.and_then(|value| length(value).or_else(|| number_of(value))) else {
            return;
        };
        let is_exact = sign.iter().any(|token| token.is_mark('='));
        let little = if is_exact { 0.0 } else { 0.01 };
        let is_less = sign.iter().any(|token| token.is_mark('<'));
        let is_more = sign.iter().any(|token| token.is_mark('>'));
        if !is_less && !is_more {
            (least, most) = (size, size);
        } else if is_less == is_before {
            least = size + little;
        } else {
            most = size - little;
        }
    };
    let before = &content[..place];
    if let Some(value) = before.first() {
        limit(&before[1..], Some(value), true);
    }
    let after = &content[place + 1..];
    let signs = after.iter().take_while(|token| is_sign(token)).count();
    limit(&after[..signs], after.get(signs), false);
    match &content[place] {
        Token::Word(word) if &**word == "width" => Condition::Width(least, most),
        Token::Word(word) if &**word == "height" => Condition::Height(least, most),
        Token::Word(word) if &**word == "aspect-ratio" => Condition::Shape(least, most),
        _ => Condition::Is(false),
    }
}

fn is_supported(token: &Token) -> Condition {
    Condition::Is(match token {
        Token::Block('(', content) => match content.as_slice() {
            [Token::Word(name), Token::Mark(':'), value @ ..] => {
                match Property::find(&name.to_ascii_lowercase()) {
                    Some(Property::Named(_)) => true,
                    Some(property) => {
                        let around = Style::default();
                        let mut style = Style::default();
                        let mut applier = Applier {
                            style: &mut style,
                            around: &around,
                            measure: Measure {
                                em: 16.0,
                                rem: 16.0,
                                line: 20.0,
                                window: (1000.0, 1000.0),
                            },
                        };
                        applier.apply(property, value).is_some()
                    }
                    None => false,
                }
            }
            _ => false,
        },
        // Everything that `select` can read works.
        Token::Function(name, content) if &**name == "selector" => match content.as_slice() {
            [Token::Mark(':'), Token::Function(name, _)] => {
                select::read(&alloc::format!(":{name}(a)"), None).is_some()
            }
            [Token::Mark(':'), Token::Word(name)] => {
                select::read(&alloc::format!(":{name}"), None).is_some()
            }
            _ => false,
        },
        _ => false,
    })
}
