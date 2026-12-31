//! What is on each page. Two columns: the subject on the left, its controls on the right.

use super::app::{App, W};
use super::kit::*;
use super::paint::{rect, Align, Rect, Weight};
use crate::art::icons;
use crate::art::palette::*;
use crate::config::{Cursor, Priority, SceneMode, Splash, Target};
use crate::flags::{self, Preset, Verdict};
use crate::util::{fmt_ago, fmt_duration, fmt_size};
use crate::{deploy, discord, game, games, registry, store, uri, util, win};
use std::path::PathBuf;

const LEFT: f32 = 32.0;
const COL: f32 = 292.0;
const RIGHT: f32 = W - 32.0;

struct Group {
    top: f32,
    left: f32,
}

impl App {
    fn group(&mut self, title: &str, about: &str) -> Group {
        let top = self.y;
        let p = &mut self.kit.p;
        p.pixel_text(LEFT, top + 18.0, 2.0, title, VIOLET_HI);
        let mut left = top + 48.0;
        if !about.is_empty() {
            let h = p.paragraph_height(about, 12.5, 212.0);
            p.paragraph(rect(LEFT, top + 42.0, 212.0, h + 4.0), about, 12.5, DIM);
            left = top + 46.0 + h;
        }
        Group { top, left }
    }

    fn end(&mut self, g: Group) {
        self.y = self.y.max(g.left).max(g.top) + 22.0;
        self.kit.p.hline(LEFT, self.y, RIGHT - LEFT, LINE);
        self.y += 6.0;
    }

    /// A labelled line. Returns the vertical centre for its control.
    fn row(&mut self, label: &str, about: &str) -> f32 {
        let h = if about.is_empty() { 46.0 } else { 58.0 };
        let (y, p) = (self.y, &mut self.kit.p);
        if about.is_empty() {
            p.text(rect(COL, y, 360.0, h), label, 14.0, Weight::Medium, Align::Left, WHITE);
        } else {
            p.text(rect(COL, y + 9.0, 360.0, 20.0), label, 14.0, Weight::Medium, Align::Left, WHITE);
            p.text(rect(COL, y + 29.0, 440.0, 18.0), about, 12.5, Weight::Regular, Align::Left, DIM);
        }
        self.y += h;
        y + h / 2.0
    }

    fn switch(&mut self, label: &str, about: &str, value: bool) -> bool {
        let cy = self.row(label, about);
        self.kit.toggle(label, RIGHT, cy, value)
    }

    // -----------------------------------------------------------------------------------------
    // Home

    pub fn home(&mut self) {
        if self.setup.is_some() {
            return self.setup_panel();
        }
        let y = self.y + 6.0;
        let targets = [Target::Player, Target::Store, Target::Studio];
        let at = targets.iter().position(|t| *t == self.set.target).unwrap_or(0);
        // Left column: what to start, and the button that starts it.
        let labels = ["Roblox", "Microsoft Store", "Studio"];
        let width = self.kit.choice_width(&labels);
        if let Some(i) = self.kit.choice("target", LEFT + width, y + 17.0, &labels, at) {
            self.set.target = targets[i];
            self.set.save();
        }
        let r = rect(LEFT, y + 52.0, 400.0, 66.0);
        let c = self.kit.click(id("play"), r);
        let h = self.kit.ease(id("play"), c.hover as u8 as f32, 16.0);
        self.curious |= c.hover;
        let press = if c.hover && self.kit.input.down { 1.0 } else { 0.0 };
        let body = rect(r.x, r.y + press, r.w, r.h);
        self.kit.p.notch(rect(r.x, r.y + 4.0, r.w, r.h), 3.0, VIOLET_LO);
        self.kit.p.notch(body, 3.0, mix(WHITE, 0xFFE4D6FF, h));
        let missing = self.set.target == Target::Store && self.store.is_none();
        let label = match self.set.target {
            Target::Store if missing => "Get it from the Microsoft Store",
            Target::Studio => "Open Studio",
            _ => "Play",
        };
        let tw = self.kit.p.measure(label, 18.0, Weight::Bold);
        let x = body.x + (body.w - tw - 32.0) / 2.0;
        self.kit.play_glyph(x + h * 2.0, body.y + body.h / 2.0, 2.0, mix(INK, VIOLET_LO, h));
        self.kit.p.text(rect(x + 32.0, body.y, tw + 6.0, body.h), label, 18.0, Weight::Bold, Align::Left, INK);
        if c.focused {
            self.kit.p.fill(rect(r.x, r.bottom() + 9.0, r.w, 2.0), VIOLET);
        }
        if c.clicked {
            if missing {
                store::open_store_page();
            } else {
                self.launch(self.set.target, None);
            }
        }

        let mut fy = y + 140.0;
        if let Some(s) = self.history.last().filter(|s| !s.private && util::now().saturating_sub(s.joined + s.seconds) < 6 * 3600).cloned() {
            let label = "Rejoin the last server";
            let w = self.kit.p.measure(label, 13.0, Weight::Medium) + 52.0;
            let r = rect(LEFT, fy, w, 34.0);
            if self.kit.button("rejoin", r, &format!("     {label}")) {
                self.launch(self.join_target(), Some(uri::join_link(s.place, Some(&s.job))));
            }
            self.kit.p.sprite(icons::REPLAY, r.x + 13.0, r.y + 10.0, 2.0, VIOLET_HI);
            fy += 50.0;
        }
        if self.state.last_launch_ms > 0 {
            let t = format!("The last start took {} ms, then Roblox took over.", self.state.last_launch_ms);
            self.kit.p.text(rect(LEFT, fy, 420.0, 20.0), &t, 12.5, Weight::Regular, Align::Left, DIM);
        }

        // Right column: games.
        let x = 520.0;
        self.kit.p.pixel_text(x, y + 6.0, 2.0, "Recently played", WHITE);
        let mut ry = y + 34.0;
        if self.recent.is_empty() {
            let text = if self.set.activity { "Games show up here once you have played them. One click brings you back." } else { "Turn on activity in the Activity page to see your games here." };
            self.kit.p.paragraph(rect(x, ry + 4.0, 380.0, 60.0), text, 13.5, DIM);
        }
        for i in 0..self.recent.len().min(4) {
            let (s, total) = (self.recent[i].last.clone(), self.recent[i].total);
            let r = rect(x - 12.0, ry, RIGHT - x + 12.0, 60.0);
            let c = self.kit.click(id(("recent", i)), r);
            let h = self.kit.ease(id(("recent", i)), (c.hover || c.focused) as u8 as f32, 18.0);
            if h > 0.02 {
                self.kit.p.notch(r, 2.0, mix(INK, INK_HI, h));
            }
            self.game_icon(&s, rect(x, ry + 9.0, 42.0, 42.0));
            let name = if s.name.is_empty() { "Unknown game" } else { &s.name };
            self.kit.p.text(rect(x + 56.0, ry + 11.0, 316.0, 20.0), name, 14.0, Weight::Medium, Align::Left, WHITE);
            let sub = format!("{} · {} in total", fmt_ago(s.joined + s.seconds), fmt_duration(total));
            self.kit.p.text(rect(x + 56.0, ry + 30.0, 316.0, 18.0), &sub, 12.5, Weight::Regular, Align::Left, DIM);
            if h > 0.05 {
                self.kit.play_glyph(RIGHT - 32.0 + h * 3.0, ry + 30.0, 2.0, mix(INK_HI, VIOLET_HI, h));
            }
            if c.clicked {
                self.launch(self.join_target(), Some(uri::join_link(s.place, None)));
            }
            ry += 62.0;
        }
        self.y = y + 300.0;
    }

    /// Games open in the edition that is selected, and never in Studio.
    fn join_target(&self) -> Target {
        if self.set.target == Target::Store && self.store.is_some() { Target::Store } else { Target::Player }
    }

    fn game_icon(&mut self, s: &crate::config::Session, r: Rect) {
        let key = s.universe;
        if key == 0 || !self.kit.p.picture(key, &games::icon_path(key), r, 1.0) {
            self.kit.p.fill(r, INK_HI);
            self.kit.p.sprite(icons::PAW, r.x + (r.w - 20.0) / 2.0, r.y + (r.h - 18.0) / 2.0, 2.0, DIM);
        }
        // Cut the corners the same way as every other shape.
        for (cx, cy, sx, sy) in [(r.x, r.y, 1.0, 1.0), (r.right(), r.y, -1.0, 1.0), (r.x, r.bottom(), 1.0, -1.0), (r.right(), r.bottom(), -1.0, -1.0)] {
            for (w, h) in [(4.0, 2.0), (2.0, 4.0)] {
                self.kit.p.fill(rect(if sx > 0.0 { cx } else { cx - w }, if sy > 0.0 { cy } else { cy - h }, w, h), INK);
            }
        }
    }

    fn setup_panel(&mut self) {
        let Some(mut s) = self.setup.take() else { return };
        let y = self.y + 6.0;
        let label = if s.update { "Update Firstlight" } else { "Install Firstlight" };
        let r = rect(LEFT, y + 14.0, 340.0, 60.0);
        self.kit.p.notch(rect(r.x, r.y + 4.0, r.w, r.h), 3.0, VIOLET_LO);
        let c = self.kit.click(id("install"), r);
        let h = self.kit.ease(id("install"), c.hover as u8 as f32, 16.0);
        self.curious |= c.hover;
        self.kit.p.notch(r, 3.0, mix(WHITE, 0xFFE4D6FF, h));
        self.kit.p.text(r, label, 16.5, Weight::Bold, Align::Center, INK);
        let later = self.kit.button("later", rect(LEFT, y + 96.0, 200.0, 34.0), "Use it without installing");
        self.kit.p.paragraph(
            rect(LEFT, y + 148.0, 350.0, 90.0),
            "Everything goes into your own user folder, no administrator rights needed. Uninstalling gives all links back to the program that had them.",
            12.5,
            DIM,
        );
        let mut ty = y + 34.0;
        let mut line = |app: &mut App, label: &str, about: &str, v: &mut bool| {
            app.kit.p.text(rect(460.0, ty - 19.0, 420.0, 20.0), label, 14.0, Weight::Medium, Align::Left, WHITE);
            app.kit.p.text(rect(460.0, ty + 1.0, 440.0, 18.0), about, 12.5, Weight::Regular, Align::Left, DIM);
            if app.kit.toggle(("setup", label), RIGHT, ty, *v) {
                *v = !*v;
            }
            ty += 62.0;
        };
        line(self, "Open Roblox links", "Clicking Play on roblox.com starts Firstlight.", &mut s.player);
        line(self, "Open Studio links and place files", "Studio gets installed and updated the same way.", &mut s.studio);
        line(self, "Shortcut on the desktop", "The start menu entry is always created.", &mut s.desktop);
        if let Some((from, n)) = s.found {
            line(self, &format!("Bring {n} flags from {from}"), "Flags that Roblox refuses are filtered out later.", &mut s.import);
        }
        self.y = y + 290.0;
        self.setup = Some(s);
        if later {
            self.setup = None;
        } else if c.clicked {
            self.finish_setup();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Performance

    fn flag(&self, name: &str) -> Option<&str> {
        flags::get(&self.flags.player, name)
    }

    fn put(&mut self, pairs: &[(&str, Option<&str>)]) {
        for (k, v) in pairs {
            flags::set(&mut self.flags.player, k, *v);
        }
        self.flags.save();
    }

    fn setting(&self, key: &str, default: &str) -> String {
        self.set.game.get(key).or_else(|| self.game.get(key)).cloned().unwrap_or_else(|| default.into())
    }

    fn put_setting(&mut self, key: &str, v: String) {
        self.set.game.insert(key.into(), v);
        self.set.save();
        if !self.running {
            game::apply(&self.set.game);
        }
    }

    fn current_preset(&self) -> Option<Preset> {
        [Preset::Stock, Preset::Balanced, Preset::Competitive, Preset::Cinematic].into_iter().find(|p| {
            let mut f = crate::config::Flags::default();
            flags::apply_preset(&mut f, *p);
            flags::ALLOWLIST.iter().all(|k| flags::get(&f.player, k) == self.flag(k))
        })
    }

    pub fn performance(&mut self) {
        let g = self.group("Presets", "Only settings that Roblox really honours. No magic boosts.");
        let presets = [
            (Preset::Stock, "Untouched", "Roblox decides"),
            (Preset::Balanced, "Balanced", "Clean and quick"),
            (Preset::Competitive, "Competitive", "Every frame counts"),
            (Preset::Cinematic, "Cinematic", "For good hardware"),
        ];
        let now = self.current_preset();
        let w = (RIGHT - COL - 30.0) / 4.0;
        for (i, (p, name, about)) in presets.into_iter().enumerate() {
            let r = rect(COL + i as f32 * (w + 10.0), self.y + 14.0, w, 64.0);
            let c = self.kit.click(id(("preset", i)), r);
            let on = now == Some(p);
            let h = self.kit.ease(id(("preset", i)), c.hover as u8 as f32, 18.0);
            let k = self.kit.ease(id(("preset-on", i)), on as u8 as f32, 18.0);
            self.kit.p.notch_line(r, 2.0, mix(mix(LINE_HI, VIOLET, h), WHITE, k), mix(mix(INK, INK_HI, h), WHITE, k));
            self.kit.p.text(rect(r.x + 14.0, r.y + 12.0, w - 20.0, 20.0), name, 14.0, Weight::Bold, Align::Left, mix(WHITE, INK, k));
            self.kit.p.text(rect(r.x + 14.0, r.y + 32.0, w - 20.0, 18.0), about, 12.5, Weight::Regular, Align::Left, mix(DIM, 0xFF5C5270, k));
            if c.clicked {
                flags::apply_preset(&mut self.flags, p);
                self.flags.save();
            }
        }
        self.y += 88.0;
        self.end(g);

        let g = self.group("Frame rate", "Stored in Roblox's own settings, so it also works in the Microsoft Store edition.");
        // Roblox writes -1 for "not chosen", which means 60.
        let fps: f32 = self.setting("FramerateCap", "60").parse().ok().filter(|v| *v > 0.0).unwrap_or(60.0);
        let cy = self.row("Limit", "Roblox allows up to 240 frames per second.");
        self.kit.p.text(rect(RIGHT - 56.0, cy - 12.0, 56.0, 24.0), &format!("{} fps", fps.clamp(30.0, 240.0)), 13.5, Weight::Bold, Align::Right, WHITE);
        if let Some(v) = self.kit.slider("fps", rect(RIGHT - 320.0, cy - 12.0, 250.0, 24.0), 30.0, 240.0, 5.0, fps) {
            self.put_setting("FramerateCap", format!("{}", v as i32));
        }
        let hz = self.hz.clamp(30, 240);
        let cy = self.row("Match the display", &format!("Your display runs at {} Hz.", self.hz));
        if fps as u32 == hz {
            self.kit.p.text(rect(RIGHT - 120.0, cy - 12.0, 120.0, 24.0), "Matched", 13.0, Weight::Medium, Align::Right, VIOLET_HI);
        } else if self.kit.button_end("match", RIGHT, cy, &format!("Set to {hz}")).0 {
            self.put_setting("FramerateCap", hz.to_string());
        }
        let stats = self.setting("PerformanceStatsVisible", "false") == "true";
        if self.switch("Performance stats", "Roblox's own overlay with memory, CPU, GPU and ping.", stats) {
            self.put_setting("PerformanceStatsVisible", (!stats).to_string());
        }
        self.end(g);

        let g = self.group("Graphics", "Sent as FastFlags from Roblox's official allowlist. Used by the managed Roblox, not the Store edition.");
        let quality: f32 = self.setting("SavedQualityLevel", "0").parse().unwrap_or(0.0);
        let cy = self.row("Quality level", "The slider from the in-game menu.");
        let shown = if quality < 1.0 { "Auto".to_string() } else { format!("{quality}") };
        self.kit.p.text(rect(RIGHT - 56.0, cy - 12.0, 56.0, 24.0), &shown, 13.5, Weight::Bold, Align::Right, WHITE);
        if let Some(v) = self.kit.slider("quality", rect(RIGHT - 320.0, cy - 12.0, 250.0, 24.0), 0.0, 10.0, 1.0, quality) {
            self.put_setting("SavedQualityLevel", format!("{}", v as i32));
        }
        const API: [&str; 3] = ["FFlagDebugGraphicsPreferD3D11", "FFlagDebugGraphicsPreferVulkan", "FFlagDebugGraphicsPreferOpenGL"];
        let at = API.iter().position(|k| self.flag(k) == Some("True")).map_or(0, |i| i + 1);
        let cy = self.row("Renderer", "Change it only if Roblox stutters or shows glitches.");
        if let Some(i) = self.kit.choice("api", RIGHT, cy, &["Auto", "Direct3D 11", "Vulkan", "OpenGL"], at) {
            let pick: Vec<(&str, Option<&str>)> = API.iter().enumerate().map(|(n, k)| (*k, (n + 1 == i).then_some("True"))).collect();
            self.put(&pick);
        }
        let at = self.flag("DFIntTextureQualityOverride").and_then(|v| v.parse::<usize>().ok()).map_or(0, |v| v.min(3) + 1);
        let cy = self.row("Textures", "");
        if let Some(i) = self.kit.choice("textures", RIGHT, cy, &["Auto", "Lowest", "Low", "Medium", "High"], at) {
            let v = (i.max(1) - 1).to_string();
            let on = i > 0;
            self.put(&[("DFFlagTextureQualityOverrideEnabled", on.then_some("True")), ("DFIntTextureQualityOverride", on.then_some(v.as_str()))]);
        }
        const AA: [&str; 4] = ["1", "2", "4", "8"];
        let at = self.flag("FIntDebugForceMSAASamples").and_then(|v| AA.iter().position(|a| *a == v)).map_or(0, |i| i + 1);
        let cy = self.row("Edge smoothing", "");
        if let Some(i) = self.kit.choice("aa", RIGHT, cy, &["Auto", "Off", "2x", "4x", "8x"], at) {
            self.put(&[("FIntDebugForceMSAASamples", (i > 0).then(|| AA[i - 1]))]);
        }
        let grass = self.flag("FIntFRMMaxGrassDistance") == Some("0");
        if self.switch("Hide grass", "Terrain without animated grass.", grass) {
            let v = (!grass).then_some("0");
            self.put(&[("FIntFRMMaxGrassDistance", v), ("FIntFRMMinGrassDistance", v)]);
        }
        for (key, on, label, about) in [
            ("DFFlagDebugPauseVoxelizer", "True", "Freeze voxel lighting", "Saves CPU time, some games look darker or flatter."),
            ("FFlagDebugSkyGray", "True", "Plain grey sky", "Replaces the skybox with one colour."),
            ("DFFlagDisableDPIScale", "True", "Ignore Windows scaling", "Renders at the real resolution on scaled displays."),
            ("FFlagHandleAltEnterFullscreenManually", "False", "True fullscreen with Alt+Enter", "Lowest input delay, as long as no program records the whole screen."),
        ] {
            let v = self.flag(key) == Some(on);
            if self.switch(label, about, v) {
                self.put(&[(key, (!v).then_some(on))]);
            }
        }
        self.end(g);

        let g = self.group("Windows", "How Windows treats the game.");
        let list = [Priority::Normal, Priority::Above, Priority::High];
        let at = list.iter().position(|p| *p == self.set.priority).unwrap_or(0);
        let cy = self.row("Process priority", "Helps when other programs are busy.");
        if let Some(i) = self.kit.choice("priority", RIGHT, cy, &["Normal", "Above normal", "High"], at) {
            self.set.priority = list[i];
            self.set.save();
        }
        if self.switch("Always use the fast graphics card", "For laptops with two graphics chips.", self.set.gpu_high) {
            self.set.gpu_high ^= true;
            self.set.save();
        }
        if self.switch("Turn off fullscreen optimisations", "The old exclusive mode. Recorders, Alt+Tab and the mouse can fail.", self.set.no_fso) {
            self.set.no_fso ^= true;
            self.set.save();
        }
        if self.switch("Quiet Wi-Fi", "Windows does not search for other networks while you play.", self.set.quiet_wifi) {
            self.set.quiet_wifi ^= true;
            self.set.save();
        }
        self.end(g);

        let g = self.group("In the game", "Written before each start, for every edition.");
        for (key, label, max, step) in [("MouseSensitivity", "Mouse sensitivity", 2.0f32, 0.02f32), ("MasterVolume", "Volume", 1.0, 0.05)] {
            let v: f32 = self.setting(key, "0.5").parse().unwrap_or(0.5);
            let cy = self.row(label, "");
            let shown = if key == "MasterVolume" { format!("{:.0} %", v * 100.0) } else { format!("{v:.2}") };
            self.kit.p.text(rect(RIGHT - 56.0, cy - 12.0, 56.0, 24.0), &shown, 13.5, Weight::Bold, Align::Right, WHITE);
            if let Some(n) = self.kit.slider(key, rect(RIGHT - 320.0, cy - 12.0, 250.0, 24.0), 0.0, max, step, v) {
                self.put_setting(key, format!("{n:.3}"));
            }
        }
        for (key, label, about) in [("Fullscreen", "Start in fullscreen", ""), ("ReducedMotion", "Reduce motion", "Fewer animations in Roblox menus.")] {
            let v = self.setting(key, "false") == "true";
            if self.switch(label, about, v) {
                self.put_setting(key, (!v).to_string());
            }
        }
        if !self.set.game.is_empty() {
            let cy = self.row("Back to the old values", "Frame limit, quality, volume and mouse as they were before Firstlight.");
            if self.kit.button_end("forget", RIGHT, cy, "Restore").0 {
                if self.running {
                    self.say("Close Roblox first");
                } else {
                    self.set.game.clear();
                    self.set.save();
                    game::restore();
                    self.game = game::read();
                    self.say("Your old values are back");
                }
            }
        }
        self.end(g);
    }

    // -----------------------------------------------------------------------------------------
    // Flags

    fn flag_map(&mut self) -> &mut serde_json::Map<String, serde_json::Value> {
        if self.studio_flags { &mut self.flags.studio } else { &mut self.flags.player }
    }

    pub fn flag_list(&mut self) {
        let studio = self.studio_flags;
        let total = self.flag_map().len();
        let counts = {
            let mut n = [0usize; 4];
            if !studio {
                for k in self.flags.player.keys() {
                    n[flags::verdict(k, &self.state.verdicts) as usize] += 1;
                }
            }
            n
        };
        let g = self.group(
            "FastFlags",
            if studio { "Studio accepts every flag." } else { "Roblox ignores flags that are not on its allowlist. After each start Firstlight reads the log and shows which ones it refused." },
        );
        let cy = self.y + 32.0;
        let kinds = self.kit.choice_width(&["Player", "Studio"]);
        if let Some(i) = self.kit.choice("flag-kind", COL + kinds, cy, &["Player", "Studio"], studio as usize) {
            self.studio_flags = i == 1;
            self.editing = None;
        }
        let (paste, x) = self.kit.button_end("paste", RIGHT, cy, "Paste from clipboard");
        let (copy, x) = self.kit.button_end("copy", x - 8.0, cy, "Copy all");
        if copy {
            let text = serde_json::to_string_pretty(self.flag_map()).unwrap_or_default();
            win::set_clipboard(&text);
            self.say(format!("Copied {total} flags"));
        }
        if paste {
            match flags::parse(&win::get_clipboard()) {
                Some(m) if !m.is_empty() => {
                    let n = m.len();
                    self.flag_map().extend(m);
                    self.flags.save();
                    self.say(format!("Added {n} flags"));
                }
                _ => self.say("There is no flag JSON in the clipboard"),
            }
        }
        if let Some((name, path)) = flags::foreign().into_iter().next().filter(|_| !studio && total == 0) {
            if self.kit.button_end("import", x - 8.0, cy, &format!("Bring from {name}")).0 {
                if let Some(m) = std::fs::read_to_string(path).ok().and_then(|t| flags::parse(&t)) {
                    self.say(format!("Added {} flags", m.len()));
                    self.flags.player.extend(m);
                    self.flags.save();
                }
            }
        }
        self.y += 66.0;

        if !studio && total > 0 {
            let refused = counts[Verdict::Refused as usize];
            let works = counts[Verdict::Works as usize];
            let open = total - refused - works;
            let line = match (works + refused, open) {
                (0, _) => format!("{total} flags, not tested yet. Start Roblox once to find out which ones work."),
                (_, 0) => format!("Roblox accepts {works} of {total} flags."),
                _ => format!("Roblox accepts {works} and refuses {refused}. {open} are not tested yet."),
            };
            self.kit.p.text(rect(COL, self.y, 480.0, 24.0), &line, 14.0, Weight::Medium, Align::Left, WHITE);
            if refused > 0 && self.kit.button_end("purge", RIGHT, self.y + 12.0, &format!("Remove {refused} refused")).0 {
                let v = self.state.verdicts.clone();
                self.flags.player.retain(|k, _| flags::verdict(k, &v) != Verdict::Refused);
                self.flags.save();
                self.say(format!("Removed {refused} flags that did nothing"));
            }
            // One pixel block per slice of flags.
            let n = 72;
            let bw = (RIGHT - COL) / n as f32;
            for i in 0..n {
                let q = (i as f32 + 0.5) / n as f32 * total as f32;
                // At least one block for a group that is not empty.
                let edge = (works as f32).max(if works > 0 { total as f32 / n as f32 } else { 0.0 });
                let c = if q < edge { VIOLET } else if q < edge + open as f32 { LINE_HI } else { INK_HI };
                self.kit.p.fill(rect(COL + i as f32 * bw, self.y + 38.0, bw - 2.0, 8.0), c);
            }
            self.y += 60.0;
            if self.switch("Only send flags that work", "Refused flags stay in the list and are retried every two weeks.", self.set.only_working_flags) {
                self.set.only_working_flags ^= true;
                self.set.save();
            }
        }

        let r = rect(COL, self.y + 6.0, RIGHT - COL, 36.0);
        let mut q = std::mem::take(&mut self.query);
        let (_, enter) = self.kit.field("query", r, &mut q, "Search, or type FlagName = value and press Enter to add it");
        if enter {
            if let Some((k, v)) = q.split_once(['=', ':']) {
                let (k, v) = (k.trim().trim_matches('"').to_string(), v.trim().trim_matches([',', '"']).trim().to_string());
                if flags::valid_name(&k) && !v.is_empty() {
                    let good = studio || flags::ALLOWLIST.contains(&k.as_str());
                    flags::set(self.flag_map(), &k, Some(&v));
                    self.flags.save();
                    self.say(if good { format!("Added {k}") } else { format!("Added {k}, but it is not on Roblox's allowlist") });
                    q.clear();
                } else {
                    self.say("Flag names start with FFlag, DFFlag, FInt, DFInt, FString or DFString");
                }
            }
        }
        let needle = q.split(['=', ':']).next().unwrap_or("").trim().to_ascii_lowercase();
        self.query = q;
        self.y += 54.0;

        let verdicts = self.state.verdicts.clone();
        let mut rows: Vec<(String, String, Option<Verdict>)> = self
            .flag_map()
            .iter()
            .filter(|(k, _)| needle.is_empty() || k.to_ascii_lowercase().contains(&needle))
            .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string(), (!studio).then(|| flags::verdict(k, &verdicts))))
            .collect();
        rows.sort_by_key(|(k, _, v)| (matches!(v, Some(Verdict::Refused)), matches!(v, Some(Verdict::Doubtful)), k.to_ascii_lowercase()));
        if rows.is_empty() {
            let text = if total == 0 { "No flags. The Performance page sets the useful ones for you." } else { "Nothing matches." };
            self.kit.p.text(rect(COL, self.y, 500.0, 30.0), text, 13.5, Weight::Regular, Align::Left, DIM);
            self.y += 40.0;
        }
        for (name, value, v) in rows {
            let y = self.y;
            self.y += 36.0;
            if !(60.0..=700.0).contains(&y) {
                continue;
            }
            let r = rect(COL - 10.0, y, RIGHT - COL + 10.0, 36.0);
            let hover = self.kit.over(r);
            if hover {
                self.kit.p.fill(r, INK_UP);
            }
            let dim = v == Some(Verdict::Refused);
            match v {
                Some(Verdict::Works) => self.kit.p.sprite(icons::CHECK, COL, y + 12.0, 2.0, VIOLET_HI),
                Some(Verdict::Refused) => self.kit.p.sprite(icons::CROSS, COL + 2.0, y + 13.0, 2.0, 0xFF574F68),
                Some(Verdict::Expected) => self.kit.p.sprite(icons::DOT, COL + 5.0, y + 16.0, 2.0, VIOLET),
                Some(Verdict::Doubtful) => self.kit.p.sprite(icons::DOT, COL + 5.0, y + 16.0, 2.0, LINE_HI),
                None => {}
            }
            self.kit.p.text(rect(COL + 24.0, y, 410.0, 36.0), &name, 13.0, Weight::Regular, Align::Left, if dim { DIM } else { WHITE });
            let vr = rect(RIGHT - 220.0, y + 3.0, 180.0, 30.0);
            if self.editing.as_ref().is_some_and(|e| e.0 == name) {
                let (_, mut text) = self.editing.take().unwrap();
                let (_, enter) = self.kit.field(("edit", &name), vr, &mut text, "");
                let done = enter || self.kit.focus != Some(id(("edit", &name)));
                if done {
                    let t = text.trim().to_string();
                    if !t.is_empty() && t != value {
                        flags::set(self.flag_map(), &name, Some(&t));
                        self.flags.save();
                    }
                } else {
                    self.editing = Some((name.clone(), text));
                }
            } else {
                let c = self.kit.click(id(("value", &name)), vr);
                let ink = if dim { DIM } else if c.hover { VIOLET_HI } else { SOFT };
                self.kit.p.text(rect(vr.x, y, vr.w, 36.0), &value, 13.0, Weight::Medium, Align::Right, ink);
                if c.clicked {
                    self.kit.focus = Some(id(("edit", &name)));
                    self.editing = Some((name.clone(), value.clone()));
                }
            }
            if hover && self.kit.icon_button(("drop", &name), rect(RIGHT - 32.0, y, 32.0, 36.0), icons::CROSS, 2.0, DIM, WHITE) {
                self.flag_map().shift_remove(&name);
                self.flags.save();
            }
        }
        self.end(g);
    }

    // -----------------------------------------------------------------------------------------
    // Look

    fn file_row(&mut self, label: &str, about: &str, current: Option<&PathBuf>, filter: (&str, &str)) -> Option<Option<PathBuf>> {
        let shown = current.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
        let cy = self.row(label, shown.as_deref().unwrap_or(about));
        let mut out = None;
        let (pick, x) = self.kit.button_end((label, "pick"), RIGHT, cy, "Choose file");
        if pick {
            out = win::pick_file(self.hwnd, filter.0, filter.1).map(Some);
        }
        if current.is_some() && self.kit.button_end((label, "clear"), x - 8.0, cy, "Reset").0 {
            out = Some(None);
        }
        out
    }

    pub fn look(&mut self) {
        let g = self.group("Cursor", "Drawn for Firstlight. Violet means that something is clickable.");
        let kinds = [(Cursor::Default, "Roblox"), (Cursor::Pixel, "Pixel arrow"), (Cursor::Dot, "Dot"), (Cursor::Cross, "Crosshair")];
        let w = (RIGHT - COL - 30.0) / 4.0;
        for (i, (kind, name)) in kinds.into_iter().enumerate() {
            let r = rect(COL + i as f32 * (w + 10.0), self.y + 14.0, w, 108.0);
            let c = self.kit.click(id(("cursor", i)), r);
            let on = self.set.cursor == kind;
            let h = self.kit.ease(id(("cursor", i)), c.hover as u8 as f32, 18.0);
            let k = self.kit.ease(id(("cursor-on", i)), on as u8 as f32, 18.0);
            self.kit.p.notch_line(r, 2.0, mix(mix(LINE_HI, VIOLET, h), WHITE, k), mix(INK, INK_HI, h.max(k)));
            let (cx, cy) = (r.x + w / 2.0, r.y + 44.0);
            if kind == Cursor::Default {
                self.kit.p.text(rect(r.x, r.y + 28.0, w, 32.0), "Stock", 13.0, Weight::Regular, Align::Center, DIM);
            } else {
                let px = crate::overlay::cursor_pixels(kind, c.hover);
                let u = 2.0;
                let (ox, oy) = if kind == Cursor::Pixel { (37.0, 39.0) } else { (32.0, 32.0) };
                for y in 20..50 {
                    for x in 20..50 {
                        let o = (y * 64 + x) * 4;
                        if px[o + 3] > 0 {
                            let col = 0xFF00_0000 | (px[o] as u32) << 16 | (px[o + 1] as u32) << 8 | px[o + 2] as u32;
                            self.kit.p.fill(rect(cx + (x as f32 - ox) * u, cy + (y as f32 - oy) * u, u, u), if col == INK { 0xFF3A3448 } else { col });
                        }
                    }
                }
            }
            self.kit.p.text(rect(r.x, r.bottom() - 30.0, w, 20.0), name, 13.0, Weight::Medium, Align::Center, mix(SOFT, WHITE, h.max(k)));
            if c.clicked {
                self.set.cursor = kind;
                self.set.save();
            }
        }
        self.y += 134.0;
        self.end(g);

        let g = self.group("Files", "Changes are laid over Roblox and can be undone at any time. The Store edition does not allow them.");
        let font = self.set.font.clone();
        if let Some(v) = self.file_row("Font", "One font for all text in Roblox (.ttf or .otf).", font.as_ref(), ("Fonts", "*.ttf;*.otf")) {
            self.set.font = v;
            self.set.save();
        }
        let sound = self.set.death_sound.clone();
        if let Some(v) = self.file_row("Reset sound", "Plays when a character is defeated (.ogg).", sound.as_ref(), ("Ogg audio", "*.ogg")) {
            self.set.death_sound = v;
            self.set.save();
        }
        let cy = self.row("Your own files", "Same folder layout as Roblox, for example content/textures.");
        if self.kit.button_end("mods", RIGHT, cy, "Open folder").0 {
            let _ = std::fs::create_dir_all(util::mods_dir());
            win::open(&util::mods_dir().to_string_lossy());
        }
        self.end(g);

        let g = self.group("Scenery", "Kuro lives here. He likes to be petted.");
        let list = [SceneMode::Clock, SceneMode::Dawn, SceneMode::Night];
        let at = list.iter().position(|m| *m == self.set.scene).unwrap_or(0);
        let cy = self.row("Time of day", "");
        if let Some(i) = self.kit.choice("scene", RIGHT, cy, &["Follow the clock", "Sunrise", "Moonlight"], at) {
            self.set.scene = list[i];
            self.set.save();
        }
        let on = self.set.splash == Splash::Full;
        if self.switch("Sunrise while Roblox starts", "Turn it off to start without any window.", on) {
            self.set.splash = if on { Splash::Off } else { Splash::Full };
            self.set.save();
        }
        if self.switch("Firstlight icon on Roblox", "In the taskbar, the title bar and Alt+Tab.", self.set.brand) {
            self.set.brand ^= true;
            self.set.save();
        }
        if self.switch("Close this window when playing", "Otherwise it is minimised.", self.set.close_on_launch) {
            self.set.close_on_launch ^= true;
            self.set.save();
        }
        self.end(g);
    }

    // -----------------------------------------------------------------------------------------
    // Activity

    pub fn activity(&mut self) {
        let g = self.group("This week", "Counted on this PC only. Nothing is uploaded.");
        let (today, _) = win::local_day(util::now());
        let mut days = [0u64; 7];
        for s in &self.history {
            let back = today - win::local_day(s.joined).0;
            if (0..7).contains(&back) {
                days[6 - back as usize] += s.seconds;
            }
        }
        let sum: u64 = days.iter().sum();
        let top = self.y + 20.0;
        self.kit.p.pixel_text(COL, top, 5.0, &format!("{}h {:02}m", sum / 3600, sum % 3600 / 60), WHITE);
        let all: u64 = self.history.iter().map(|s| s.seconds).sum();
        self.kit.p.text(rect(COL, top + 50.0, 260.0, 20.0), &format!("{} in total", fmt_duration(all)), 13.0, Weight::Regular, Align::Left, DIM);
        let max = days.iter().copied().max().unwrap_or(0).max(1800) as f32;
        let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        let x0 = RIGHT - 7.0 * 46.0 + 6.0;
        for (i, secs) in days.iter().enumerate() {
            let x = x0 + i as f32 * 46.0;
            let blocks = ((*secs as f32 / max) * 10.0).ceil() as i32;
            for b in 0..10 {
                let y = top + 72.0 - b as f32 * 8.0;
                let c = if b < blocks { if i == 6 { VIOLET_HI } else { VIOLET } } else { INK_HI };
                self.kit.p.fill(rect(x, y, 34.0, 6.0), c);
            }
            let (_, wd) = win::local_day(util::now() - (6 - i as u64) * 86400);
            self.kit.p.text(rect(x, top + 82.0, 34.0, 18.0), names[wd as usize], 11.5, Weight::Regular, Align::Center, if i == 6 { WHITE } else { DIM });
            if self.kit.over(rect(x, top - 4.0, 34.0, 104.0)) && *secs > 0 {
                self.kit.p.text(rect(x - 30.0, top - 24.0, 94.0, 18.0), &fmt_duration(*secs), 12.0, Weight::Medium, Align::Center, WHITE);
            }
        }
        self.y += 126.0;
        self.end(g);

        let g = self.group("Sessions", "Rejoin works while the server is still up.");
        if self.history.is_empty() {
            let cy = self.row("Nothing here yet", "");
            let _ = cy;
        }
        for i in (0..self.history.len()).rev().take(30) {
            let s = self.history[i].clone();
            let y = self.y;
            self.y += 54.0;
            if !(40.0..720.0).contains(&y) {
                continue;
            }
            self.game_icon(&s, rect(COL, y + 9.0, 36.0, 36.0));
            let name = if s.name.is_empty() { "Unknown game" } else { &s.name };
            self.kit.p.text(rect(COL + 50.0, y + 8.0, 380.0, 20.0), name, 14.0, Weight::Medium, Align::Left, WHITE);
            let mut sub = format!("{} · {}", fmt_ago(s.joined), fmt_duration(s.seconds));
            if !s.region.is_empty() {
                sub.push_str(&format!(" · {}", s.region));
            }
            self.kit.p.text(rect(COL + 50.0, y + 27.0, 400.0, 18.0), &sub, 12.5, Weight::Regular, Align::Left, DIM);
            if s.private {
                self.kit.p.text(rect(RIGHT - 120.0, y, 120.0, 54.0), "Private", 12.5, Weight::Regular, Align::Right, DIM);
            } else if util::now().saturating_sub(s.joined + s.seconds) < 24 * 3600 {
                if self.kit.button_end(("back", i), RIGHT, y + 27.0, "Rejoin").0 {
                    self.launch(self.join_target(), Some(uri::join_link(s.place, Some(&s.job))));
                }
            } else if self.kit.button_end(("play", i), RIGHT, y + 27.0, "Play").0 {
                self.launch(self.join_target(), Some(uri::join_link(s.place, None)));
            }
        }
        self.end(g);

        let g = self.group("While you play", "A small tray icon reads Roblox's own log file. It never touches the game.");
        if self.switch("Keep track of games", "Recently played, play time and flag results.", self.set.activity) {
            self.set.activity ^= true;
            self.set.save();
        }
        if self.switch("Show where the server is", "Looks up the server's address on ipinfo.io.", self.set.notify_region) {
            self.set.notify_region ^= true;
            self.set.save();
        }
        self.end(g);

        let g = self.group("Discord", "Your status reads Firstlight, with the game you are in and its picture. Without a game it says that you are in the main menu.");
        if self.switch("Show what I am playing", "", self.set.discord) {
            self.set.discord ^= true;
            self.set.save();
        }
        let id = self.set.discord_app.clone();
        let good = discord::valid_id(&id);
        let cy = self.row("Application ID", if good || id.is_empty() { "From discord.com/developers. Any application of yours works." } else { "An ID has 17 to 20 digits." });
        let mut text = id.clone();
        if self.kit.field("discord-app", rect(RIGHT - 220.0, cy - 16.0, 220.0, 32.0), &mut text, "Numbers only").0 {
            self.set.discord_app = text.chars().filter(char::is_ascii_digit).take(20).collect();
            self.set.save();
        }
        if self.switch("Let friends join", "Adds a button that leads to your public server.", self.set.discord_join) {
            self.set.discord_join ^= true;
            self.set.save();
        }
        self.end(g);
    }

    // -----------------------------------------------------------------------------------------
    // Settings

    pub fn settings(&mut self) {
        let g = self.group("Links", "What happens when you press Play on roblox.com.");
        let store = self.store.is_some();
        let cy = self.row("Website links open", if store { "The Store edition uses its own login." } else { "Install the Microsoft Store edition to choose it here." });
        let at = (self.set.web_links == Target::Store && store) as usize;
        if let Some(i) = self.kit.choice("links", RIGHT, cy, &["Roblox", "Microsoft Store"], at) {
            if i == 1 && !store {
                store::open_store_page();
            } else {
                self.set.web_links = if i == 1 { Target::Store } else { Target::Player };
                self.set.save();
            }
        }
        let portable = util::is_portable() || !util::installed_exe().is_file();
        for (studio, label, about) in [(false, "Open Roblox links", "Taken back automatically when Roblox changes them."), (true, "Open Studio links and place files", "Also .rbxl and .rbxlx files.")] {
            let on = if studio { self.set.handle_studio } else { self.set.handle_player } && !portable;
            if self.switch(label, if portable { "Available after installing Firstlight." } else { about }, on) {
                if portable {
                    self.say("Install Firstlight first");
                } else {
                    if studio {
                        self.set.handle_studio = !on;
                    } else {
                        self.set.handle_player = !on;
                    }
                    self.set.save();
                    registry::set_handler(studio, !on);
                }
            }
        }
        self.end(g);

        let g = self.group("Updates", "Downloads run over eight connections, and files that did not change are kept.");
        if self.switch("Turbo start", "Skip the version check if there was one in the last 30 minutes.", self.set.turbo) {
            self.set.turbo ^= true;
            self.set.save();
        }
        if self.switch("Play first, update later", "Small hotfixes wait until you close the game.", self.set.play_first) {
            self.set.play_first ^= true;
            self.set.save();
        }
        if self.switch("Prepare the next version", "Downloaded right after you close the game, never during it.", self.set.prefetch) {
            self.set.prefetch ^= true;
            self.set.save();
        }
        if self.switch("Remove old versions", "", self.set.clean) {
            self.set.clean ^= true;
            self.set.save();
        }
        self.end(g);

        let g = self.group("Storage", "");
        let disk = *self.disk.get_or_insert_with(|| util::dir_size(&util::versions_dir()));
        let cy = self.row("Installed versions", &format!("{} on disk", fmt_size(disk)));
        let (clean, x) = self.kit.button_end("clean", RIGHT, cy, "Clean up");
        if clean {
            let freed = deploy::clean_versions();
            self.disk = None;
            self.say(if freed > 0 { format!("Freed {}", fmt_size(freed)) } else { "Already tidy".into() });
        }
        if self.kit.button_end("folder", x - 8.0, cy, "Open folder").0 {
            let _ = std::fs::create_dir_all(util::home());
            win::open(&util::home().to_string_lossy());
        }
        let cy = self.row("Repair Roblox", "Downloads the current version again on the next start.");
        if self.kit.button_end("repair", RIGHT, cy, "Repair").0 {
            if self.running {
                self.say("Close Roblox first");
            } else {
                self.state = crate::config::State::update(|s| s.player = Default::default());
                deploy::clean_versions();
                self.disk = None;
                self.say("Roblox is downloaded again on the next start");
            }
        }
        self.end(g);

        let g = self.group("About", "");
        let cy = self.row(&format!("Firstlight {}", util::VERSION), "MIT licence. Not affiliated with Roblox Corporation.");
        if !portable && self.kit.button_end("uninstall", RIGHT, cy, "Uninstall").0 {
            let _ = std::env::current_exe().map(|e| std::process::Command::new(e).arg("--uninstall").spawn());
            self.quit = true;
        }
        self.end(g);
    }
}
