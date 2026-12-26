//! The question of sudo: may a program have root? It covers everything, and only
//! the desktop can show it, so that no program can answer it.

use alloc::format;
use alloc::string::String;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::screen::KeyEvent;
use uno::text::Style;
use uno::users;
use uno::widgets::{Dialog, Kind, Question, TextField, Ui, wrapped};

/// It can come up while someone types something else or clicks. This long, nothing
/// counts as an answer.
const TOO_SOON: u64 = 600;
/// What fits into the dialog.
const LINES: usize = 4;
const LINE_WIDTH: i32 = 372;
/// Longer names than this do not fit into the title.
const LONGEST_NAME: usize = 24;
/// Programs in here were put there by root.
const PROGRAMS: &str = "/programs/";
/// Runs commands that someone has typed after "sudo".
const PROMPT: &str = "prompt";

const BUTTONS: [(&str, Kind); 2] = [("No", Kind::Text), ("Allow", Kind::Filled)];

pub struct Asking {
    pub id: u64,
    title: String,
    text: String,
    pub needs_password: bool,
    problem: Option<String>,
    since: u64,
    /// The mouse button was up since the question came, so that a click is meant
    /// for it.
    is_ready: bool,
    dialog: Dialog,
}

fn dialog(needs_password: bool) -> Dialog {
    if needs_password {
        Dialog::typing(TextField::secret())
    } else {
        // "No" is chosen, so that Enter alone allows nothing.
        Dialog::asking(0)
    }
}

/// Cuts the middle part of a text until all of it can be read. The rest has to stay
/// whole, because the end is what someone could want to hide.
fn fit(before: &str, middle: &str, after: &str) -> String {
    let mut length = middle.len();
    loop {
        let shown = &middle[..length];
        let more = if length < middle.len() { "..." } else { "" };
        let text = format!("{before}{shown}{more}{after}");
        let lines = wrapped(Style::BODY, &text, LINE_WIDTH).count();
        if lines <= LINES || length == 0 {
            return text;
        }
        length = middle.floor_char_boundary(length - 1);
    }
}

impl Asking {
    pub fn new(question: &users::Question, is_down: bool) -> Self {
        let (program, text) = (question.program(), question.text());
        let name = program.rsplit('/').next().unwrap_or(program);
        let short: String = name.chars().take(LONGEST_NAME).collect();
        // A name alone came with the system.
        let from = if !program.contains('/') {
            String::new()
        } else if program.starts_with(PROGRAMS) {
            format!(" This is {program}.")
        } else {
            format!(" This is {program}, which did not come with the system.")
        };
        let password = if question.needs_password != 0 {
            " Type root's password to allow it."
        } else {
            ""
        };
        let end = format!("”.{from}{password}");
        let (title, text) = if question.is_start == 0 {
            let title = format!("“{short}” wants root");
            (title, fit("It says: “", text, &end))
        } else if program == PROMPT {
            let title = String::from("Run this as root?");
            (title, fit("The command is “", text, &end))
        } else if text.is_empty() {
            let title = format!("Start “{short}” as root?");
            (title, format!("It can change everything.{from}{password}"))
        } else {
            let title = format!("Start “{short}” as root?");
            (title, fit("It gets “", text, &end))
        };
        let needs_password = question.needs_password != 0;
        Self {
            id: question.id,
            title,
            text,
            needs_password,
            problem: None,
            since: uno::uptime(),
            is_ready: !is_down,
            dialog: dialog(needs_password),
        }
    }

    fn question(&self) -> Question<'_> {
        Question {
            icon: Some(Icon::LOCK_FILL),
            title: &self.title,
            text: self.problem.as_ref().unwrap_or(&self.text),
            buttons: &BUTTONS,
        }
    }

    fn is_too_soon(&self) -> bool {
        uno::uptime() < self.since + TOO_SOON
    }

    /// Says what went wrong, and lets someone try again.
    pub fn complain(&mut self, problem: &str) {
        self.problem = Some(format!("{problem} This was about: {}", self.title));
        self.dialog = dialog(self.needs_password);
    }

    pub fn password(&self) -> String {
        self.dialog.text().collect()
    }

    /// Returns yes or no once someone has decided.
    pub fn press(&mut self, key: KeyEvent) -> Option<bool> {
        if self.is_too_soon() {
            return None;
        }
        let mut dialog = self.dialog.clone();
        let button = dialog.press(key, &self.question());
        self.dialog = dialog;
        button.map(|button| button == 1)
    }

    /// The same for the pointer, and whether to draw again.
    pub fn point(
        &mut self,
        screen: Area,
        pointer: (i32, i32),
        buttons: u8,
    ) -> (bool, Option<bool>) {
        if buttons == 0 {
            self.is_ready = true;
        } else if self.is_too_soon() {
            self.is_ready = false;
        }
        let buttons = if self.is_ready { buttons } else { 0 };
        let mut dialog = self.dialog.clone();
        let (is_new, button) = dialog.point(screen, &self.question(), pointer, buttons);
        self.dialog = dialog;
        (is_new, button.map(|button| button == 1))
    }

    pub fn step(&mut self, milliseconds: u32) -> bool {
        self.dialog.step(milliseconds)
    }

    pub fn draw(&self, canvas: &mut Canvas, ui: &Ui, screen: Area) {
        self.dialog.draw(canvas, ui, screen, &self.question());
    }
}
