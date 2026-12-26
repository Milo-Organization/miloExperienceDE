//! Backgrounds, gradients and shadows.

use super::apply::Applier;
use super::color::{Color, NOTHING, Paint};
use super::math;
use super::names::Property;
use super::style::{Back, BackSize, Gradient, GradientShape, Image, Reach, Shadow};
use super::token::{Token, Unit};
use super::values::Length;
use alloc::sync::Arc;
use alloc::vec::Vec;

const HALF: Length = Length::Sum(0.0, 50.0);

pub fn apply(to: &mut Applier, property: Property, tokens: &[Token]) -> Option<()> {
    use Property as P;
    let layers = || tokens.split(|token| token.is_mark(','));
    match property {
        P::Background => return background(to, tokens),
        P::BackgroundColor => to.style.back_color = to.paint(tokens.first()?)?,
        P::BackgroundClip => {
            to.style.is_back_in_text = tokens.iter().any(|token| token.is_word("text"));
        }
        P::BackgroundImage => {
            let images: Vec<Option<Image>> = layers()
                .map(|layer| layer.first().and_then(|token| image(to, token)))
                .collect();
            let old = core::mem::take(&mut to.style.backs);
            let backs = images.into_iter().enumerate().map(|(place, image)| Back {
                image,
                ..cycle(&old, place)
            });
            to.style.backs = backs.collect();
        }
        P::BackgroundSize => {
            let sizes: Option<Vec<_>> = layers().map(|layer| size(to, layer)).collect();
            set(to, sizes?, |back, size| back.size = size);
        }
        P::BackgroundRepeat => {
            let all: Option<Vec<_>> = layers().map(repeats).collect();
            set(to, all?, |back, repeats| back.repeats = repeats);
        }
        P::BackgroundPosition => {
            let all: Option<Vec<_>> = layers().map(|layer| position(to, layer)).collect();
            set(to, all?, |back, (x, y)| (back.x, back.y) = (x, y));
        }
        P::BackgroundPositionX => {
            let all: Option<Vec<_>> = layers().map(|layer| position(to, layer)).collect();
            set(to, all?, |back, (x, _)| back.x = x);
        }
        P::BackgroundPositionY => {
            // A single length is always for the first direction.
            let one = |layer: &[Token]| {
                let (x, y) = position(to, layer)?;
                let is_length = !matches!(layer.first(), Some(Token::Word(_)));
                Some(if is_length { x } else { y })
            };
            let all: Option<Vec<_>> = layers().map(one).collect();
            set(to, all?, |back, y| back.y = y);
        }
        P::Mask | P::MaskImage => {
            to.style.mask = tokens
                .iter()
                .find(|token| matches!(token, Token::Url(_)))
                .and_then(|token| image(to, token));
        }
        P::BoxShadow => {
            if tokens.first()?.is_word("none") {
                to.style.shadows.clear();
                return Some(());
            }
            let shadows: Option<Vec<Shadow>> = layers().map(|layer| shadow(to, layer)).collect();
            to.style.shadows = shadows?;
        }
        _ => return None,
    }
    Some(())
}

/// Lists that are too short start again from the front.
fn cycle(backs: &[Back], place: usize) -> Back {
    match backs.len() {
        0 => Back::default(),
        count => backs[place % count].clone(),
    }
}

/// Gives every layer its value.
fn set<T: Clone>(to: &mut Applier, values: Vec<T>, change: impl Fn(&mut Back, T)) {
    let backs = &mut to.style.backs;
    while backs.len() < values.len() {
        backs.push(Back::default());
    }
    for (place, back) in backs.iter_mut().enumerate() {
        change(back, values[place % values.len()].clone());
    }
}

fn background(to: &mut Applier, tokens: &[Token]) -> Option<()> {
    let mut backs = Vec::new();
    let mut color = Paint::Color(NOTHING);
    let mut is_in_text = false;
    for layer in tokens.split(|token| token.is_mark(',')) {
        let mut back = Back::default();
        let mut place = Vec::new();
        let mut words = Vec::new();
        let mut sizes: Option<Vec<Token>> = None;
        for token in layer {
            if let Some(found) = image(to, token) {
                back.image = Some(found);
                continue;
            }
            if token.is_mark('/') {
                sizes = Some(Vec::new());
                continue;
            }
            if let Token::Word(word) = token {
                match &**word {
                    "none" | "scroll" | "fixed" | "local" | "border-box" | "padding-box"
                    | "content-box" => continue,
                    "text" => {
                        is_in_text = true;
                        continue;
                    }
                    "repeat" | "no-repeat" | "repeat-x" | "repeat-y" | "space" | "round" => {
                        words.push(token.clone());
                        continue;
                    }
                    "left" | "right" | "top" | "bottom" | "center" => {
                        place.push(token.clone());
                        continue;
                    }
                    "auto" | "cover" | "contain" => {
                        sizes.get_or_insert_default().push(token.clone());
                        continue;
                    }
                    _ => {}
                }
            }
            if let Some(paint) = to.paint(token) {
                color = paint;
                continue;
            }
            to.measure.length(token)?;
            match &mut sizes {
                Some(sizes) => sizes.push(token.clone()),
                None => place.push(token.clone()),
            }
        }
        if !place.is_empty() {
            (back.x, back.y) = position(to, &place)?;
        }
        if !words.is_empty() {
            back.repeats = repeats(&words)?;
        }
        if let Some(sizes) = sizes {
            back.size = size(to, &sizes)?;
        }
        if back.image.is_some() {
            backs.push(back);
        }
    }
    let style = &mut *to.style;
    (style.backs, style.back_color, style.is_back_in_text) = (backs, color, is_in_text);
    Some(())
}

fn size(to: &Applier, tokens: &[Token]) -> Option<BackSize> {
    let first = tokens.first()?;
    if first.is_word("cover") {
        return Some(BackSize::Cover);
    }
    if first.is_word("contain") {
        return Some(BackSize::Contain);
    }
    let width = to.measure.length(first)?;
    let height = match tokens.get(1) {
        Some(token) => to.measure.length(token)?,
        None => Length::Auto,
    };
    if width.is_auto() && height.is_auto() {
        return Some(BackSize::Natural);
    }
    Some(BackSize::Exact(width, height))
}

fn repeats(tokens: &[Token]) -> Option<(bool, bool)> {
    let one = |token: &Token| {
        Some(match token {
            Token::Word(word) => &**word != "no-repeat",
            _ => return None,
        })
    };
    let first = tokens.first()?;
    if first.is_word("repeat-x") {
        return Some((true, false));
    }
    if first.is_word("repeat-y") {
        return Some((false, true));
    }
    let across = one(first)?;
    Some((across, tokens.get(1).and_then(one).unwrap_or(across)))
}

/// Reads a place such as "center", "right 10px top" or "50% 20px".
pub fn position(to: &Applier, tokens: &[Token]) -> Option<(Length, Length)> {
    let (mut x, mut y) = (None, None);
    // With more than two parts, lengths belong to the side before them.
    let has_sides = tokens.len() > 2;
    let mut last: Option<(bool, bool)> = None;
    for token in tokens {
        let side = match token {
            Token::Word(word) => match word.to_ascii_lowercase().as_str() {
                "left" => Some((false, false)),
                "right" => Some((false, true)),
                "top" => Some((true, false)),
                "bottom" => Some((true, true)),
                "center" => {
                    let free = if x.is_none() { &mut x } else { &mut y };
                    *free = Some(HALF);
                    last = None;
                    continue;
                }
                _ => return None,
            },
            _ => None,
        };
        if let Some((is_down, is_far)) = side {
            let edge = Length::Sum(0.0, if is_far { 100.0 } else { 0.0 });
            if is_down {
                y = Some(edge);
            } else {
                if x.is_some() {
                    y = x.take();
                }
                x = Some(edge);
            }
            last = side;
            continue;
        }
        let length = to.measure.length(token)?;
        if has_sides && let Some((is_down, is_far)) = last.take() {
            let length = match length {
                Length::Sum(pixels, percent) if is_far => Length::Sum(-pixels, 100.0 - percent),
                length => length,
            };
            *(if is_down { &mut y } else { &mut x }) = Some(length);
            continue;
        }
        *(if x.is_none() { &mut x } else { &mut y }) = Some(length);
    }
    Some((x.unwrap_or(HALF), y.unwrap_or(HALF)))
}

fn shadow(to: &Applier, tokens: &[Token]) -> Option<Shadow> {
    let mut sizes = Vec::new();
    let mut paint = Paint::Text;
    let mut is_inside = false;
    for token in tokens {
        if token.is_word("inset") {
            is_inside = true;
        } else if let Some(size) = to.measure.size(token) {
            sizes.push(math::round(size));
        } else {
            paint = to.paint(token)?;
        }
    }
    let get = |place: usize| sizes.get(place).copied();
    Some(Shadow {
        x: get(0)?,
        y: get(1)?,
        blur: get(2).unwrap_or(0).max(0),
        spread: get(3).unwrap_or(0),
        paint,
        is_inside,
    })
}

/// Reads an address of a picture, or a gradient.
pub fn image(to: &Applier, token: &Token) -> Option<Image> {
    let (name, content) = match token {
        Token::Url(address) if !address.is_empty() => {
            return Some(Image::Address(address.clone()));
        }
        Token::Function(name, content) => (&**name, content),
        _ => return None,
    };
    if name.ends_with("image-set") {
        return content.iter().find_map(|token| match token {
            Token::Url(address) | Token::Text(address) => Some(Image::Address(address.clone())),
            _ => None,
        });
    }
    let is_old = name.starts_with("-webkit-");
    let name = name.trim_start_matches("-webkit-");
    let (name, repeats) = match name.strip_prefix("repeating-") {
        Some(name) => (name, true),
        None => (name, false),
    };
    let mut parts = content.split(|token| token.is_mark(',')).peekable();
    let first = *parts.peek()?;
    // The first part is only a color if there is one in it.
    let has_shape = !first.iter().any(|token| to.paint(token).is_some());
    let shape = match name {
        "linear-gradient" => line_shape(first, is_old),
        "radial-gradient" => circle_shape(to, first),
        "conic-gradient" => turn_shape(to, first),
        _ => return None,
    };
    if has_shape {
        parts.next();
    }
    let shape = shape.filter(|_| has_shape).unwrap_or(match name {
        "linear-gradient" => GradientShape::Line(180.0),
        "radial-gradient" => GradientShape::Circle {
            middle: (HALF, HALF),
            is_round: false,
            reach: Reach::FarCorner,
        },
        _ => GradientShape::Turn((HALF, HALF), 0.0),
    });
    let mut stops: Vec<(Color, Option<Length>)> = Vec::new();
    for part in parts {
        let Some(color) = part.iter().find_map(|token| to.color(token)) else {
            // Only a hint where the middle between two colors is.
            continue;
        };
        let mut places = part.iter().filter_map(|token| match token {
            Token::Size(degrees, Unit::Deg) => Some(Length::Sum(0.0, degrees / 3.6)),
            _ => to.measure.length(token),
        });
        stops.push((color, places.next()));
        // One color can go from one place to another.
        if let Some(end) = places.next() {
            stops.push((color, Some(end)));
        }
    }
    (!stops.is_empty()).then(|| {
        Image::Gradient(Arc::new(Gradient {
            shape,
            stops,
            repeats,
        }))
    })
}

fn line_shape(tokens: &[Token], is_old: bool) -> Option<GradientShape> {
    if let Some(Token::Size(degrees, Unit::Deg)) = tokens.first() {
        let degrees = if is_old { 90.0 - degrees } else { *degrees };
        return Some(GradientShape::Line(degrees));
    }
    let has = |word: &str| tokens.iter().any(|token| token.is_word(word));
    // Old ones say where it starts and not where it goes.
    let (left, right) = (has("left"), has("right"));
    let (top, bottom) = (has("top"), has("bottom"));
    let (left, right) = if is_old { (right, left) } else { (left, right) };
    let (top, bottom) = if is_old { (bottom, top) } else { (top, bottom) };
    Some(match (left || right, top || bottom) {
        (true, true) => GradientShape::Corner(right, bottom),
        (true, false) => GradientShape::Line(if right { 90.0 } else { 270.0 }),
        (false, true) => GradientShape::Line(if top { 0.0 } else { 180.0 }),
        _ => return None,
    })
}

/// Everything after "at".
fn middle(to: &Applier, tokens: &[Token]) -> (Length, Length) {
    let place = tokens.iter().position(|token| token.is_word("at"));
    let place = place.and_then(|place| position(to, &tokens[place + 1..]));
    place.unwrap_or((HALF, HALF))
}

fn circle_shape(to: &Applier, tokens: &[Token]) -> Option<GradientShape> {
    let end = tokens.iter().position(|token| token.is_word("at"));
    let mut is_round = false;
    let mut reach = Reach::FarCorner;
    let mut sizes = Vec::new();
    for token in &tokens[..end.unwrap_or(tokens.len())] {
        match token {
            Token::Word(word) => match &**word {
                "circle" => is_round = true,
                "closest-side" | "contain" => reach = Reach::NearSide,
                "closest-corner" => reach = Reach::NearCorner,
                "farthest-side" => reach = Reach::FarSide,
                _ => {}
            },
            _ => sizes.extend(to.measure.length(token)),
        }
    }
    if let Some(across) = sizes.first() {
        is_round |= sizes.len() == 1;
        let down = sizes.get(1).unwrap_or(across);
        reach = Reach::Exact(across.clone(), down.clone());
    }
    Some(GradientShape::Circle {
        middle: middle(to, tokens),
        is_round,
        reach,
    })
}

fn turn_shape(to: &Applier, tokens: &[Token]) -> Option<GradientShape> {
    let start = tokens.iter().find_map(|token| match token {
        Token::Size(degrees, Unit::Deg) => Some(*degrees),
        _ => None,
    });
    Some(GradientShape::Turn(
        middle(to, tokens),
        start.unwrap_or(0.0),
    ))
}
