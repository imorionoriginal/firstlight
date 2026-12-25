//! The launch window: a sunrise whose sun is the progress bar.
//! Plain GDI, no graphics device to create, so it is on screen within milliseconds.

use crate::art::palette::*;
use crate::art::scene::{Pose, Scene};
use crate::art::{font, icons, Canvas};
use crate::deploy::{Progress, Stage};
use crate::launch::{self, Outcome, Request};
use crate::{util, win};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const W: i32 = 180;
pub const H: i32 = 100;

/// Everything the picture depends on.
pub struct View {
    pub t: f64,
    pub sun: f32,
    pub stage: Stage,
    pub fraction: f32,
    pub speed: f32,
    pub hover_close: bool,
}

pub fn draw(c: &mut Canvas, v: &View) {
    let downloading = matches!(v.stage, Stage::Downloading | Stage::Installing);
    let scene = Scene {
        t: v.t,
        sun: v.sun,
        sun_x: 0.62,
        horizon: 60,
        ground: 83,
        cat_x: 98,
        pose: if v.stage == Stage::Done { Pose::Curious } else { Pose::Watching },
        shade_top: 18,
        ..Default::default()
    };
    scene.render(c);
    font::draw(c, 8, 8, "firstlight", WHITE);
    for (y, row) in icons::CLOSE.iter().enumerate() {
        for (x, b) in row.bytes().enumerate() {
            if b == b'#' {
                c.set(W - 15 + x as i32, 8 + y as i32, if v.hover_close { WHITE } else { RAMP[8] });
            }
        }
    }
    let text = match v.stage {
        Stage::Starting | Stage::Preparing => "Getting ready",
        Stage::Checking => "Checking the version",
        Stage::Downloading => "Downloading",
        Stage::Installing => "Unpacking",
        Stage::Launching | Stage::Waiting => "Starting Roblox",
        Stage::Done => "Have fun",
        Stage::Failed => "That did not work",
    };
    font::draw(c, 8, H - 13, text, WHITE);
    if downloading {
        let p = format!("{}%", (v.fraction * 100.0) as i32);
        font::draw(c, W - 8 - font::width(&p), H - 13, &p, RAMP[9]);
        if v.stage == Stage::Downloading && v.speed > 0.1 {
            let s = format!("{:.0} MB/s", v.speed);
            font::draw(c, 8 + font::width(text) + 6, H - 13, &s, DIM);
        }
        c.rect(0, H - 1, W, 1, RAMP[2]);
        c.rect(0, H - 1, (W as f32 * v.fraction) as i32, 1, VIOLET);
    }
}

struct Shared {
    close: bool,
    hover: bool,
    unit: i32,
}

thread_local! {
    static SHARED: std::cell::RefCell<Shared> = const { std::cell::RefCell::new(Shared { close: false, hover: false, unit: 3 }) };
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at_close = || {
        let u = SHARED.with(|s| s.borrow().unit);
        let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32 / u, ((lp.0 >> 16) & 0xFFFF) as i16 as i32 / u);
        x > W - 22 && y < 21
    };
    match msg {
        WM_MOUSEMOVE => {
            let h = at_close();
            SHARED.with(|s| s.borrow_mut().hover = h);
        }
        WM_LBUTTONDOWN => {
            if at_close() {
                SHARED.with(|s| s.borrow_mut().close = true);
            } else {
                let _ = ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
            }
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => SHARED.with(|s| s.borrow_mut().close = true),
        WM_CLOSE => SHARED.with(|s| s.borrow_mut().close = true),
        WM_ERASEBKGND => return LRESULT(1),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe fn show(hwnd: HWND, c: &Canvas, unit: i32) {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: c.w,
            biHeight: -c.h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = GetDC(Some(hwnd));
    SetStretchBltMode(dc, COLORONCOLOR);
    StretchDIBits(dc, 0, 0, c.w * unit, c.h * unit, 0, 0, c.w, c.h, Some(c.px.as_ptr() as *const _), &info, DIB_RGB_COLORS, SRCCOPY);
    ReleaseDC(Some(hwnd), dc);
}

/// Launch on a worker thread and show the sunrise until the game's window is there.
pub fn run(req: Request) -> Option<Outcome> {
    let p = Arc::new(Progress::default());
    let worker = {
        let p = p.clone();
        std::thread::spawn(move || {
            win::com_init();
            let r = launch::run(&req, &p);
            match &r {
                Ok(o) => {
                    launch::wait_for_window(o, &p);
                    p.set(Stage::Done);
                }
                Err(_) => p.set(Stage::Failed),
            }
            r
        })
    };
    unsafe { animate(&p) };
    match worker.join().ok()? {
        Ok(o) => Some(o),
        Err(e) => {
            if !p.cancelled() {
                util::log(format!("launch failed: {e:#}"));
                win::message(&format!("Roblox could not be started.\n\n{e:#}"), true);
            }
            None
        }
    }
}

unsafe fn animate(p: &Progress) {
    let inst = GetModuleHandleW(None).unwrap_or_default();
    let class = w!("FirstlightSplash");
    let icon = LoadIconW(Some(inst.into()), PCWSTR(1 as *const u16)).unwrap_or_default();
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: inst.into(),
        lpszClassName: class,
        hIcon: icon,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    });
    let unit = (3.0 * GetDpiForSystem() as f32 / 96.0).round().max(2.0) as i32;
    SHARED.with(|s| s.borrow_mut().unit = unit);
    let (cw, ch) = (W * unit, H * unit);
    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    let a = mi.rcWork;
    let Ok(hwnd) = CreateWindowExW(
        WS_EX_APPWINDOW | WS_EX_LAYERED,
        class,
        w!("Firstlight"),
        WS_POPUP | WS_SYSMENU,
        (a.left + a.right - cw) / 2,
        (a.top + a.bottom - ch) / 2,
        cw,
        ch,
        None,
        None,
        Some(inst.into()),
        None,
    ) else {
        return;
    };
    let round = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);

    let mut canvas = Canvas::new(W, H);
    let start = Instant::now();
    let mut sun = -0.2f32;
    let mut speed = 0.0f32;
    let mut last_bytes = (0u64, Instant::now());
    let mut leaving: Option<Instant> = None;
    let mut shown = false;
    loop {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let stage = p.stage();
        let (close, hover) = SHARED.with(|s| (s.borrow().close, s.borrow().hover));
        if close && !p.cancelled() {
            p.cancel.store(true, Relaxed);
            leaving.get_or_insert(Instant::now());
        }
        let fraction = p.fraction();
        let goal = match stage {
            Stage::Downloading | Stage::Installing => -0.2 + 0.75 * fraction,
            Stage::Done => 0.8,
            Stage::Failed => -0.3,
            _ if p.unpack_total.load(Relaxed) > 0 => 0.6,
            _ => 0.5,
        };
        sun += (goal - sun) * if stage == Stage::Done { 0.12 } else { 0.05 };
        let dt = last_bytes.1.elapsed().as_secs_f32();
        if dt > 0.5 {
            let b = p.down_done.load(Relaxed);
            let v = b.saturating_sub(last_bytes.0) as f32 / dt / 1_048_576.0;
            speed = if speed == 0.0 { v } else { speed * 0.6 + v * 0.4 };
            last_bytes = (b, Instant::now());
        }
        draw(&mut canvas, &View { t: start.elapsed().as_secs_f64() + 1.0, sun, stage, fraction, speed, hover_close: hover });
        if !shown {
            shown = true;
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        show(hwnd, &canvas, unit);
        if matches!(stage, Stage::Done | Stage::Failed) {
            leaving.get_or_insert(Instant::now());
        }
        if let Some(t) = leaving {
            // Hold the finished sunrise for a moment, then fade.
            let hold = if stage == Stage::Done { 0.25 } else { 0.0 };
            let k = ((t.elapsed().as_secs_f32() - hold) / 0.2).clamp(0.0, 1.0);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (255.0 * (1.0 - k)) as u8, LWA_ALPHA);
            if k >= 1.0 {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let _ = DestroyWindow(hwnd);
}
