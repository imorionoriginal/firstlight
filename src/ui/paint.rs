//! Direct2D and DirectWrite, reduced to what the interface needs.

use crate::art::{font, Canvas};
use std::collections::HashMap;
use std::path::Path;
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GENERIC_READ, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn inset(&self, d: f32) -> Rect {
        rect(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
    Bold,
}

pub struct Painter {
    pub rt: ID2D1RenderTarget,
    hwnd_rt: Option<ID2D1HwndRenderTarget>,
    dw: IDWriteFactory,
    wic: IWICImagingFactory,
    brush: ID2D1SolidColorBrush,
    family: HSTRING,
    formats: HashMap<(u32, Weight, Align, bool), IDWriteTextFormat>,
    widths: HashMap<(String, u32, Weight), f32>,
    scene: Option<(ID2D1Bitmap, i32, i32)>,
    pictures: HashMap<u64, Option<ID2D1Bitmap>>,
    pub scale: f32,
    #[cfg_attr(not(feature = "preview"), allow(dead_code))]
    offscreen: Option<IWICBitmap>,
}

fn color(c: u32) -> D2D1_COLOR_F {
    let f = |s: u32| ((c >> s) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: f(16), g: f(8), b: f(0), a: f(24) }
}

fn props(scale: f32) -> D2D1_RENDER_TARGET_PROPERTIES {
    D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0 * scale,
        dpiY: 96.0 * scale,
        ..Default::default()
    }
}

impl Painter {
    pub fn for_window(hwnd: HWND, w: u32, h: u32, scale: f32) -> Result<Self> {
        unsafe {
            let f: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let mut p = props(scale);
            p.pixelFormat.alphaMode = D2D1_ALPHA_MODE_IGNORE;
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: D2D_SIZE_U { width: w, height: h }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
            let rt = f.CreateHwndRenderTarget(&p, &hp)?;
            Self::new(rt.cast()?, Some(rt), scale, None)
        }
    }

    /// Render into memory. Used to preview pages without opening a window.
    #[cfg(feature = "preview")]
    pub fn offscreen(w: u32, h: u32, scale: f32) -> Result<Self> {
        unsafe {
            let f: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bmp = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let rt = f.CreateWicBitmapRenderTarget(&bmp, &props(scale))?;
            Self::new(rt, None, scale, Some(bmp))
        }
    }

    fn new(rt: ID2D1RenderTarget, hwnd_rt: Option<ID2D1HwndRenderTarget>, scale: f32, offscreen: Option<IWICBitmap>) -> Result<Self> {
        unsafe {
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let brush = rt.CreateSolidColorBrush(&color(0xFFFF_FFFF), None)?;
            let mut fonts = None;
            dw.GetSystemFontCollection(&mut fonts, false)?;
            let (mut index, mut exists) = (0, false.into());
            if let Some(c) = &fonts {
                c.FindFamilyName(w!("Segoe UI Variable Text"), &mut index, &mut exists)?;
            }
            let family = if exists.as_bool() { "Segoe UI Variable Text" } else { "Segoe UI" };
            Ok(Self {
                rt,
                hwnd_rt,
                dw,
                wic,
                brush,
                family: family.into(),
                formats: HashMap::new(),
                widths: HashMap::new(),
                scene: None,
                pictures: HashMap::new(),
                scale,
                offscreen,
            })
        }
    }

    pub fn resize(&mut self, w: u32, h: u32, scale: f32) {
        self.scale = scale;
        unsafe {
            if let Some(rt) = &self.hwnd_rt {
                let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                rt.SetDpi(96.0 * scale, 96.0 * scale);
            }
        }
    }

    pub fn begin(&self, clear: u32) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.Clear(Some(&color(clear)));
            self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            self.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
    }

    /// False means the device was lost and the painter has to be created again.
    pub fn end(&self) -> bool {
        unsafe { self.rt.EndDraw(None, None).is_ok() }
    }

    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    pub fn fill(&self, r: Rect, c: u32) {
        let (x0, y0) = (self.snap(r.x), self.snap(r.y));
        let (x1, y1) = (self.snap(r.right()).max(x0), self.snap(r.bottom()).max(y0));
        unsafe {
            self.brush.SetColor(&color(c));
            self.rt.FillRectangle(&D2D_RECT_F { left: x0, top: y0, right: x1, bottom: y1 }, &self.brush);
        }
    }

    pub fn hline(&self, x: f32, y: f32, w: f32, c: u32) {
        let y = self.snap(y);
        self.fill(rect(x, y, w, 1.0 / self.scale.min(1.0)), c);
    }

    /// Rectangle with stair-stepped corners, the pixel-art answer to a rounded one.
    pub fn notch(&self, r: Rect, u: f32, c: u32) {
        self.fill(rect(r.x + 2.0 * u, r.y, r.w - 4.0 * u, r.h), c);
        self.fill(rect(r.x + u, r.y + u, r.w - 2.0 * u, r.h - 2.0 * u), c);
        self.fill(rect(r.x, r.y + 2.0 * u, r.w, r.h - 4.0 * u), c);
    }

    pub fn notch_line(&self, r: Rect, u: f32, line: u32, inside: u32) {
        self.notch(r, u, line);
        self.notch(r.inset(1.0), u, inside);
    }

    /// Sprite pixels always cover whole screen pixels, otherwise the art turns uneven.
    fn whole(&self, u: f32) -> f32 {
        (u * self.scale).round().max(1.0) / self.scale
    }

    pub fn sprite(&self, art: &[&str], x: f32, y: f32, u: f32, c: u32) {
        let (x, y, u) = (self.snap(x), self.snap(y), self.whole(u));
        for (r, row) in art.iter().enumerate() {
            let b = row.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] != b'#' {
                    i += 1;
                    continue;
                }
                let s = i;
                while i < b.len() && b[i] == b'#' {
                    i += 1;
                }
                self.fill(rect(x + s as f32 * u, y + r as f32 * u, (i - s) as f32 * u, u), c);
            }
        }
    }

    /// Pixel font. `y` is the cap line, a capital is seven units tall.
    pub fn pixel_text(&self, x: f32, y: f32, u: f32, text: &str, c: u32) -> f32 {
        let (x, y, u) = (self.snap(x), self.snap(y), self.whole(u));
        font::runs(text, |rx, ry, n| self.fill(rect(x + rx as f32 * u, y + ry as f32 * u, n as f32 * u, u), c)) as f32 * u
    }

    fn format(&mut self, size: f32, weight: Weight, align: Align, wrap: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, weight, align, wrap);
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        unsafe {
            let wt = match weight {
                Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
                Weight::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
                Weight::Bold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            };
            let f = self
                .dw
                .CreateTextFormat(PCWSTR(self.family.as_ptr()), None, wt, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))
                .ok()?;
            let _ = f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            if wrap {
                let _ = f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, size * 1.45, size * 1.12);
            } else {
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                if let Ok(dots) = self.dw.CreateEllipsisTrimmingSign(&f) {
                    let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots);
                }
            }
            self.formats.insert(key, f.clone());
            Some(f)
        }
    }

    /// One line, vertically centred in `r`, cut with an ellipsis if it is too long.
    pub fn text(&mut self, r: Rect, text: &str, size: f32, weight: Weight, align: Align, c: u32) {
        self.draw(r, text, size, weight, align, false, c);
    }

    pub fn paragraph(&mut self, r: Rect, text: &str, size: f32, c: u32) {
        self.draw(r, text, size, Weight::Regular, Align::Left, true, c);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, r: Rect, text: &str, size: f32, weight: Weight, align: Align, wrap: bool, c: u32) {
        let Some(f) = self.format(size, weight, align, wrap) else { return };
        let t: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.brush.SetColor(&color(c));
            self.rt.DrawText(&t, &f, &r.d2d(), &self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    pub fn measure(&mut self, text: &str, size: f32, weight: Weight) -> f32 {
        let key = (text.to_string(), (size * 10.0) as u32, weight);
        if let Some(&w) = self.widths.get(&key) {
            return w;
        }
        let Some(f) = self.format(size, weight, Align::Left, false) else { return 0.0 };
        let t: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if let Ok(l) = self.dw.CreateTextLayout(&t, &f, 4000.0, 100.0) {
                let _ = l.GetMetrics(&mut m);
            }
        }
        if self.widths.len() > 2000 {
            self.widths.clear();
        }
        self.widths.insert(key, m.widthIncludingTrailingWhitespace);
        m.widthIncludingTrailingWhitespace
    }

    pub fn paragraph_height(&mut self, text: &str, size: f32, width: f32) -> f32 {
        let Some(f) = self.format(size, Weight::Regular, Align::Left, true) else { return 0.0 };
        let t: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if let Ok(l) = self.dw.CreateTextLayout(&t, &f, width, 1000.0) {
                let _ = l.GetMetrics(&mut m);
            }
        }
        m.height
    }

    pub fn push_clip(&self, r: Rect) {
        unsafe { self.rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn pop_clip(&self) {
        unsafe { self.rt.PopAxisAlignedClip() }
    }

    /// Upload the landscape and draw it with hard pixel edges.
    pub fn canvas(&mut self, c: &Canvas, x: f32, y: f32, unit: f32) {
        unsafe {
            if !matches!(&self.scene, Some((_, w, h)) if *w == c.w && *h == c.h) {
                let bp = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                self.scene = self.rt.CreateBitmap(D2D_SIZE_U { width: c.w as u32, height: c.h as u32 }, None, 0, &bp).ok().map(|b| (b, c.w, c.h));
            }
            let Some((b, _, _)) = &self.scene else { return };
            let _ = b.CopyFromMemory(None, c.px.as_ptr() as *const _, c.w as u32 * 4);
            let r = rect(self.snap(x), self.snap(y), c.w as f32 * unit, c.h as f32 * unit).d2d();
            self.rt.DrawBitmap(b, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        }
    }

    fn load_png(&self, path: &Path) -> Option<ID2D1Bitmap> {
        unsafe {
            let d = self.wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
            let conv = self.wic.CreateFormatConverter().ok()?;
            conv.Initialize(&d.GetFrame(0).ok()?, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
            self.rt.CreateBitmapFromWicBitmap(&conv, None).ok()
        }
    }

    /// Draw a cached picture. Returns false if there is none.
    pub fn picture(&mut self, key: u64, path: &Path, r: Rect, alpha: f32) -> bool {
        if !self.pictures.contains_key(&key) {
            let b = self.load_png(path);
            self.pictures.insert(key, b);
        }
        let Some(Some(b)) = self.pictures.get(&key) else { return false };
        unsafe { self.rt.DrawBitmap(b, Some(&r.d2d()), alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
        true
    }

    pub fn forget_pictures(&mut self) {
        self.pictures.clear();
    }

    /// Pixels of an offscreen painter as RGBA.
    #[cfg(feature = "preview")]
    pub fn pixels(&self) -> Option<Vec<u8>> {
        let b = self.offscreen.as_ref()?;
        unsafe {
            let (mut w, mut h) = (0, 0);
            b.GetSize(&mut w, &mut h).ok()?;
            let mut buf = vec![0u8; (w * h * 4) as usize];
            b.CopyPixels(std::ptr::null(), w * 4, &mut buf).ok()?;
            for p in buf.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255;
            }
            Some(buf)
        }
    }
}
