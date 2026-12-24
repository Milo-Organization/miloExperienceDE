//! Panes of glass over whatever is already drawn: the background behind them
//! gets blurred and more colorful, bends along the edge like in a thick lens,
//! gets a tint, and catches light at the top left and the bottom right. Right
//! at the rim it is less blurred, so that one sees what bends there.
//!
//! The work has two halves. `prepare` reads the background and blurs it, and
//! `paint` makes the pane from that. `paint` can be called again and again,
//! also for small parts, and always gives the same pixels. It keeps its own
//! copy of the background under the pane, so it does not matter what was drawn
//! there in between.
//!
//! A side of a pane that lies on the edge of the screen, or past it, is not an
//! edge of the glass: it gets no lens, no light and no round corners.

use alloc::vec::Vec;
use uno::color::Scheme;
use uno::drawing::Area;

#[path = "glass/blur.rs"]
mod blur;
#[path = "glass/lens.rs"]
mod lens;
#[path = "glass/paint.rs"]
mod paint;

/// How one kind of pane looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GlassStyle {
    /// How soft the background gets, in pixels: 8 to 12 look right.
    pub blur: i32,
    /// How wide the bending edge is.
    pub lens: i32,
    pub tint: u32,
    /// How much of the tint there is, 0..=256.
    pub tint_alpha: u32,
    /// The color of the light that the edge catches, mostly white.
    pub light: u32,
}

/// The panes of the desktop, so that they all look alike.
impl GlassStyle {
    fn of(scheme: &Scheme, lens: i32, tint_alpha: u32) -> Self {
        Self {
            blur: 6,
            lens,
            tint: scheme.surface,
            tint_alpha,
            light: 0x00FF_FFFF,
        }
    }

    /// The floating bar at the bottom, 52 high: radius 14.
    pub fn taskbar(scheme: &Scheme) -> Self {
        Self::of(scheme, 16, 123)
    }

    /// Launcher, quick settings and other panels with text: radius 24.
    pub fn panel(scheme: &Scheme) -> Self {
        Self::of(scheme, 28, 148)
    }
}

/// Panes and screens are not larger than this, which keeps all sums small.
const LARGEST: i32 = 16384;

/// Pulls a far away area closer, so that the sums in `Area` cannot run over.
fn near(area: Area) -> Area {
    const FAR: i32 = 1 << 24;
    Area::new(
        area.x.clamp(-FAR, FAR),
        area.y.clamp(-FAR, FAR),
        area.width.clamp(0, FAR),
        area.height.clamp(0, FAR),
    )
}

/// What `prepare` found out, for `paint`.
#[derive(Clone, Copy)]
struct Ready {
    screen: (i32, i32),
    pane: Area,
    /// The part of the pane that is on the screen, and that `under` holds.
    seen: Area,
    /// Where the first cell of the small picture is, and how many there are.
    grid: (i32, i32),
    columns: usize,
    rows: usize,
}

/// The memory that one pane needs. It grows to the size of the pane and is then
/// used again, so that a frame does not allocate.
pub struct Glass {
    /// For fading the whole pane in and out, 0..=256.
    pub alpha: u32,
    /// The blurred background at a quarter of the size.
    small: Vec<u64>,
    /// The same, but not softened, for the rim of the lens.
    clear: Vec<u64>,
    spare: Vec<u64>,
    /// The sharp background under the pane.
    under: Vec<u32>,
    /// One row of the small picture, for painting.
    line: Vec<u64>,
    map: lens::Map,
    ready: Option<Ready>,
}

impl Default for Glass {
    fn default() -> Self {
        Self::new()
    }
}

/// Changes the length of a list, and says whether there was memory for it.
fn sized<T: Clone + Default>(list: &mut Vec<T>, length: usize) -> bool {
    list.clear();
    if list.try_reserve(length).is_err() {
        return false;
    }
    list.resize(length, T::default());
    true
}

/// How far around a pane its background is read.
fn border(style: &GlassStyle) -> i32 {
    // Three passes at a quarter of the size, and a cell on each side for the
    // grid and for reading between cells.
    12 * blur::radius(style.blur) as i32 + 8
}

/// The part of the background that a pane reads. All of it has to be drawn
/// before `prepare` or `draw`.
pub fn needed(pane: Area, style: &GlassStyle) -> Area {
    if pane.is_empty() {
        return Area::default();
    }
    let border = border(style);
    Area::new(
        pane.x.saturating_sub(border),
        pane.y.saturating_sub(border),
        pane.width.saturating_add(2 * border),
        pane.height.saturating_add(2 * border),
    )
}

/// Whether there are enough pixels for the screen.
fn fits(length: usize, stride: usize, screen: (i32, i32)) -> bool {
    let (width, height) = screen;
    (1..=LARGEST).contains(&width)
        && (1..=LARGEST).contains(&height)
        && stride >= width as usize
        && stride
            .checked_mul(height as usize - 1)
            .and_then(|rows| rows.checked_add(width as usize))
            .is_some_and(|needed| needed <= length)
}

impl Glass {
    pub const fn new() -> Self {
        Self {
            alpha: 256,
            small: Vec::new(),
            clear: Vec::new(),
            spare: Vec::new(),
            under: Vec::new(),
            line: Vec::new(),
            map: lens::Map::new(),
            ready: None,
        }
    }

    /// Reads and blurs the background of a pane.
    pub fn prepare(
        &mut self,
        canvas_pixels: &[u32],
        stride: usize,
        screen: (i32, i32),
        pane: Area,
        style: &GlassStyle,
    ) {
        self.ready = None;
        let is_sensible = |value: i32| (-LARGEST..=LARGEST).contains(&value);
        if !fits(canvas_pixels.len(), stride, screen)
            || pane.is_empty()
            || !is_sensible(pane.x)
            || !is_sensible(pane.y)
            || pane.width > 2 * LARGEST
            || pane.height > 2 * LARGEST
        {
            return;
        }
        let whole = Area::new(0, 0, screen.0, screen.1);
        let seen = pane.overlap(&whole);
        let read = needed(pane, style).overlap(&whole);
        if seen.is_empty() {
            return;
        }
        // The cells stay where they are when a pane moves, so that the blur
        // does not shimmer.
        let grid = (read.x & !3, read.y & !3);
        let columns = (read.right() - grid.0 + 3) as usize / 4;
        let rows = (read.bottom() - grid.1 + 3) as usize / 4;
        if !sized(&mut self.small, columns * rows)
            || !sized(&mut self.clear, columns * rows)
            || !sized(&mut self.spare, columns * (rows + 1))
            || !sized(&mut self.under, seen.width as usize * seen.height as usize)
            || !sized(&mut self.line, columns)
        {
            return;
        }
        let source = blur::Source {
            pixels: canvas_pixels,
            stride,
            screen,
        };
        blur::shrink(&source, grid, columns, &mut self.small);
        self.clear.copy_from_slice(&self.small);
        blur::saturate(&mut self.clear);
        let radius = blur::radius(style.blur);
        let passes = blur::passes(style.blur);
        blur::soften(&mut self.small, &mut self.spare, columns, radius, passes);
        blur::saturate(&mut self.small);
        for (row, to) in self.under.chunks_exact_mut(seen.width as usize).enumerate() {
            let start = (seen.y as usize + row) * stride + seen.x as usize;
            to.copy_from_slice(&canvas_pixels[start..start + to.len()]);
        }
        self.ready = Some(Ready {
            screen,
            pane,
            seen,
            grid,
            columns,
            rows,
        });
    }

    /// Makes the pane that was prepared, inside of `clip`.
    pub fn paint(
        &mut self,
        canvas_pixels: &mut [u32],
        stride: usize,
        radius: i32,
        style: &GlassStyle,
        clip: Area,
    ) {
        let Some(ready) = self.ready else {
            return;
        };
        let area = ready.seen.overlap(&near(clip));
        if area.is_empty() || !fits(canvas_pixels.len(), stride, ready.screen) {
            return;
        }
        let pane = ready.pane;
        let half = pane.width.min(pane.height) / 2;
        let radius = radius.clamp(0, half.min(512));
        let width = style.lens.clamp(0, half.min(64));
        if !self.map.make(radius, width) {
            return;
        }
        // Sides at the edge of the screen are pushed out of sight.
        let push = self.map.size() + 4;
        let pushed = |flush: bool| if flush { push } else { 0 };
        let left = pushed(pane.x <= 0);
        let right = pushed(pane.right() >= ready.screen.0);
        let top = pushed(pane.y <= 0);
        let bottom = pushed(pane.bottom() >= ready.screen.1);
        let shape = Area::new(
            pane.x - left,
            pane.y - top,
            pane.width + left + right,
            pane.height + top + bottom,
        );
        paint::Painter {
            ready: &ready,
            shape,
            map: &self.map,
            small: &self.small,
            clear: &self.clear,
            under: &self.under,
            line: &mut self.line,
            alpha: self.alpha.min(256),
        }
        .paint(canvas_pixels, stride, style, area);
    }
}
