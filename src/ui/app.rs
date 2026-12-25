//! The main window: title bar, landscape, navigation and page switching.

use super::kit::*;
use super::paint::{rect, Align, Painter, Weight};
use crate::art::palette::*;
use crate::art::scene::{sky_at, Pose, Scene};
use crate::art::{icons, Canvas};
use crate::config::{Flags, SceneMode, Session, Settings, State, Target};
use crate::discord::{self, Discord, Presence};
use crate::store::StoreApp;
use crate::{config, deploy, game, registry, store, util, win};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, ValidateRect, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const W: f32 = 1000.0;
pub const H: f32 = 664.0;
const HERO: f32 = 333.0;
const STRIP: f32 = 126.0;
const TICK: f64 = 0.08;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Page {
    Home,
    Performance,
    Flags,
    Look,
    Activity,
    Settings,
}

pub const PAGES: [(Page, &str); 6] = [
    (Page::Home, "Home"),
    (Page::Performance, "Performance"),
    (Page::Flags, "Flags"),
    (Page::Look, "Look"),
    (Page::Activity, "Activity"),
    (Page::Settings, "Settings"),
];

/// One entry of "recently played": sessions of the same game merged.
pub struct Recent {
    pub last: Session,
    pub total: u64,
}

pub struct Setup {
    pub update: bool,
    pub player: bool,
    pub studio: bool,
    pub desktop: bool,
    pub import: bool,
    pub found: Option<(&'static str, usize)>,
}

pub struct App {
    pub kit: Kit,
    pub page: Page,
    pub y: f32,
    pub scroll: f32,
    scroll_goal: f32,
    content: f32,
    pub set: Settings,
    pub flags: Flags,
    pub state: State,
    pub history: Vec<Session>,
    pub recent: Vec<Recent>,
    /// What Roblox currently has in its own settings file.
    pub game: BTreeMap<String, String>,
    pub store: Option<StoreApp>,
    pub hz: u32,
    pub running: bool,
    pub setup: Option<Setup>,
    pub toast: Option<(String, f64)>,
    pub quit: bool,
    pub minimize: bool,
    pub hwnd: HWND,
    canvas: Canvas,
    scene: Scene,
    next_tick: f64,
    petted: Option<f64>,
    pub curious: bool,
    last_input: f64,
    launched: Option<f64>,
    pub hour: f32,
    // Page state.
    pub studio_flags: bool,
    pub query: String,
    pub editing: Option<(String, String)>,
    pub disk: Option<u64>,
    polled: f64,
    discord: Option<(String, Discord)>,
    menu: Presence,
}

pub fn merge_recent(history: &[Session]) -> Vec<Recent> {
    let mut out: Vec<Recent> = Vec::new();
    for s in history.iter().rev() {
        let same = |r: &&mut Recent| if s.universe != 0 { r.last.universe == s.universe } else { r.last.place == s.place };
        match out.iter_mut().find(same) {
            Some(r) => {
                r.total += s.seconds;
                if r.last.name.is_empty() {
                    r.last.name = s.name.clone();
                }
            }
            None => out.push(Recent { last: s.clone(), total: s.seconds }),
        }
    }
    out
}

impl App {
    pub fn new(p: Painter) -> Self {
        let history = config::load_history();
        let me = std::env::current_exe().unwrap_or_default();
        let set = Settings::load();
        let installed = util::installed_exe();
        let setup = (!util::is_portable() && me != installed).then(|| {
            let found = crate::flags::foreign()
                .into_iter()
                .find_map(|(n, p)| Some((n, crate::flags::parse(&std::fs::read_to_string(p).ok()?)?.len())))
                .filter(|f| f.1 > 0);
            Setup {
                update: installed.is_file(),
                player: set.handle_player,
                studio: set.handle_studio,
                desktop: true,
                import: found.is_some() && Flags::load().player.is_empty(),
                found,
            }
        });
        let mut app = Self {
            kit: Kit::new(p),
            page: Page::Home,
            y: 0.0,
            scroll: 0.0,
            scroll_goal: 0.0,
            content: 0.0,
            flags: Flags::load(),
            state: State::load(),
            recent: merge_recent(&history),
            history,
            game: game::read(),
            store: store::find(),
            hz: win::refresh_rate(),
            running: false,
            setup,
            toast: None,
            quit: false,
            minimize: false,
            hwnd: HWND::default(),
            canvas: Canvas::new(1, 1),
            scene: Scene::default(),
            next_tick: 0.0,
            petted: None,
            curious: false,
            last_input: 0.0,
            launched: None,
            hour: win::local_hour(),
            studio_flags: false,
            query: String::new(),
            editing: None,
            disk: None,
            polled: 0.0,
            discord: None,
            menu: discord::menu(),
            set,
        };
        app.poll();
        app
    }

    /// "In the main menu" while this window is open. The process that follows a game has priority.
    fn presence(&mut self) {
        let on = self.set.discord && !win::mutex_taken(crate::watcher::WATCHER);
        let id = &self.set.discord_app;
        if !on || self.discord.as_ref().is_some_and(|d| d.0 != *id) {
            self.discord = None;
        }
        if on && self.discord.is_none() {
            self.discord = Discord::start(id).map(|d| {
                d.set(std::process::id(), Some(self.menu.clone()));
                (id.clone(), d)
            });
        }
    }

    fn poll(&mut self) {
        self.presence();
        // Preview pictures do not depend on what happens to be open.
        self.running = !cfg!(feature = "preview") && !win::pids_of(deploy::exe_name(false)).is_empty();
        self.hour = win::local_hour();
        let state = State::load();
        if state.launches != self.state.launches || state.player.guid != self.state.player.guid || state.verdicts.time != self.state.verdicts.time {
            self.game = game::read();
        }
        self.state = state;
        let history = config::load_history();
        if history.len() != self.history.len() {
            self.recent = merge_recent(&history);
            self.history = history;
            self.kit.p.forget_pictures();
        }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), self.kit.time));
        let id = id("toast");
        self.kit.jump(id, 0.0);
    }

    pub fn go(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.scroll = 0.0;
            self.scroll_goal = 0.0;
            self.editing = None;
            self.kit.jump(id("page"), 0.0);
        }
    }

    pub fn launch(&mut self, target: Target, link: Option<String>) {
        let name = match target {
            Target::Player => "player",
            Target::Store => "store",
            Target::Studio => "studio",
        };
        let Ok(exe) = std::env::current_exe() else { return };
        let mut c = std::process::Command::new(exe);
        c.args(["--launch", name]);
        if let Some(l) = link {
            c.arg(l);
        }
        match c.spawn() {
            Ok(_) => self.launched = Some(self.kit.time),
            Err(e) => self.say(format!("Could not start: {e}")),
        }
    }

    /// The colour a piece of content fades in with after a page change.
    pub fn frame(&mut self) {
        let k = &mut self.kit;
        k.begin();
        k.p.begin(INK);
        if k.input.pressed || k.input.wheel != 0.0 || !k.input.keys.is_empty() {
            self.last_input = k.time;
        }
        if k.time - self.polled > 2.0 {
            self.polled = k.time;
            self.poll();
        }
        if let Some(at) = self.launched {
            if self.kit.time - at > 0.5 {
                self.launched = None;
                if self.set.close_on_launch {
                    self.quit = true;
                } else {
                    self.minimize = true;
                }
            }
        }

        let full = self.kit.ease(id("hero"), if self.page == Page::Home { HERO } else { STRIP }, 13.0).round();
        self.curious = false;
        let rise = self.kit.ease(id("page"), 1.0, 9.0);

        // Page content below the landscape.
        let area = rect(0.0, full, W, H - full);
        if self.page != Page::Home {
            let max = (self.content - area.h + 24.0).max(0.0);
            self.scroll_goal = (self.scroll_goal - self.kit.input.wheel * 90.0).clamp(0.0, max);
            if let Some(r) = self.kit.reveal.filter(|r| r.y > 60.0) {
                if r.y < area.y + 20.0 {
                    self.scroll_goal = (self.scroll_goal - (area.y + 20.0 - r.y)).max(0.0);
                } else if r.bottom() > H - 20.0 {
                    self.scroll_goal = (self.scroll_goal + r.bottom() - H + 40.0).min(max);
                }
            }
            let d = self.scroll_goal - self.scroll;
            if d.abs() > 0.5 {
                self.scroll += d * (1.0 - (-20.0 * self.kit.dt).exp());
                self.kit.moving = true;
            } else {
                self.scroll = self.scroll_goal;
            }
        }
        self.kit.set_clip(Some(area));
        let start = full + 18.0 + (1.0 - rise) * 14.0;
        self.y = start - self.scroll.round();
        let top = self.y;
        match self.page {
            Page::Home => self.home(),
            Page::Performance => self.performance(),
            Page::Flags => self.flag_list(),
            Page::Look => self.look(),
            Page::Activity => self.activity(),
            Page::Settings => self.settings(),
        }
        self.content = self.y - top + 18.0;
        if rise < 0.98 {
            // Fade without touching every widget: cover with the background colour.
            let a = ((1.0 - rise) * 255.0) as u32;
            self.kit.p.fill(area, (a << 24) | (INK & 0xFF_FFFF));
        }
        self.kit.set_clip(None);
        if self.page != Page::Home && self.content > area.h {
            let len = (area.h * area.h / self.content).max(36.0);
            let at = area.y + 6.0 + (area.h - 12.0 - len) * (self.scroll / (self.content - area.h + 24.0).max(1.0));
            self.kit.p.fill(rect(W - 9.0, at, 3.0, len), LINE_HI);
        }

        self.landscape(full);
        self.bar();
        self.toast_line();

        let drag = self.kit.input.pressed && !self.kit.claimed && self.kit.input.y < full;
        self.kit.end();
        if drag && !self.hwnd.is_invalid() {
            DRAG.with(|d| *d.borrow_mut() = true);
        }
    }

    fn landscape(&mut self, full: f32) {
        let scale = self.kit.p.scale;
        let unit = (3.0 * scale).round().max(1.0) / scale;
        let (cw, ch) = ((W / unit).ceil() as i32, (HERO / unit).round() as i32);
        let cat = self.scene.cat_rect();
        // On the strip the view moves down to the treetops, where the cat fits next to the title.
        let k = 1.0 - ((full - STRIP) / (HERO - STRIP)).clamp(0.0, 1.0);
        let top = full - ch as f32 * unit + (k * 13.0).round() * unit;
        let cat_box = rect(cat.0 as f32 * unit, top + cat.1 as f32 * unit, cat.2 as f32 * unit, cat.3 as f32 * unit);
        let c = self.kit.click(id("cat"), cat_box);
        if c.clicked {
            self.petted = Some(self.kit.time);
        }
        self.curious |= c.hover;
        let pet = self.petted.map(|p| (self.kit.time - p) as f32).filter(|p| *p < 2.4);

        if self.kit.time >= self.next_tick || self.canvas.w != cw || self.canvas.h != ch {
            self.next_tick = self.kit.time + TICK;
            if self.canvas.w != cw || self.canvas.h != ch {
                self.canvas = Canvas::new(cw, ch);
            }
            let (sun, moon) = match self.set.scene {
                SceneMode::Clock => sky_at(self.hour),
                SceneMode::Dawn => (0.42, false),
                SceneMode::Night => (0.62, true),
            };
            let s = &mut self.scene;
            s.t = self.kit.time;
            (s.sun, s.moon) = (sun, moon);
            s.horizon = ch * 66 / 100;
            s.ground = ch * 87 / 100;
            s.sun_x = 0.7;
            let goal = if self.page == Page::Home { cw * 66 / 100 } else { cw * 32 / 100 };
            let way = goal - s.cat_x;
            let running = way.abs() > 5;
            s.cat_x = if running { s.cat_x + way.signum() * 6 } else { goal };
            s.shade_top = 30;
            s.petted = pet;
            let aim = (self.kit.input.x.clamp(0.0, W) / W - 0.5) * 2.0;
            s.parallax += (aim - s.parallax) * 0.18;
            let idle = self.kit.time - self.last_input > 45.0;
            s.pose = if running {
                Pose::Running(way < 0)
            } else if self.curious || pet.is_some() {
                Pose::Curious
            } else if idle || (self.hour < 5.0 && self.set.scene != SceneMode::Dawn) {
                Pose::Asleep
            } else {
                Pose::Watching
            };
            self.scene.render(&mut self.canvas);
            // The horizon sits right behind the tabs there, so calm it down.
            if k > 0.0 {
                let first = (-top / unit) as i32;
                let rows = (full / unit) as i32;
                for y in first.max(0)..ch {
                    let depth = ((y - first) / 3 * 3) as f32 / rows as f32;
                    let a = k * (0.80 - depth * 0.55).max(0.0);
                    for x in 0..cw {
                        let i = (y * cw + x) as usize;
                        // Pull the bright sun towards violet first, or it turns grey under the shade.
                        let c = self.canvas.px[i];
                        let c = if (c >> 8) & 255 > (RAMP[6] >> 8) & 255 { mix(c, RAMP[6], k) } else { c };
                        self.canvas.px[i] = mix(c, INK, a);
                    }
                }
            }
        }
        self.kit.p.push_clip(rect(0.0, 0.0, W, full));
        self.kit.p.canvas(&self.canvas, 0.0, top, unit);

        let home = self.kit.ease(id("home-text"), (self.page == Page::Home) as u8 as f32, 12.0);
        if home > 0.05 {
            let y = 118.0 - (1.0 - home) * 40.0;
            let hello = match self.hour {
                h if !(5.0..22.5).contains(&h) => "Good night",
                h if h < 12.0 => "Good morning",
                h if h < 18.0 => "Good afternoon",
                _ => "Good evening",
            };
            let title = match &self.setup {
                Some(s) if s.update => "Update",
                Some(_) => "First light",
                None => hello,
            };
            let col = |a: f32, c: u32| (((a * 255.0) as u32) << 24) | (c & 0xFF_FFFF);
            self.kit.p.pixel_text(32.0, y, 4.0, title, col(home, WHITE));
            let line = self.status_line();
            self.kit.p.text(rect(33.0, y + 42.0, 460.0, 22.0), &line, 14.5, Weight::Regular, Align::Left, col(home, 0xFFDCD3EE));
        }
        if home < 0.95 {
            let title = PAGES.iter().find(|p| p.0 == self.page).map(|p| p.1).unwrap_or_default();
            if self.page != Page::Home {
                self.kit.p.pixel_text(32.0, 78.0 + home * 30.0, 3.0, title, WHITE);
            }
        }
        self.kit.p.pop_clip();
    }

    fn status_line(&self) -> String {
        if let Some(s) = &self.setup {
            return if s.update { "This copy replaces the installed one. Your settings stay." } else { "A fast, quiet way into Roblox." }.into();
        }
        if self.running {
            return "Roblox is running.".into();
        }
        match self.set.target {
            Target::Store => match &self.store {
                Some(s) => format!("Microsoft Store edition {}", s.version),
                None => "The Microsoft Store edition is not installed.".into(),
            },
            t => {
                let i = self.state.install(t == Target::Studio);
                let name = if t == Target::Studio { "Roblox Studio" } else { "Roblox" };
                if i.guid.is_empty() {
                    format!("{name} is downloaded on the first start.")
                } else {
                    format!("{name} {} is ready.", i.version)
                }
            }
        }
    }

    fn bar(&mut self) {
        let k = &mut self.kit;
        k.p.pixel_text(32.0, 24.0, 2.0, "firstlight", WHITE);
        if k.icon_button("close", rect(W - 52.0, 10.0, 40.0, 40.0), icons::CLOSE, 2.0, 0xFFCFC6E0, WHITE) {
            self.quit = true;
        }
        if k.icon_button("minimize", rect(W - 92.0, 10.0, 40.0, 40.0), icons::MINIMIZE, 2.0, 0xFFCFC6E0, WHITE) {
            self.minimize = true;
        }
        if self.setup.is_some() {
            return;
        }
        let widths: Vec<f32> = PAGES.iter().map(|p| k.p.measure(p.1, 13.5, Weight::Medium) + 26.0).collect();
        let mut x = W - 108.0 - widths.iter().sum::<f32>();
        let mut go = None;
        for (i, (page, name)) in PAGES.iter().enumerate() {
            let r = rect(x, 14.0, widths[i], 32.0);
            let c = k.click(id(("tab", i)), r);
            let on = self.page == *page;
            let h = k.ease(id(("tab-h", i)), if on { 1.0 } else { c.hover as u8 as f32 * 0.75 }, 18.0);
            k.p.text(r, name, 13.5, if on { Weight::Bold } else { Weight::Medium }, Align::Center, mix(0xFFB9AECB, WHITE, h));
            if on {
                let ux = k.ease(id("tab-x"), x + 13.0, 20.0);
                let uw = k.ease(id("tab-w"), widths[i] - 26.0, 20.0);
                k.p.fill(rect(ux, 44.0, uw, 3.0), VIOLET_HI);
            }
            if c.focused {
                k.p.fill(rect(x + 13.0, 49.0, widths[i] - 26.0, 2.0), WHITE);
            }
            if c.clicked {
                go = Some(*page);
            }
            x += widths[i];
        }
        if let Some(p) = go {
            self.go(p);
        }
    }

    fn toast_line(&mut self) {
        let Some((text, at)) = self.toast.clone() else { return };
        let age = self.kit.time - at;
        if age > 3.4 {
            self.toast = None;
            return;
        }
        let k = self.kit.ease(id("toast"), if age < 3.0 { 1.0 } else { 0.0 }, 14.0);
        let w = self.kit.p.measure(&text, 13.5, Weight::Medium) + 44.0;
        let r = rect((W - w) / 2.0, H - 64.0 * k + 8.0, w, 38.0);
        self.kit.p.notch(r, 2.0, WHITE);
        self.kit.p.text(r, &text, 13.5, Weight::Medium, Align::Center, INK);
    }

    pub fn tick(&mut self, dt: f32) {
        self.kit.dt = dt.min(0.05);
        self.kit.time += dt as f64;
    }

    fn wait(&self) -> f64 {
        if self.toast.is_some() || self.launched.is_some() {
            return 0.03;
        }
        (self.next_tick - self.kit.time).max(0.0)
    }
}

// ---------------------------------------------------------------------------------------------
// Window plumbing

#[derive(Default)]
struct Raw {
    input: Input,
    dirty: bool,
    dpi: Option<u32>,
    quit: bool,
    page_key: Option<usize>,
}

thread_local! {
    static RAW: RefCell<Raw> = RefCell::default();
    static DRAG: RefCell<bool> = const { RefCell::new(false) };
    static HAND: RefCell<bool> = const { RefCell::new(false) };
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let raw = |f: &mut dyn FnMut(&mut Raw)| {
        RAW.with(|r| {
            if let Ok(mut r) = r.try_borrow_mut() {
                r.dirty = true;
                f(&mut r);
            }
        })
    };
    let at = || {
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        ((lp.0 & 0xFFFF) as i16 as f32 / scale, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / scale)
    };
    match msg {
        WM_MOUSEMOVE => {
            let (x, y) = at();
            raw(&mut |r| (r.input.x, r.input.y) = (x, y));
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
        }
        WM_MOUSELEAVE => raw(&mut |r| {
            if !r.input.down {
                (r.input.x, r.input.y) = (-100.0, -100.0)
            }
        }),
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            let (x, y) = at();
            raw(&mut |r| {
                (r.input.x, r.input.y) = (x, y);
                r.input.down = true;
                r.input.pressed = true;
            });
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let (x, y) = at();
            raw(&mut |r| {
                (r.input.x, r.input.y) = (x, y);
                r.input.down = false;
                r.input.released = true;
            });
        }
        WM_MOUSEWHEEL => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            raw(&mut |r| r.input.wheel += d);
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wp.0 as u32) {
                raw(&mut |r| r.input.chars.push(c));
            }
        }
        WM_KEYDOWN => {
            let k = wp.0 as u16;
            raw(&mut |r| {
                r.input.ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                r.input.shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                r.input.keys.push(k);
                if r.input.ctrl && (0x31..=0x36).contains(&k) {
                    r.page_key = Some((k - 0x31) as usize);
                }
            });
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            let hand = HAND.with(|h| *h.borrow());
            SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok());
            return LRESULT(1);
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            let d = (wp.0 & 0xFFFF) as u32;
            raw(&mut |x| x.dpi = Some(d));
        }
        WM_PAINT => {
            let _ = ValidateRect(Some(hwnd), None);
            raw(&mut |_| {});
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_CLOSE => raw(&mut |r| r.quit = true),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

const CLASS: PCWSTR = w!("FirstlightWindow");

pub fn run() {
    unsafe {
        // A second start brings the first window forward.
        if let Some(h) = FindWindowW(CLASS, None).ok().filter(|_| !util::is_portable()) {
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
            return;
        }
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst.into(),
            lpszClassName: CLASS,
            hIcon: LoadIconW(Some(inst.into()), PCWSTR(1 as *const u16)).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let scale = GetDpiForSystem() as f32 / 96.0;
        let size = |s: f32| ((W * s).round() as i32, (H * s).round() as i32);
        let (cw, ch) = size(scale);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut mi);
        let a = mi.rcWork;
        let mut pos = ((a.left + a.right - cw) / 2, (a.top + a.bottom - ch) / 2);
        // Automated checks run the real window outside of the visible desktop.
        let hidden = std::env::var_os("FIRSTLIGHT_OFFSCREEN").is_some();
        if hidden {
            pos = (-30_000, -30_000);
        }
        let ex = if hidden { WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW } else { WS_EX_APPWINDOW };
        let Ok(hwnd) = CreateWindowExW(ex, CLASS, w!("Firstlight"), WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX, pos.0, pos.1, cw, ch, None, None, Some(inst.into()), None)
        else {
            return;
        };
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
        let border: u32 = 0x002B_1D21;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as *const _, 4);

        let make = |scale: f32| {
            let (w, h) = size(scale);
            Painter::for_window(hwnd, w as u32, h as u32, scale)
        };
        let painter = match make(scale) {
            Ok(p) => p,
            Err(e) => {
                win::message(&format!("Direct2D is not available: {e}"), true);
                return;
            }
        };
        let mut app = App::new(painter);
        app.hwnd = hwnd;
        app.frame();
        app.kit.p.end();
        let _ = ShowWindow(hwnd, if hidden { SW_SHOWNOACTIVATE } else { SW_SHOW });
        util::log(format!("window ready after {} ms", win::process_age_ms()));

        let mut last = Instant::now();
        loop {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    return;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let (dirty, dpi, quit) = RAW.with(|r| {
                let mut r = r.borrow_mut();
                let i = &mut app.kit.input;
                (i.x, i.y, i.down, i.ctrl, i.shift) = (r.input.x, r.input.y, r.input.down, r.input.ctrl, r.input.shift);
                i.pressed |= std::mem::take(&mut r.input.pressed);
                i.released |= std::mem::take(&mut r.input.released);
                i.wheel += std::mem::take(&mut r.input.wheel);
                i.chars.append(&mut r.input.chars);
                i.keys.append(&mut r.input.keys);
                if let Some(p) = r.page_key.take() {
                    if app.setup.is_none() {
                        app.go(PAGES[p].0);
                    }
                }
                (std::mem::take(&mut r.dirty), r.dpi.take(), r.quit)
            });
            if quit || app.quit {
                break;
            }
            if let Some(d) = dpi {
                let s = d as f32 / 96.0;
                let (w, h) = size(s);
                app.kit.p.resize(w as u32, h as u32, s);
            }
            let small = IsIconic(hwnd).as_bool();
            let wait = if small { 1.0 } else if app.kit.moving { 0.0 } else { app.wait() };
            let elapsed = last.elapsed().as_secs_f64();
            if !small && (dirty || app.kit.moving || elapsed >= wait) {
                last = Instant::now();
                app.tick(elapsed as f32);
                app.frame();
                if !app.kit.p.end() {
                    // Driver reset or remote session: build a new target and carry on.
                    if let Ok(p) = make(app.kit.p.scale) {
                        app.kit.p = p;
                    }
                }
                HAND.with(|h| {
                    if *h.borrow() != app.kit.hand {
                        *h.borrow_mut() = app.kit.hand;
                        let _ = SetCursor(LoadCursorW(None, if app.kit.hand { IDC_HAND } else { IDC_ARROW }).ok());
                    }
                });
                if std::mem::take(&mut app.minimize) {
                    let _ = ShowWindow(hwnd, SW_MINIMIZE);
                }
                if DRAG.with(|d| std::mem::take(&mut *d.borrow_mut())) {
                    let _ = ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
                    RAW.with(|r| r.borrow_mut().input.down = false);
                }
                if app.kit.moving {
                    // Vertical sync normally paces this; the sleep covers drivers that turn it off.
                    if last.elapsed() < Duration::from_millis(2) {
                        std::thread::sleep(Duration::from_millis(3));
                    }
                }
            } else {
                let ms = ((wait - elapsed).max(0.001) * 1000.0).ceil() as u32;
                MsgWaitForMultipleObjects(None, false, ms, QS_ALLINPUT);
            }
        }
        let _ = DestroyWindow(hwnd);
    }
}

impl App {
    /// Finish the setup panel: copy the program, register it, bring settings along.
    pub fn finish_setup(&mut self) {
        let Some(s) = self.setup.take() else { return };
        self.set.handle_player = s.player;
        self.set.handle_studio = s.studio;
        self.set.save();
        if s.import {
            if let Some((_, p)) = crate::flags::foreign().into_iter().next() {
                if let Some(m) = std::fs::read_to_string(p).ok().and_then(|t| crate::flags::parse(&t)) {
                    self.flags.player.extend(m);
                    self.flags.save();
                }
            }
        }
        match registry::install_self(s.player, s.studio, s.desktop) {
            Ok(exe) => {
                // Continue in the installed copy.
                if !util::is_portable() && std::process::Command::new(exe).arg("--after-setup").spawn().is_ok() {
                    self.quit = true;
                }
            }
            Err(e) => {
                self.say(format!("Setup failed: {e}"));
                self.setup = Some(s);
            }
        }
    }
}
