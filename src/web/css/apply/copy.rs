//! Takes over the value of one property from another style.

use crate::css::color::{NOTHING, Paint};
use crate::css::names::Property;
use crate::css::style::Style;

/// Takes what a property says from another style.
pub(super) fn copy(property: Property, to: &mut Style, from: &Style) {
    use Property as P;
    macro_rules! take {
        ($($property:pat => $($field:ident $(. $part:tt)* $([$place:literal])?),+;)*) => {
            match property {
                $($property => {
                    $(to.$field $(.$part)* $([$place])? = from.$field $(.$part)* $([$place])?.clone();)+
                })*
                _ => {}
            }
        };
    }
    take! {
        P::Color => text.color;
        P::FontSize => text.size;
        P::FontWeight => text.weight;
        P::FontStyle => text.is_slanted;
        P::FontFamily => text.is_mono, text.is_icons;
        P::Font => text.size, text.weight, text.is_slanted, text.is_mono, text.is_icons, text.line_height;
        P::LineHeight => text.line_height;
        P::LetterSpacing => text.spacing;
        P::TextAlign => text.align;
        P::Direction => text.is_right_to_left;
        P::TextTransform => text.transform;
        P::TextIndent => text.indent;
        P::TextDecoration | P::TextDecorationLine => text.lines;
        P::WhiteSpace | P::TextWrap => text.white_space;
        P::OverflowWrap | P::WordBreak => text.breaks_words;
        P::ListStyle | P::ListStyleType => text.mark;
        P::Visibility => text.is_visible;
        P::PointerEvents => text.takes_clicks;
        P::UserSelect => text.can_mark;
        P::BorderCollapse => text.joins_borders;
        P::BorderSpacing => text.border_spacing;
        P::Fill => text.fill;
        P::Stroke => text.stroke;
        P::StrokeWidth => text.stroke_width;
        P::Display => display;
        P::Position => position;
        P::Float => float;
        P::Clear => clear;
        P::Width => width;
        P::Height => height;
        P::MinWidth => least.0;
        P::MinHeight => least.1;
        P::MaxWidth => most.0;
        P::MaxHeight => most.1;
        P::Margin => margin;
        P::MarginTop => margin[0];
        P::MarginRight => margin[1];
        P::MarginBottom => margin[2];
        P::MarginLeft => margin[3];
        P::Padding => padding;
        P::PaddingTop => padding[0];
        P::PaddingRight => padding[1];
        P::PaddingBottom => padding[2];
        P::PaddingLeft => padding[3];
        P::Inset => inset;
        P::Top => inset[0];
        P::Right => inset[1];
        P::Bottom => inset[2];
        P::Left => inset[3];
        P::Border | P::BorderColor | P::BorderStyle | P::BorderWidth => border;
        P::BorderTop => border[0];
        P::BorderRight => border[1];
        P::BorderBottom => border[2];
        P::BorderLeft => border[3];
        P::BorderRadius => radius;
        P::BoxSizing => is_border_box;
        P::Background => back_color, backs, is_back_in_text;
        P::BackgroundColor => back_color;
        P::BackgroundImage => backs;
        P::BackdropFilter => blurs_behind;
        P::BoxShadow => shadows;
        P::Opacity => opacity;
        P::Overflow => overflow;
        P::OverflowX => overflow.0;
        P::OverflowY => overflow.1;
        P::ZIndex => z;
        P::VerticalAlign => vertical_align;
        P::Flex => grow, shrink, basis;
        P::FlexGrow => grow;
        P::FlexShrink => shrink;
        P::FlexBasis => basis;
        P::FlexDirection => flex_column, flex_reverse;
        P::FlexWrap => flex_wrap, wrap_reverse;
        P::Order => order;
        P::Gap => gap;
        P::RowGap => gap.0;
        P::ColumnGap => gap.1;
        P::AlignContent => align_content;
        P::AlignItems => align_items;
        P::AlignSelf => align_self;
        P::JustifyContent => justify_content;
        P::JustifyItems => justify_items;
        P::JustifySelf => justify_self;
        P::GridTemplate | P::GridTemplateColumns | P::GridTemplateRows | P::GridTemplateAreas => grid;
        P::GridArea | P::GridColumn | P::GridRow => lines;
        P::ObjectFit => fit;
        P::AspectRatio => aspect;
        P::Transform => moved, scale, turn, is_gone;
        P::TransformOrigin => origin;
        P::Scale => scale, is_gone;
        P::Translate => moved;
        P::Clip | P::ClipPath => is_gone;
        P::TextOverflow => has_dots;
        P::LineClamp => most_lines;
        P::Content => content;
        P::Appearance => has_own_look;
        P::Mask | P::MaskImage => mask;
        P::Animation | P::AnimationName => animation;
        P::Columns | P::ColumnCount | P::ColumnWidth => columns;
    }
    if property == P::All {
        *to = from.clone();
    }
    if property == P::BackgroundColor && from.back_color == Paint::Text {
        to.back_color = Paint::Color(NOTHING);
    }
}
