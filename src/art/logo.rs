//! The logo: a black cat in front of the rising sun. Also used by the build script for the icon.

const HEAD: [&str; 8] = [
    "#........#",
    "##......##",
    "##########",
    "##########",
    "##########",
    "##########",
    "##########",
    ".########.",
];

fn blend(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t.clamp(0.0, 1.0)) as u8)
}

/// One RGBA pixel of the 16x16 icon.
pub fn icon(x: i32, y: i32) -> [u8; 4] {
    let edge = |v: i32| v == 0 || v == 15;
    if edge(x) && edge(y) {
        return [0; 4];
    }
    let (hx, hy) = (x - 3, y - 8);
    if (0..10).contains(&hx) && (0..8).contains(&hy) && HEAD[hy as usize].as_bytes()[hx as usize] == b'#' {
        let eye = (hy == 4) && (hx == 2 || hx == 7);
        return if eye { [246, 243, 251, 255] } else { [10, 9, 14, 255] };
    }
    let (dx, dy) = (x as f32 - 7.5, y as f32 - 6.5);
    let d = (dx * dx + dy * dy).sqrt();
    if d < 4.9 {
        let c = blend([255, 255, 255], [201, 176, 255], (y as f32 - 3.0) / 8.0);
        return [c[0], c[1], c[2], 255];
    }
    let sky = blend([24, 15, 42], [110, 72, 183], y as f32 / 13.0);
    let c = blend([165, 124, 255], sky, (d - 4.6) / 4.5);
    [c[0], c[1], c[2], 255]
}
