//! miloExperienceDE, the desktop of miloOS: windows of other programs, a floating
//! taskbar, a top bar, panels of glass and the pointer.
//!
//! Programs with windows use `uno::windows`, and one that crashes only loses its
//! own window.
//!
//! Build with:
//!   cargo build --release --target x86_64-unknown-none

#![no_std]
#![no_main]

extern crate alloc;

use desktop::{Desktop, FRAME};
use uno::channels::Offer;
use uno::screen::{self, Wait};
use uno::windows;

mod apps;
mod asking;
mod cards;
mod choices;
mod controls;
mod desktop;
mod door;
mod glass;
mod info;
mod launcher;
mod message;
mod milo;
mod month;
mod notices;
mod panel;
mod picture;
mod pointer;
mod power;
mod quick;
mod scene;
mod spark;
mod status;
mod style;
mod switcher;
mod taskbar;
mod topbar;
mod wallpaper;
mod window;

uno::program!(main);

#[global_allocator]
static HEAP: uno::Heap = uno::Heap::new();

fn main(argument: &str) {
    let offer = match Offer::new(windows::NAME) {
        Ok(offer) => offer,
        Err(_) => {
            uno::println!("the desktop is running already");
            uno::exit(1);
        }
    };
    let (width, height) = uno::screen_size();
    if width < 320 || height < 200 {
        uno::println!("the desktop needs a screen with at least 320x200 pixels");
        uno::exit(1);
    }
    let mut desktop = Desktop::new((width as i32, height as i32));
    if let Ok(mouse) = uno::mouse::read_within(desktop.mouse, 0) {
        desktop.mouse = mouse;
    }
    // From here on, Control and C is for the windows.
    let _ = screen::read_event_within(0);
    desktop.begin(argument);
    run(&mut desktop, &offer);
}

fn run(desktop: &mut Desktop, offer: &Offer) {
    let mut last = uno::uptime();
    let mut was_moving = false;
    while !desktop.is_done {
        let now = uno::uptime();
        // After a sleep, nothing has moved yet.
        let passed = if was_moving {
            (now - last).min(64) as u32
        } else {
            FRAME as u32
        };
        last = now;
        let mut sleep = desktop.step(passed);
        was_moving = sleep <= FRAME;
        desktop.draw();
        if was_moving {
            sleep = sleep.saturating_sub(uno::uptime() - now).max(1);
        }
        wait(desktop, offer, sleep);
        desktop.follow_question();
        desktop.accept(offer);
        desktop.read_requests();
        while !desktop.is_done
            && let Ok(key) = screen::read_event_within(0)
        {
            desktop.touched = uno::uptime();
            desktop.press(key);
        }
        while let Ok(mouse) = uno::mouse::read_within(desktop.mouse, 0) {
            desktop.touched = uno::uptime();
            desktop.move_mouse(mouse);
        }
        desktop.end_programs();
    }
    uno::clear_screen();
}

/// Sleeps until something happens, or for a time.
fn wait(desktop: &Desktop, offer: &Offer, milliseconds: u64) {
    let mut all = alloc::vec![
        Wait::keys(),
        Wait::mouse(desktop.mouse),
        offer.input(),
        desktop.next_question(),
    ];
    all.extend(desktop.windows.iter().map(|window| window.channel.input()));
    all.extend(
        desktop
            .programs
            .iter()
            .map(|started| started.program.ended()),
    );
    let _ = Wait::any(&all, milliseconds);
}
