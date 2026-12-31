#![windows_subsystem = "windows"]
// Resource ids are passed to Windows as small integers in a pointer.
#![allow(clippy::manual_dangling_ptr)]
//! Firstlight, a fast and minimal Roblox launcher.

mod activity;
mod art;
mod config;
mod deploy;
mod discord;
mod flags;
mod game;
mod games;
mod launch;
mod net;
mod overlay;
#[cfg(feature = "preview")]
mod preview;
mod registry;
mod store;
mod ui;
mod unzip;
mod uri;
mod util;
mod watcher;
mod wifi;
mod win;

use config::{Settings, Splash, Target};
use launch::Request;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        util::log(format!("crash: {info}"));
        win::message(&format!("Firstlight ran into a problem and has to close.\n\n{info}"), true);
    }));
    win::com_init();
    let args: Vec<String> = std::env::args().skip(1).collect();

    #[cfg(feature = "preview")]
    if preview::run(&args) {
        return;
    }

    match args.first().map(String::as_str) {
        None => ui::app::run(),
        Some("--after-setup") => {
            // The copy that ran the setup needs a moment to close its window.
            std::thread::sleep(std::time::Duration::from_millis(600));
            ui::app::run();
        }
        Some("--uninstall") => uninstall(),
        Some("--launch") => {
            let target = match args.get(1).map(String::as_str) {
                Some("store") => Target::Store,
                Some("studio") => Target::Studio,
                _ => Target::Player,
            };
            start(Request { target, arg: args.get(2).and_then(|l| uri::sanitize(l)) });
        }
        Some(arg) => match launch::request_for(arg, &Settings::load()) {
            Some(req) => start(req),
            None => {
                util::log("ignored an argument that is not a Roblox link");
                ui::app::run();
            }
        },
    }
}

fn start(req: Request) {
    let outcome = if Settings::load().splash == Splash::Full {
        ui::splash::run(req)
    } else {
        launch::run(&req, &deploy::Progress::default())
            .inspect_err(|e| {
                util::log(format!("launch failed: {e:#}"));
                win::message(&format!("Roblox could not be started.\n\n{e:#}"), true);
            })
            .ok()
    };
    if let Some(o) = outcome {
        watcher::run(o);
    }
}

fn uninstall() {
    if !win::ask("Remove Firstlight?\n\nRoblox and Roblox Studio versions installed by Firstlight, your settings, your play time and the files in its mods folder are deleted. Links go back to the program that opened them before.") {
        return;
    }
    if !win::pids_of(deploy::exe_name(false)).is_empty() || !win::pids_of(deploy::exe_name(true)).is_empty() {
        win::message("Please close Roblox and Roblox Studio first.", true);
        return;
    }
    registry::uninstall_self();
    win::message("Firstlight is removed.", false);
}
