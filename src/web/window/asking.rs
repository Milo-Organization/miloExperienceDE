//! Questions in the middle of the window: from the browser itself, or from a page.

use super::shelf;
use crate::Browser;
use alloc::format;
use alloc::string::String;
use uno::icons::Icon;
use uno::widgets::{Dialog, Kind, Question};

/// More than this does not fit.
const LONGEST: usize = 300;

const FORGETTING: Question = Question {
    icon: Some(Icon::DELETE),
    title: "Forget all sites?",
    text: "You will be signed out everywhere, and sites lose what they keep here. \
           Your downloads stay.",
    buttons: &[("Cancel", Kind::Text), ("Forget", Kind::Danger)],
};

/// Who wants to know something.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum About {
    /// Whether to stop the downloads and close the window.
    Closing,
    /// Whether to forget what all sites keep.
    Forgetting,
    /// The page in the tab with this number. It can want a yes or a no.
    Page(u32, bool),
}

impl About {
    pub fn question<'a>(self, title: &'a str, text: &'a str) -> Question<'a> {
        let buttons: &[(&str, Kind)] = match self {
            Self::Closing => return shelf::CLOSING,
            Self::Forgetting => return FORGETTING,
            Self::Page(_, true) => &[("Cancel", Kind::Text), ("OK", Kind::Filled)],
            Self::Page(_, false) => &[("OK", Kind::Filled)],
        };
        Question {
            icon: None,
            title,
            text,
            buttons,
        }
    }
}

pub struct Asking {
    pub dialog: Dialog,
    pub about: About,
    pub title: String,
    pub text: String,
}

impl Browser {
    /// Asks one of the questions that are from the browser itself.
    pub fn ask(&mut self, about: About) {
        if self.asking.is_none() {
            self.asking = Some(Asking {
                dialog: Dialog::asking(0),
                about,
                title: String::new(),
                text: String::new(),
            });
        }
        self.is_dirty = true;
    }

    /// Shows what the page wants to ask, once nothing else does.
    pub fn ask_for_page(&mut self) {
        let tab = &mut self.tabs[self.now];
        if self.asking.is_some() {
            return;
        }
        let Some((text, has_choice)) = tab.question.take() else {
            return;
        };
        // It has to be clear that this is not from the system.
        let host = tab.view.as_ref().map_or("", |view| &view.address.host);
        let end = text.floor_char_boundary(LONGEST);
        let more = if end < text.len() { "…" } else { "" };
        self.asking = Some(Asking {
            dialog: Dialog::asking(usize::from(has_choice)),
            about: About::Page(tab.id, has_choice),
            title: format!("{host} says"),
            text: format!("{}{more}", &text[..end]),
        });
        self.close_popup();
        self.is_dirty = true;
    }

    /// Someone clicked a button. If there are several, the first one changes nothing.
    pub fn answer(&mut self, button: usize) {
        let Some(asking) = self.asking.take() else {
            return;
        };
        self.is_dirty = true;
        match asking.about {
            About::Closing => self.is_done = button == 1,
            About::Forgetting => {
                if button == 1 {
                    self.forget(None);
                }
            }
            About::Page(tab, _) => {
                let place = self.tab_place(tab);
                let view = place.and_then(|place| self.tabs[place].view.as_mut());
                if let Some(scripts) = view.and_then(|view| view.scripts.as_mut()) {
                    scripts.answer(button == 1);
                }
            }
        }
    }
}
