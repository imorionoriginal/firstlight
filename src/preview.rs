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
