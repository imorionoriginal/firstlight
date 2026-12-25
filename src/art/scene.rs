//! The living landscape: sky, sun or moon, stars, mountains, pines and a cat that watches it all.

use super::palette::{dither, mix, INK, RAMP, WHITE};
use super::Canvas;

#[derive(Clone, Copy, PartialEq)]
pub enum Pose {
    /// Looking at the sunrise.
    Watching,
    /// Looking at you.
    Curious,
    /// Eyes closed, tail curled.
    Asleep,
    /// On the way somewhere, to the left if true.
    Running(bool),
}

pub struct Scene {
    pub t: f64,
    /// Sun height above the horizon, -0.4 (deep night) to 1.0 (morning).
    pub sun: f32,
    pub sun_x: f32,
    /// Row where the farthest land meets the sky.
    pub horizon: i32,
    /// Row where the foreground hill starts.
    pub ground: i32,
    pub cat_x: i32,
    pub pose: Pose,
    /// Seconds since the cat was petted.
    pub petted: Option<f32>,
    pub parallax: f32,
    pub moon: bool,
    pub sun_size: Option<f32>,
    /// How much the upper sky is darkened so that text stays readable.
    pub shade_top: i32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            t: 0.0,
            sun: 0.3,
            sun_x: 0.68,
            horizon: 74,
            ground: 98,
            cat_x: 220,
            pose: Pose::Watching,
            petted: None,
            parallax: 0.0,
            moon: false,
            sun_size: None,
            shade_top: 0,
        }
    }
}

const BODY: &[&str] = &[
    ".........######......",
    "........########.....",
    ".......#########.....",
    "......##########.....",
    ".....############....",
    "....#############....",
    "...##############....",
    "...##############....",
    "..###############....",
    "..###############....",
    ".################....",
    ".################....",
    ".################....",
    ".################....",
    ".###############.....",
    ".###########.###.....",
    ".###########.###.....",
    ".###########.###.....",
    ".###########.###.....",
    ".############.###....",
    "##################...",
];

const HEAD_SIDE: &[&str] = &[
    "..#......#...",
    "..##....##...",
    "..###..###...",
    ".#########...",
    ".##########..",
    ".##########..",
    ".###########.",
    ".############",
    ".###########.",
    "..#########..",
    "...#######...",
];

const HEAD_FRONT: &[&str] = &[
    "#.........#..",
    "##.......##..",
    "###.....###..",
    "###########..",
    "###########..",
    "###########..",
    "###########..",
    "###########..",
    "###########..",
    ".#########...",
    "..#######....",
];

const SLEEP: &[&str] = &[
    ".......................#.....#..",
    "......#########........##...##..",
    "....#############......#######..",
    "..################....#########.",
    ".###################.##########.",
    ".###############################",
    "################################",
    "################################",
    "################################",
    "###############################.",
    ".#############################..",
];

const RUN: &[&str] = &[
    "......................#.....#..",
    "......................##...##..",
    "......................#######..",
    "......................########.",
    "......................########.",
    "...................###########.",
    "...###################.#######.",
    ".######################.####...",
    ".########################......",
    ".########################......",
    ".#######################.......",
    "..######################.......",
    "...####################........",
];

const HEART: &[&str] = &["#.#", "###", ".#."];

fn hash(n: i32) -> f32 {
    let mut x = n as u32;
    x = x.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    (x & 0xFFFF) as f32 / 65535.0
}

fn noise(x: f32, seed: i32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let a = hash(i as i32 + seed * 7919);
    let b = hash(i as i32 + 1 + seed * 7919);
    a + (b - a) * f
}

/// Sharp mountain profile, 0..1.
fn ridge(x: f32, seed: i32) -> f32 {
    let big = noise(x / 46.0, seed);
    let mid = noise(x / 17.0, seed + 1);
    let fine = noise(x / 5.0, seed + 2);
    big * 0.62 + mid * 0.28 + fine * 0.10
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Scene {
    pub fn sun_pos(&self, w: i32) -> (f32, f32) {
        let r = self.sun_radius();
        let travel = self.horizon as f32 * 0.78;
        (self.sun_x * w as f32, self.horizon as f32 + r * 0.55 - self.sun * travel)
    }

    fn sun_radius(&self) -> f32 {
        if let Some(r) = self.sun_size {
            r
        } else if self.moon {
            8.5
        } else {
            (self.horizon as f32 * 0.21).clamp(9.0, 17.0)
        }
    }

    /// Bounding box of the cat in canvas pixels, for hit testing.
    pub fn cat_rect(&self) -> (i32, i32, i32, i32) {
        (self.cat_x - 12, self.cat_ground() - 32, 34, 34)
    }

    fn hill(&self, x: i32) -> i32 {
        let d = (x - self.cat_x - 8) as f32;
        let mound = 7.0 * (-(d * d) / 2600.0).exp();
        let roll = 2.4 * ((x as f32) * 0.021 + 1.3).sin();
        self.ground - (mound + roll).round() as i32
    }

    fn cat_ground(&self) -> i32 {
        self.hill(self.cat_x + 8)
    }

    pub fn render(&self, c: &mut Canvas) {
        self.sky(c);
        self.stars(c);
        self.disc(c);
        self.clouds(c);
        self.birds(c);
        self.land(c);
        self.foreground(c);
        self.cat(c);
        self.motes(c);
    }

    fn sky(&self, c: &mut Canvas) {
        let (sx, sy) = self.sun_pos(c.w);
        let day = smooth(-0.25, 0.75, self.sun);
        let low = smooth(-0.45, 0.05, self.sun);
        let hz = self.horizon as f32;
        let reach = if self.moon { 13.0 } else { 20.0 + 34.0 * day };
        let power = if self.moon { 2.6 } else { 1.2 + 4.6 * low };
        for y in 0..c.h.min(self.horizon + 30) {
            let ny = (y as f32 / hz).min(1.0);
            let top = 0.15 + 1.5 * day;
            let bottom = 1.5 + 2.1 * low + 2.2 * day;
            let mut base = top + (bottom - top) * ny.powf(1.55);
            if y < self.shade_top {
                base -= (1.0 - y as f32 / self.shade_top as f32) * 1.6;
            }
            for x in 0..c.w {
                let dx = (x as f32 - sx) * 0.72;
                let dy = y as f32 - sy;
                let d = (dx * dx + dy * dy).sqrt();
                let v = base.max(0.0) + power * (-d / reach).exp();
                c.px[(y * c.w + x) as usize] = dither(v.min(8.4), x, y);
            }
        }
    }

    fn stars(&self, c: &mut Canvas) {
        let vis = 1.0 - smooth(-0.1, 0.75, self.sun);
        if vis <= 0.02 {
            return;
        }
        let count = c.w * self.horizon / 210;
        for i in 0..count {
            let x = (hash(i * 3 + 11) * c.w as f32) as i32;
            let y = (hash(i * 5 + 77).powf(1.4) * self.horizon as f32 * 0.86) as i32;
            let tw = ((self.t * (0.5 + hash(i) as f64 * 1.3) + hash(i + 900) as f64 * std::f64::consts::TAU).sin() * 0.5 + 0.5) as f32;
            let bright = vis * (0.25 + 0.75 * tw) * (0.35 + 0.65 * hash(i + 31));
            c.blend(x, y, WHITE, bright);
            if hash(i + 4000) > 0.94 {
                for (ox, oy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    c.blend(x + ox, y + oy, RAMP[8], bright * 0.45);
                }
            }
        }
        // A shooting star every now and then.
        let period = 11.0;
        let k = (self.t / period).floor();
        let p = (self.t - k * period) as f32;
        if p < 0.7 && vis > 0.3 {
            let sx = 20.0 + hash(k as i32 + 5) * c.w as f32 * 0.6;
            let sy = 6.0 + hash(k as i32 + 9) * self.horizon as f32 * 0.3;
            for i in 0..12 {
                let q = p * 70.0 - i as f32;
                if q > 0.0 {
                    c.blend((sx + q) as i32, (sy + q * 0.45) as i32, WHITE, vis * (1.0 - i as f32 / 12.0) * (1.0 - p / 0.7));
                }
            }
        }
    }

    fn disc(&self, c: &mut Canvas) {
        let (sx, sy) = self.sun_pos(c.w);
        let r = self.sun_radius();
        let ri = r.ceil() as i32 + 1;
        for y in -ri..=ri {
            for x in -ri..=ri {
                let (px, py) = ((sx + x as f32).round() as i32, (sy + y as f32).round() as i32);
                let d2 = (x * x + y * y) as f32;
                if d2 > r * r + 1.0 || py > self.horizon + 26 {
                    continue;
                }
                if self.moon {
                    let (mx, my) = (x as f32 + 4.2, y as f32 + 2.2);
                    if mx * mx + my * my < r * r * 0.86 {
                        continue;
                    }
                    c.set(px, py, if d2 > (r - 1.6) * (r - 1.6) { RAMP[9] } else { RAMP[10] });
                } else {
                    let v = 10.0 - (y as f32 + r) / (2.0 * r) * 1.25;
                    c.set(px, py, dither(v, px, py));
                }
            }
        }
    }

    fn clouds(&self, c: &mut Canvas) {
        let lit = smooth(-0.3, 0.4, self.sun);
        for i in 0..5 {
            let speed = 0.5 + hash(i + 60) as f64 * 0.7;
            let span = c.w as f64 + 120.0;
            let x0 = ((hash(i + 41) as f64 * span + self.t * speed) % span) as i32 - 60;
            let y0 = (self.horizon as f32 * (0.34 + 0.44 * hash(i + 17))) as i32;
            let len = 24 + (hash(i + 23) * 34.0) as i32;
            for row in 0..3 {
                let inset = [7, 0, 5][row as usize] + (hash(i * 9 + row) * 5.0) as i32;
                for x in inset..len - inset {
                    let (px, py) = (x0 + x, y0 + row);
                    if super::palette::bayer(px, py) < 0.72 {
                        c.blend(px, py, if row == 2 { RAMP[8] } else { RAMP[6] }, 0.12 + 0.34 * lit);
                    }
                }
            }
        }
    }

    fn birds(&self, c: &mut Canvas) {
        if self.sun < 0.05 || self.moon {
            return;
        }
        let span = c.w as f64 + 160.0;
        let lead = (self.t * 7.0) % span - 40.0;
        for i in 0..4 {
            let x = (lead - i as f64 * 9.0 - hash(i) as f64 * 5.0) as i32;
            let y = (self.horizon as f32 * 0.3) as i32 + (hash(i + 3) * 9.0) as i32 + ((self.t * 0.9 + i as f64).sin() * 1.5) as i32;
            let up = ((self.t * 5.0 + i as f64 * 1.7).sin()) > 0.0;
            let col = RAMP[1];
            c.set(x, y, col);
            let wy = if up { -1 } else { 1 };
            c.set(x - 1, y + wy.min(0), col);
            c.set(x + 1, y + wy.min(0), col);
            c.set(x - 2, y + wy, col);
            c.set(x + 2, y + wy, col);
        }
    }

    fn land(&self, c: &mut Canvas) {
        let (sx, _) = self.sun_pos(c.w);
        let light = smooth(-0.35, 0.5, self.sun);
        // (seed, base row offset, height, ramp value, haze, parallax)
        let layers = [
            (3, 0, 32.0, 3.7 + 1.7 * light, 1.6, 2.0),
            (14, 9, 24.0, 2.5 + 0.7 * light, 1.9, 4.0),
            (29, 18, 14.0, 1.1 + 0.3 * light, 1.0, 7.0),
        ];
        for (n, &(seed, off, height, tone, haze, depth)) in layers.iter().enumerate() {
            let shift = self.parallax * depth + seed as f32 * 91.0;
            for x in 0..c.w {
                let mut top = (self.horizon + off) as f32 - ridge(x as f32 + shift, seed) * height + height * 0.28;
                if n == 2 {
                    // Pine line on the nearest ridge.
                    let k = ((x as f32 + shift) / 5.0).floor();
                    let local = (x as f32 + shift) - k * 5.0 - 2.0;
                    let tall = 3.0 + hash(k as i32 + 700) * 6.0;
                    top -= (tall - local.abs() * tall * 0.52).max(0.0);
                }
                let top = top.round() as i32;
                let near_sun = (-((x as f32 - sx).abs()) / 60.0).exp();
                for y in top..(self.ground + 8).min(c.h) {
                    let depth_in = (y - top) as f32;
                    let mut v = tone + haze * light * (depth_in / (height * 0.95)).min(1.0);
                    v += near_sun * light * (0.9 - n as f32 * 0.25);
                    if depth_in < 1.0 && n < 2 {
                        v += 1.1 * near_sun * light;
                    }
                    c.set(x, y, dither(v.min(7.0), x, y));
                }
            }
        }
    }

    fn foreground(&self, c: &mut Canvas) {
        let wind = self.t * 1.3;
        for x in 0..c.w {
            let top = self.hill(x);
            for y in top..c.h {
                c.set(x, y, INK);
            }
            // Grass.
            let r = hash(x + 5000);
            if r > 0.52 {
                let len = 1 + (r * 7.0) as i32 % 5;
                for i in 0..len {
                    let sway = ((wind + x as f64 * 0.09).sin() * i as f64 * 0.32).round() as i32;
                    c.set(x + sway, top - 1 - i, INK);
                }
            }
        }
    }

    fn stamp(&self, c: &mut Canvas, art: &[&str], x: i32, y: i32, mask: &mut Vec<(i32, i32)>) {
        for (r, row) in art.iter().enumerate() {
            for (k, ch) in row.bytes().enumerate() {
                if ch == b'#' {
                    let p = (x + k as i32, y + r as i32);
                    c.set(p.0, p.1, INK);
                    mask.push(p);
                }
            }
        }
    }

    fn cat(&self, c: &mut Canvas) {
        let gx = self.cat_x;
        let gy = self.cat_ground();
        let mut mask: Vec<(i32, i32)> = Vec::with_capacity(400);
        let breathe = if (self.t * 0.55).fract() < 0.5 { 0 } else { 1 };

        if self.pose == Pose::Asleep {
            let y = gy - SLEEP.len() as i32 + 1;
            self.stamp(c, &SLEEP[..6], gx - 8, y + breathe, &mut mask);
            self.stamp(c, &SLEEP[6..], gx - 8, y + 6, &mut mask);
            self.rim(c, &mask);
            for k in 0..2 {
                let p = ((self.t * 0.45 + k as f64 * 0.5).fract()) as f32;
                let zx = gx + 25 + (p * 7.0) as i32;
                let zy = y - 2 - (p * 12.0) as i32;
                let a = (1.0 - p) * 0.9;
                for (ox, oy) in [(0, 0), (1, 0), (2, 0), (1, 1), (0, 2), (1, 2), (2, 2)] {
                    c.blend(zx + ox, zy + oy, RAMP[9], a);
                }
            }
            return;
        }

        if let Pose::Running(left) = self.pose {
            let phase = self.t * 17.0;
            let hop = if phase.sin() > 0.3 { 1 } else { 0 };
            let y = gy - RUN.len() as i32 - 5 - hop;
            let flip = |x: i32| gx + if left { 24 - x } else { x - 6 };
            let mut dot = |x: i32, y: i32| {
                c.set(flip(x), y, INK);
                mask.push((flip(x), y));
            };
            for (r, row) in RUN.iter().enumerate() {
                for (k, ch) in row.bytes().enumerate() {
                    if ch == b'#' {
                        dot(k as i32, y + r as i32);
                    }
                }
            }
            for i in 0..13 {
                let s = i as f64 / 12.0;
                let lift = (phase * 0.5 + s * 2.0).sin() * 1.6 * s;
                for o in 0..2 {
                    dot(1 - (s * 9.0) as i32, y + 7 + o - (s * 4.0 + lift) as i32);
                }
            }
            for (n, x0) in [4, 7, 18, 21].into_iter().enumerate() {
                let swing = (phase + [0.0, 0.9, 3.1, 4.0][n]).sin();
                for i in 0..6 {
                    let x = x0 + (swing * i as f64 * 0.9).round() as i32;
                    dot(x, y + 12 + i);
                    dot(x + 1, y + 12 + i);
                }
            }
            self.rim(c, &mask);
            return;
        }

        // Tail first, so the body covers its root.
        let sway = (self.t * 1.7).sin() as f32;
        let flick = ((self.t * 0.37).sin().max(0.0).powi(6)) as f32 * (self.t * 11.0).sin() as f32;
        let steps = 56;
        for i in 0..=steps {
            let s = i as f32 / steps as f32;
            let tx = gx as f32 + 1.0 - 12.5 * (s * 1.9).sin().max(0.0) - 1.0 * s;
            let ty = gy as f32 - 1.0 - 20.0 * s * s - 1.0 * s;
            let bend = (sway * 3.4 + flick * 2.6) * s * s;
            let (px, py) = ((tx + bend).round() as i32, ty.round() as i32);
            for (ox, oy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                if s > 0.93 && oy == 0 && ox == 0 {
                    continue;
                }
                c.set(px + ox, py + oy, INK);
                mask.push((px + ox, py + oy));
            }
        }

        let by = gy - BODY.len() as i32 + 1;
        self.stamp(c, &BODY[..9], gx, by + breathe, &mut mask);
        self.stamp(c, &BODY[8..], gx, by + 8, &mut mask);
        let head = if self.pose == Pose::Curious { HEAD_FRONT } else { HEAD_SIDE };
        let (hx, hy) = (gx + 6, by - head.len() as i32 + 2 + breathe);
        self.stamp(c, head, hx, hy, &mut mask);
        // Ear twitch.
        if self.pose == Pose::Watching && (self.t * 0.21).fract() < 0.02 {
            c.set(hx + 2, hy, self.sky_near(c, hx + 1, hy));
        }
        self.rim(c, &mask);

        if self.pose == Pose::Curious {
            let blink = (self.t * 0.31).fract() < 0.035;
            let happy = self.petted.is_some_and(|p| p < 1.8);
            for ex in [hx + 2, hx + 7] {
                if happy {
                    c.rect(ex, hy + 5, 2, 1, WHITE);
                    c.set(ex - 1, hy + 6, WHITE);
                    c.set(ex + 2, hy + 6, WHITE);
                } else if blink {
                    c.rect(ex, hy + 6, 2, 1, RAMP[7]);
                } else {
                    c.rect(ex, hy + 5, 2, 2, WHITE);
                    c.set(ex + 1, hy + 6, RAMP[6]);
                }
            }
            c.set(hx + 5, hy + 7, RAMP[7]);
        }

        if let Some(p) = self.petted {
            for k in 0..3 {
                let q = p - k as f32 * 0.22;
                if !(0.0..1.5).contains(&q) {
                    continue;
                }
                let x = hx + 4 + [0, -7, 7][k as usize] + ((q * 5.0 + k as f32).sin() * 1.6) as i32;
                let y = hy - 6 - (q * 13.0) as i32;
                for (r, row) in HEART.iter().enumerate() {
                    for (i, ch) in row.bytes().enumerate() {
                        if ch == b'#' {
                            c.blend(x + i as i32, y + r as i32, RAMP[9], 1.0 - q / 1.5);
                        }
                    }
                }
            }
        }
    }

    fn sky_near(&self, c: &Canvas, x: i32, y: i32) -> u32 {
        c.get(x, y)
    }

    /// Light the silhouette's edge where it faces the sun or moon.
    fn rim(&self, c: &mut Canvas, mask: &[(i32, i32)]) {
        let (sx, sy) = self.sun_pos(c.w);
        let set: std::collections::HashSet<(i32, i32)> = mask.iter().copied().collect();
        let strength = if self.moon { 0.55 } else { 0.35 + 0.65 * smooth(-0.3, 0.4, self.sun) };
        for &(x, y) in &set {
            let mut lit = 0.0f32;
            for (ox, oy) in [(1, 0), (-1, 0), (0, -1)] {
                if set.contains(&(x + ox, y + oy)) {
                    continue;
                }
                let (dx, dy) = (sx - x as f32, sy - y as f32);
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                lit = lit.max((dx / len * ox as f32 + dy / len * oy as f32).max(0.0));
            }
            if lit > 0.3 {
                c.set(x, y, mix(INK, RAMP[7], lit * strength * 0.8));
            }
        }
    }

    /// Slow dust in the light.
    fn motes(&self, c: &mut Canvas) {
        let a = smooth(-0.2, 0.5, self.sun) * 0.6;
        for i in 0..14 {
            let life = (self.t * (0.05 + hash(i + 300) as f64 * 0.06) + hash(i + 200) as f64).fract() as f32;
            let x = hash(i + 100) * c.w as f32 + life * 14.0;
            let y = self.ground as f32 - life * 46.0;
            c.blend(x as i32, y as i32, RAMP[9], a * (life * std::f32::consts::PI).sin());
        }
    }
}

/// A square picture for places that show Firstlight large, such as Discord. 64 pixels wide.
#[cfg(feature = "preview")]
pub fn portrait() -> Canvas {
    let mut c = Canvas::new(64, 64);
    Scene { t: 20.4, sun: 0.56, sun_x: 0.53, horizon: 48, ground: 66, cat_x: 23, pose: Pose::Curious, sun_size: Some(18.0), ..Default::default() }.render(&mut c);
    c
}

/// Sun height for a wall-clock hour, plus whether the moon is out.
pub fn sky_at(hour: f32) -> (f32, bool) {
    if (5.0..20.5).contains(&hour) {
        // Rises until midday, sets in the evening; stays low enough to be seen.
        let h = if hour < 12.5 { (hour - 5.0) / 7.5 } else { (20.5 - hour) / 8.0 };
        (-0.12 + 0.92 * h.clamp(0.0, 1.0).powf(0.8), false)
    } else {
        (0.62, true)
    }
}
