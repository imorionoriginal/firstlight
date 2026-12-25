//! Modifications: laid over a version folder and fully reversible.

use crate::art::icons;
use crate::config::{Cursor, Flags, Settings, State};
use crate::deploy::{originals_dir, version_dir, VersionManifest};
use crate::util::{self, log, mods_dir};
use anyhow::{Context, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

enum Source {
    File(PathBuf),
    Bytes(Vec<u8>),
}

const CURSORS: &str = "content/textures/Cursors/KeyboardMouse";
const FLAGS_FILE: &str = "ClientSettings/ClientAppSettings.json";

fn walk(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), base, out),
            Ok(t) if t.is_file() => out.extend(e.path().strip_prefix(base).map(Path::to_path_buf)),
            _ => {}
        }
    }
}

fn stamp(p: &Path) -> String {
    fs::metadata(p)
        .map(|m| {
            let t = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
            format!("{}:{}:{t};", p.display(), m.len())
        })
        .unwrap_or_default()
}

/// Bring the version folder in line with the settings. Does nothing when nothing changed.
pub fn sync(guid: &str, studio: bool, set: &Settings, flags: &Flags, state: &State) -> Result<()> {
    let mut manifest = VersionManifest::load(guid).context("version manifest is missing")?;
    let flag_map = if studio { flags.studio.clone() } else { crate::flags::effective(&flags.player, &state.verdicts, set.only_working_flags) };

    let mut user = Vec::new();
    walk(&mods_dir(), &mods_dir(), &mut user);
    user.sort();

    let mut print = format!("v1;{};{:?};", serde_json::to_string(&flag_map)?, set.cursor as u8);
    for p in &user {
        print.push_str(&stamp(&mods_dir().join(p)));
    }
    for p in [&set.font, &set.death_sound].into_iter().flatten() {
        print.push_str(&stamp(p));
    }
    let print = util::md5_hex(print.as_bytes());
    if manifest.fingerprint == print {
        return Ok(());
    }

    let root = version_dir(guid);
    let orig = originals_dir(guid);
    // Reads always go to the untouched copy, so repeated runs never stack up.
    let pristine = |rel: &str| {
        let o = orig.join(rel);
        if o.is_file() { o } else { root.join(rel) }
    };

    let mut plan: BTreeMap<String, Source> = BTreeMap::new();
    if set.cursor != Cursor::Default {
        plan.insert(format!("{CURSORS}/ArrowCursor.png"), Source::Bytes(cursor_png(set.cursor, true)));
        plan.insert(format!("{CURSORS}/ArrowFarCursor.png"), Source::Bytes(cursor_png(set.cursor, false)));
    }
    if let Some(s) = set.death_sound.as_ref().filter(|p| p.is_file()) {
        plan.insert("content/sounds/ouch.ogg".into(), Source::File(s.clone()));
        plan.insert("content/sounds/oof.ogg".into(), Source::File(s.clone()));
    }
    if let Some(f) = set.font.as_ref().filter(|p| p.is_file()) {
        let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("ttf").to_ascii_lowercase();
        let name = format!("FirstlightFont.{ext}");
        plan.insert(format!("content/fonts/{name}"), Source::File(f.clone()));
        for e in fs::read_dir(root.join("content/fonts/families")).into_iter().flatten().flatten() {
            let rel = format!("content/fonts/families/{}", e.file_name().to_string_lossy());
            if let Some(json) = redirect_font(&pristine(&rel), &format!("rbxasset://fonts/{name}")) {
                plan.insert(rel, Source::Bytes(json));
            }
        }
    }
    for p in user {
        let rel = p.to_string_lossy().replace('\\', "/");
        plan.insert(rel, Source::File(mods_dir().join(&p)));
    }
    if flag_map.is_empty() {
        plan.remove(FLAGS_FILE);
    } else {
        plan.insert(FLAGS_FILE.into(), Source::Bytes(serde_json::to_vec_pretty(&flag_map)?));
    }

    // Undo everything that is no longer wanted.
    for rel in &manifest.modded {
        if !plan.contains_key(rel) {
            let _ = fs::remove_file(root.join(rel));
            if orig.join(rel).is_file() {
                fs::rename(orig.join(rel), root.join(rel)).with_context(|| format!("restoring {rel}"))?;
            }
        }
    }
    for (rel, src) in &plan {
        let dst = root.join(rel);
        if let Some(d) = dst.parent() {
            fs::create_dir_all(d)?;
        }
        if dst.is_file() && !manifest.modded.contains(rel) {
            let keep = orig.join(rel);
            if let Some(d) = keep.parent() {
                fs::create_dir_all(d)?;
            }
            fs::rename(&dst, &keep).with_context(|| format!("backing up {rel}"))?;
        }
        // Always replace the file instead of writing into it: it may be hard-linked.
        let _ = fs::remove_file(&dst);
        match src {
            Source::Bytes(b) => fs::write(&dst, b),
            Source::File(f) => fs::copy(f, &dst).map(|_| ()),
        }
        .with_context(|| format!("applying {rel}"))?;
    }
    log(format!("applied {} modified files", plan.len()));
    manifest.modded = plan.into_keys().collect();
    manifest.fingerprint = print;
    manifest.save(guid)
}

/// Point every face of a font family to one file.
fn redirect_font(family: &Path, asset: &str) -> Option<Vec<u8>> {
    let mut v: Value = serde_json::from_slice(&fs::read(family).ok()?).ok()?;
    for face in v.get_mut("faces")?.as_array_mut()? {
        face["assetId"] = Value::String(asset.into());
    }
    serde_json::to_vec_pretty(&v).ok()
}

/// 64x64 RGBA image with the hot spot in the middle, as Roblox expects.
pub fn cursor_pixels(kind: Cursor, near: bool) -> Vec<u8> {
    let mut px = vec![0u8; 64 * 64 * 4];
    let mut set = |x: i32, y: i32, c: [u8; 4]| {
        if (0..64).contains(&x) && (0..64).contains(&y) {
            px[((y * 64 + x) * 4) as usize..][..4].copy_from_slice(&c);
        }
    };
    let ink = [10, 9, 14, 255];
    let fill = if near { [165, 124, 255, 255] } else { [246, 243, 251, 255] };
    match kind {
        Cursor::Default => {}
        Cursor::Pixel => {
            for (y, row) in icons::ARROW_CURSOR.iter().enumerate() {
                for (x, ch) in row.bytes().enumerate() {
                    match ch {
                        b'#' => set(32 + x as i32, 32 + y as i32, ink),
                        b'o' => set(32 + x as i32, 32 + y as i32, fill),
                        _ => {}
                    }
                }
            }
        }
        Cursor::Dot => {
            for y in -4..=4i32 {
                for x in -4..=4i32 {
                    let d = x * x + y * y;
                    if d <= 7 {
                        set(32 + x, 32 + y, fill);
                    } else if d <= 14 {
                        set(32 + x, 32 + y, ink);
                    }
                }
            }
        }
        Cursor::Cross => {
            for i in 4..=9i32 {
                for (dx, dy) in [(i, 0), (-i, 0), (0, i), (0, -i)] {
                    for o in -1..=1 {
                        let (ox, oy) = if dx == 0 { (o, 0) } else { (0, o) };
                        set(32 + dx + ox, 32 + dy + oy, if o == 0 && i < 9 { fill } else { ink });
                    }
                }
            }
            set(32, 32, fill);
        }
    }
    px
}

fn cursor_png(kind: Cursor, near: bool) -> Vec<u8> {
    encode_png(64, 64, &cursor_pixels(kind, near))
}

/// 1024x1024 picture of Kuro at sunrise, the source of docs/logo.png.
#[cfg(feature = "preview")]
pub fn portrait_png() -> Vec<u8> {
    const N: usize = 1024;
    let c = crate::art::scene::portrait();
    let mut px = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let p = c.get((x * c.w as usize / N) as i32, (y * c.h as usize / N) as i32);
            px.extend([(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
        }
    }
    encode_png(N as u32, N as u32, &px)
}

pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgba.len() + h as usize);
    for row in rgba.chunks_exact(w as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = libdeflater::Compressor::new(libdeflater::CompressionLvl::default());
    let mut data = vec![0; z.zlib_compress_bound(raw.len())];
    let n = z.zlib_compress(&raw, &mut data).unwrap_or(0);
    data.truncate(n);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        out.extend((body.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(body);
        let crc = libdeflater::crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    };
    let mut head = Vec::new();
    head.extend(w.to_be_bytes());
    head.extend(h.to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    out
}
