//! Stays in the tray while Roblox runs: flag verdicts, server location, play time, Discord,
//! and the update for next time once the game is closed.

use crate::activity::{Event, Parser};
use crate::config::{push_history, Session, Settings, State, Target};
use crate::discord::{Discord, Presence};
use crate::launch::Outcome;
use crate::util::{log, now, wide};
use crate::wifi::QuietWifi;
use crate::{deploy, flags, games, uri, win};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Held by the process that follows the running game.
pub const WATCHER: &str = "Firstlight-Watcher";

const TRAY: u32 = WM_APP + 1;
const REFRESH: u32 = WM_APP + 2;
const FINISHED: u32 = WM_APP + 3;

#[derive(Default, Clone)]
struct View {
    game: Option<Session>,
    balloon: Option<(String, String)>,
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static VIEW: Mutex<Option<View>> = Mutex::new(None);

fn view(f: impl FnOnce(&mut View)) {
    f(VIEW.lock().unwrap().get_or_insert_with(View::default));
    post(REFRESH);
}

fn post(msg: u32) {
    let h = WINDOW.load(SeqCst);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn run(o: Outcome) {
    let set = Settings::load();
    // One watcher is enough, and only the player writes the log lines we read.
    if o.target == Target::Studio || o.pid == 0 {
        return;
    }
    let Some(_single) = win::NamedMutex::acquire(WATCHER, 0) else { return };
    win::trim_memory();
    if !set.activity {
        follow(&o, &set);
        after_game(&o, &set);
        return;
    }
    let worker = std::thread::spawn(move || {
        follow(&o, &set);
        // The tray icon goes away with the game; the update continues quietly.
        post(FINISHED);
        if !STOP.load(SeqCst) {
            after_game(&o, &set);
        }
    });
    tray_loop();
    let _ = worker.join();
}

fn after_game(o: &Outcome, set: &Settings) {
    if o.target != Target::Player || !(set.prefetch || o.update_waiting) {
        return;
    }
    match deploy::prefetch(false) {
        // Forget the last check so that the next launch switches over.
        Ok(true) => {
            State::update(|s| s.player.checked = 0);
            log("the next version is ready");
        }
        Ok(false) => {}
        Err(e) => log(format!("could not prepare the next version: {e:#}")),
    }
    if set.clean {
        let freed = deploy::clean_versions();
        if freed > 0 {
            log(format!("removed old versions, {} freed", crate::util::fmt_size(freed)));
        }
    }
}

fn newest_log(dir: &Path, since: SystemTime) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.contains("_Player_") && !n.contains("CrashHandler") && n.ends_with(".log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.created().ok()?, e.path())))
        .filter(|(c, _)| *c >= since)
        .max_by_key(|(c, _)| *c)
        .map(|(_, p)| p)
}

/// Read the log as it grows until Roblox is closed.
fn follow(o: &Outcome, set: &Settings) {
    win::com_init();
    // A link that was handed to an open Roblox continues in the log that is already there.
    let since = if o.already_running { SystemTime::UNIX_EPOCH } else { o.started - Duration::from_secs(3) };
    let mut pid = o.pid;
    let mut badge = Badge::default();
    let mut wifi = QuietWifi::default();
    let exe = deploy::exe_path(&State::load().player.guid, false);
    let alive = |pid: &mut u32| {
        let all = win::pids_of(deploy::exe_name(false));
        if all.contains(pid) {
            return true;
        }
        // Roblox replaces its own process now and then.
        let still = if o.target == Target::Store { !all.is_empty() } else { win::in_use(&exe) };
        if let Some(&p) = all.last().filter(|_| still) {
            *pid = p;
        }
        still && !all.is_empty()
    };
    let mut path = None;
    for _ in 0..120 {
        badge.keep(pid, set);
        wifi.keep(set.quiet_wifi);
        path = newest_log(&o.logs, since);
        if path.is_some() || STOP.load(SeqCst) || !alive(&mut pid) {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let Some(mut path) = path else {
        log("no Roblox log appeared");
        return;
    };
    let opened = now();
    let mut live = Live::new(set);
    let current: Arc<Mutex<Option<Session>>> = Arc::default();
    let mut parser = Parser::default();
    let mut tail = Tail::open(&path);
    if o.already_running {
        tail.skip_to_end();
    }
    let mut checked = Instant::now();
    loop {
        for line in tail.lines() {
            match parser.feed(&line) {
                Some(Event::Flags(denied)) if !o.sent_flags.is_empty() => {
                    log(format!("Roblox refused {} of {} flags", denied.len(), o.sent_flags.len()));
                    flags::record(&o.sent_flags, denied);
                }
                Some(Event::Joined(g)) => {
                    let s = Session { place: g.place, universe: g.universe, job: g.job.clone(), joined: now(), private: g.private, ..Default::default() };
                    *current.lock().unwrap() = Some(s.clone());
                    view(|v| v.game = Some(s));
                    let (current, set) = (current.clone(), live.set.clone());
                    std::thread::spawn(move || describe(g.job, g.universe, g.ip, current, set));
                }
                Some(Event::Left) => {
                    finish(&current);
                }
                _ => {}
            }
        }
        if STOP.load(SeqCst) {
            break;
        }
        live.show(pid, opened, &current);
        if checked.elapsed() > Duration::from_secs(2) {
            checked = Instant::now();
            if !alive(&mut pid) {
                break;
            }
            live.reload();
            badge.keep(pid, &live.set);
            wifi.keep(live.set.quiet_wifi);
            // Roblox restarts itself now and then and continues in a new file.
            if let Some(newer) = newest_log(&o.logs, since).filter(|n| *n != path) {
                finish(&current);
                path = newer;
                tail = Tail::open(&path);
                parser = Parser::default();
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    finish(&current);
    // Dropping the connection clears the status; give Discord a moment to hear it.
    drop(live);
    std::thread::sleep(Duration::from_millis(300));
}

/// Settings that take effect while a game is running, and the Discord status that follows it.
struct Live {
    set: Settings,
    stamp: Option<SystemTime>,
    discord: Option<Discord>,
    shown: Option<Presence>,
}

impl Live {
    fn new(set: &Settings) -> Self {
        let mut l = Self { set: set.clone(), stamp: Settings::changed(), discord: None, shown: None };
        l.connect();
        l
    }

    fn connect(&mut self) {
        self.shown = None;
        self.discord = self.set.discord.then(|| Discord::start(&self.set.discord_app)).flatten();
    }

    fn reload(&mut self) {
        let stamp = Settings::changed();
        if stamp == self.stamp {
            return;
        }
        self.stamp = stamp;
        let new = Settings::load();
        let again = (new.discord, &new.discord_app) != (self.set.discord, &self.set.discord_app);
        self.set = new;
        if again {
            self.connect();
        }
    }

    fn show(&mut self, pid: u32, opened: u64, current: &Mutex<Option<Session>>) {
        let Some(d) = &self.discord else { return };
        let want = match current.lock().unwrap().as_ref() {
            // The name arrives a moment after the join. Do not flash a placeholder.
            Some(s) if s.name.is_empty() && now().saturating_sub(s.joined) < 5 => return,
            Some(s) => Presence::Game {
                name: s.name.clone(),
                creator: s.creator.clone(),
                icon: s.icon.clone(),
                since: s.joined,
                place: s.place,
                private: s.private,
                join: (self.set.discord_join && !s.private).then(|| uri::join_link(s.place, Some(&s.job))),
            },
            None => Presence::Menu { since: opened },
        };
        if self.shown.as_ref() != Some(&want) {
            d.set(pid, Some(want.clone()));
            self.shown = Some(want);
        }
    }
}

fn finish(current: &Mutex<Option<Session>>) {
    if let Some(mut s) = current.lock().unwrap().take() {
        s.seconds = now().saturating_sub(s.joined);
        push_history(s);
    }
    view(|v| v.game = None);
}

/// Look up name, icon and location, then tell the player.
fn describe(job: String, universe: u64, ip: String, current: Arc<Mutex<Option<Session>>>, set: Settings) {
    let region = if set.notify_region { games::region(&ip).ok() } else { None };
    let info = if universe != 0 { games::info(universe).ok() } else { None };
    let session = {
        let mut guard = current.lock().unwrap();
        let Some(s) = guard.as_mut().filter(|s| s.job == job) else { return };
        if let Some(i) = &info {
            s.name = i.name.clone();
            s.creator = i.creator.clone();
            s.icon = i.icon_url.clone();
        }
        s.region = region.clone().unwrap_or_default();
        s.clone()
    };
    view(|v| {
        v.game = Some(session.clone());
        if let Some(r) = region {
            let title = if session.name.is_empty() { "Roblox".to_string() } else { session.name.clone() };
            v.balloon = Some((title, format!("{} {r}", "Server:")));
        }
    });
}

/// Keeps the Firstlight icon on the game window, also after Roblox opened a new one.
#[derive(Default)]
struct Badge(Option<HWND>);

impl Badge {
    fn keep(&mut self, pid: u32, set: &Settings) {
        if !set.brand {
            return;
        }
        let Some(h) = win::main_window(pid).filter(|h| self.0 != Some(*h)) else { return };
        match win::brand(h, &std::env::current_exe().unwrap_or_default()) {
            Ok(()) => log("the Roblox window has the Firstlight icon"),
            Err(e) => log(format!("could not set the window icon: {e:#}")),
        }
        self.0 = Some(h);
    }
}

impl Drop for Badge {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            win::unbrand(h);
        }
    }
}

struct Tail {
    file: Option<File>,
    pos: u64,
    rest: Vec<u8>,
}

impl Tail {
    fn open(p: &Path) -> Self {
        Self { file: File::open(p).ok(), pos: 0, rest: Vec::new() }
    }

    fn skip_to_end(&mut self) {
        self.pos = self.file.as_ref().and_then(|f| f.metadata().ok()).map(|m| m.len()).unwrap_or(0);
    }

    /// Complete lines added since the last call.
    fn lines(&mut self) -> Vec<String> {
        let Some(f) = self.file.as_mut() else { return vec![] };
        let mut buf = Vec::new();
        if f.seek(SeekFrom::Start(self.pos)).is_err() {
            return vec![];
        }
        if let Ok(n) = f.take(4 << 20).read_to_end(&mut buf) {
            self.pos += n as u64;
        }
        self.rest.extend(buf);
        let Some(end) = self.rest.iter().rposition(|&b| b == b'\n') else { return vec![] };
        let done: Vec<u8> = self.rest.drain(..=end).collect();
        String::from_utf8_lossy(&done).lines().map(str::to_string).collect()
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

fn copy_text(dst: &mut [u16], s: &str) {
    let max = dst.len() - 1;
    let mut n = 0;
    for u in s.encode_utf16().take(max) {
        dst[n] = u;
        n += 1;
    }
    dst[n] = 0;
}

fn tray_loop() {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("FirstlightTray");
        let wc = WNDCLASSW { lpfnWndProc: Some(tray_proc), hInstance: inst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(Default::default(), class, w!("Firstlight"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(inst.into()), None) else { return };
        let mut d = icon_data(hwnd);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = TRAY;
        d.hIcon = LoadIconW(Some(inst.into()), PCWSTR(1 as *const u16)).unwrap_or_default();
        copy_text(&mut d.szTip, "Firstlight");
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
        WINDOW.store(hwnd.0 as isize, SeqCst);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        WINDOW.store(0, SeqCst);
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        TRAY => {
            let ev = lp.0 as u32 & 0xFFFF;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                menu(hwnd);
            }
        }
        REFRESH => {
            let (game, balloon) = {
                let mut g = VIEW.lock().unwrap();
                let v = g.get_or_insert_with(View::default);
                (v.game.clone(), v.balloon.take())
            };
            let mut d = icon_data(hwnd);
            d.uFlags = NIF_TIP;
            let tip = match game {
                Some(s) if !s.name.is_empty() => format!("{}\n{}", s.name.chars().take(80).collect::<String>(), s.region),
                _ => "Firstlight".into(),
            };
            copy_text(&mut d.szTip, &tip);
            if let Some((title, text)) = balloon {
                d.uFlags |= NIF_INFO;
                d.dwInfoFlags = NIIF_USER | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
                copy_text(&mut d.szInfoTitle, &title);
                copy_text(&mut d.szInfo, &text);
            }
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
        FINISHED => {
            let _ = DestroyWindow(hwnd);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe fn menu(hwnd: HWND) {
    let game = VIEW.lock().unwrap().as_ref().and_then(|v| v.game.clone());
    let Ok(m) = CreatePopupMenu() else { return };
    let add = |id: usize, text: &str, on: bool| {
        let s = wide(text);
        let _ = AppendMenuW(m, if on { MF_STRING } else { MF_STRING | MF_GRAYED }, id, PCWSTR(s.as_ptr()));
    };
    if let Some(s) = &game {
        add(9, if s.name.is_empty() { "Roblox" } else { &s.name }, false);
        if !s.region.is_empty() {
            add(9, &format!("{} {}", "Server:", s.region), false);
        }
        if !s.private {
            add(1, "Copy a link to this server", true);
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
    }
    add(2, "Open Firstlight", true);
    add(3, "Stop watching", true);
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let _ = SetForegroundWindow(hwnd);
    let pick = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, None, hwnd, None);
    let _ = DestroyMenu(m);
    match pick.0 {
        1 => {
            if let Some(s) = game {
                win::set_clipboard(&uri::join_link(s.place, Some(&s.job)));
            }
        }
        2 => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).spawn();
            }
        }
        3 => {
            STOP.store(true, SeqCst);
            let _ = DestroyWindow(hwnd);
        }
        _ => {}
    }
}
