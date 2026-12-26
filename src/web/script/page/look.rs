//! How elements look in the end, written the way that scripts expect it.

use super::Tool;
use crate::css::color::{Color, Paint};
use crate::css::style::{
    Align, Display, LineHeight, LineStyle, Mark, Overflow, Position, Side, Style, TextAlign,
    Transform, VerticalAlign,
};
use crate::css::token::Token;
use crate::css::values::Length;
use crate::pages::tree::{Id, atom};
use crate::script::run::Engine;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;

pub(super) const TOOLS: &[Tool] = &[];

fn color(color: Color) -> String {
    let [alpha, red, green, blue] = color.0.to_be_bytes();
    match alpha {
        255 => format!("rgb({red}, {green}, {blue})"),
        0 if color.0 == 0 => "rgba(0, 0, 0, 0)".into(),
        // Two digits are what is left of most shares.
        _ => {
            let share = (u32::from(alpha) * 1000 + 127) / 255;
            let text = format!("{:03}", share);
            let text = text.trim_end_matches('0');
            format!("rgba({red}, {green}, {blue}, 0.{text})")
        }
    }
}

fn paint(paint: Paint, style: &Style) -> String {
    color(paint.color(style.text.color))
}

fn pixels(number: f32) -> String {
    format!("{}px", number_text(number))
}

fn number_text(number: f32) -> String {
    // Three digits after the point are more than anyone sees.
    let whole = crate::css::math::round(number * 1000.0);
    let (sign, whole) = (if whole < 0 { "-" } else { "" }, whole.unsigned_abs());
    let rest = format!("{:03}", whole % 1000);
    let rest = rest.trim_end_matches('0');
    let point = if rest.is_empty() { "" } else { "." };
    format!("{sign}{}{point}{rest}", whole / 1000)
}

fn length(value: &Length, usual: &str) -> String {
    match value {
        Length::Auto => usual.into(),
        Length::Sum(size, 0.0) => pixels(*size),
        Length::Sum(0.0, percent) => format!("{}%", number_text(*percent)),
        Length::Sum(size, percent) => {
            format!("calc({}% + {})", number_text(*percent), pixels(*size))
        }
        Length::Least => "min-content".into(),
        Length::Most => "max-content".into(),
        Length::Fit => "fit-content".into(),
        value => pixels(value.or_zero(0) as f32),
    }
}

fn align(value: Align) -> &'static str {
    match value {
        Align::Normal => "normal",
        Align::Start => "flex-start",
        Align::End => "flex-end",
        Align::Center => "center",
        Align::Stretch => "stretch",
        Align::Baseline => "baseline",
        Align::SpaceBetween => "space-between",
        Align::SpaceAround => "space-around",
        Align::SpaceEvenly => "space-evenly",
    }
}

fn display(value: Display) -> &'static str {
    match value {
        Display::None => "none",
        Display::Contents => "contents",
        Display::Inline => "inline",
        Display::InlineBlock => "inline-block",
        Display::Block => "block",
        Display::FlowRoot => "flow-root",
        Display::Flex => "flex",
        Display::InlineFlex => "inline-flex",
        Display::Grid => "grid",
        Display::InlineGrid => "inline-grid",
        Display::Table => "table",
        Display::InlineTable => "inline-table",
        Display::Rows => "table-row-group",
        Display::Row => "table-row",
        Display::Cell => "table-cell",
        Display::Caption => "table-caption",
        Display::Columns => "table-column",
        Display::ListItem => "list-item",
    }
}

fn overflow(value: Overflow) -> &'static str {
    match value {
        Overflow::Visible => "visible",
        Overflow::Hidden => "hidden",
        Overflow::Scroll => "auto",
    }
}

fn line_style(value: LineStyle) -> &'static str {
    match value {
        LineStyle::None => "none",
        LineStyle::Solid => "solid",
        LineStyle::Dashed => "dashed",
        LineStyle::Dotted => "dotted",
        LineStyle::Double => "double",
    }
}

fn four(parts: [String; 4]) -> String {
    let [top, right, bottom, left] = &parts;
    if left != right {
        parts.join(" ")
    } else if top != bottom {
        format!("{top} {right} {bottom}")
    } else if top != right {
        format!("{top} {right}")
    } else {
        top.clone()
    }
}

/// Writes tokens again, as a sheet has them.
fn tokens(list: &[Token]) -> String {
    let mut text = String::new();
    for token in list {
        let one = match token {
            Token::Word(word) => word.to_string(),
            Token::Text(content) => format!("\"{content}\""),
            Token::Hash(hash) => format!("#{hash}"),
            Token::Number(number) => number_text(*number),
            Token::Percent(number) => format!("{}%", number_text(*number)),
            Token::Size(number, unit) => format!("{}{}", number_text(*number), unit.text()),
            Token::Url(address) => format!("url(\"{address}\")"),
            Token::Function(name, content) => format!("{name}({})", tokens(content)),
            Token::Block(open, content) => {
                let close = if *open == '[' { ']' } else { ')' };
                format!("{open}{}{close}", tokens(content))
            }
            Token::Mark(mark) => mark.to_string(),
        };
        let is_mark = matches!(token, Token::Mark(','));
        if !text.is_empty() && !is_mark {
            text.push(' ');
        }
        text.push_str(&one);
    }
    text
}

/// The value of one property.
fn write(style: &Style, name: &str) -> Option<String> {
    let text = &style.text;
    let word = |word: &str| Some(String::from(word));
    let side = |name: &str| {
        ["top", "right", "bottom", "left"]
            .iter()
            .position(|s| name == *s)
    };
    if let Some(at) = side(name) {
        return Some(length(&style.inset[at], "auto"));
    }
    if let Some((whole, last)) = name.rsplit_once('-')
        && let Some(at) = side(last)
    {
        match whole {
            "margin" => return Some(length(&style.margin[at], "auto")),
            "padding" => return Some(length(&style.padding[at], "0px")),
            _ => {}
        }
    }
    if let Some(rest) = name.strip_prefix("border-") {
        if let Some((at, what)) = rest.split_once('-')
            && let Some(at) = side(at)
        {
            let border = &style.border[at];
            match what {
                "width" => return Some(pixels(border.size() as f32)),
                "style" => return word(line_style(border.style)),
                "color" => return Some(paint(border.paint, style)),
                _ => {}
            }
        }
        let corners = ["top-left", "top-right", "bottom-right", "bottom-left"];
        let corner = corners
            .iter()
            .position(|corner| rest.strip_suffix("-radius") == Some(corner));
        if let Some(corner) = corner {
            return Some(length(&style.radius[corner], "0px"));
        }
    }
    Some(match name {
        "display" => display(style.display).into(),
        "position" => match style.position {
            Position::Static => "static",
            Position::Relative => "relative",
            Position::Absolute => "absolute",
            Position::Fixed => "fixed",
            Position::Sticky => "sticky",
        }
        .into(),
        "float" => match style.float {
            Side::Left => "left",
            Side::Right => "right",
            _ => "none",
        }
        .into(),
        "color" => color(text.color),
        "background-color" => paint(style.back_color, style),
        "background-image" if style.backs.is_empty() => "none".into(),
        "opacity" => number_text(style.opacity),
        "visibility" => (if text.is_visible { "visible" } else { "hidden" }).into(),
        "pointer-events" => (if text.takes_clicks { "auto" } else { "none" }).into(),
        "user-select" => (if text.can_mark { "auto" } else { "none" }).into(),
        "overflow" if style.overflow.0 == style.overflow.1 => overflow(style.overflow.0).into(),
        "overflow" => format!(
            "{} {}",
            overflow(style.overflow.0),
            overflow(style.overflow.1)
        ),
        "overflow-x" => overflow(style.overflow.0).into(),
        "overflow-y" => overflow(style.overflow.1).into(),
        "z-index" => style.z.map_or("auto".into(), |z| z.to_string()),
        "width" => length(&style.width, "auto"),
        "height" => length(&style.height, "auto"),
        "min-width" => length(&style.least.0, "auto"),
        "min-height" => length(&style.least.1, "auto"),
        "max-width" => length(&style.most.0, "none"),
        "max-height" => length(&style.most.1, "none"),
        "margin" => four([0, 1, 2, 3].map(|at| length(&style.margin[at], "auto"))),
        "padding" => four([0, 1, 2, 3].map(|at| length(&style.padding[at], "0px"))),
        "border-width" => four([0, 1, 2, 3].map(|at| pixels(style.border[at].size() as f32))),
        "border-style" => four([0, 1, 2, 3].map(|at| line_style(style.border[at].style).into())),
        "border-color" => four([0, 1, 2, 3].map(|at| paint(style.border[at].paint, style))),
        "border-radius" => four([0, 1, 2, 3].map(|at| length(&style.radius[at], "0px"))),
        "box-sizing" => (if style.is_border_box {
            "border-box"
        } else {
            "content-box"
        })
        .into(),
        "font-size" => pixels(text.size),
        "font-weight" => text.weight.to_string(),
        "font-style" => (if text.is_slanted { "italic" } else { "normal" }).into(),
        "font-family" => (if text.is_mono {
            "monospace"
        } else {
            "sans-serif"
        })
        .into(),
        "line-height" => match text.line_height {
            LineHeight::Normal => "normal".into(),
            LineHeight::Times(times) => pixels(times * text.size),
            LineHeight::Pixels(size) => pixels(size),
        },
        "letter-spacing" if text.spacing == 0.0 => "normal".into(),
        "letter-spacing" => pixels(text.spacing),
        "direction" => (if text.is_right_to_left { "rtl" } else { "ltr" }).into(),
        "text-align" => match text.align {
            TextAlign::Start => "start",
            TextAlign::End => "end",
            TextAlign::Left => "left",
            TextAlign::Right => "right",
            _ => "center",
        }
        .into(),
        "text-transform" => match text.transform {
            Transform::None => "none",
            Transform::Upper => "uppercase",
            Transform::Lower => "lowercase",
            Transform::Words => "capitalize",
        }
        .into(),
        "text-decoration" | "text-decoration-line" => {
            match (text.lines.under, text.lines.through) {
                (true, _) => "underline",
                (_, true) => "line-through",
                _ => "none",
            }
            .into()
        }
        "white-space" => {
            let space = &text.white_space;
            match (space.joins, space.keeps_lines, space.wraps) {
                (true, true, _) => "pre-line",
                (true, _, true) => "normal",
                (true, _, false) => "nowrap",
                (false, _, true) => "pre-wrap",
                (false, _, false) => "pre",
            }
            .into()
        }
        "list-style-type" => match text.mark {
            Mark::None => "none",
            Mark::Disc => "disc",
            Mark::Circle => "circle",
            Mark::Square => "square",
            Mark::Numbers => "decimal",
            Mark::Letters => "lower-alpha",
            Mark::BigLetters => "upper-alpha",
            Mark::Roman => "lower-roman",
            Mark::BigRoman => "upper-roman",
        }
        .into(),
        "vertical-align" => match &style.vertical_align {
            VerticalAlign::Baseline => "baseline".into(),
            VerticalAlign::Top => "top".into(),
            VerticalAlign::Middle => "middle".into(),
            VerticalAlign::Bottom => "bottom".into(),
            VerticalAlign::Raised(by) => length(by, "0px"),
        },
        "flex-direction" => match (style.flex_column, style.flex_reverse) {
            (false, false) => "row",
            (false, true) => "row-reverse",
            (true, false) => "column",
            (true, true) => "column-reverse",
        }
        .into(),
        "flex-wrap" => (if style.flex_wrap { "wrap" } else { "nowrap" }).into(),
        "flex-grow" => number_text(style.grow),
        "flex-shrink" => number_text(style.shrink),
        "flex-basis" => length(&style.basis, "auto"),
        "order" => style.order.to_string(),
        "row-gap" => length(&style.gap.0, "normal"),
        "column-gap" => length(&style.gap.1, "normal"),
        "justify-content" => align(style.justify_content).into(),
        "align-items" => align(style.align_items).into(),
        "align-content" => align(style.align_content).into(),
        "align-self" => align(style.align_self).into(),
        "transform" if !style.is_moved() => "none".into(),
        "transform" => format!(
            "matrix({}, 0, 0, {}, {}, {})",
            number_text(style.scale.0),
            number_text(style.scale.1),
            style.moved.0.or_zero(0),
            style.moved.1.or_zero(0)
        ),
        "color-scheme" => (if text.is_dark { "dark" } else { "normal" }).into(),
        "cursor" => "auto".into(),
        "content" => "none".into(),
        "transition-duration" | "transition-delay" | "animation-duration" | "animation-delay" => {
            "0s".into()
        }
        "transition-property" => "all".into(),
        "animation-name" | "filter" | "box-shadow" | "text-shadow" | "clip-path"
        | "will-change" | "perspective" | "backdrop-filter" => "none".into(),
        "animation-iteration-count" => "1".into(),
        "touch-action" => "auto".into(),
        "writing-mode" => "horizontal-tb".into(),
        _ => return None,
    })
}

impl Engine {
    /// The value of a property in the end. Empty if there is none.
    pub fn look_of(&mut self, id: Id, part: u8, name: &str) -> String {
        self.page.view.update();
        let view = &self.page.view;
        let style: Option<&Arc<Style>> = match part {
            0 => view.styles.get(id),
            part => view.styles.parts.get(&(id, part)),
        };
        let Some(style) = style else {
            // Nothing in something hidden gets a style, but scripts ask for it.
            let is_shown = part == 0 && self.page.tree().is_shown(id);
            return (if name == "display" && is_shown {
                "none"
            } else {
                ""
            })
            .into();
        };
        if name.starts_with("--") {
            let named = style.text.named.as_ref();
            let value = named.and_then(|named| named.get(atom(name)));
            return value.map_or(String::new(), |value| tokens(value));
        }
        // These say how large it is, and not what the sheet says.
        if part == 0
            && matches!(name, "width" | "height")
            && style.display != Display::Inline
            && let Some((area, _)) = view.area_of_node(id)
        {
            let is_wide = name == "width";
            let sides = if is_wide { [1, 3] } else { [0, 2] };
            let inner = |at: usize| style.border[at].size() + style.padding[at].or_zero(area.width);
            let edges = if style.is_border_box {
                0
            } else {
                sides.map(inner).iter().sum()
            };
            let size = if is_wide { area.width } else { area.height };
            return pixels((size - edges).max(0) as f32);
        }
        write(style, name).unwrap_or_default()
    }
}
