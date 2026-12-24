//! The strip at the bottom, which shows the downloads.

use super::downloads::{self, Download, Source};
use super::{Browser, Target};
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::Style;
use uno::widgets::{Button, Dialog, Hover, IconButton, Kind, Question, Ui};
use uno::{Error, Program};

const ROW: i32 = 56;
const EDGE: i32 = 8;
/// How many are seen at once.
const MOST: usize = 3;
const FOLDER_BUTTON: &str = "Open folder";

/// What closing the window asks while something is still on its way.
pub const CLOSING: Question = Question {
    icon: Some(Icon::DOWNLOAD),
    title: "Stop the download?",
    text: "A file is still on its way. If this window closes now, the file is not saved.",
    buttons: &[("Keep going", Kind::Text), ("Stop and close", Kind::Danger)],
};

/// The places of those that are seen. Those that run come first, then new ones.
fn shown(downloads: &[Download]) -> Vec<usize> {
    let mut places: Vec<usize> = (0..downloads.len()).rev().collect();
    places.sort_by_key(|&place| !downloads[place].is_running());
    places.truncate(MOST);
    places
}

pub fn height(downloads: &[Download]) -> i32 {
    match downloads.len().min(MOST) as i32 {
        0 => 0,
        rows => rows * ROW + EDGE,
    }
}

/// Each row that is seen, and which download is in it.
fn rows(downloads: &[Download], window: Area) -> impl Iterator<Item = (usize, Area)> {
    let top = window.height - height(downloads);
    let rows = shown(downloads).into_iter().enumerate();
    rows.map(move |(row, place)| {
        let y = top + row as i32 * ROW;
        (
            place,
            Area::new(EDGE, y, window.width - 2 * EDGE, ROW - EDGE),
        )
    })
}

fn stop_area(row: Area) -> Area {
    Area::new(row.right() - 42, row.y + 6, 36, 36)
}

fn folder_area(row: Area) -> Area {
    let width = Button::new(FOLDER_BUTTON, Kind::Text).width();
    Area::new(stop_area(row).x - width - 4, row.y + 6, width, 36)
}

pub fn target_at(downloads: &[Download], window: Area, x: i32, y: i32) -> Option<Target> {
    rows(downloads, window).find_map(|(place, row)| {
        if stop_area(row).contains(x, y) {
            return Some(Target::Stop(place));
        }
        let is_folder = downloads[place].is_saved() && folder_area(row).contains(x, y);
        is_folder.then_some(Target::Folder(place))
    })
}

pub fn draw(canvas: &mut Canvas, ui: &Ui, downloads: &[Download], hover: &Hover<Target>) {
    let scheme = &ui.scheme;
    let window = canvas.area();
    let height = height(downloads);
    let strip = Area::new(0, window.height - height, window.width, height);
    canvas.fill(strip, scheme.surface);
    for (place, row) in rows(downloads, window) {
        let download = &downloads[place];
        canvas.round(row, 14, scheme.container_high, 256);
        let (icon, color) = match (download.is_running(), download.is_saved()) {
            (true, _) => (Icon::DOWNLOAD, scheme.primary),
            (_, true) => (Icon::CHECK, scheme.primary),
            _ => (Icon::INFO, scheme.error),
        };
        canvas.icon(
            Area::new(row.x + 14, row.y, 22, row.height),
            22,
            icon,
            color,
        );
        let end = if download.is_saved() {
            let mut button = Button::new(FOLDER_BUTTON, Kind::Text);
            button.touch = hover.touch(Target::Folder(place));
            button.draw(canvas, ui, folder_area(row));
            folder_area(row).x
        } else {
            stop_area(row).x
        };
        let mut button = IconButton::new(Icon::CLOSE);
        button.touch = hover.touch(Target::Stop(place));
        button.draw(canvas, ui, stop_area(row));
        let line = Area::new(row.x + 50, row.y + 5, end - row.x - 60, 20);
        canvas.write_left(line, Style::LABEL, &download.name, scheme.on_surface);
        let line = line.moved(0, 18);
        let quiet = scheme.on_surface_quiet;
        canvas.write_left(line, Style::SMALL, &download.status, quiet);
        if let Some(progress) = download.progress() {
            let track = Area::new(row.x + 14, row.bottom() - 4, row.width - 28, 3);
            canvas.round(track, 1, scheme.container_highest, 256);
            let width = track.width * progress / 256;
            canvas.round(Area { width, ..track }, 1, scheme.primary, 256);
        }
    }
}

impl Browser {
    pub fn save(&mut self, source: Source) {
        self.downloads.push(Download::new(source));
        self.hover.clear();
        self.is_dirty = true;
    }

    pub fn look_at_downloads(&mut self) {
        for download in &mut self.downloads {
            self.is_dirty |= download.look();
        }
    }

    /// Stops a download that runs, or takes away the row of one that does not.
    pub fn stop_download(&mut self, place: usize) {
        self.old_downloads
            .extend(self.downloads.remove(place).stop());
        self.hover.clear();
        self.is_dirty = true;
    }

    pub fn open_folder(&mut self) -> Result<(), Error> {
        self.programs
            .push(Program::start("files", &downloads::folder())?);
        Ok(())
    }

    /// Someone closes the window. Returns whether it can go now.
    pub fn may_close(&mut self) -> bool {
        if !self.downloads.iter().any(Download::is_running) {
            return true;
        }
        if self.asking.is_none() {
            self.asking = Some(Dialog::asking(0));
        }
        self.is_dirty = true;
        false
    }

    /// A button of the question. The first one changes nothing.
    pub fn answer(&mut self, button: usize) {
        self.asking = None;
        self.is_dirty = true;
        self.is_done = button == 1;
    }
}
