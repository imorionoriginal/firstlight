//! Developer commands (cargo feature `preview`): render pages to PNG without opening a window.

use crate::art::Canvas;
use crate::config::*;
use crate::deploy::{self, Progress, Stage};
use crate::ui::app::{App, PAGES};
use crate::ui::paint::Painter;
use crate::ui::splash;
use crate::{overlay, util};

pub fn run(a: &[String]) -> bool {
    let arg = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
    let num = |i: usize, d: f32| arg(i).parse::<f32>().unwrap_or(d);
    match arg(0) {
        // --page <name> <file> [scale] [scroll] [mouse x] [mouse y] [hour]
        "--page" => {
            let s = num(3, 1.0);
            let (w, h) = ((crate::ui::app::W * s) as u32, (crate::ui::app::H * s) as u32);
            let mut app = App::new(Painter::offscreen(w, h, s).unwrap());
            if arg(1) != "setup" {
                app.setup = None;
                if let Some(p) = PAGES.iter().find(|p| p.1.eq_ignore_ascii_case(arg(1))) {
                    app.go(p.0);
                }
            } else {
                app.setup = Some(crate::ui::app::Setup { update: false, player: true, studio: false, desktop: true, import: true, found: Some(("Voidstrap", 280)) });
            }
            app.hour = num(7, 9.0);
            (app.kit.input.x, app.kit.input.y) = (num(5, -100.0), num(6, -100.0));
            for i in 0..90 {
                app.tick(0.04);
                if i == 40 {
                    app.kit.input.wheel = -num(4, 0.0) / 90.0;
                }
                app.hour = num(7, 9.0);
                app.kit.input.pressed = i == 66 && arg(8) == "click";
                app.kit.input.released = i == 68 && arg(8) == "click";
                app.frame();
                std::thread::sleep(std::time::Duration::from_millis(12));
                app.kit.p.end();
            }
            let png = overlay::encode_png(w, h, &app.kit.p.pixels().unwrap());
            std::fs::write(arg(2), png).unwrap();
        }
        "--splash" => {
            let mut c = Canvas::new(splash::W, splash::H);
            let stage = match arg(1) { "down" => Stage::Downloading, "done" => Stage::Done, _ => Stage::Waiting };
            splash::draw(&mut c, &splash::View { t: 3.0, sun: num(3, 0.4), stage, fraction: num(4, 0.62), speed: 34.0, hover_close: false });
            let mut px = Vec::new();
            for y in 0..splash::H * 3 {
                for x in 0..splash::W * 3 {
                    let p = c.get(x / 3, y / 3);
                    px.extend([(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
                }
            }
            std::fs::write(arg(2), overlay::encode_png(splash::W as u32 * 3, splash::H as u32 * 3, &px)).unwrap();
        }
        // --movie <banner|launch|kuro> <file>: raw RGB frames, preceded by width, height and count.
        "--movie" => {
            let frames = match arg(1) {
                "banner" => film::banner(),
                "launch" => film::launch(),
                _ => film::kuro(),
            };
            let mut out = Vec::new();
            for n in [frames[0].w as u32, frames[0].h as u32, frames.len() as u32] {
                out.extend(n.to_le_bytes());
            }
            for p in frames.iter().flat_map(|c| &c.px) {
                out.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
            }
            std::fs::write(arg(2), out).unwrap();
        }
        // --card <file> <scale> <text file>: the still pictures of the README.
        "--card" => {
            let spec = std::fs::read_to_string(arg(3)).unwrap();
            let c = film::card(&spec);
            let z = num(2, 3.0) as i32;
            let mut px = Vec::new();
            for y in 0..c.h * z {
                for x in 0..c.w * z {
                    let p = c.get(x / z, y / z);
                    px.extend([(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
                }
            }
            std::fs::write(arg(1), overlay::encode_png((c.w * z) as u32, (c.h * z) as u32, &px)).unwrap();
        }
        "--logo" => std::fs::write(arg(1), crate::overlay::portrait_png()).unwrap(),
        "--install-only" => {
            let studio = arg(1) == "studio";
            let r = deploy::latest(studio, std::time::Duration::from_secs(10)).and_then(|rel| {
                deploy::install(studio, &rel, &Progress::default())?;
                deploy::commit(studio, &rel);
                Ok(())
            });
            if let Err(e) = r {
                util::log(format!("ERROR {e:#}"));
            }
        }
        "--sync-only" => {
            let s = State::load();
            if let Err(e) = overlay::sync(&s.player.guid, false, &Settings::load(), &Flags::load(), &s) {
                util::log(format!("ERROR {e:#}"));
            }
        }
        _ => return false,
    }
    true
}

/// Pictures for the README, made with the same art as the program.
mod film {
    use crate::art::palette::*;
    use crate::art::scene::{Pose, Scene};
    use crate::art::{font, Canvas};
    use crate::deploy::Stage;
    use crate::ui::splash;

    const FPS: f32 = 12.0;

    fn ease(a: f32, b: f32, t: f32) -> f32 {
        let k = ((t - a) / (b - a)).clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    }

    fn big(c: &mut Canvas, x: i32, y: i32, u: i32, text: &str, color: u32) -> i32 {
        let mut spans = Vec::new();
        let w = font::runs(text, |rx, ry, n| spans.push((rx, ry, n)));
        for (rx, ry, n) in spans {
            c.rect(x + rx * u, y + ry * u, n * u, u, color);
        }
        w * u
    }

    /// Night, a cat runs in, the sun rises behind it, and everything goes back to night.
    pub fn banner() -> Vec<Canvas> {
        let (w, h) = (320, 108);
        let total = 10.0;
        let mut out = Vec::new();
        let mut cat = -46;
        for n in 0..(total * FPS) as i32 {
            let t = n as f32 / FPS;
            let up = ease(1.4, 5.0, t) - ease(8.1, 9.9, t);
            let seat = 226;
            let pose = if t < 8.0 && cat < seat {
                cat = (cat + 8).min(seat);
                Pose::Running(false)
            } else if t >= 8.2 {
                cat += 8;
                Pose::Running(false)
            } else if t > 5.2 {
                Pose::Curious
            } else {
                Pose::Watching
            };
            let mut c = Canvas::new(w, h);
            Scene {
                t: 2.0 + t as f64,
                sun: -0.42 + 1.0 * up,
                sun_x: 0.745,
                horizon: 70,
                ground: 93,
                cat_x: cat,
                pose,
                petted: (6.0..7.6).contains(&t).then_some(t - 6.0),
                ..Default::default()
            }
            .render(&mut c);
            // The name assembles letter by letter and leaves the same way.
            let mut x = 20;
            for (i, ch) in "firstlight".chars().enumerate() {
                let k = ease(1.0 + i as f32 * 0.09, 1.5 + i as f32 * 0.09, t) * (1.0 - ease(8.4 + i as f32 * 0.05, 8.8 + i as f32 * 0.05, t));
                let s = ch.to_string();
                let adv = font::width(&s) * 4 + 4;
                if k > 0.02 {
                    let color = if k > 0.98 { WHITE } else { mix(c.get(x, 40), WHITE, k) };
                    big(&mut c, x, 30 + ((1.0 - k) * 8.0) as i32, 4, &s, color);
                }
                x += adv;
            }
            let k = ease(3.0, 3.8, t) * (1.0 - ease(8.2, 8.6, t));
            if k > 0.05 {
                let color = mix(c.get(20, 76), 0xFFE8DDFF, k);
                font::draw(&mut c, 21, 68, "a fast, quiet way into Roblox", color);
            }
            out.push(c);
        }
        out
    }

    pub fn launch() -> Vec<Canvas> {
        let total = 6.4;
        (0..(total * FPS) as i32)
            .map(|n| {
                let t = n as f32 / FPS;
                let f = ease(0.5, 4.2, t);
                let stage = match t {
                    t if t < 0.5 => Stage::Checking,
                    t if t < 3.6 => Stage::Downloading,
                    t if t < 4.2 => Stage::Installing,
                    t if t < 5.0 => Stage::Launching,
                    _ => Stage::Done,
                };
                let sun = -0.2 + 0.75 * f + 0.25 * ease(5.0, 5.6, t) - 1.0 * ease(6.0, 6.4, t);
                let mut c = Canvas::new(splash::W, splash::H);
                splash::draw(&mut c, &splash::View { t: 1.0 + t as f64, sun, stage, fraction: f, speed: 38.0 + 6.0 * (t * 2.0).sin(), hover_close: false });
                c
            })
            .collect()
    }

    /// Watching, noticing you, being petted, falling asleep.
    pub fn kuro() -> Vec<Canvas> {
        let total = 9.0;
        (0..(total * FPS) as i32)
            .map(|n| {
                let t = n as f32 / FPS;
                let pose = match t {
                    t if t < 1.6 => Pose::Watching,
                    t if t < 5.2 => Pose::Curious,
                    t if t < 8.2 => Pose::Asleep,
                    _ => Pose::Watching,
                };
                let mut c = Canvas::new(168, 72);
                Scene {
                    t: 40.0 + t as f64,
                    sun: 0.42,
                    sun_x: 0.6,
                    horizon: 46,
                    ground: 64,
                    cat_x: 76,
                    pose,
                    petted: (2.6..5.0).contains(&t).then_some(t - 2.6),
                    ..Default::default()
                }
                .render(&mut c);
                c
            })
            .collect()
    }

    fn notch(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, color: u32) {
        c.rect(x + 2, y, w - 4, h, color);
        c.rect(x + 1, y + 1, w - 2, h - 2, color);
        c.rect(x, y + 2, w, h - 4, color);
    }

    /// First line: kind and size. Further lines depend on the kind, fields are separated by `|`.
    pub fn card(spec: &str) -> Canvas {
        let mut lines = spec.lines();
        let head: Vec<&str> = lines.next().unwrap_or_default().split('|').collect();
        let (w, h) = (head[1].parse().unwrap(), head[2].parse().unwrap());
        let mut c = Canvas::new(w, h);
        let rows: Vec<Vec<&str>> = lines.filter(|l| !l.is_empty()).map(|l| l.split('|').collect()).collect();
        c.px.fill(0);
        match head[0] {
            "stats" => {
                Scene { t: 5.0, sun: 0.02, sun_x: 0.5, horizon: h * 62 / 100, ground: h * 92 / 100, cat_x: -90, ..Default::default() }.render(&mut c);
                let step = w / rows.len() as i32;
                for (i, r) in rows.iter().enumerate() {
                    let mid = step * i as i32 + step / 2;
                    let (nw, uw) = (font::width(r[0]) * 3, font::width(r[1]));
                    let x = mid - (nw + 4 + uw) / 2;
                    big(&mut c, x, 16, 3, r[0], WHITE);
                    font::draw(&mut c, x + nw + 4, 30, r[1], RAMP[9]);
                    font::draw(&mut c, mid - font::width(r[2]) / 2, 44, r[2], 0xFFCFC3E6);
                }
            }
            "bars" => {
                notch(&mut c, 0, 0, w, h, INK);
                font::draw(&mut c, 12, 11, head[3], WHITE);
                font::draw(&mut c, 12, 23, head[4], DIM);
                let max: f32 = rows.iter().map(|r| r[1].parse::<f32>().unwrap()).fold(0.0, f32::max);
                let (x0, span) = (74, w - 74 - 46);
                for (i, r) in rows.iter().enumerate() {
                    let y = 42 + i as i32 * 17;
                    let v: f32 = r[1].parse().unwrap();
                    let len = ((v / max) * span as f32).round().max(2.0) as i32;
                    let own = i == 0;
                    font::draw(&mut c, x0 - 8 - font::width(r[0]), y, r[0], if own { WHITE } else { SOFT });
                    c.rect(x0, y - 1, len, 9, if own { VIOLET } else { 0xFF6B6280 });
                    font::draw(&mut c, x0 + len + 5, y, r[2], if own { WHITE } else { SOFT });
                }
                c.rect(x0 - 1, 38, 1, rows.len() as i32 * 17 + 2, LINE_HI);
            }
            _ => {
                notch(&mut c, 0, 2, w, h - 2, VIOLET_LO);
                notch(&mut c, 0, 0, w, h - 2, WHITE);
                let (a, b) = (rows[0][0], rows[0][1]);
                let x = (w - font::width(a) - 14) / 2;
                for (y, l) in [3, 5, 7, 5, 3].iter().enumerate() {
                    // A small arrow that points down into a tray.
                    let _ = l;
                    let k = [1, 1, 5, 3, 1][y];
                    c.rect(x + 3 - k / 2, 8 + y as i32, k, 1, INK);
                }
                c.rect(x, 14, 7, 1, INK);
                font::draw(&mut c, x + 14, 8, a, INK);
                font::draw(&mut c, (w - font::width(b)) / 2, 21, b, 0xFF5C5270);
            }
        }
        c
    }
}
