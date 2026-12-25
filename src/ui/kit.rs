//! Widgets. State lives in the caller; the kit only remembers animations, focus and the pointer.

use super::paint::{rect, Align, Painter, Rect, Weight};
use crate::art::icons;
use crate::art::palette::*;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

#[derive(Default)]
pub struct Input {
    pub x: f32,
    pub y: f32,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub wheel: f32,
    pub chars: Vec<char>,
    /// Virtual key codes.
    pub keys: Vec<u16>,
    pub ctrl: bool,
    pub shift: bool,
}

impl Input {
    fn key(&self, k: u16) -> bool {
        self.keys.contains(&k)
    }
}

pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_SPACE: u16 = 0x20;
pub const VK_LEFT: u16 = 0x25;
pub const VK_RIGHT: u16 = 0x27;

pub struct Kit {
    pub p: Painter,
    pub input: Input,
    pub dt: f32,
    pub time: f64,
    /// Something is still moving, so the next frame should follow at once.
    pub moving: bool,
    pub hand: bool,
    /// A widget used the press, so it must not start a window drag.
    pub claimed: bool,
    pub focus: Option<u64>,
    focus_visible: bool,
    active: Option<u64>,
    anim: HashMap<u64, f32>,
    clip: Option<Rect>,
    order: Vec<(u64, Rect)>,
    last_order: Vec<(u64, Rect)>,
    /// Set when keyboard focus moved to something outside of the scroll view.
    pub reveal: Option<Rect>,
}

pub fn id(name: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut h);
    h.finish()
}

pub struct Click {
    pub hover: bool,
    pub clicked: bool,
    pub focused: bool,
}

impl Kit {
    pub fn new(p: Painter) -> Self {
        Self {
            p,
            input: Input { x: -100.0, y: -100.0, ..Default::default() },
            dt: 0.016,
            time: 0.0,
            moving: false,
            hand: false,
            claimed: false,
            focus: None,
            focus_visible: false,
            active: None,
            anim: HashMap::new(),
            clip: None,
            order: Vec::new(),
            last_order: Vec::new(),
            reveal: None,
        }
    }

    pub fn begin(&mut self) {
        self.moving = false;
        self.hand = false;
        self.claimed = false;
        self.reveal = None;
        if self.input.pressed {
            self.focus_visible = false;
        }
        if self.input.key(VK_TAB) && !self.last_order.is_empty() {
            let n = self.last_order.len();
            let at = self.focus.and_then(|f| self.last_order.iter().position(|o| o.0 == f));
            let next = match (at, self.input.shift) {
                (Some(i), false) => (i + 1) % n,
                (Some(i), true) => (i + n - 1) % n,
                (None, false) => 0,
                (None, true) => n - 1,
            };
            self.focus = Some(self.last_order[next].0);
            self.reveal = Some(self.last_order[next].1);
            self.focus_visible = true;
        }
    }

    pub fn end(&mut self) {
        if self.input.pressed && !self.claimed {
            self.focus = None;
        }
        if self.input.released {
            self.active = None;
        }
        self.last_order = std::mem::take(&mut self.order);
        let i = &mut self.input;
        i.pressed = false;
        i.released = false;
        i.wheel = 0.0;
        i.chars.clear();
        i.keys.clear();
    }

    /// Exponential easing towards `target`, remembered per id.
    pub fn ease(&mut self, id: u64, target: f32, speed: f32) -> f32 {
        let v = self.anim.entry(id).or_insert(target);
        let d = target - *v;
        if d.abs() < 0.004 {
            *v = target;
        } else {
            *v += d * (1.0 - (-speed * self.dt).exp());
            self.moving = true;
        }
        *v
    }

    pub fn jump(&mut self, id: u64, value: f32) {
        self.anim.insert(id, value);
    }

    pub fn set_clip(&mut self, r: Option<Rect>) {
        match r {
            Some(r) => self.p.push_clip(r),
            None => self.p.pop_clip(),
        }
        self.clip = r;
    }

    fn visible(&self, r: Rect) -> bool {
        self.clip.is_none_or(|c| r.bottom() > c.y && r.y < c.bottom())
    }

    pub fn over(&self, r: Rect) -> bool {
        r.has(self.input.x, self.input.y) && self.clip.is_none_or(|c| c.has(self.input.x, self.input.y))
    }

    pub fn click(&mut self, id: u64, r: Rect) -> Click {
        self.order.push((id, r));
        let hover = self.over(r) && (self.active.is_none() || self.active == Some(id));
        if hover {
            self.hand = true;
        }
        if hover && self.input.pressed {
            self.active = Some(id);
            self.focus = Some(id);
            self.claimed = true;
        }
        let focused = self.focus == Some(id);
        let by_key = focused && self.focus_visible && (self.input.key(VK_RETURN) || self.input.key(VK_SPACE));
        let clicked = (hover && self.input.released && self.active == Some(id)) || by_key;
        Click { hover, clicked, focused: focused && self.focus_visible }
    }

    fn focus_ring(&self, r: Rect, on: bool) {
        if on {
            let o = rect(r.x - 4.0, r.y - 4.0, r.w + 8.0, r.h + 8.0);
            for (x, y, dx, dy) in [(o.x, o.y, 1.0, 1.0), (o.right(), o.y, -1.0, 1.0), (o.x, o.bottom(), 1.0, -1.0), (o.right(), o.bottom(), -1.0, -1.0)] {
                let h = if dx > 0.0 { rect(x, if dy > 0.0 { y } else { y - 2.0 }, 8.0, 2.0) } else { rect(x - 8.0, if dy > 0.0 { y } else { y - 2.0 }, 8.0, 2.0) };
                let v = if dy > 0.0 { rect(if dx > 0.0 { x } else { x - 2.0 }, y, 2.0, 8.0) } else { rect(if dx > 0.0 { x } else { x - 2.0 }, y - 8.0, 2.0, 8.0) };
                self.p.fill(h, VIOLET);
                self.p.fill(v, VIOLET);
            }
        }
    }

    pub fn button(&mut self, name: impl Hash, r: Rect, label: &str) -> bool {
        let id = id(name);
        let c = self.click(id, r);
        let h = self.ease(id, c.hover as u8 as f32, 18.0);
        let press = if c.hover && self.input.down { 1.0 } else { 0.0 };
        let r2 = rect(r.x, r.y + press, r.w, r.h);
        if self.visible(r) {
            self.p.notch_line(r2, 2.0, mix(LINE_HI, VIOLET, h), mix(INK, INK_HI, h));
            self.p.text(r2, label, 13.0, Weight::Medium, Align::Center, mix(SOFT, WHITE, 0.4 + 0.6 * h));
            self.focus_ring(r, c.focused);
        }
        c.clicked
    }

    /// Right-aligned quiet button sized to its label. Returns (clicked, left edge).
    pub fn button_end(&mut self, name: impl Hash, right: f32, cy: f32, label: &str) -> (bool, f32) {
        let w = self.p.measure(label, 13.0, Weight::Medium) + 28.0;
        let r = rect(right - w, cy - 16.0, w, 32.0);
        (self.button(name, r, label), r.x)
    }

    pub fn toggle(&mut self, name: impl Hash, right: f32, cy: f32, on: bool) -> bool {
        let id = id(name);
        let r = rect(right - 44.0, cy - 12.0, 44.0, 24.0);
        let c = self.click(id, rect(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0));
        let k = self.ease(id, on as u8 as f32, 16.0);
        let h = self.ease(id ^ 1, c.hover as u8 as f32, 18.0);
        if self.visible(r) {
            self.p.notch_line(r, 2.0, mix(mix(LINE_HI, DIM, h), VIOLET, k), mix(INK, VIOLET_LO, k));
            let x = r.x + 4.0 + 20.0 * k;
            self.p.notch(rect(x, r.y + 4.0, 16.0, 16.0), 1.0, mix(mix(DIM, SOFT, h), WHITE, k));
            self.focus_ring(r, c.focused);
        }
        c.clicked
    }

    pub fn choice_width(&mut self, options: &[&str]) -> f32 {
        options.iter().map(|o| self.p.measure(o, 13.0, Weight::Medium) + 24.0).sum::<f32>() + 6.0
    }

    /// Row of options, right-aligned at `right`. Returns the picked index.
    pub fn choice(&mut self, name: impl Hash, right: f32, cy: f32, options: &[&str], selected: usize) -> Option<usize> {
        let base = id(name);
        let widths: Vec<f32> = options.iter().map(|o| self.p.measure(o, 13.0, Weight::Medium) + 24.0).collect();
        let total: f32 = widths.iter().sum::<f32>() + 6.0;
        let frame = rect(right - total, cy - 17.0, total, 34.0);
        let mut picked = None;
        let show = self.visible(frame);
        if show {
            self.p.notch_line(frame, 2.0, LINE_HI, INK);
        }
        let target: f32 = frame.x + 3.0 + widths[..selected.min(options.len() - 1)].iter().sum::<f32>();
        let sx = self.ease(base ^ 7, target, 22.0);
        let sw = self.ease(base ^ 8, widths[selected.min(options.len() - 1)], 22.0);
        if show {
            self.p.notch(rect(sx, frame.y + 3.0, sw, 28.0), 2.0, WHITE);
        }
        let mut x = frame.x + 3.0;
        for (i, o) in options.iter().enumerate() {
            let r = rect(x, frame.y, widths[i], frame.h);
            let c = self.click(base.wrapping_add(100 + i as u64), r);
            let h = self.ease(base.wrapping_add(200 + i as u64), c.hover as u8 as f32, 18.0);
            let k = self.ease(base.wrapping_add(300 + i as u64), (i == selected) as u8 as f32, 22.0);
            if show {
                self.p.text(r, o, 13.0, Weight::Medium, Align::Center, mix(mix(SOFT, WHITE, h), INK, k));
                self.focus_ring(rect(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 8.0), c.focused);
            }
            if c.clicked && i != selected {
                picked = Some(i);
            }
            x += widths[i];
        }
        picked
    }

    /// Stepped slider. Returns the new value while it is dragged.
    pub fn slider(&mut self, name: impl Hash, r: Rect, min: f32, max: f32, step: f32, value: f32) -> Option<f32> {
        let id = id(name);
        let hit = rect(r.x - 8.0, r.y - 6.0, r.w + 16.0, r.h + 12.0);
        let c = self.click(id, hit);
        let held = self.active == Some(id) && self.input.down;
        let mut new = None;
        if held {
            self.hand = true;
            let k = ((self.input.x - r.x - 6.0) / (r.w - 12.0)).clamp(0.0, 1.0);
            new = Some(((min + (max - min) * k) / step).round() * step);
        } else if c.focused {
            let d = self.input.key(VK_RIGHT) as i32 - self.input.key(VK_LEFT) as i32;
            if d != 0 {
                new = Some(((value + d as f32 * step) / step).round() * step);
            }
        }
        let shown = new.unwrap_or(value).clamp(min, max);
        let k = (shown - min) / (max - min);
        let h = self.ease(id, (c.hover || held) as u8 as f32, 18.0);
        if self.visible(r) {
            let cy = r.y + r.h / 2.0;
            // The track is a row of pixels, filled up to the value.
            let n = ((r.w - 12.0) / 6.0).floor() as i32;
            for i in 0..n {
                let on = (i as f32 + 0.5) / n as f32 <= k;
                self.p.fill(rect(r.x + 6.0 + i as f32 * 6.0, cy - 2.0, 4.0, 4.0), if on { mix(VIOLET, VIOLET_HI, h) } else { LINE_HI });
            }
            let x = r.x + 6.0 + (r.w - 12.0) * k;
            self.p.notch(rect(x - 8.0, cy - 10.0, 16.0, 20.0), 1.0, INK);
            self.p.notch(rect(x - 5.0, cy - 8.0, 10.0, 16.0), 1.0, WHITE);
            self.focus_ring(rect(r.x, cy - 9.0, r.w, 18.0), c.focused);
        }
        new.map(|v| v.clamp(min, max)).filter(|v| (v - value).abs() > step * 0.01)
    }

    /// Single-line input. Returns (changed, enter pressed).
    pub fn field(&mut self, name: impl Hash, r: Rect, text: &mut String, hint: &str) -> (bool, bool) {
        let id = id(name);
        let c = self.click(id, r);
        let focused = self.focus == Some(id);
        let h = self.ease(id, (focused || c.hover) as u8 as f32, 18.0);
        let (mut changed, mut enter) = (false, false);
        if focused {
            for ch in std::mem::take(&mut self.input.chars) {
                if !ch.is_control() && text.chars().count() < 4000 {
                    text.push(ch);
                    changed = true;
                }
            }
            if self.input.key(VK_BACK) {
                if self.input.ctrl {
                    text.clear();
                } else {
                    text.pop();
                }
                changed = true;
            }
            if self.input.ctrl && self.input.key(b'V' as u16) {
                text.push_str(crate::win::get_clipboard().lines().next().unwrap_or("").trim());
                changed = true;
            }
            if self.input.ctrl && self.input.key(b'C' as u16) {
                crate::win::set_clipboard(text);
            }
            enter = self.input.key(VK_RETURN);
        }
        if self.visible(r) {
            self.p.notch_line(r, 2.0, mix(LINE_HI, VIOLET, if focused { 1.0 } else { h * 0.5 }), INK);
            let inner = rect(r.x + 12.0, r.y, r.w - 24.0, r.h);
            if text.is_empty() && !focused {
                self.p.text(inner, hint, 13.0, Weight::Regular, Align::Left, DIM);
            } else {
                let w = self.p.measure(text, 13.0, Weight::Regular);
                let shift = (w - inner.w + 4.0).max(0.0);
                self.p.push_clip(inner);
                self.p.text(rect(inner.x - shift, r.y, w + 8.0, r.h), text, 13.0, Weight::Regular, Align::Left, WHITE);
                if focused && (self.time * 1.6).fract() < 0.6 {
                    self.p.fill(rect(inner.x - shift + w + 1.0, r.y + r.h / 2.0 - 8.0, 2.0, 16.0), VIOLET);
                }
                self.p.pop_clip();
            }
        }
        (changed, enter)
    }

    pub fn icon_button(&mut self, name: impl Hash, r: Rect, art: &[&str], u: f32, idle: u32, hot: u32) -> bool {
        let id = id(name);
        let c = self.click(id, r);
        let h = self.ease(id, c.hover as u8 as f32, 20.0);
        let (w, hh) = (art[0].len() as f32 * u, art.len() as f32 * u);
        self.p.sprite(art, r.x + (r.w - w) / 2.0, r.y + (r.h - hh) / 2.0, u, mix(idle, hot, h));
        self.focus_ring(r.inset(4.0), c.focused);
        c.clicked
    }

    pub fn play_glyph(&self, x: f32, cy: f32, u: f32, c: u32) {
        self.p.sprite(icons::PLAY, x, cy - 3.5 * u, u, c);
    }
}
