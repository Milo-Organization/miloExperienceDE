//! The state of the desktop, and what everything else asks it to do.

use crate::cards::Cards;
use crate::choices::Choices;
use crate::message::Messages;
use crate::pointer::{self, Pointer};
use crate::scene::{Scene, layer};
use crate::status::Status;
use crate::switcher::Switcher;
use crate::taskbar::{self, Layout, Taskbar};
use crate::topbar::{self, Island};
use crate::window::{Ghost, Sign, Window};
use alloc::string::String;
use alloc::vec::Vec;
use uno::channels::SharedMemory;
use uno::color::{Look, Scheme};
use uno::drawing::Area;
use uno::screen::Mouse;
use uno::windows::Event;
use uno::{Program, system};

#[path = "desktop/animate.rs"]
mod animate;
#[path = "desktop/backdrop.rs"]
mod backdrop;
#[path = "desktop/guard.rs"]
mod guard;
#[path = "desktop/keys.rs"]
mod keys;
#[path = "desktop/manage.rs"]
mod manage;
#[path = "desktop/mouse.rs"]
mod mouse;
#[path = "desktop/wallpaper.rs"]
mod on_wallpaper;
#[path = "desktop/panels.rs"]
mod panels;
#[path = "desktop/programs.rs"]
mod programs;

pub use animate::FRAME;
pub use backdrop::Backdrop;
pub use guard::Guard;
pub use mouse::{Drag, Preview};
pub use panels::Open;

/// A program that was started and may still open a window.
pub struct Started {
    pub program: Program,
    pub app: usize,
    pub since: u64,
    pub has_window: bool,
}

pub struct Desktop {
    pub size: (i32, i32),
    pub scene: Scene,
    /// From the bottom to the top.
    pub windows: Vec<Window>,
    pub programs: Vec<Started>,
    pub last_id: u64,
    pub mouse: Mouse,
    pub drag: Drag,
    pub last_click: (u64, i32, i32),
    pub switcher: Option<Switcher>,
    pub copied: Option<(SharedMemory, u32)>,
    pub messages: Messages,
    pub island: Island,
    pub status: Status,
    /// When the status was read last.
    pub status_read: u64,
    pub choices: Choices,
    pub look: Look,
    pub scheme: Scheme,
    pub backdrop: Backdrop,
    pub layout: Layout,
    pub taskbar: Taskbar,
    pub panel: Option<Open>,
    /// The number and the app of every window that has pixels.
    pub open_windows: Vec<(u64, usize)>,
    /// Windows that are on their way out of sight.
    pub ghosts: Vec<Ghost>,
    pub preview: Preview,
    pub pointer: Pointer,
    pub pointer_shape: pointer::Shape,
    pub hover_sign: Option<(u64, Sign)>,
    pub hover_top: Option<topbar::Hit>,
    /// Whether the Windows key is held, and nothing else was done with it.
    pub windows_key: Option<bool>,
    /// The window that was told last where the pointer is.
    pub told: Option<u64>,
    /// The bars are shown over a full screen window for a while.
    pub is_peeking: bool,
    /// Whether the bars were away when they were looked at last.
    pub was_bare: bool,
    pub cards: Cards,
    /// Whether a card was moving, so that its last step gets shown.
    pub cards_moved: bool,
    /// When the live wallpaper moved last.
    pub lived: u64,
    /// When someone last used a key or the mouse.
    pub touched: u64,
    pub guard: Guard,
    pub is_done: bool,
}

impl Desktop {
    pub fn new(size: (i32, i32)) -> Self {
        let guard = Guard::new();
        let choices = Choices::load();
        let backdrop = Backdrop::load(&choices, size);
        let look = choices.look(backdrop.seed);
        let scheme = Scheme::new(look);
        let layout = taskbar::layout(size, &choices, &[]);
        let mut desktop = Self {
            size,
            scene: Scene::new(size),
            windows: Vec::new(),
            programs: Vec::new(),
            last_id: 0,
            mouse: Mouse::default(),
            drag: Drag::Nothing,
            last_click: (0, 0, 0),
            switcher: None,
            copied: None,
            messages: Messages::default(),
            island: Island::new(),
            status: Status::read(None),
            status_read: uno::uptime(),
            choices,
            look,
            scheme,
            backdrop,
            layout,
            taskbar: Taskbar::new(),
            panel: None,
            open_windows: Vec::new(),
            ghosts: Vec::new(),
            preview: Preview::new(),
            pointer: Pointer::new(),
            pointer_shape: pointer::Shape::Arrow,
            hover_sign: None,
            hover_top: None,
            windows_key: None,
            told: None,
            is_peeking: false,
            was_bare: false,
            cards: Cards::new(),
            cards_moved: false,
            lived: 0,
            touched: uno::uptime(),
            guard,
            is_done: false,
        };
        desktop.backdrop.redraw_shapes(&desktop.scheme);
        if let Some(problem) = desktop.backdrop.problem.take() {
            desktop.say(None, problem.into());
        }
        desktop
    }

    /// Tells something in the island, and keeps it in the notifications.
    pub fn say(&mut self, app: Option<usize>, text: String) {
        let now = uno::uptime();
        self.messages.add(app, text.clone(), now);
        self.island.show(app, text, now);
        self.damage_topbar();
        self.damage_panel();
    }

    pub fn top_layout(&self) -> topbar::Layout {
        let new = self.messages.new_count();
        let number = self.choices.battery_number;
        topbar::layout(self.size, &self.status, &self.island, new, number)
    }

    pub fn damage_topbar(&mut self) {
        let bar = self.topbar_area();
        self.scene.damage(bar, layer::TOPBAR);
    }

    /// The taskbar and the label above its icons.
    pub fn damage_taskbar(&mut self) {
        let bar = self.layout.bar;
        self.scene.damage(bar, layer::TASKBAR);
        let above = Area::new(bar.x, bar.y - 56, bar.width, 56);
        self.scene.damage(above, layer::TASKBAR);
    }

    /// Windows were opened, closed, hidden or raised.
    pub fn windows_changed(&mut self) {
        self.open_windows = self
            .windows
            .iter()
            .filter(|window| window.memory.is_some())
            .map(|window| (window.id, window.app))
            .collect();
        self.open_windows.sort_unstable();
        self.taskbar.set_running(&self.windows);
        self.arrange_taskbar();
        self.damage_topbar();
        self.damage_panel();
    }

    pub fn arrange_taskbar(&mut self) {
        self.layout = taskbar::layout(self.size, &self.choices, &self.taskbar.running);
        let active = self.active().map(|window| window.app);
        self.taskbar.follow(&self.layout, active);
        self.damage_taskbar();
    }

    /// Takes over new choices: wallpaper, colors and pinned apps.
    pub fn choose(&mut self, choices: Choices) {
        if choices == self.choices {
            return;
        }
        if choices.save().is_err() {
            self.say(None, "cannot keep your choices".into());
        }
        self.take_choices(choices);
    }

    /// Shows them, without keeping them.
    pub fn take_choices(&mut self, choices: Choices) {
        let is_other_picture = choices.wallpaper != self.choices.wallpaper;
        self.choices = choices;
        if is_other_picture {
            self.backdrop = Backdrop::load(&self.choices, self.size);
            if let Some(problem) = self.backdrop.problem.take() {
                self.say(None, problem.into());
            }
        }
        self.apply_look();
        self.arrange_taskbar();
    }

    fn apply_look(&mut self) {
        let look = self.choices.look(self.backdrop.seed);
        if look != self.look {
            self.look = look;
            self.scheme = Scheme::new(look);
            if let Some(door) = &mut self.guard.door {
                door.follow(look);
            }
            for window in &self.windows {
                window.tell(Event::Look(look));
            }
        }
        self.backdrop.redraw_shapes(&self.scheme);
        self.scene.everything();
        for pane in [
            &mut self.scene.taskbar,
            &mut self.scene.panel,
            &mut self.scene.switcher,
            &mut self.scene.topbar,
            &mut self.scene.preview,
        ] {
            pane.is_stale = true;
        }
    }

    pub fn turn_off(&mut self) {
        let error = system::turn_off();
        self.say(None, alloc::format!("this did not work: {error}"));
    }

    pub fn restart(&mut self) {
        let error = system::restart();
        self.say(None, alloc::format!("this did not work: {error}"));
    }
}
