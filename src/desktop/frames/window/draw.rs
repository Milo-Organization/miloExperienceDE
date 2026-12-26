//! Draws a window: the soft shadow, the header and the content.

use super::{HEADER, Sign, Window};
use crate::panels::apps;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas, Corners};
use uno::icons::Icon;
use uno::text::Style;

/// What the header of one window looks like right now.
pub struct Chrome {
    pub is_active: bool,
    /// The sign under the pointer.
    pub hover: Option<Sign>,
}

pub fn draw(canvas: &mut Canvas, window: &Window, scheme: &Scheme, chrome: &Chrome) {
    let frame = window.frame();
    let radius = window.radius();
    if radius > 0 {
        let (blur, offset, alpha) = if chrome.is_active {
            (30, 10, 96)
        } else {
            (18, 6, 60)
        };
        let alpha = if scheme.is_dark {
            alpha + 30
        } else {
            alpha / 2 + 10
        };
        canvas.shadow(frame, radius, blur, offset, 0, alpha);
    }
    header(canvas, window, scheme, chrome, radius);
    let content = window.content;
    let corners = Corners {
        top_left: 0,
        top_right: 0,
        bottom_right: radius,
        bottom_left: radius,
    };
    if let Some(pixels) = window.pixels() {
        canvas.copy_round(content, corners, pixels, content.width as usize, 256);
    }
}

fn header(canvas: &mut Canvas, window: &Window, scheme: &Scheme, chrome: &Chrome, radius: i32) {
    let area = window.header();
    let color = if chrome.is_active {
        scheme.surface
    } else {
        scheme.container_low
    };
    let corners = Corners {
        top_left: radius,
        top_right: radius,
        bottom_right: 0,
        bottom_left: 0,
    };
    canvas.round(area, corners, color, 256);
    if area.overlap(&canvas.clip).is_empty() {
        return;
    }
    let app = &apps::ALL[window.app.min(apps::ALL.len() - 1)];
    let (fill, on) = scheme.accent(app.accent);
    let badge = Area::new(area.x + 10, area.y + (HEADER - 24) / 2, 24, 24);
    canvas.round(badge, 8, fill, 256);
    canvas.icon(badge, 16, app.icon_filled, on);

    let text = if chrome.is_active {
        scheme.on_surface
    } else {
        scheme.on_surface_quiet
    };
    let hide = window.button(Sign::Hide);
    let room = Area::new(
        badge.right() + 10,
        area.y,
        hide.x - badge.right() - 18,
        HEADER,
    );
    if room.width > 0 {
        canvas.write_left(room, Style::LABEL, &window.title, text);
    }

    for sign in super::SIGNS {
        let button = window.button(sign);
        let is_over = chrome.hover == Some(sign);
        let mut color = text;
        if is_over {
            let circle = button.inside(3);
            if sign == Sign::Close {
                canvas.round(circle, i32::MAX / 2, scheme.error, 256);
                color = scheme.on_error;
            } else {
                canvas.round(circle, i32::MAX / 2, scheme.on_surface, 30);
            }
        }
        let icon = match sign {
            Sign::Hide => Icon::MINIMIZE,
            Sign::Enlarge if window.radius() == 0 => Icon::RESTORE,
            Sign::Enlarge => Icon::MAXIMIZE,
            Sign::Close => Icon::CLOSE,
        };
        canvas.icon(button, 18, icon, color);
    }
}
