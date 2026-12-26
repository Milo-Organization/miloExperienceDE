//! Changes a style the way that one line of a rule says. What makes no sense
//! changes nothing.

mod copy;
mod text;
mod words;
use copy::copy;
pub use words::four;
use words::{alignment, alignments, display, line_style, word};

use super::backs;
use super::color::{self, Color, Paint};
use super::grid;
use super::names::Property;
use super::style::{
    Border, Fit, Generated, Image, LineStyle, Overflow, Position, Side, Style, VerticalAlign,
};
use super::token::{Token, Unit};
use super::values::{Length, Measure, ZERO, number_of};
use crate::pages::tree::atom;
use alloc::vec::Vec;

pub struct Applier<'a> {
    pub style: &'a mut Style,
    /// The style of the element around this one.
    pub around: &'a Style,
    pub measure: Measure,
}

impl Applier<'_> {
    pub fn paint(&self, token: &Token) -> Option<Paint> {
        color::read(token, self.style.text.is_dark)
    }

    pub fn color(&self, token: &Token) -> Option<Color> {
        Some(self.paint(token)?.color(self.style.text.color))
    }

    pub fn length(&self, tokens: &[Token]) -> Option<Length> {
        self.measure.length(tokens.first()?)
    }

    pub fn lengths(&self, tokens: &[Token]) -> Option<Vec<Length>> {
        tokens
            .iter()
            .map(|token| self.measure.length(token))
            .collect()
    }

    /// What is at the start and at the end, as left and right.
    fn sided<T>(&self, (start, end): (T, T)) -> (T, T) {
        if self.style.text.is_right_to_left {
            (end, start)
        } else {
            (start, end)
        }
    }

    /// Does what one line of a rule says.
    pub fn apply(&mut self, property: Property, tokens: &[Token]) -> Option<()> {
        let property = property.sided(self.style.text.is_right_to_left);
        if let [Token::Word(word)] = tokens {
            let initial;
            let from = match word.to_ascii_lowercase().as_str() {
                "inherit" => self.around,
                "initial" => {
                    initial = Style::default();
                    &initial
                }
                "unset" | "revert" | "revert-layer" => {
                    initial = Style::within(&self.around.text);
                    &initial
                }
                _ => return self.apply_value(property, tokens),
            };
            copy(property, self.style, from);
            return Some(());
        }
        self.apply_value(property, tokens)
    }

    fn apply_value(&mut self, property: Property, tokens: &[Token]) -> Option<()> {
        use Property as P;
        // Shares of percent come first, as they need the style as it is.
        match property {
            P::Font
            | P::FontFamily
            | P::FontSize
            | P::FontStyle
            | P::FontWeight
            | P::LineHeight
            | P::LetterSpacing
            | P::Direction
            | P::TextAlign
            | P::TextIndent
            | P::TextTransform
            | P::TextDecoration
            | P::TextDecorationColor
            | P::TextDecorationLine
            | P::TextWrap
            | P::WhiteSpace
            | P::WordBreak
            | P::OverflowWrap
            | P::ListStyle
            | P::ListStylePosition
            | P::ListStyleType => return self.apply_text(property, tokens),
            P::Background
            | P::BackgroundClip
            | P::BackgroundColor
            | P::BackgroundImage
            | P::BackgroundPosition
            | P::BackgroundPositionX
            | P::BackgroundPositionY
            | P::BackgroundRepeat
            | P::BackgroundSize
            | P::Mask
            | P::MaskImage
            | P::BoxShadow => return backs::apply(self, property, tokens),
            P::Grid
            | P::GridArea
            | P::GridAutoColumns
            | P::GridAutoFlow
            | P::GridAutoRows
            | P::GridColumn
            | P::GridColumnEnd
            | P::GridColumnStart
            | P::GridRow
            | P::GridRowEnd
            | P::GridRowStart
            | P::GridTemplate
            | P::GridTemplateAreas
            | P::GridTemplateColumns
            | P::GridTemplateRows => return grid::apply(self, property, tokens),
            _ => {}
        }
        if self.apply_border(property, tokens).is_some() {
            return Some(());
        }
        let first = tokens.first()?;
        match property {
            P::Color => {
                let color = self.paint(first)?.color(self.around.text.color);
                self.style.text.color = color;
            }
            P::BackdropFilter => self.style.blurs_behind = !first.is_word("none"),
            P::Width => self.style.width = self.length(tokens)?,
            P::Height => self.style.height = self.length(tokens)?,
            P::MinWidth => self.style.least.0 = self.length(tokens)?,
            P::MinHeight => self.style.least.1 = self.length(tokens)?,
            P::MaxWidth | P::MaxHeight => {
                let length = if first.is_word("none") {
                    Length::Auto
                } else {
                    self.length(tokens)?
                };
                if property == P::MaxWidth {
                    self.style.most.0 = length;
                } else {
                    self.style.most.1 = length;
                }
            }
            P::Margin => self.style.margin = four(&self.lengths(tokens)?)?,
            P::MarginTop => self.style.margin[0] = self.length(tokens)?,
            P::MarginRight => self.style.margin[1] = self.length(tokens)?,
            P::MarginBottom => self.style.margin[2] = self.length(tokens)?,
            P::MarginLeft => self.style.margin[3] = self.length(tokens)?,
            P::MarginBlock => {
                let both = self.pair(tokens)?;
                (self.style.margin[0], self.style.margin[2]) = both;
            }
            P::MarginInline => {
                let both = self.pair(tokens)?;
                (self.style.margin[3], self.style.margin[1]) = self.sided(both);
            }
            P::Padding => self.style.padding = four(&self.lengths(tokens)?)?,
            P::PaddingTop => self.style.padding[0] = self.length(tokens)?,
            P::PaddingRight => self.style.padding[1] = self.length(tokens)?,
            P::PaddingBottom => self.style.padding[2] = self.length(tokens)?,
            P::PaddingLeft => self.style.padding[3] = self.length(tokens)?,
            P::PaddingBlock => {
                let both = self.pair(tokens)?;
                (self.style.padding[0], self.style.padding[2]) = both;
            }
            P::PaddingInline => {
                let both = self.pair(tokens)?;
                (self.style.padding[3], self.style.padding[1]) = self.sided(both);
            }
            P::Inset => self.style.inset = four(&self.lengths(tokens)?)?,
            P::Top => self.style.inset[0] = self.length(tokens)?,
            P::Right => self.style.inset[1] = self.length(tokens)?,
            P::Bottom => self.style.inset[2] = self.length(tokens)?,
            P::Left => self.style.inset[3] = self.length(tokens)?,
            P::InsetBlock => {
                let both = self.pair(tokens)?;
                (self.style.inset[0], self.style.inset[2]) = both;
            }
            P::InsetInline => {
                let both = self.pair(tokens)?;
                (self.style.inset[3], self.style.inset[1]) = self.sided(both);
            }
            P::Gap => {
                let (rows, columns) = self.gaps(tokens)?;
                self.style.gap = (rows, columns);
            }
            P::RowGap => self.style.gap.0 = self.gaps(tokens)?.0,
            P::ColumnGap => self.style.gap.1 = self.gaps(tokens)?.0,
            P::Flex => self.flex(tokens)?,
            P::FlexGrow => self.style.grow = number_of(first)?.max(0.0),
            P::FlexShrink => self.style.shrink = number_of(first)?.max(0.0),
            P::FlexBasis => {
                self.style.basis = if first.is_word("content") {
                    Length::Most
                } else {
                    self.length(tokens)?
                };
            }
            P::Order => self.style.order = number_of(first)? as i32,
            P::ZIndex => {
                self.style.z = if first.is_word("auto") {
                    None
                } else {
                    Some(number_of(first)? as i32)
                };
            }
            P::Opacity => {
                let opacity = match first {
                    Token::Percent(percent) => percent / 100.0,
                    _ => number_of(first)?,
                };
                self.style.opacity = opacity.clamp(0.0, 1.0);
            }
            P::AlignContent => self.style.align_content = alignment(tokens)?,
            P::AlignItems => self.style.align_items = alignment(tokens)?,
            P::AlignSelf => self.style.align_self = alignment(tokens)?,
            P::JustifyContent => self.style.justify_content = alignment(tokens)?,
            P::JustifyItems => self.style.justify_items = alignment(tokens)?,
            P::JustifySelf => self.style.justify_self = alignment(tokens)?,
            P::PlaceContent => {
                let (across, along) = alignments(tokens)?;
                (self.style.align_content, self.style.justify_content) = (across, along);
            }
            P::PlaceItems => {
                let (across, along) = alignments(tokens)?;
                (self.style.align_items, self.style.justify_items) = (across, along);
            }
            P::PlaceSelf => {
                let (across, along) = alignments(tokens)?;
                (self.style.align_self, self.style.justify_self) = (across, along);
            }
            P::VerticalAlign => {
                self.style.vertical_align = match word(tokens).as_deref() {
                    Some("baseline") => VerticalAlign::Baseline,
                    Some("top" | "text-top") => VerticalAlign::Top,
                    Some("middle") => VerticalAlign::Middle,
                    Some("bottom" | "text-bottom") => VerticalAlign::Bottom,
                    Some("sub") => VerticalAlign::Raised(Length::pixels(self.measure.em * -0.2)),
                    Some("super") => VerticalAlign::Raised(Length::pixels(self.measure.em * 0.35)),
                    _ => match self.length(tokens)? {
                        Length::Sum(pixels, percent) => VerticalAlign::Raised(Length::pixels(
                            pixels + percent * self.style.text.line_exact() / 100.0,
                        )),
                        _ => return None,
                    },
                };
            }
            P::AspectRatio => {
                let numbers: Vec<f32> = tokens.iter().filter_map(number_of).collect();
                self.style.aspect = match numbers[..] {
                    [width] if width > 0.0 => Some(width),
                    [width, height, ..] if width > 0.0 && height > 0.0 => Some(width / height),
                    _ => None,
                };
            }
            P::ObjectPosition => {
                self.style.fit_place = backs::position(self, tokens)?;
            }
            P::Transform => self.transform(tokens),
            P::TransformOrigin => self.style.origin = backs::position(self, tokens)?,
            P::Translate => {
                let mut lengths = self.lengths(tokens).unwrap_or_default().into_iter();
                let (x, y) = (lengths.next(), lengths.next());
                self.style.moved = (x.unwrap_or(ZERO), y.unwrap_or(ZERO));
            }
            P::Scale => {
                let across = number_of(first).unwrap_or(1.0);
                let down = tokens.get(1).and_then(number_of).unwrap_or(across);
                self.style.scale = (across.abs(), down.abs());
                self.style.is_gone = across == 0.0 || down == 0.0;
            }
            P::Rotate => {
                if let Token::Size(degrees, Unit::Deg) = first {
                    self.style.turn = *degrees;
                }
            }
            P::Clip | P::ClipPath => {
                // These hide text that is only for reading aloud.
                self.style.is_gone = match first {
                    Token::Function(name, content) if &**name == "rect" => {
                        let mut sizes = content.iter().filter(|token| !token.is_mark(','));
                        sizes.all(|size| self.measure.size(size).is_some_and(|size| size <= 1.0))
                    }
                    Token::Function(name, content) if &**name == "inset" => {
                        matches!(content.first(), Some(Token::Percent(percent)) if *percent >= 50.0)
                    }
                    Token::Function(name, content) if &**name == "circle" => {
                        matches!(
                            content.first(),
                            Some(Token::Number(0.0) | Token::Percent(0.0))
                        )
                    }
                    _ => false,
                };
            }
            P::Fill | P::Stroke => {
                let paint = match first {
                    Token::Word(word) if &**word == "none" => None,
                    // A drawing can fill things with a part of itself.
                    Token::Url(_) => tokens.get(1).and_then(|token| self.paint(token)),
                    _ => Some(self.paint(first)?),
                };
                if property == P::Fill {
                    self.style.text.fill = paint;
                } else {
                    self.style.text.stroke = paint;
                }
            }
            P::StrokeWidth => {
                self.style.text.stroke_width = match first {
                    Token::Number(number) => *number,
                    _ => self.measure.size(first)?,
                };
            }
            P::BorderSpacing => {
                let across = self.measure.size(first)?;
                let down = tokens.get(1).and_then(|token| self.measure.size(token));
                self.style.text.border_spacing = (across, down.unwrap_or(across));
            }
            P::Columns | P::ColumnCount | P::ColumnWidth => {
                let (mut count, mut width) = self.style.columns.unwrap_or((0, 0.0));
                for token in tokens {
                    if let Some(number) = number_of(token) {
                        count = number as i32;
                    } else if let Some(size) = self.measure.size(token) {
                        width = size;
                    } else if token.is_word("auto") {
                        match property {
                            P::ColumnCount => count = 0,
                            P::ColumnWidth => width = 0.0,
                            _ => {}
                        }
                    }
                }
                self.style.columns = (count > 0 || width > 0.0).then_some((count, width));
            }
            P::LineClamp => {
                let lines = number_of(first).map(|lines| (lines as i32).max(1));
                self.style.most_lines = lines;
            }
            P::Content => self.style.content = self.content(tokens),
            P::ColorScheme => {}
            P::Animation => {
                let mut name = 0;
                let mut stays = false;
                for token in tokens {
                    let Token::Word(word) = token else {
                        continue;
                    };
                    match word.to_ascii_lowercase().as_str() {
                        "forwards" | "both" => stays = true,
                        "none" | "ease" | "linear" | "ease-in" | "ease-out" | "ease-in-out"
                        | "infinite" | "alternate" | "normal" | "reverse" | "backwards"
                        | "running" | "paused" | "alternate-reverse" | "step-end"
                        | "step-start" => {}
                        _ => name = atom(word),
                    }
                }
                self.style.animation = (name, stays);
            }
            P::AnimationName => {
                self.style.animation.0 = match first {
                    Token::Word(word) if &**word != "none" => atom(word),
                    Token::Text(text) => atom(text),
                    _ => 0,
                };
            }
            _ => self.apply_word(property, &word(tokens)?, tokens)?,
        }
        Some(())
    }

    /// Everything that is one of a few words.
    fn apply_word(&mut self, property: Property, word: &str, tokens: &[Token]) -> Option<()> {
        use Property as P;
        match property {
            P::Display => self.style.display = display(word, tokens)?,
            P::Position => {
                self.style.position = match word {
                    "static" => Position::Static,
                    "relative" => Position::Relative,
                    "absolute" => Position::Absolute,
                    "fixed" => Position::Fixed,
                    "sticky" | "-webkit-sticky" => Position::Sticky,
                    _ => return None,
                };
            }
            P::Float | P::Clear => {
                let side = match word {
                    "none" => Side::None,
                    "inline-start" => self.sided((Side::Left, Side::Right)).0,
                    "inline-end" => self.sided((Side::Left, Side::Right)).1,
                    "left" => Side::Left,
                    "right" => Side::Right,
                    "both" => Side::Both,
                    _ => return None,
                };
                if property == P::Float {
                    self.style.float = side;
                } else {
                    self.style.clear = side;
                }
            }
            P::BoxSizing => self.style.is_border_box = word == "border-box",
            P::Overflow | P::OverflowX | P::OverflowY => {
                let one = |token: &Token| {
                    Some(match token {
                        Token::Word(word) => match word.to_ascii_lowercase().as_str() {
                            "visible" => Overflow::Visible,
                            "hidden" | "clip" => Overflow::Hidden,
                            "auto" | "scroll" | "overlay" => Overflow::Scroll,
                            _ => return None,
                        },
                        _ => return None,
                    })
                };
                let first = one(&tokens[0])?;
                let second = tokens.get(1).and_then(one).unwrap_or(first);
                match property {
                    P::Overflow => self.style.overflow = (first, second),
                    P::OverflowX => self.style.overflow.0 = first,
                    _ => self.style.overflow.1 = first,
                }
            }
            P::FlexDirection | P::FlexWrap | P::FlexFlow => {
                for token in tokens {
                    let Token::Word(word) = token else {
                        return None;
                    };
                    let style = &mut *self.style;
                    match word.to_ascii_lowercase().as_str() {
                        "row" => (style.flex_column, style.flex_reverse) = (false, false),
                        "row-reverse" => (style.flex_column, style.flex_reverse) = (false, true),
                        "column" => (style.flex_column, style.flex_reverse) = (true, false),
                        "column-reverse" => (style.flex_column, style.flex_reverse) = (true, true),
                        "nowrap" => style.flex_wrap = false,
                        "wrap" => (style.flex_wrap, style.wrap_reverse) = (true, false),
                        "wrap-reverse" => (style.flex_wrap, style.wrap_reverse) = (true, true),
                        _ => return None,
                    }
                }
            }
            P::ObjectFit => {
                self.style.fit = match word {
                    "fill" => Fit::Fill,
                    "contain" | "scale-down" => Fit::Contain,
                    "cover" => Fit::Cover,
                    "none" => Fit::None,
                    _ => return None,
                };
            }
            P::Visibility => self.style.text.is_visible = word == "visible",
            P::PointerEvents => self.style.text.takes_clicks = word != "none",
            // This is up to what is around it.
            P::UserSelect if word == "auto" => {}
            P::UserSelect => self.style.text.can_mark = word != "none",
            P::BorderCollapse => self.style.text.joins_borders = word == "collapse",
            P::TextOverflow => self.style.has_dots = word == "ellipsis",
            P::Appearance => self.style.has_own_look = word != "none",
            P::TableLayout => self.style.is_fixed_table = word == "fixed",
            P::AnimationFill => {
                self.style.animation.1 = word == "forwards" || word == "both";
            }
            _ => return None,
        }
        Some(())
    }

    fn pair(&self, tokens: &[Token]) -> Option<(Length, Length)> {
        let lengths = self.lengths(tokens)?;
        let first = lengths.first()?.clone();
        Some((first.clone(), lengths.get(1).cloned().unwrap_or(first)))
    }

    fn gaps(&self, tokens: &[Token]) -> Option<(Length, Length)> {
        if tokens.first()?.is_word("normal") {
            return Some((ZERO, ZERO));
        }
        self.pair(tokens)
    }

    fn flex(&mut self, tokens: &[Token]) -> Option<()> {
        let style = &mut *self.style;
        match word(tokens).as_deref() {
            Some("none") => {
                (style.grow, style.shrink, style.basis) = (0.0, 0.0, Length::Auto);
                return Some(());
            }
            Some("auto") if tokens.len() == 1 => {
                (style.grow, style.shrink, style.basis) = (1.0, 1.0, Length::Auto);
                return Some(());
            }
            _ => {}
        }
        let mut numbers = Vec::new();
        let mut basis = None;
        for (place, token) in tokens.iter().enumerate() {
            match number_of(token) {
                // The third number is a length of zero.
                Some(number) if numbers.len() < 2 && (place < 2 || basis.is_some()) => {
                    numbers.push(number);
                }
                _ if token.is_word("content") => basis = Some(Length::Most),
                _ => basis = Some(self.measure.length(token)?),
            }
        }
        // Without a size, everything gets a share of the whole room.
        self.style.basis = basis.unwrap_or(Length::Sum(0.0, 0.0));
        self.style.grow = numbers.first().copied().unwrap_or(1.0);
        self.style.shrink = numbers.get(1).copied().unwrap_or(1.0);
        Some(())
    }

    fn transform(&mut self, tokens: &[Token]) {
        let (mut x, mut y) = (ZERO, ZERO);
        let (mut scale, mut turn) = ((1.0, 1.0), 0.0);
        let mut is_gone = false;
        for token in tokens {
            let Token::Function(name, content) = token else {
                continue;
            };
            let parts: Vec<&Token> = content.iter().filter(|token| !token.is_mark(',')).collect();
            let length = |place: usize| {
                let token = parts.get(place)?;
                self.measure.length(token)
            };
            let number = |place: usize| {
                let token = parts.get(place)?;
                match token {
                    Token::Percent(percent) => Some(percent / 100.0),
                    _ => number_of(token),
                }
            };
            match &**name {
                "translate" | "translate3d" => {
                    x = length(0).unwrap_or(x);
                    y = length(1).unwrap_or(y);
                }
                "translatex" => x = length(0).unwrap_or(x),
                "translatey" => y = length(0).unwrap_or(y),
                "scale" | "scale3d" | "scalex" | "scaley" => {
                    let first = number(0).unwrap_or(1.0);
                    let (across, down) = match &**name {
                        "scalex" => (first, 1.0),
                        "scaley" => (1.0, first),
                        _ => (first, number(1).unwrap_or(first)),
                    };
                    is_gone |= across == 0.0 || down == 0.0;
                    scale = (scale.0 * across.abs(), scale.1 * down.abs());
                }
                "rotate" | "rotatez" => {
                    if let Some(Token::Size(degrees, Unit::Deg)) = parts.first() {
                        turn = *degrees;
                    }
                }
                "rotatex" | "rotatey" => {
                    // From behind, or from the side.
                    if let Some(Token::Size(degrees, Unit::Deg)) = parts.first() {
                        is_gone |= degrees.abs() == 90.0;
                    }
                }
                "matrix" => {
                    let get = |place| number(place).unwrap_or(0.0);
                    x = Length::pixels(get(4));
                    y = Length::pixels(get(5));
                    scale = if get(1) == 0.0 && get(2) == 0.0 {
                        (get(0).abs(), get(3).abs())
                    } else {
                        (1.0, 1.0)
                    };
                    is_gone |= get(0) == 0.0 && get(1) == 0.0;
                }
                _ => {}
            }
        }
        let style = &mut *self.style;
        (style.moved, style.scale, style.turn) = ((x, y), scale, turn);
        style.is_gone = is_gone;
    }

    fn content(&self, tokens: &[Token]) -> Option<Vec<Generated>> {
        let mut result = Vec::new();
        for token in tokens {
            result.push(match token {
                Token::Text(text) => Generated::Text(text.clone()),
                Token::Url(address) => Generated::Image(Image::Address(address.clone())),
                Token::Function(name, content) => match (&**name, content.first()) {
                    ("attr", Some(Token::Word(name))) => {
                        Generated::Attribute(crate::pages::tree::small_atom(name))
                    }
                    ("counter" | "counters", Some(Token::Word(name))) => {
                        Generated::Counter(atom(name))
                    }
                    _ => continue,
                },
                Token::Word(word) => match word.to_ascii_lowercase().as_str() {
                    "none" | "normal" => return None,
                    "open-quote" => Generated::Text("“".into()),
                    "close-quote" => Generated::Text("”".into()),
                    _ => continue,
                },
                // What comes after this is only for reading aloud.
                Token::Mark('/') => break,
                _ => continue,
            });
        }
        Some(result)
    }

    fn apply_border(&mut self, property: Property, tokens: &[Token]) -> Option<()> {
        use Property as P;
        const ALL: &[usize] = &[0, 1, 2, 3];
        let radius = |place: usize, this: &mut Self| {
            this.style.radius[place] = this.length(tokens)?;
            Some(())
        };
        // The sides, and which part of the line.
        let (sides, part) = match property {
            P::BorderRadius => {
                // What comes after a "/" is only for round corners that are flat.
                let first = tokens.split(|token| token.is_mark('/')).next()?;
                self.style.radius = four(&self.lengths(first)?)?;
                return Some(());
            }
            P::BorderTopLeftRadius => return radius(0, self),
            P::BorderTopRightRadius => return radius(1, self),
            P::BorderBottomRightRadius => return radius(2, self),
            P::BorderBottomLeftRadius => return radius(3, self),
            P::Border => (ALL, 'a'),
            P::BorderBlock => (&[0, 2][..], 'a'),
            P::BorderInline => (&[1, 3][..], 'a'),
            P::BorderTop => (&[0][..], 'a'),
            P::BorderRight => (&[1][..], 'a'),
            P::BorderBottom => (&[2][..], 'a'),
            P::BorderLeft => (&[3][..], 'a'),
            P::BorderWidth => (ALL, 'w'),
            P::BorderTopWidth => (&[0][..], 'w'),
            P::BorderRightWidth => (&[1][..], 'w'),
            P::BorderBottomWidth => (&[2][..], 'w'),
            P::BorderLeftWidth => (&[3][..], 'w'),
            P::BorderStyle => (ALL, 's'),
            P::BorderTopStyle => (&[0][..], 's'),
            P::BorderRightStyle => (&[1][..], 's'),
            P::BorderBottomStyle => (&[2][..], 's'),
            P::BorderLeftStyle => (&[3][..], 's'),
            P::BorderColor => (ALL, 'c'),
            P::BorderTopColor => (&[0][..], 'c'),
            P::BorderRightColor => (&[1][..], 'c'),
            P::BorderBottomColor => (&[2][..], 'c'),
            P::BorderLeftColor => (&[3][..], 'c'),
            _ => return None,
        };
        let width = |token: &Token| match token {
            Token::Word(word) => match &**word {
                "thin" => Some(1.0),
                "medium" => Some(3.0),
                "thick" => Some(5.0),
                _ => None,
            },
            _ => self.measure.size(token),
        };
        let style = |token: &Token| match token {
            Token::Word(word) => line_style(&word.to_ascii_lowercase()),
            _ => None,
        };
        if part == 'a' {
            let mut border = Border {
                width: 3.0,
                style: LineStyle::None,
                paint: Paint::Text,
            };
            for token in tokens {
                if let Some(width) = width(token) {
                    border.width = width;
                } else if let Some(style) = style(token) {
                    border.style = style;
                } else {
                    border.paint = self.paint(token)?;
                }
            }
            for &side in sides {
                self.style.border[side] = border;
            }
            return Some(());
        }
        // One value for one side, or up to four for all of them.
        let place = |side: usize| if sides.len() == 4 { side } else { 0 };
        match part {
            'w' => {
                let all: Option<Vec<f32>> = tokens.iter().map(width).collect();
                let all = four(&all?)?;
                for &side in sides {
                    self.style.border[side].width = all[place(side)];
                }
            }
            's' => {
                let all: Option<Vec<LineStyle>> = tokens.iter().map(style).collect();
                let all = four(&all?)?;
                for &side in sides {
                    self.style.border[side].style = all[place(side)];
                }
            }
            _ => {
                let all: Option<Vec<Paint>> =
                    tokens.iter().map(|token| self.paint(token)).collect();
                let all = four(&all?)?;
                for &side in sides {
                    self.style.border[side].paint = all[place(side)];
                }
            }
        }
        Some(())
    }
}
