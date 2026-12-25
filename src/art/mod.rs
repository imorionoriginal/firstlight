//! Everything pixel-art: palette, font, sprites and the animated landscape.
//! All of it is drawn in code, so the executable ships without image files.

pub mod font;
pub mod icons;
pub mod palette;
pub mod scene;

/// A tiny software canvas in premultiplied BGRA (0xAARRGGBB).
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, px: vec![0xFF00_0000; (w.max(0) * h.max(0)) as usize] }
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32) -> u32 {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize]
        } else {
            0
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    /// Blend `c` over the canvas with a 0..1 factor.
    pub fn blend(&mut self, x: i32, y: i32, c: u32, a: f32) {
        let b = self.get(x, y);
        self.set(x, y, palette::mix(b, c, a));
    }
}
