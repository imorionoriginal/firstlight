//! From click to running game.

use crate::config::{Flags, Priority, Settings, State, Target};
use crate::deploy::{self, Progress, Stage};
use crate::util::{self, log, now};
use crate::{flags, game, overlay, registry, store, uri, win};
use anyhow::{anyhow, bail, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use windows::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS};

/// A confirmed version is trusted this long in turbo mode.
const TRUST: u64 = 30 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub target: Target,
    pub arg: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub target: Target,
    pub pid: u32,
    pub logs: PathBuf,
    pub started: SystemTime,
    /// Flags that were in the file Roblox is reading right now.
    pub sent_flags: Vec<String>,
    /// Roblox was already open, so somebody else is already watching it.
    pub already_running: bool,
    pub update_waiting: bool,
}

/// Decide what a command-line argument means.
pub fn request_for(arg: &str, set: &Settings) -> Option<Request> {
    let low = arg.to_ascii_lowercase();
    if low.ends_with(".rbxl") || low.ends_with(".rbxlx") {
        return Path::new(arg).is_file().then(|| Request { target: Target::Studio, arg: Some(arg.to_string()) });
    }
    let link = uri::sanitize(arg)?;
    let target = if low.starts_with("roblox-studio") {
        Target::Studio
    } else if set.web_links == Target::Store && store::find().is_some() {
        Target::Store
    } else {
        Target::Player
    };
    Some(Request { target, arg: Some(link) })
}

pub fn run(req: &Request, p: &Progress) -> Result<Outcome> {
    let set = Settings::load();
    match req.target {
        Target::Store => run_store(req, &set, p),
        Target::Player => run_managed(req, &set, p, false),
        Target::Studio => run_managed(req, &set, p, true),
    }
}

fn run_managed(req: &Request, set: &Settings, p: &Progress, studio: bool) -> Result<Outcome> {
    let state = State::load();
    let current = state.install(studio).clone();
    let have = deploy::is_installed(&current.guid, studio);
    // Only our own copy matters here. The Store edition or another launcher has its own files.
    let running = have && win::in_use(&deploy::exe_path(&current.guid, studio));
    let mut guid = current.guid.clone();
    let mut update_waiting = false;

    // Files of a running game are never touched, and a recent answer does not need repeating.
    let fresh = have && (running || (set.turbo && now().saturating_sub(current.checked) < TRUST));
    if !fresh {
        p.set(Stage::Checking);
        let patience = Duration::from_millis(if have { 2500 } else { 15_000 });
        match deploy::latest(studio, patience) {
            Ok(rel) if have && rel.guid == current.guid => {
                deploy::commit(studio, &rel);
            }
            Ok(rel) if have && !deploy::is_installed(&rel.guid, studio) && set.play_first && deploy::is_hotfix(&current.version, &rel.version) => {
                log(format!("{} is a hotfix, updating after the game", rel.version));
                update_waiting = true;
            }
            Ok(rel) => {
                deploy::install(studio, &rel, p)?;
                guid = deploy::commit(studio, &rel).guid;
            }
            Err(e) if have => log(format!("version check failed, starting the installed one: {e:#}")),
            Err(e) => {
                log(format!("version check failed: {e:#}"));
                bail!("Could not reach Roblox. Check your internet connection.");
            }
        }
    }
    if p.cancelled() {
        bail!("cancelled");
    }

    p.set(Stage::Preparing);
    let exe = deploy::exe_path(&guid, studio);
    let dir = deploy::version_dir(&guid);
    if !running {
        if let Err(e) = overlay::sync(&guid, studio, set, &Flags::load(), &state) {
            // A broken mod must not keep anyone from playing.
            log(format!("modifications were skipped: {e:#}"));
        }
        if !studio {
            game::apply_edition(&set.game, false);
            registry::game_options(&exe, set);
        }
    }
    registry::keep_handlers(set);

    p.set(Stage::Launching);
    let args = match (&req.arg, studio) {
        (None, _) => String::new(),
        (Some(a), true) if !a.to_ascii_lowercase().starts_with("roblox-") => format!("-task EditFile -localPlaceFile \"{a}\""),
        (Some(a), _) => a.clone(),
    };
    let class = match set.priority {
        _ if studio => NORMAL_PRIORITY_CLASS,
        Priority::Normal => NORMAL_PRIORITY_CLASS,
        Priority::Above => ABOVE_NORMAL_PRIORITY_CLASS,
        Priority::High => HIGH_PRIORITY_CLASS,
    };
    if p.cancelled() {
        bail!("cancelled");
    }
    let started = SystemTime::now();
    let pid = win::spawn(&exe, &args, &dir, class)?;
    let ms = win::process_age_ms();
    log(format!("started {} (pid {pid}) after {ms} ms", exe.display()));
    State::update(|s| {
        s.launches += 1;
        // Launches that had to download something say nothing about launch speed.
        if p.down_total.load(std::sync::atomic::Ordering::Relaxed) == 0 && !running {
            s.last_launch_ms = ms;
        }
    });

    let sent_flags = std::fs::read_to_string(dir.join("ClientSettings").join("ClientAppSettings.json"))
        .ok()
        .and_then(|t| flags::parse(&t))
        .map(|m| m.into_iter().map(|(k, _)| k).collect())
        .unwrap_or_default();
    p.set(Stage::Waiting);
    Ok(Outcome { target: req.target, pid, logs: util::roblox_data().join("logs"), started, sent_flags, already_running: running, update_waiting })
}

fn run_store(req: &Request, set: &Settings, p: &Progress) -> Result<Outcome> {
    let Some(app) = store::find() else {
        store::open_store_page();
        return Err(anyhow!("The Microsoft Store version is not installed. Its store page was opened."));
    };
    p.set(Stage::Preparing);
    let before = win::pids_of(deploy::exe_name(false));
    let running = !before.is_empty();
    if !running {
        game::apply_edition(&set.game, true);
    }
    registry::keep_handlers(set);
    p.set(Stage::Launching);
    let link = req.arg.as_deref().and_then(uri::for_store);
    let started = SystemTime::now();
    store::launch(&app, link.as_deref())?;
    let ms = win::process_age_ms();
    log(format!("handed over to the Store app after {ms} ms"));
    State::update(|s| {
        s.launches += 1;
        s.last_launch_ms = ms;
    });
    p.set(Stage::Waiting);
    // The Store starts the game through a helper, so look for the process it leaves behind.
    let mut pid = 0;
    for _ in 0..60 {
        if let Some(&found) = win::pids_of(deploy::exe_name(false)).iter().find(|p| !before.contains(p)) {
            pid = found;
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    // No new process: the link went to a Roblox that was already open.
    if pid == 0 {
        pid = before.last().copied().unwrap_or(0);
    }
    Ok(Outcome { target: Target::Store, pid, logs: util::store_data().join("logs"), started, sent_flags: vec![], already_running: before.contains(&pid), update_waiting: false })
}

/// Block until the game shows its window, gives up its process or takes too long.
pub fn wait_for_window(o: &Outcome, p: &Progress) {
    for i in 0..300 {
        if p.cancelled() || win::main_window(o.pid).is_some() {
            break;
        }
        if i % 10 == 9 && !win::processes().iter().any(|x| x.0 == o.pid) {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}
