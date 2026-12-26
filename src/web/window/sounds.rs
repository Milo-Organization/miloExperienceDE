//! What plays on the pages: finds the elements for it, and does what their controls say.

use super::controls::{self, Controls, Part};
use super::draw;
use super::view::View;
use crate::css::style::Style;
use crate::pages::address::Address;
use crate::pages::tree::{Id, Tree, atom};
use crate::paint::Shape;
use crate::paint::surface::Surface;
use crate::script::runner::{Given, Task};
use crate::sound;
use crate::sound::player::Player;
use crate::{Browser, FRAME, LOAD, Target};
use alloc::collections::btree_map::Entry;
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;
use uno::Error;
use uno::drawing::Area;
use uno::keys;
use uno::screen::KeyEvent;

/// How often to look while something plays, in milliseconds.
const PLAYING: u64 = 60;
/// How long films show their controls after the mouse moved, in milliseconds.
const SHOWN: u64 = 2500;
/// How far the arrow keys go, in milliseconds.
const STEP: u64 = 5000;

/// The addresses of the files that an element can play, as the page wants them.
fn choices(tree: &Tree, id: Id, base: &Address) -> Vec<Arc<str>> {
    let whole = |address: &str| {
        let address = address.trim();
        if ["data:", "blob:"]
            .iter()
            .any(|kind| address.starts_with(kind))
        {
            return Some(address.into());
        }
        Some(base.join(address)?.to_string().into())
    };
    let own = tree.element(id).and_then(|element| element.get("src"));
    if let Some(address) = own {
        let address = Some(address).filter(|address| !address.trim().is_empty());
        return address.and_then(whole).into_iter().collect();
    }
    let sources = tree.children(id).filter_map(|id| tree.element(id));
    let sources = sources.filter(|element| {
        let kind = element.get("type").unwrap_or("");
        element.is("source") && (kind.is_empty() || sound::can_play(kind))
    });
    let addresses = sources.filter_map(|element| element.get("src"));
    addresses.filter_map(whole).collect()
}

impl View {
    /// The page wants to play something with an element, even if it is not to be seen.
    pub fn know_sound(&mut self, id: Id) -> &mut Player {
        if let Entry::Vacant(place) = self.sounds.players.entry(id) {
            let document = self.document.as_ref();
            let element = document.and_then(|document| document.tree.element(id));
            let is = |name: &str| element.is_some_and(|element| element.has(name));
            let is_film = element.is_some_and(|element| element.is("video"));
            place.insert(Player::new(is("muted"), is_film));
            self.sounds.seen = None;
        }
        self.find_sounds();
        self.sounds.players.entry(id).or_default()
    }

    /// Looks for elements that play something.
    fn find_sounds(&mut self) {
        let Some(document) = &self.document else {
            return;
        };
        let tree = &document.tree;
        if self.sounds.seen == Some(tree.version) {
            return;
        }
        self.sounds.seen = Some(tree.version);
        let kinds = [atom("audio"), atom("video")];
        if !kinds.iter().any(|kind| tree.names.contains_key(kind)) {
            return;
        }
        for id in 0..tree.nodes.len() {
            let Some(element) = tree
                .element(id)
                .filter(|element| kinds.contains(&element.name))
            else {
                continue;
            };
            let is_shown = tree.is_shown(id);
            if !is_shown && !self.sounds.players.contains_key(&id) {
                continue;
            }
            let is_muted = element.has("muted");
            let player = self.sounds.players.entry(id);
            let player = player.or_insert_with(|| Player::new(is_muted, element.is("video")));
            let choices = choices(tree, id, &document.base);
            if player.choices() != choices {
                player.set_choices(choices);
            }
            if player.may_start && element.has("autoplay") && !player.choices().is_empty() {
                // Pages only make noise by themselves if someone does something there.
                player.may_start = false;
                if self.has_acted || player.is_muted {
                    player.play();
                }
            }
            if player.was_shown && !is_shown {
                player.stop();
            }
            player.was_shown = is_shown;
        }
    }

    /// Goes on with everything that plays. Returns whether something looks different.
    fn step_sounds(&mut self) -> bool {
        self.find_sounds();
        if self.sounds.players.is_empty() {
            return false;
        }
        let Some(document) = &self.document else {
            return false;
        };
        let has = |id: Id, name: &str| {
            let element = document.tree.element(id);
            element.is_some_and(|element| element.has(name))
        };
        for (&id, player) in &mut self.sounds.players {
            player.repeat(has(id, "loop"));
        }
        let wants_early = |id: Id| {
            let element = document.tree.element(id);
            element.is_none_or(|element| element.get("preload") != Some("none"))
        };
        let news = self.sounds.step(&self.address, wants_early);
        let mut is_changed = false;
        for (&id, player) in &mut self.sounds.players {
            let has_controls = has(id, "controls");
            is_changed |= has_controls && player.looks_new() && player.shows_controls;
            if player.is_film {
                self.must_arrange |= player.takes_size();
                let shows =
                    !player.is_on() || player.held.is_some() || uno::uptime() < player.shown_until;
                is_changed |= has_controls && player.shows_controls != shows;
                player.shows_controls = shows;
            }
        }
        self.sounds.untold.extend(news);
        if self
            .scripts
            .as_ref()
            .is_some_and(|scripts| scripts.is_reading())
        {
            return is_changed;
        }
        for (id, kinds) in core::mem::take(&mut self.sounds.untold) {
            for kind in kinds {
                let given = Vec::from([Given::Text(kind.to_string())]);
                self.tell(Task::Event("sound", Some(id), given));
            }
        }
        is_changed
    }

    /// Where something that plays is in the window.
    fn area_of_sound(&self, node: Id) -> Option<Area> {
        let mut items = self.list.items.iter();
        let is_it =
            |shape: &Shape| matches!(shape, Shape::Sound(id) | Shape::Film(id) if *id == node);
        let item = items.find(|item| is_it(&item.shape))?;
        Some(
            item.area
                .moved(0, item.hold.shift(self.scroll) - self.scroll),
        )
    }

    /// Where the controls of an element are in the window.
    fn controls(&self, node: Id) -> Option<Controls> {
        let mut area = self.area_of_sound(node)?;
        let player = self.sounds.players.get(&node)?;
        if player.is_film {
            area = controls::on_film(area);
        }
        Some(Controls::new(area, &player.condition()))
    }

    /// Films that have a new picture, and where they are in the window. Those that
    /// nobody can see get none.
    fn new_pictures(&mut self, is_open: bool) -> Vec<Area> {
        let mut news = Vec::new();
        let window = Area::new(0, 0, self.window.width, self.window.height);
        let films = self
            .sounds
            .players
            .iter()
            .filter(|(_, player)| player.is_film);
        let films: Vec<Id> = films.map(|(&id, _)| id).collect();
        for id in films {
            let area = self.area_of_sound(id).map(|area| area.overlap(&window));
            let area = area.filter(|area| is_open && !area.is_empty());
            let Some(player) = self.sounds.players.get_mut(&id) else {
                continue;
            };
            match area {
                None => player.look_away(),
                Some(area) if player.has_new_picture() => news.push(area),
                Some(_) => {}
            }
        }
        news
    }

    pub fn draw_film_controls(&self, surface: &mut Surface, node: Id, area: Area) {
        let element = self
            .document
            .as_ref()
            .and_then(|document| document.tree.element(node));
        let player = self.sounds.players.get(&node);
        let Some(player) = player.filter(|player| player.shows_controls) else {
            return;
        };
        if element.is_some_and(|element| element.has("controls")) {
            self.draw_own_controls(surface, player, true, controls::on_film(area));
        }
    }

    pub fn draw_controls(&self, surface: &mut Surface, node: Id, style: &Style, area: Area) {
        let nothing = Player::default();
        let player = self.sounds.players.get(&node).unwrap_or(&nothing);
        // Text is bright where everything else is dark.
        let [_, red, green, blue] = style.text.color.0.to_be_bytes();
        let is_dark = u32::from(red) + u32::from(green) + u32::from(blue) > 3 * 140;
        self.draw_own_controls(surface, player, is_dark, area);
    }

    fn draw_own_controls(&self, surface: &mut Surface, player: &Player, is_dark: bool, area: Area) {
        let mut condition = player.condition();
        condition.place = player.held.unwrap_or(condition.place);
        let volume = if player.is_muted { 0 } else { player.volume };
        let controls = Controls::new(area, &condition);
        let mut canvas = surface.canvas();
        controls.draw(&mut canvas, &condition, volume, is_dark, self.accent.0);
    }

    /// The address of the file that can be played there, and whether it is a film.
    pub fn sound_at(&self, x: i32, y: i32) -> Option<(Address, bool)> {
        let Some(Target::Sound(node)) = self.target_at(x, y) else {
            return None;
        };
        let player = self.sounds.players.get(&node)?;
        Some((Address::parse(player.file()?.0)?, player.is_film))
    }

    /// Starts or stops what an element plays.
    fn turn_sound(&mut self, node: Id) {
        let Some(player) = self.sounds.players.get_mut(&node) else {
            return;
        };
        if player.is_on() {
            player.stop();
        } else {
            if player.condition().has_failed {
                // Maybe it works now.
                let choices = player.choices().to_vec();
                player.set_choices(choices);
                self.sounds.forget_failed();
            }
            self.sounds.play(node);
        }
    }
}

impl Browser {
    /// Goes on with what plays, in all tabs.
    pub fn run_sounds(&mut self) {
        for (place, tab) in self.tabs.iter_mut().enumerate() {
            let Some(view) = &mut tab.view else {
                continue;
            };
            let was_playing = view.sounds.is_playing();
            let is_changed = view.step_sounds();
            // Tabs have a sign while something plays.
            self.is_dirty |= view.sounds.is_playing() != was_playing;
            self.is_dirty |= is_changed && place == self.now;
            let news = view.new_pictures(place == self.now);
            if place == self.now {
                self.films = news;
            }
        }
    }

    /// Draws only the films that have new pictures, because the rest is as it was.
    pub fn draw_films(&mut self, back: &mut Vec<u32>) -> Result<(), Error> {
        let films = core::mem::take(&mut self.films);
        let page = draw::page_area(self.room());
        let size = (self.window.width(), self.room().height);
        let view = self.tabs[self.now].view.as_ref();
        let is_alone = self.popup.is_none()
            && self.asking.is_none()
            && view.is_some_and(|view| view.open.is_none() && view.problem.is_none())
            && !matches!(self.hover.over(), Some(Target::Link(_)));
        for area in films {
            let area = area.moved(page.x, page.y).overlap(&page);
            let bar = draw::scroll_bar(self.room());
            if !is_alone || !bar.overlap(&area).is_empty() {
                // Other things can be on top of it.
                return self.draw(back);
            }
            if let Some(view) = &mut self.tabs[self.now].view {
                draw::draw_page(back, size, view, area);
            }
            let width = self.window.width();
            let from = (area.y * width + area.x) as usize;
            let rows = &back[from..];
            self.window.canvas().copy(area, rows, width as usize);
            self.window.show(area)?;
        }
        Ok(())
    }

    /// How long nothing has to happen for it.
    pub fn sound_rest(&self) -> u64 {
        let views = self.tabs.iter().filter_map(|tab| tab.view.as_ref());
        let rests = views.map(|view| match &view.sounds {
            sounds if sounds.is_showing() => FRAME,
            sounds if sounds.is_playing() || !sounds.streams.is_empty() => PLAYING,
            sounds if sounds.is_busy() => LOAD,
            _ => u64::MAX,
        });
        rests.min().unwrap_or(u64::MAX)
    }

    /// The button of the mouse went down on the page.
    pub fn press_sound(&mut self, under: Option<Target>) {
        let (x, y) = (self.pointer.0, self.pointer.1 - draw::TOP);
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        let Some(Target::Sound(node)) = under else {
            view.sounds.chosen = None;
            return;
        };
        view.sounds.chosen = Some(node);
        let mut part = view.controls(node).and_then(|c| c.part_at(x, y));
        let player = view.sounds.players.get(&node);
        if player.is_some_and(|player| player.is_film) {
            // A click on the pictures is enough.
            part = part.or(Some(Part::Play));
        }
        let Some((part, player)) = part.zip(view.sounds.players.get_mut(&node)) else {
            return;
        };
        match part {
            Part::Play => view.turn_sound(node),
            Part::Quiet => {
                player.is_muted = !player.is_muted && player.volume > 0;
                if player.volume == 0 {
                    player.volume = 1000;
                }
                player.apply();
            }
            Part::Line | Part::Volume => {
                view.sounds.held = Some((node, part));
                self.hold_sound();
            }
        }
        self.is_dirty = true;
    }

    /// Films show their controls when the mouse moves on them.
    pub fn show_controls(&mut self, under: Option<Target>) {
        if let Some(view) = &mut self.tabs[self.now].view
            && let Some(Target::Sound(node)) = under
            && let Some(player) = view.sounds.players.get_mut(&node)
        {
            player.shown_until = uno::uptime() + SHOWN;
        }
    }

    /// The mouse moves something on the controls while its button is down.
    pub fn hold_sound(&mut self) {
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        let Some((node, part)) = view.sounds.held else {
            return;
        };
        let along = view.controls(node).map(|c| c.along(part, self.pointer.0));
        let Some((along, player)) = along.zip(view.sounds.players.get_mut(&node)) else {
            return;
        };
        if part == Part::Volume {
            (player.volume, player.is_muted) = (along, false);
            player.apply();
        } else {
            let time = player.condition().time;
            player.held = time.map(|time| time * u64::from(along) / 1000);
        }
        self.is_dirty = true;
    }

    /// The button is up again.
    pub fn release_sound(&mut self) {
        if let Some(view) = &mut self.tabs[self.now].view
            && let Some((node, _)) = view.sounds.held.take()
            && let Some(player) = view.sounds.players.get_mut(&node)
            && let Some(place) = player.held.take()
        {
            player.go_to(place);
            self.is_dirty = true;
        }
    }

    /// Keys are for what someone clicked last. Returns whether this one was.
    pub fn press_for_sound(&mut self, key: KeyEvent) -> bool {
        let Some(view) = &mut self.tabs[self.now].view else {
            return false;
        };
        let Some(node) = view.sounds.chosen else {
            return false;
        };
        let is_plain = key.held & (KeyEvent::CONTROL | KeyEvent::ALT) == 0;
        let Some(player) = view.sounds.players.get_mut(&node).filter(|_| is_plain) else {
            return false;
        };
        let place = player.condition().place;
        match key.code {
            keys::LEFT => _ = player.go_to(place.saturating_sub(STEP)),
            keys::RIGHT => _ = player.go_to(place + STEP),
            _ if key.character == ' ' => view.turn_sound(node),
            _ => return false,
        }
        self.is_dirty = true;
        true
    }
}
