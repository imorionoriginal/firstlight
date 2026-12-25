//! Minimal, parallel ZIP extraction for Roblox packages. Whole-buffer inflate through libdeflate.

use anyhow::{anyhow, bail, Context, Result};
use rayon::prelude::*;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

struct Entry {
    name: String,
    method: u16,
    packed: usize,
    size: usize,
    offset: usize,
}

fn u16_at(b: &[u8], o: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(b.get(o..o + 2).context("zip: truncated")?.try_into()?) as usize)
}

fn u32_at(b: &[u8], o: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(b.get(o..o + 4).context("zip: truncated")?.try_into()?) as usize)
}

fn entries(zip: &[u8]) -> Result<Vec<Entry>> {
    let floor = zip.len().saturating_sub(65_557);
    let end = (floor..zip.len().saturating_sub(21))
        .rev()
        .find(|&i| zip[i..].starts_with(b"PK\x05\x06"))
        .ok_or_else(|| anyhow!("zip: no directory"))?;
    let count = u16_at(zip, end + 10)?;
    let mut o = u32_at(zip, end + 16)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if !zip.get(o..).is_some_and(|s| s.starts_with(b"PK\x01\x02")) {
            bail!("zip: bad directory entry");
        }
        let (n, x, c) = (u16_at(zip, o + 28)?, u16_at(zip, o + 30)?, u16_at(zip, o + 32)?);
        let name = zip.get(o + 46..o + 46 + n).context("zip: truncated")?;
        out.push(Entry {
            name: String::from_utf8_lossy(name).replace('\\', "/"),
            method: u16_at(zip, o + 10)? as u16,
            packed: u32_at(zip, o + 20)?,
            size: u32_at(zip, o + 24)?,
            offset: u32_at(zip, o + 42)?,
        });
        o += 46 + n + x + c;
    }
    Ok(out)
}

/// Reject absolute paths, drive letters and `..`.
pub fn safe_relative(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if name.contains(':') || !p.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        return None;
    }
    Some(p.components().filter(|c| matches!(c, Component::Normal(_))).collect())
}

/// Extract into `root/sub` and return the written paths relative to `root`.
pub fn extract(zip: &[u8], root: &Path, sub: &str, progress: &(dyn Fn(u64) + Sync)) -> Result<Vec<String>> {
    let mut list = Vec::new();
    let mut dirs = BTreeSet::new();
    for e in entries(zip)? {
        if e.name.ends_with('/') || e.name.is_empty() {
            continue;
        }
        let rel = safe_relative(&e.name).ok_or_else(|| anyhow!("zip: unsafe path"))?;
        let rel = Path::new(sub).join(rel);
        if let Some(d) = rel.parent() {
            dirs.insert(root.join(d));
        }
        list.push((e, rel));
    }
    fs::create_dir_all(root.join(sub))?;
    for d in &dirs {
        fs::create_dir_all(d)?;
    }
    // Start with the biggest file so it does not end up alone at the tail.
    list.sort_by_key(|(e, _)| std::cmp::Reverse(e.size));
    list.par_iter()
        .with_max_len(1)
        .map(|(e, rel)| {
            let o = e.offset;
            let data = o + 30 + u16_at(zip, o + 26)? + u16_at(zip, o + 28)?;
            let raw = zip.get(data..data + e.packed).context("zip: truncated data")?;
            let path = root.join(rel);
            match e.method {
                0 => fs::write(&path, raw),
                8 => {
                    let mut buf = vec![0u8; e.size];
                    let n = libdeflater::Decompressor::new()
                        .deflate_decompress(raw, &mut buf)
                        .map_err(|err| anyhow!("zip: {} ({err:?})", e.name))?;
                    if n != e.size {
                        bail!("zip: size mismatch in {}", e.name);
                    }
                    fs::write(&path, buf)
                }
                m => bail!("zip: unsupported method {m}"),
            }
            .with_context(|| format!("writing {}", rel.display()))?;
            progress(e.size as u64);
            Ok(rel.to_string_lossy().replace('\\', "/"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_paths_that_escape() {
        assert!(safe_relative("../evil.dll").is_none());
        assert!(safe_relative("a/../../evil.dll").is_none());
        assert!(safe_relative("C:/evil.dll").is_none());
        assert!(safe_relative("/evil.dll").is_none());
        assert_eq!(safe_relative("content/fonts/a.ttf").unwrap(), Path::new("content/fonts/a.ttf"));
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(entries(b"").is_err());
        assert!(entries(&[0u8; 100]).is_err());
        let mut z = vec![0u8; 60];
        z.extend(b"PK\x05\x06");
        z.extend([0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0]);
        assert!(entries(&z).is_err());
    }
}
