//! Colors in all the ways that style sheets write them.

use super::math::{angle, cosine, cube_root, power, root, round, sine};
use super::token::{Token, Unit};
use super::values::number_of;
use alloc::vec::Vec;

/// A color with a share from 0 (nothing) to 255 (solid) in the top byte.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Color(pub u32);

pub const NOTHING: Color = Color(0);
pub const BLACK: Color = Color(0xFF00_0000);
pub const WHITE: Color = Color(0xFFFF_FFFF);

impl Color {
    pub const fn solid(color: u32) -> Self {
        Self(color | 0xFF00_0000)
    }

    pub fn is_nothing(self) -> bool {
        self.0 >> 24 == 0
    }

    /// How much of it there is, from 0 to 256, as the canvas wants it.
    pub fn alpha(self) -> u32 {
        let alpha = self.0 >> 24;
        alpha + (alpha >> 7)
    }

    /// The color without its share.
    pub fn plain(self) -> u32 {
        self.0 & 0x00FF_FFFF
    }

    /// From parts between zero and one.
    fn from_parts([red, green, blue]: [f32; 3], alpha: f32) -> Self {
        let part = |part: f32| round(part.clamp(0.0, 1.0) * 255.0) as u32;
        Self(part(alpha) << 24 | part(red) << 16 | part(green) << 8 | part(blue))
    }

    fn parts(self) -> ([f32; 3], f32) {
        let part = |shift: u32| (self.0 >> shift & 0xFF) as f32 / 255.0;
        ([part(16), part(8), part(0)], part(24))
    }

    /// Goes from one color to another. `amount` is between zero and one.
    pub fn mix(self, other: Self, amount: f32) -> Self {
        let ((one, solid), (two, other_solid)) = (self.parts(), other.parts());
        let alpha = solid + (other_solid - solid) * amount;
        if alpha <= 0.0 {
            return NOTHING;
        }
        // What cannot be seen does not change the other color.
        let mixed = core::array::from_fn(|i| {
            (one[i] * solid * (1.0 - amount) + two[i] * other_solid * amount) / alpha
        });
        Self::from_parts(mixed, alpha)
    }
}

/// What a color is, or that it is the one of the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Paint {
    Text,
    Color(Color),
}

impl Paint {
    pub fn color(self, text: Color) -> Color {
        match self {
            Self::Text => text,
            Self::Color(color) => color,
        }
    }
}

/// Reads "0a8", "0a8c", "00aa88" and "00aa88cc".
fn from_hash(text: &str) -> Option<Color> {
    let number = u32::from_str_radix(text, 16).ok()?;
    let wide = |shift: u32| (number >> shift & 0xF) * 0x11;
    Some(Color(match text.len() {
        3 => 0xFF00_0000 | wide(8) << 16 | wide(4) << 8 | wide(0),
        4 => wide(0) << 24 | wide(12) << 16 | wide(8) << 8 | wide(4),
        6 => 0xFF00_0000 | number,
        8 => number.rotate_right(8),
        _ => return None,
    }))
}

/// Reads one color.
pub fn read(token: &Token, is_dark: bool) -> Option<Paint> {
    match token {
        Token::Hash(text) => from_hash(text).map(Paint::Color),
        Token::Word(word) => {
            let word = word.to_ascii_lowercase();
            match word.as_str() {
                "currentcolor" => Some(Paint::Text),
                "transparent" => Some(Paint::Color(NOTHING)),
                _ => named(&word).map(|color| Paint::Color(Color::solid(color))),
            }
        }
        Token::Function(name, content) => function(name, content, is_dark),
        _ => None,
    }
}

/// A part of a color. A percentage is a share of `whole`.
fn part(token: &Token, whole: f32) -> Option<f32> {
    match token {
        Token::Percent(percent) => Some(percent / 100.0 * whole),
        Token::Size(degrees, Unit::Deg) => Some(*degrees),
        Token::Word(word) if &**word == "none" => Some(0.0),
        _ => number_of(token),
    }
}

/// Puts the parts of another color in place of their names, as in
/// "rgb(from red r g b / 50%)".
fn with_names(content: &[Token], names: &[(&str, f32)]) -> Vec<Token> {
    let replace = |token: &Token| match token {
        Token::Word(word) => {
            let found = names.iter().find(|(name, _)| *name == &**word);
            found.map_or_else(|| token.clone(), |&(_, value)| Token::Number(value))
        }
        Token::Function(name, content) => Token::Function(name.clone(), with_names(content, names)),
        Token::Block(kind, content) => Token::Block(*kind, with_names(content, names)),
        _ => token.clone(),
    };
    content.iter().map(replace).collect()
}

fn function(name: &str, content: &[Token], is_dark: bool) -> Option<Paint> {
    match name {
        "light-dark" => {
            let mut parts = content.split(|token| token.is_mark(','));
            let (light, dark) = (parts.next()?, parts.next()?);
            return read((if is_dark { dark } else { light }).first()?, is_dark);
        }
        "color-mix" => return color_mix(content, is_dark),
        _ => {}
    }
    if let [Token::Word(from), origin, rest @ ..] = content
        && &**from == "from"
    {
        let Paint::Color(origin) = read(origin, is_dark)? else {
            return None;
        };
        let (rgb, alpha) = origin.parts();
        let names: Vec<(&str, f32)> = match name {
            "rgb" | "rgba" => Vec::from([
                ("r", rgb[0] * 255.0),
                ("g", rgb[1] * 255.0),
                ("b", rgb[2] * 255.0),
            ]),
            "hsl" | "hsla" => {
                let [h, s, l] = to_hsl(rgb);
                Vec::from([("h", h), ("s", s * 100.0), ("l", l * 100.0)])
            }
            "oklab" | "oklch" => {
                let [l, a, b] = to_oklab(rgb);
                let c = root(a * a + b * b);
                Vec::from([("l", l), ("a", a), ("b", b), ("c", c), ("h", angle(b, a))])
            }
            "color" => Vec::from([("r", rgb[0]), ("g", rgb[1]), ("b", rgb[2])]),
            _ => return None,
        };
        let mut names = names;
        names.push(("alpha", alpha));
        return plain_function(name, &with_names(rest, &names));
    }
    plain_function(name, content)
}

fn plain_function(name: &str, content: &[Token]) -> Option<Paint> {
    let (content, name) = match (name, content) {
        // The first word is the kind of numbers.
        ("color", [Token::Word(_), rest @ ..]) => (rest, "color"),
        _ => (content, name),
    };
    let mut parts = content
        .iter()
        .filter(|token| !token.is_mark(',') && !token.is_mark('/'));
    let three = [parts.next()?, parts.next()?, parts.next()?];
    let alpha = match parts.next() {
        Some(token) => part(token, 1.0)?,
        None => 1.0,
    };
    let get = |place: usize, whole: f32| part(three[place], whole);
    let rgb = match name {
        "rgb" | "rgba" => [
            get(0, 255.0)? / 255.0,
            get(1, 255.0)? / 255.0,
            get(2, 255.0)? / 255.0,
        ],
        "color" => [get(0, 1.0)?, get(1, 1.0)?, get(2, 1.0)?],
        "hsl" | "hsla" => from_hsl(
            get(0, 360.0)?,
            get(1, 100.0)? / 100.0,
            get(2, 100.0)? / 100.0,
        ),
        "hwb" => {
            let (white, black) = (get(1, 100.0)? / 100.0, get(2, 100.0)? / 100.0);
            let most = (white + black).max(1.0);
            let (white, black) = (white / most, black / most);
            from_hsl(get(0, 360.0)?, 1.0, 0.5).map(|part| part * (1.0 - white - black) + white)
        }
        "oklab" => from_oklab(get(0, 1.0)?, get(1, 0.4)?, get(2, 0.4)?),
        "oklch" => {
            let (chroma, hue) = (get(1, 0.4)?, get(2, 360.0)?);
            from_oklab(get(0, 1.0)?, chroma * cosine(hue), chroma * sine(hue))
        }
        "lab" => from_lab(get(0, 100.0)?, get(1, 125.0)?, get(2, 125.0)?),
        "lch" => {
            let (chroma, hue) = (get(1, 150.0)?, get(2, 360.0)?);
            from_lab(get(0, 100.0)?, chroma * cosine(hue), chroma * sine(hue))
        }
        _ => return None,
    };
    Some(Paint::Color(Color::from_parts(rgb, alpha)))
}

/// Reads "color-mix(in oklab, red 30%, blue)".
fn color_mix(content: &[Token], is_dark: bool) -> Option<Paint> {
    let mut parts = content.split(|token| token.is_mark(','));
    let way = parts.next()?;
    let one = |tokens: &[Token]| {
        let mut color = None;
        let mut share = None;
        for token in tokens {
            match token {
                Token::Percent(percent) => share = Some(percent / 100.0),
                Token::Function(name, _) if &**name == "calc" => {
                    share = part(token, 1.0).or(share);
                }
                _ => color = read(token, is_dark),
            }
        }
        match color? {
            Paint::Color(color) => Some((color, share)),
            // The color of the text is not known here, so take its usual one.
            Paint::Text => Some((if is_dark { WHITE } else { BLACK }, share)),
        }
    };
    let ((first, first_share), (second, second_share)) = (one(parts.next()?)?, one(parts.next()?)?);
    let (first_share, second_share) = match (first_share, second_share) {
        (Some(first), Some(second)) => (first, second),
        (Some(first), None) => (first, 1.0 - first),
        (None, Some(second)) => (1.0 - second, second),
        (None, None) => (0.5, 0.5),
    };
    let sum = first_share + second_share;
    if sum <= 0.0 {
        return None;
    }
    let amount = second_share / sum;
    let is_ok = way
        .iter()
        .any(|token| matches!(token, Token::Word(word) if word.starts_with("ok")));
    let has_both = !first.is_nothing() && !second.is_nothing();
    let mut mixed = first.mix(second, amount);
    if is_ok && has_both {
        let ((one, solid), (two, other_solid)) = (first.parts(), second.parts());
        let (one, two) = (to_oklab(one), to_oklab(two));
        let alpha = solid + (other_solid - solid) * amount;
        let [l, a, b] = core::array::from_fn(|i| {
            (one[i] * solid * (1.0 - amount) + two[i] * other_solid * amount) / alpha
        });
        mixed = Color::from_parts(from_oklab(l, a, b), alpha);
    }
    if sum < 1.0 {
        let (parts, alpha) = mixed.parts();
        mixed = Color::from_parts(parts, alpha * sum);
    }
    Some(Paint::Color(mixed))
}

fn from_hsl(hue: f32, saturation: f32, light: f32) -> [f32; 3] {
    let (saturation, light) = (saturation.clamp(0.0, 1.0), light.clamp(0.0, 1.0));
    let turns = hue / 360.0;
    let hue = (turns - super::math::floor(turns) as f32) * 12.0;
    let reach = saturation * light.min(1.0 - light);
    [0.0, 8.0, 4.0].map(|n| {
        let mut k: f32 = n + hue;
        if k >= 12.0 {
            k -= 12.0;
        }
        light - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

fn to_hsl([red, green, blue]: [f32; 3]) -> [f32; 3] {
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let light = (most + least) / 2.0;
    let range = most - least;
    if range <= 0.0 {
        return [0.0, 0.0, light];
    }
    let saturation = range / (1.0 - (2.0 * light - 1.0).abs());
    let hue = if most == red {
        (green - blue) / range + if green < blue { 6.0 } else { 0.0 }
    } else if most == green {
        (blue - red) / range + 2.0
    } else {
        (red - green) / range + 4.0
    };
    [hue * 60.0, saturation, light]
}

/// From light that adds up to the numbers that screens take.
fn to_screen(light: f32) -> f32 {
    if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * power(light, 1.0 / 2.4) - 0.055
    }
}

fn from_screen(part: f32) -> f32 {
    if part <= 0.040_45 {
        part / 12.92
    } else {
        power((part + 0.055) / 1.055, 2.4)
    }
}

fn from_oklab(light: f32, a: f32, b: f32) -> [f32; 3] {
    let cube = |x: f32| x * x * x;
    let l = cube(light + 0.396_337_8 * a + 0.215_803_76 * b);
    let m = cube(light - 0.105_561_346 * a - 0.063_854_17 * b);
    let s = cube(light - 0.089_484_18 * a - 1.291_485_5 * b);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
    .map(to_screen)
}

fn to_oklab(rgb: [f32; 3]) -> [f32; 3] {
    let [red, green, blue] = rgb.map(from_screen);
    let l = cube_root(0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue);
    let m = cube_root(0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue);
    let s = cube_root(0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue);
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_lab(light: f32, a: f32, b: f32) -> [f32; 3] {
    let y = (light + 16.0) / 116.0;
    let back = |t: f32| {
        if t > 0.206_896_55 {
            t * t * t
        } else {
            (116.0 * t - 16.0) / 903.3
        }
    };
    // With the white of paper in daylight.
    let x = back(y + a / 500.0) * 0.964_22;
    let z = back(y - b / 200.0) * 0.825_21;
    let y = back(y);
    [
        3.133_856 * x - 1.616_867 * y - 0.490_614_6 * z,
        -0.978_768_4 * x + 1.916_141_5 * y + 0.033_454 * z,
        0.071_945_3 * x - 0.228_991_4 * y + 1.405_242_7 * z,
    ]
    .map(to_screen)
}

/// Names in the order of the alphabet, each with its color.
const NAMES: &str = "\
aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 azure f0ffff beige f5f5dc \
bisque ffe4c4 black 000000 blanchedalmond ffebcd blue 0000ff blueviolet 8a2be2 brown a52a2a \
burlywood deb887 cadetblue 5f9ea0 canvas ffffff chartreuse 7fff00 chocolate d2691e coral ff7f50 \
cornflowerblue 6495ed cornsilk fff8dc crimson dc143c cyan 00ffff darkblue 00008b \
darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 darkgreen 006400 darkgrey a9a9a9 \
darkkhaki bdb76b darkmagenta 8b008b darkolivegreen 556b2f darkorange ff8c00 darkorchid 9932cc \
darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f darkslateblue 483d8b darkslategray 2f4f4f \
darkslategrey 2f4f4f darkturquoise 00ced1 darkviolet 9400d3 deeppink ff1493 deepskyblue 00bfff \
dimgray 696969 dimgrey 696969 dodgerblue 1e90ff firebrick b22222 floralwhite fffaf0 \
forestgreen 228b22 fuchsia ff00ff gainsboro dcdcdc ghostwhite f8f8ff gold ffd700 \
goldenrod daa520 gray 808080 green 008000 greenyellow adff2f grey 808080 honeydew f0fff0 \
hotpink ff69b4 indianred cd5c5c indigo 4b0082 ivory fffff0 khaki f0e68c lavender e6e6fa \
lavenderblush fff0f5 lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 \
lightcyan e0ffff lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgreen 90ee90 \
lightgrey d3d3d3 lightpink ffb6c1 lightsalmon ffa07a lightseagreen 20b2aa lightskyblue 87cefa \
lightslategray 778899 lightslategrey 778899 lightsteelblue b0c4de lightyellow ffffe0 \
lime 00ff00 limegreen 32cd32 linen faf0e6 magenta ff00ff maroon 800000 mediumaquamarine 66cdaa \
mediumblue 0000cd mediumorchid ba55d3 mediumpurple 9370db mediumseagreen 3cb371 \
mediumslateblue 7b68ee mediumspringgreen 00fa9a mediumturquoise 48d1cc mediumvioletred c71585 \
midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin ffe4b5 navajowhite ffdead \
navy 000080 oldlace fdf5e6 olive 808000 olivedrab 6b8e23 orange ffa500 orangered ff4500 \
orchid da70d6 palegoldenrod eee8aa palegreen 98fb98 paleturquoise afeeee palevioletred db7093 \
papayawhip ffefd5 peachpuff ffdab9 peru cd853f pink ffc0cb plum dda0dd powderblue b0e0e6 \
purple 800080 rebeccapurple 663399 red ff0000 rosybrown bc8f8f royalblue 4169e1 \
saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee \
sienna a0522d silver c0c0c0 skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 \
snow fffafa springgreen 00ff7f steelblue 4682b4 tan d2b48c teal 008080 thistle d8bfd8 \
tomato ff6347 turquoise 40e0d0 violet ee82ee wheat f5deb3 white ffffff whitesmoke f5f5f5 \
yellow ffff00 yellowgreen 9acd32";

fn named(wanted: &str) -> Option<u32> {
    let mut words = NAMES.split(' ');
    while let (Some(name), Some(color)) = (words.next(), words.next()) {
        if name == wanted {
            return u32::from_str_radix(color, 16).ok();
        }
    }
    None
}
