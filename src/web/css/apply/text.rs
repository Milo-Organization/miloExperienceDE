//! What properties do with text.

use super::{Applier, word};
use crate::css::math;
use crate::css::names::Property;
use crate::css::style::{LineHeight, Lines, Mark, TextAlign, Transform, WhiteSpace};
use crate::css::token::Token;
use crate::css::values::{Length, number_of};

impl Applier<'_> {
    pub(super) fn apply_text(&mut self, property: Property, tokens: &[Token]) -> Option<()> {
        use Property as P;
        let first = tokens.first()?;
        let lower = word(tokens);
        let lower = lower.as_deref();
        match property {
            P::Font => self.font(tokens)?,
            P::FontFamily => self.family(tokens),
            P::FontSize => {
                self.style.text.size = self.font_size(first)?;
            }
            P::FontStyle => self.style.text.is_slanted = lower? != "normal",
            P::FontWeight => {
                self.style.text.weight = self.weight(first)?;
            }
            P::LineHeight => self.style.text.line_height = self.line_height(first)?,
            P::LetterSpacing => {
                self.style.text.spacing = match lower {
                    Some("normal") => 0.0,
                    _ => self.measure.size(first)?,
                };
            }
            P::TextAlign => {
                self.style.text.align = match lower? {
                    "center" => TextAlign::Center,
                    "-webkit-center" | "-moz-center" => TextAlign::Everything,
                    "end" => TextAlign::End,
                    "left" | "-webkit-left" => TextAlign::Left,
                    "right" | "-webkit-right" => TextAlign::Right,
                    _ => TextAlign::Start,
                };
            }
            P::Direction => self.style.text.is_right_to_left = lower? == "rtl",
            P::TextIndent => self.style.text.indent = self.length(tokens)?,
            P::TextTransform => {
                self.style.text.transform = match lower? {
                    "uppercase" => Transform::Upper,
                    "lowercase" => Transform::Lower,
                    "capitalize" => Transform::Words,
                    _ => Transform::None,
                };
            }
            P::TextDecoration | P::TextDecorationLine => {
                let mut lines = Lines::default();
                for token in tokens {
                    if token.is_word("underline") {
                        lines.under = true;
                    } else if token.is_word("overline") {
                        lines.over = true;
                    } else if token.is_word("line-through") {
                        lines.through = true;
                    } else if let Some(paint) = self.paint(token) {
                        lines.paint = Some(paint.color(self.style.text.color));
                    }
                }
                self.style.text.lines = lines;
            }
            P::TextDecorationColor => self.style.text.lines.paint = Some(self.color(first)?),
            P::TextWrap => self.style.text.white_space.wraps = lower? != "nowrap",
            P::WhiteSpace => {
                let (joins, keeps_lines, wraps) = match lower? {
                    "normal" => (true, false, true),
                    "nowrap" => (true, false, false),
                    "pre" => (false, true, false),
                    "pre-wrap" | "break-spaces" => (false, true, true),
                    "pre-line" => (true, true, true),
                    _ => return None,
                };
                self.style.text.white_space = WhiteSpace {
                    joins,
                    keeps_lines,
                    wraps,
                };
            }
            P::WordBreak | P::OverflowWrap => {
                self.style.text.breaks_words =
                    matches!(lower?, "break-all" | "break-word" | "anywhere");
            }
            P::ListStyle => {
                for token in tokens {
                    self.list_mark(token);
                }
            }
            P::ListStylePosition | P::ListStyleType => self.list_mark(first),
            _ => return None,
        }
        Some(())
    }

    pub(super) fn list_mark(&mut self, token: &Token) {
        let text = &mut self.style.text;
        let Token::Word(word) = token else {
            // Some lists have a text of their own, and most of those are empty.
            if let Token::Text(_) = token {
                text.mark = Mark::None;
            }
            return;
        };
        match word.to_ascii_lowercase().as_str() {
            "none" => text.mark = Mark::None,
            "inside" => text.mark_inside = true,
            "outside" => text.mark_inside = false,
            "disc" => text.mark = Mark::Disc,
            "circle" => text.mark = Mark::Circle,
            "square" => text.mark = Mark::Square,
            "lower-alpha" | "lower-latin" => text.mark = Mark::Letters,
            "upper-alpha" | "upper-latin" => text.mark = Mark::BigLetters,
            "lower-roman" => text.mark = Mark::Roman,
            "upper-roman" => text.mark = Mark::BigRoman,
            _ => text.mark = Mark::Numbers,
        }
    }

    pub(super) fn font_size(&self, token: &Token) -> Option<f32> {
        let around = self.around.text.size;
        let size = match token {
            Token::Percent(percent) => around * percent / 100.0,
            Token::Word(word) => match word.to_ascii_lowercase().as_str() {
                "xx-small" => 9.0,
                "x-small" => 10.0,
                "small" => 13.0,
                "medium" => 16.0,
                "large" => 18.0,
                "x-large" => 24.0,
                "xx-large" => 32.0,
                "xxx-large" => 48.0,
                "larger" => around * 1.2,
                "smaller" => around / 1.2,
                _ => return None,
            },
            _ => match self.measure.length(token)? {
                Length::Sum(pixels, percent) => pixels + around * percent / 100.0,
                length => length.get(Some(math::round(around)))? as f32,
            },
        };
        (size >= 0.0).then_some(size.min(400.0))
    }

    pub(super) fn weight(&self, token: &Token) -> Option<u16> {
        Some(match token {
            Token::Word(word) => match word.to_ascii_lowercase().as_str() {
                "normal" => 400,
                "bold" => 700,
                "bolder" => (self.around.text.weight + 300).min(900),
                "lighter" => self.around.text.weight.saturating_sub(300).max(100),
                _ => return None,
            },
            _ => number_of(token)?.clamp(1.0, 1000.0) as u16,
        })
    }

    pub(super) fn line_height(&self, token: &Token) -> Option<LineHeight> {
        Some(match token {
            Token::Word(word) if &**word == "normal" => LineHeight::Normal,
            Token::Percent(percent) => LineHeight::Pixels(percent / 100.0 * self.style.text.size),
            _ => match number_of(token) {
                Some(number) => LineHeight::Times(number),
                None => LineHeight::Pixels(self.measure.size(token)?),
            },
        })
    }

    pub(super) fn family(&mut self, tokens: &[Token]) {
        let mut names = tokens.split(|token| token.is_mark(','));
        let mut name = alloc::string::String::new();
        for token in names.next().unwrap_or_default() {
            if let Token::Word(word) | Token::Text(word) = token {
                name.push_str(&word.to_ascii_lowercase());
                name.push(' ');
            }
        }
        const MONO: [&str; 7] = [
            "mono",
            "consol",
            "courier",
            "menlo",
            "code",
            "terminal",
            "typewriter",
        ];
        const ICONS: [&str; 6] = [
            "icon",
            "awesome",
            "material symbols",
            "glyph",
            "codicon",
            "dashicons",
        ];
        let text = &mut self.style.text;
        text.is_mono = MONO.iter().any(|part| name.contains(part));
        text.is_icons = ICONS.iter().any(|part| name.contains(part));
    }

    /// Reads "italic bold 12px/1.5 Arial".
    pub(super) fn font(&mut self, tokens: &[Token]) -> Option<()> {
        let is_size = |token: &Token| {
            matches!(
                token,
                Token::Size(..) | Token::Percent(_) | Token::Function(..)
            ) || self.font_size(token).is_some()
        };
        let place = tokens.iter().position(is_size)?;
        let size = self.font_size(&tokens[place])?;
        let text = &mut self.style.text;
        (text.is_slanted, text.weight, text.line_height) = (false, 400, LineHeight::Normal);
        text.size = size;
        for token in &tokens[..place] {
            if token.is_word("italic") || token.is_word("oblique") {
                self.style.text.is_slanted = true;
            } else if let Some(weight) = self.weight(token) {
                self.style.text.weight = weight;
            }
        }
        let mut rest = &tokens[place + 1..];
        if let [Token::Mark('/'), height, after @ ..] = rest {
            self.style.text.line_height = self.line_height(height)?;
            rest = after;
        }
        self.family(rest);
        Some(())
    }
}
