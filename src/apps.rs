//! The apps that the desktop knows.

use uno::icons::Icon;

/// An app that can be started.
pub struct App {
    pub name: &'static str,
    /// The program, and what it gets as its argument.
    pub program: &'static str,
    pub argument: &'static str,
    /// Outlined at rest, and filled when it is on.
    pub icon: Icon,
    pub icon_filled: Icon,
    /// The place in `Scheme::accent`.
    pub accent: usize,
}

pub const TERMINAL: usize = 0;
pub const FILES: usize = 1;
pub const EDITOR: usize = 2;
pub const TASKS: usize = 3;
pub const SETTINGS: usize = 4;
pub const WEB: usize = 5;
pub const INSTALL: usize = 6;
pub const CALCULATOR: usize = 7;
pub const GAME: usize = 8;
pub const PYTHON: usize = 9;
pub const TAILSCALE: usize = 10;

const fn app(
    name: &'static str,
    program: &'static str,
    argument: &'static str,
    icons: (Icon, Icon),
    accent: usize,
) -> App {
    App {
        name,
        program,
        argument,
        icon: icons.0,
        icon_filled: icons.1,
        accent,
    }
}

pub const ALL: [App; 11] = [
    app(
        "Terminal",
        "terminal",
        "",
        (Icon::TERMINAL, Icon::TERMINAL_FILL),
        0,
    ),
    app("Files", "files", "", (Icon::FOLDER, Icon::FOLDER_FILL), 1),
    app("Editor", "edit", "", (Icon::EDIT, Icon::EDIT_FILL), 2),
    app("Tasks", "monitor", "", (Icon::SPEED, Icon::SPEED), 3),
    app(
        "Settings",
        "settings",
        "",
        (Icon::SETTINGS, Icon::SETTINGS_FILL),
        4,
    ),
    app("Web", "web", "", (Icon::GLOBE, Icon::GLOBE_FILL), 2),
    app("Install", "setup", "", (Icon::SAVE, Icon::SAVE_FILL), 1),
    app(
        "Calculator",
        "calculator",
        "",
        (Icon::CALCULATE, Icon::CALCULATE_FILL),
        3,
    ),
    app("Milo Run", "game", "", (Icon::PAW, Icon::PAW), 4),
    app("Python", "terminal", "python", (Icon::CODE, Icon::CODE), 1),
    app(
        "Tailscale",
        "tailnet",
        "",
        (Icon::SHARE, Icon::SHARE_FILL),
        0,
    ),
];

/// The app that a window with this title belongs to, if the title says so.
/// Programs do not tell the desktop what they are.
pub fn by_title(title: &str) -> Option<usize> {
    // The start of these titles is up to the page, so this has to come first.
    if title == "Web" || title.ends_with(" - Web") {
        Some(WEB)
    } else if title == "Editor" || title.ends_with(" - Editor") {
        Some(EDITOR)
    } else if title == "Files" || title.starts_with("Files ") {
        Some(FILES)
    } else if title == "Settings" {
        Some(SETTINGS)
    } else if title == "Terminal" {
        Some(TERMINAL)
    } else if title == "Install" {
        Some(INSTALL)
    } else if title == "Task manager" {
        Some(TASKS)
    } else if title == "Calculator" {
        Some(CALCULATOR)
    } else if title == "Milo Run" {
        Some(GAME)
    } else if title == "python" || title.starts_with("python ") {
        Some(PYTHON)
    } else if title == "Tailscale" {
        Some(TAILSCALE)
    } else {
        None
    }
}

/// The app that a program with this name and argument is.
pub fn by_program(program: &str, argument: &str) -> Option<usize> {
    let is_exact = |app: &App| app.program == program && app.argument == argument;
    let exact = ALL.iter().position(is_exact);
    exact.or_else(|| ALL.iter().position(|app| app.program == program))
}
