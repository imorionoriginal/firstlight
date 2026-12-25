//! One palette for the landscape and the interface: black, white, violet.

pub const RAMP: [u32; 11] = [
    0xFF07060B, 0xFF0E0A17, 0xFF180F2A, 0xFF251742, 0xFF382262, 0xFF50318B, 0xFF6E48B7, 0xFF926BDD, 0xFFB795F3,
    0xFFD9C5FC, 0xFFF6F0FF,
];

pub const INK: u32 = 0xFF0A090E;
pub const INK_UP: u32 = 0xFF13111A;
pub const INK_HI: u32 = 0xFF1B1825;
pub const LINE: u32 = 0xFF211D2B;
pub const LINE_HI: u32 = 0xFF39334A;
pub const WHITE: u32 = 0xFFF6F3FB;
pub const SOFT: u32 = 0xFFA79FB8;
pub const DIM: u32 = 0xFF867E98;
pub const VIOLET: u32 = 0xFFA57CFF;
pub const VIOLET_HI: u32 = 0xFFC9B0FF;
pub const VIOLET_LO: u32 = 0xFF4B2F86;

#[inline]
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |s: u32| {
        let x = ((a >> s) & 255) as f32;
        let y = ((b >> s) & 255) as f32;
        ((x + (y - x) * t + 0.5) as u32).min(255) << s
    };
    0xFF00_0000 | ch(16) | ch(8) | ch(0)
}

const BAYER: [[f32; 4]; 4] = [
    [0.0, 8.0, 2.0, 10.0],
    [12.0, 4.0, 14.0, 6.0],
    [3.0, 11.0, 1.0, 9.0],
    [15.0, 7.0, 13.0, 5.0],
];

/// Ordered-dither threshold in (0,1) for a canvas position.
#[inline]
pub fn bayer(x: i32, y: i32) -> f32 {
    (BAYER[(y & 3) as usize][(x & 3) as usize] + 0.5) / 16.0
}

/// Map a continuous ramp position to a palette colour with ordered dithering.
#[inline]
pub fn dither(v: f32, x: i32, y: i32) -> u32 {
    let v = v.clamp(0.0, (RAMP.len() - 1) as f32);
    let i = (v + bayer(x, y)).floor() as usize;
    RAMP[i.min(RAMP.len() - 1)]
}
