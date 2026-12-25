//! Finding, downloading and installing Roblox versions.
//!
//! Speed comes from three places: unchanged packages are hard-linked from the previous version,
//! packages other launchers already downloaded are reused, and what is left is fetched in ranges
//! over several connections while finished packages are already being unpacked.

use crate::config::{Install, State};
use crate::util::{self, log, versions_dir};
use crate::win::NamedMutex;
use crate::{net, unzip};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::Read;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const CHUNK: u64 = 6 << 20;
const CONNECTIONS: usize = 8;
const ATTEMPTS: usize = 6;
const MIRRORS: [&str; 6] = [
    "https://setup.rbxcdn.com/",
    "https://setup.rbxcdn.com/channel/common/",
    "https://setup-aws.rbxcdn.com/",
    "https://setup-ak.rbxcdn.com/channel/common/",
    "https://s3.amazonaws.com/setup.roblox.com/",
    "https://setup.rbxcdn.com/",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Stage {
    Starting,
    Checking,
    Downloading,
    Installing,
    Preparing,
    Launching,
    Waiting,
    Done,
    Failed,
}

/// Shared between the worker and whatever is drawing it.
#[derive(Default)]
pub struct Progress {
    stage: AtomicU8,
    pub down_total: AtomicU64,
    pub down_done: AtomicU64,
    pub unpack_total: AtomicU64,
    pub unpack_done: AtomicU64,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn set(&self, s: Stage) {
        self.stage.store(s as u8, SeqCst);
    }

    pub fn stage(&self) -> Stage {
        use Stage::*;
        [Starting, Checking, Downloading, Installing, Preparing, Launching, Waiting, Done, Failed]
            [self.stage.load(SeqCst).min(8) as usize]
    }

    pub fn fraction(&self) -> f32 {
        let (dt, dd) = (self.down_total.load(Relaxed) as f64, self.down_done.load(Relaxed) as f64);
        let (ut, ud) = (self.unpack_total.load(Relaxed) as f64, self.unpack_done.load(Relaxed) as f64);
        let total = dt + ut * 0.12;
        if total <= 0.0 { 0.0 } else { ((dd + ud * 0.12) / total).min(1.0) as f32 }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }
}

#[derive(Clone, Debug)]
pub struct Release {
    pub guid: String,
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub md5: String,
    pub packed: u64,
    pub size: u64,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct PackageFiles {
    pub md5: String,
    pub files: Vec<String>,
}

/// `versions/<guid>.json`. It only exists once a version is completely installed.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct VersionManifest {
    pub version: String,
    pub studio: bool,
    pub packages: BTreeMap<String, PackageFiles>,
    /// Files currently replaced by modifications.
    pub modded: Vec<String>,
    pub fingerprint: String,
}

pub fn version_dir(guid: &str) -> PathBuf {
    versions_dir().join(guid)
}

/// Untouched copies of files that modifications replaced.
pub fn originals_dir(guid: &str) -> PathBuf {
    versions_dir().join(format!("{guid}.orig"))
}

fn manifest_path(guid: &str) -> PathBuf {
    versions_dir().join(format!("{guid}.json"))
}

impl VersionManifest {
    pub fn load(guid: &str) -> Option<Self> {
        serde_json::from_slice(&fs::read(manifest_path(guid)).ok()?).ok()
    }

    pub fn save(&self, guid: &str) -> Result<()> {
        Ok(util::write_atomic(&manifest_path(guid), &serde_json::to_vec(self)?)?)
    }
}

pub fn exe_name(studio: bool) -> &'static str {
    if studio { "RobloxStudioBeta.exe" } else { "RobloxPlayerBeta.exe" }
}

pub fn exe_path(guid: &str, studio: bool) -> PathBuf {
    version_dir(guid).join(exe_name(studio))
}

pub fn is_installed(guid: &str, studio: bool) -> bool {
    valid_guid(guid) && manifest_path(guid).is_file() && exe_path(guid, studio).is_file()
}

/// The version id ends up in paths and URLs, so accept only the documented shape.
fn valid_guid(g: &str) -> bool {
    g.strip_prefix("version-").is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn latest(studio: bool, limit: Duration) -> Result<Release> {
    let kind = if studio { "WindowsStudio64" } else { "WindowsPlayer" };
    let mut last = anyhow!("no answer");
    for host in ["https://clientsettingscdn.roblox.com", "https://clientsettings.roblox.com"] {
        match net::get_json_within(&format!("{host}/v2/client-version/{kind}"), limit) {
            Ok(v) => {
                let guid = v["clientVersionUpload"].as_str().unwrap_or_default().to_string();
                if valid_guid(&guid) {
                    return Ok(Release { guid, version: v["version"].as_str().unwrap_or_default().to_string() });
                }
                last = anyhow!("unexpected version answer");
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub fn parse_manifest(text: &str) -> Result<Vec<Package>> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next() != Some("v0") {
        bail!("unknown package manifest format");
    }
    let mut out = Vec::new();
    while let Some(name) = lines.next() {
        let (Some(md5), Some(packed), Some(size)) = (lines.next(), lines.next(), lines.next()) else {
            bail!("package manifest is cut off");
        };
        if unzip::safe_relative(name).is_none_or(|p| p.components().count() != 1) || md5.len() != 32 {
            bail!("package manifest is malformed");
        }
        out.push(Package { name: name.into(), md5: md5.to_lowercase(), packed: packed.parse()?, size: size.parse()? });
    }
    Ok(out)
}

/// Where each package is unpacked, relative to the version folder.
fn target_dir(package: &str) -> Option<&'static str> {
    Some(match package {
        "RobloxApp.zip" | "RobloxStudio.zip" | "Libraries.zip" | "LibrariesQt5.zip" | "redist.zip" | "WebView2.zip" => "",
        "shaders.zip" => "shaders",
        "ssl.zip" => "ssl",
        "WebView2RuntimeInstaller.zip" => "WebView2RuntimeInstaller",
        "content-avatar.zip" => "content/avatar",
        "content-configs.zip" => "content/configs",
        "content-fonts.zip" => "content/fonts",
        "content-sky.zip" => "content/sky",
        "content-sounds.zip" => "content/sounds",
        "content-textures2.zip" => "content/textures",
        "content-models.zip" => "content/models",
        "content-textures3.zip" => "PlatformContent/pc/textures",
        "content-terrain.zip" => "PlatformContent/pc/terrain",
        "content-platform-fonts.zip" => "PlatformContent/pc/fonts",
        "content-platform-dictionaries.zip" => "PlatformContent/pc/shared_compression_dictionaries",
        "extracontent-luapackages.zip" => "ExtraContent/LuaPackages",
        "extracontent-translations.zip" => "ExtraContent/translations",
        "extracontent-models.zip" => "ExtraContent/models",
        "extracontent-textures.zip" => "ExtraContent/textures",
        "extracontent-places.zip" => "ExtraContent/places",
        "extracontent-scripts.zip" => "ExtraContent/scripts",
        "content-studio_svg_textures.zip" => "content/studio_svg_textures",
        "content-qt_translations.zip" => "content/qt_translations",
        "content-api-docs.zip" => "content/api_docs",
        "studiocontent-models.zip" => "StudioContent/models",
        "studiocontent-textures.zip" => "StudioContent/textures",
        "BuiltInPlugins.zip" => "BuiltInPlugins",
        "BuiltInStandalonePlugins.zip" => "BuiltInStandalonePlugins",
        "ApplicationConfig.zip" => "ApplicationConfig",
        "Plugins.zip" => "Plugins",
        "Qml.zip" => "Qml",
        "StudioFonts.zip" => "StudioFonts",
        "RibbonConfig.zip" => "RibbonConfig",
        _ => return None,
    })
}

/// Package caches of other launchers, all keyed by MD5. Read only.
fn foreign_cache(md5: &str) -> Option<PathBuf> {
    let base = util::local_app_data();
    ["Voidstrap", "Bloxstrap", "Corestrap", "Fishstrap", "Froststrap"]
        .iter()
        .map(|n| base.join(n).join("Downloads").join(md5))
        .find(|p| p.is_file())
}

struct Job {
    pkg: Package,
    dir: &'static str,
    path: PathBuf,
    file: Option<File>,
    left: AtomicUsize,
}

pub fn install(studio: bool, rel: &Release, p: &Progress) -> Result<()> {
    if !valid_guid(&rel.guid) {
        bail!("unexpected version id");
    }
    let _lock = NamedMutex::acquire(if studio { "Firstlight-Install-Studio" } else { "Firstlight-Install-Player" }, 600_000);
    if is_installed(&rel.guid, studio) {
        return Ok(());
    }
    let started = std::time::Instant::now();
    p.set(Stage::Checking);
    let text = mirror_text(&format!("{}-rbxPkgManifest.txt", rel.guid))?;
    let mut packages = parse_manifest(&text)?;
    packages.retain(|k| {
        k.name.ends_with(".zip") && (k.name != "WebView2RuntimeInstaller.zip" || !crate::win::has_webview2())
    });

    let root = version_dir(&rel.guid);
    let staging = versions_dir().join(format!("{}.part", rel.guid));
    fs::create_dir_all(&staging)?;
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;

    let mut done = VersionManifest { version: rel.version.clone(), studio, ..Default::default() };
    let unpack_bytes: u64 = packages.iter().map(|k| k.size).sum();
    if let Some(free) = crate::win::free_space(&versions_dir()) {
        if free < unpack_bytes + (300 << 20) {
            bail!("Not enough free disk space.");
        }
    }
    p.unpack_total.store(unpack_bytes, Relaxed);
    p.unpack_done.store(0, Relaxed);
    p.down_done.store(0, Relaxed);
    p.set(Stage::Downloading);

    // 1. Hard-link packages that did not change since an installed version.
    let older = installed_manifests();
    let mut linked = 0;
    let mut jobs = Vec::new();
    for pkg in packages {
        let Some(dir) = target_dir(&pkg.name) else {
            log(format!("skipping unknown package {}", pkg.name));
            continue;
        };
        let source = older.iter().find_map(|(g, m)| m.packages.get(&pkg.name).filter(|f| f.md5 == pkg.md5).map(|f| (g, f)));
        if let Some((guid, files)) = source {
            if link_files(guid, &root, &files.files).is_ok() {
                p.unpack_done.fetch_add(pkg.size, Relaxed);
                done.packages.insert(pkg.name.clone(), files.clone());
                linked += 1;
                continue;
            }
        }
        jobs.push((pkg, dir));
    }

    // 2. Reuse foreign caches, 3. download the rest.
    let mut queue = VecDeque::new();
    let (tx, ready) = mpsc::channel::<usize>();
    let mut list: Vec<Job> = Vec::new();
    jobs.sort_by_key(|(k, _)| std::cmp::Reverse(k.packed));
    let mut reused = 0;
    let mut to_download = 0u64;
    for (pkg, dir) in jobs {
        let cached = foreign_cache(&pkg.md5).filter(|f| fs::metadata(f).map(|m| m.len() == pkg.packed).unwrap_or(false));
        if let Some(path) = cached {
            reused += 1;
            tx.send(list.len()).ok();
            list.push(Job { pkg, dir, path, file: None, left: AtomicUsize::new(0) });
        } else {
            let path = staging.join(&pkg.md5);
            let file = File::create(&path)?;
            file.set_len(pkg.packed)?;
            to_download += pkg.packed;
            let chunks = pkg.packed.div_ceil(CHUNK).max(1);
            for c in 0..chunks {
                queue.push_back((list.len(), c * CHUNK, ((c + 1) * CHUNK).min(pkg.packed)));
            }
            list.push(Job { pkg, dir, path, file: Some(file), left: AtomicUsize::new(chunks as usize) });
        }
    }
    p.down_total.store(to_download, Relaxed);
    log(format!(
        "installing {} ({} linked, {reused} reused, {} to download)",
        rel.guid,
        linked,
        util::fmt_size(to_download)
    ));

    let queue = Mutex::new(queue);
    let failure: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    let stop = AtomicBool::new(false);
    let finished: Mutex<Vec<(String, PackageFiles)>> = Mutex::new(Vec::new());
    let fail = |e: anyhow::Error| {
        failure.lock().unwrap().get_or_insert(e);
        stop.store(true, SeqCst);
    };
    let halted = || stop.load(Relaxed) || p.cancelled();
    let list = &list;

    std::thread::scope(|s| {
        for _ in 0..CONNECTIONS {
            let tx = tx.clone();
            let (queue, fail, halted) = (&queue, &fail, &halted);
            s.spawn(move || loop {
                let next = queue.lock().unwrap().pop_front();
                let Some((i, from, to)) = next else { break };
                if halted() {
                    break;
                }
                let job = &list[i];
                match fetch_range(&rel.guid, &job.pkg, job.file.as_ref().unwrap(), from, to, p, halted) {
                    Ok(()) => {
                        if job.left.fetch_sub(1, SeqCst) == 1 {
                            tx.send(i).ok();
                        }
                    }
                    Err(e) => {
                        fail(e);
                        break;
                    }
                }
            });
        }
        drop(tx);
        rayon::scope(|r| {
            for i in ready {
                let (fail, halted, finished, root) = (&fail, &halted, &finished, &root);
                r.spawn(move |_| {
                    if halted() {
                        return;
                    }
                    match unpack(&list[i], &rel.guid, root, p) {
                        Ok(files) => {
                            let k = &list[i].pkg;
                            finished.lock().unwrap().push((k.name.clone(), PackageFiles { md5: k.md5.clone(), files }));
                        }
                        Err(e) => fail(e),
                    }
                });
            }
            p.set(Stage::Installing);
        });
    });

    let error = failure.into_inner().unwrap();
    if p.cancelled() || error.is_some() {
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&staging);
        return Err(error.unwrap_or_else(|| anyhow!("cancelled")));
    }
    done.packages.extend(finished.into_inner().unwrap());
    let _ = fs::remove_dir_all(&staging);

    fs::write(
        root.join("AppSettings.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Settings>\r\n\t<ContentFolder>content</ContentFolder>\r\n\t<BaseUrl>http://www.roblox.com</BaseUrl>\r\n</Settings>\r\n",
    )?;
    if !root.join(exe_name(studio)).is_file() {
        bail!("{} is missing from the packages", exe_name(studio));
    }
    done.save(&rel.guid)?;
    if !crate::win::has_webview2() {
        crate::win::install_webview2(&root);
    }
    log(format!("installed {} in {:.1} s", rel.guid, started.elapsed().as_secs_f32()));
    Ok(())
}

fn mirror_text(name: &str) -> Result<String> {
    let mut last = anyhow!("no mirror answered");
    for m in MIRRORS {
        match net::get_text(&format!("{m}{name}")) {
            Ok(t) => return Ok(t),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn fetch_range(guid: &str, pkg: &Package, file: &File, from: u64, to: u64, p: &Progress, halted: &(dyn Fn() -> bool + Sync)) -> Result<()> {
    let mut at = from;
    let mut last = anyhow!("no mirror answered");
    let mut buf = vec![0u8; 128 << 10];
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(150 << attempt));
        }
        let url = format!("{}{guid}-{}", MIRRORS[attempt % MIRRORS.len()], pkg.name);
        let whole = at == 0 && to == pkg.packed;
        let mut req = net::agent().get(&url);
        if !whole {
            req = req.header("Range", format!("bytes={at}-{}", to - 1));
        }
        let mut resp = match req.call() {
            Ok(r) if whole || r.status() == 206 => r,
            Ok(r) => {
                last = anyhow!("server answered {} to a range request", r.status());
                continue;
            }
            Err(e) => {
                last = e.into();
                continue;
            }
        };
        let mut body = resp.body_mut().as_reader();
        while at < to {
            if halted() {
                bail!("cancelled");
            }
            let want = buf.len().min((to - at) as usize);
            match body.read(&mut buf[..want]) {
                Ok(0) => {
                    last = anyhow!("connection closed early");
                    break;
                }
                Ok(n) => {
                    let mut part = &buf[..n];
                    let mut pos = at;
                    while !part.is_empty() {
                        let w = file.seek_write(part, pos)?;
                        part = &part[w..];
                        pos += w as u64;
                    }
                    at += n as u64;
                    p.down_done.fetch_add(n as u64, Relaxed);
                }
                Err(e) => {
                    last = e.into();
                    break;
                }
            }
        }
        if at >= to {
            return Ok(());
        }
    }
    Err(last).with_context(|| format!("downloading {}", pkg.name))
}

/// Check the MD5 and unpack at the same time. The version only becomes usable if both succeed.
fn unpack(job: &Job, guid: &str, root: &Path, p: &Progress) -> Result<Vec<String>> {
    let attempt = |path: &Path| -> Result<Vec<String>> {
        let file = File::open(path)?;
        let map = unsafe { memmap2::Mmap::map(&file)? };
        let (sum, files) = rayon::join(
            || util::md5_hex(&map),
            || unzip::extract(&map, root, job.dir, &|n| {
                p.unpack_done.fetch_add(n, Relaxed);
            }),
        );
        if sum != job.pkg.md5 {
            bail!("{} is damaged", job.pkg.name);
        }
        files
    };
    match attempt(&job.path) {
        Ok(f) => Ok(f),
        Err(first) => {
            // Damaged cache or transfer: fetch this package once more on its own.
            log(format!("{first:#}, downloading it again"));
            let path = versions_dir().join(format!("{guid}.part")).join(format!("{}.retry", job.pkg.md5));
            let file = File::create(&path)?;
            file.set_len(job.pkg.packed)?;
            fetch_range(guid, &job.pkg, &file, 0, job.pkg.packed, &Progress::default(), &|| p.cancelled())?;
            drop(file);
            attempt(&path)
        }
    }
}

fn installed_manifests() -> Vec<(String, VersionManifest)> {
    let Ok(rd) = fs::read_dir(versions_dir()) else { return vec![] };
    rd.flatten()
        .filter_map(|e| {
            let guid = e.file_name().to_string_lossy().strip_suffix(".json")?.to_string();
            let m = VersionManifest::load(&guid)?;
            version_dir(&guid).is_dir().then_some((guid, m))
        })
        .collect()
}

fn link_files(old: &str, root: &Path, files: &[String]) -> Result<()> {
    let (from, orig) = (version_dir(old), originals_dir(old));
    for f in files {
        let dst = root.join(f);
        fs::create_dir_all(dst.parent().unwrap_or(root))?;
        let clean = orig.join(f);
        let src = if clean.is_file() { clean } else { from.join(f) };
        if fs::hard_link(&src, &dst).is_err() {
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// Remove versions nobody uses. Folders that are still in use are left alone.
pub fn clean_versions() -> u64 {
    let state = State::load();
    let keep = |name: &str| {
        [&state.player.guid, &state.studio.guid].iter().any(|g| !g.is_empty() && name.starts_with(g.as_str()))
    };
    let mut freed = 0;
    let Ok(rd) = fs::read_dir(versions_dir()) else { return 0 };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("version-") && !name.starts_with("trash-") || keep(&name) {
            continue;
        }
        let path = e.path();
        if path.is_dir() {
            // Renaming fails while Roblox runs from the folder, which is exactly the check we need.
            let trash = versions_dir().join(format!("trash-{}", name.trim_start_matches("trash-")));
            if path == trash || fs::rename(&path, &trash).is_ok() {
                let size = util::dir_size(&trash);
                if fs::remove_dir_all(&trash).is_ok() {
                    freed += size;
                }
            }
        } else {
            let _ = fs::remove_file(path);
        }
    }
    freed
}

/// Install the newest version next to the current one, without touching anything in use.
pub fn prefetch(studio: bool) -> Result<bool> {
    let rel = latest(studio, Duration::from_secs(10))?;
    let have = State::load().install(studio).clone();
    if rel.guid == have.guid || is_installed(&rel.guid, studio) {
        return Ok(false);
    }
    install(studio, &rel, &Progress::default())?;
    Ok(true)
}

/// Same Roblox release, different hotfix: safe to play on the older build once more.
pub fn is_hotfix(a: &str, b: &str) -> bool {
    let key = |v: &str| v.split('.').take(2).map(str::to_string).collect::<Vec<_>>();
    key(a).len() == 2 && key(a) == key(b)
}

pub fn commit(studio: bool, rel: &Release) -> Install {
    let i = Install { guid: rel.guid.clone(), version: rel.version.clone(), checked: util::now() };
    State::update(|s| *s.install_mut(studio) = i.clone());
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_round_trip() {
        let t = "v0\r\nRobloxApp.zip\r\nc41286fb4e688d914e9cd00820935ebc\r\n144176707\r\n181840939\r\nssl.zip\r\n045a0b86d002f4858c3c2732a5ebf10d\r\n142498\r\n248842\r\n";
        let m = parse_manifest(t).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!((m[1].name.as_str(), m[1].packed, m[1].size), ("ssl.zip", 142498, 248842));
        assert!(parse_manifest("v1\n").is_err());
        assert!(parse_manifest("v0\n../x.zip\n045a0b86d002f4858c3c2732a5ebf10d\n1\n1\n").is_err());
        assert!(parse_manifest("v0\nssl.zip\n045a0b86d002f4858c3c2732a5ebf10d\n1\n").is_err());
    }

    #[test]
    fn version_ids() {
        assert!(valid_guid("version-52ce6b53b208434f"));
        assert!(!valid_guid("version-../../x"));
        assert!(!valid_guid(""));
    }

    #[test]
    fn hotfix_rule() {
        assert!(is_hotfix("0.751.0.7511602", "0.751.0.7511605"));
        assert!(!is_hotfix("0.751.0.7511602", "0.752.0.7520001"));
        assert!(!is_hotfix("", ""));
    }
}
