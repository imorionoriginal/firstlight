//! Roblox's own in-game settings (GlobalBasicSettings_13.xml): FPS cap, graphics, volume, mouse.
//! These work in every edition, including the Microsoft Store one.

use crate::config::State;
use crate::util::{self, log};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const FILE: &str = "GlobalBasicSettings_13.xml";

/// Settings Firstlight may write, with their XML type.
const KNOWN: [(&str, &str); 9] = [
    ("FramerateCap", "int"),
    ("SavedQualityLevel", "token"),
    ("Fullscreen", "bool"),
    ("MasterVolume", "float"),
    ("MouseSensitivity", "float"),
    ("ReducedMotion", "bool"),
    ("PerformanceStatsVisible", "bool"),
    ("PreferredTextSize", "token"),
    ("PreferredTransparency", "float"),
];

fn files() -> [PathBuf; 2] {
    [util::roblox_data().join(FILE), util::store_data().join(FILE)]
}

pub fn read() -> BTreeMap<String, String> {
    let text = files().iter().find_map(|p| fs::read_to_string(p).ok()).unwrap_or_default();
    KNOWN.iter().filter_map(|(k, _)| Some((k.to_string(), value(&text, k)?.to_string()))).collect()
}

fn value<'a>(xml: &'a str, key: &str) -> Option<&'a str> {
    let at = xml.find(&format!("name=\"{key}\">"))? + key.len() + 8;
    let end = xml[at..].find('<')? + at;
    Some(&xml[at..end])
}

fn put(xml: &str, key: &str, kind: &str, val: &str) -> String {
    let tag = format!("name=\"{key}\">");
    if let Some(i) = xml.find(&tag) {
        let at = i + tag.len();
        if let Some(n) = xml[at..].find('<') {
            return format!("{}{val}{}", &xml[..at], &xml[at + n..]);
        }
        return xml.to_string();
    }
    match xml.find("</Properties>") {
        Some(i) => format!("{}\t<{kind} name=\"{key}\">{val}</{kind}>\n\t\t{}", &xml[..i], &xml[i..]),
        None => xml.to_string(),
    }
}

/// Newer clients keep a separate X/Y pair per camera mode.
fn put_vector(xml: &str, key: &str, val: &str) -> String {
    let Some(i) = xml.find(&format!("<Vector2 name=\"{key}\">")) else { return xml.to_string() };
    let Some(n) = xml[i..].find("</Vector2>") else { return xml.to_string() };
    format!("{}<Vector2 name=\"{key}\">\n\t\t\t\t<X>{val}</X>\n\t\t\t\t<Y>{val}</Y>\n\t\t\t{}", &xml[..i], &xml[i + n..])
}

fn sane(kind: &str, v: &str) -> bool {
    match kind {
        "bool" => v == "true" || v == "false",
        "float" => v.parse::<f32>().is_ok_and(f32::is_finite),
        _ => v.parse::<i32>().is_ok(),
    }
}

fn apply_to(xml: &str, wanted: &BTreeMap<String, String>) -> String {
    let mut out = xml.to_string();
    for (key, kind) in KNOWN {
        let Some(v) = wanted.get(key).filter(|v| sane(kind, v)) else { continue };
        out = put(&out, key, kind, v);
        if key == "MouseSensitivity" {
            out = put_vector(&out, "MouseSensitivityFirstPerson", v);
            out = put_vector(&out, "MouseSensitivityThirdPerson", v);
        }
    }
    out
}

/// Write the wanted values for every edition. Only call this while Roblox is closed: it
/// overwrites the file on exit.
pub fn apply(wanted: &BTreeMap<String, String>) {
    apply_files(wanted, &files());
}

/// Only for the edition that is about to start, because the other one may be open.
pub fn apply_edition(wanted: &BTreeMap<String, String>, store: bool) {
    apply_files(wanted, &files()[store as usize..][..1]);
}

fn apply_files(wanted: &BTreeMap<String, String>, files: &[PathBuf]) {
    if wanted.is_empty() {
        return;
    }
    for p in files {
        let Ok(xml) = fs::read_to_string(p) else { continue };
        if !xml.contains("UserGameSettings") {
            continue;
        }
        let new = apply_to(&xml, wanted);
        if new == xml {
            continue;
        }
        // Remember what was there, once per value, so that it can be put back.
        let name = p.display().to_string();
        State::update(|s| {
            let before = s.game_before.entry(name).or_default();
            for key in wanted.keys() {
                if let Some(v) = value(&xml, key) {
                    before.entry(key.clone()).or_insert_with(|| v.to_string());
                }
            }
        });
        write(p, &new);
    }
}

fn write(p: &Path, xml: &str) {
    if let Err(e) = util::write_atomic(p, xml.as_bytes()) {
        log(format!("could not write game settings: {e}"));
    }
}

/// Put Roblox's own values back.
pub fn restore() {
    let state = State::load();
    for (path, before) in &state.game_before {
        if let Ok(xml) = fs::read_to_string(path) {
            write(Path::new(path), &apply_to(&xml, before));
        }
    }
    State::update(|s| s.game_before.clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<roblox><Item class=\"UserGameSettings\"><Properties>\n\t\t\t<int name=\"FramerateCap\">240</int>\n\t\t\t<float name=\"MouseSensitivity\">0.08</float>\n\t\t\t<Vector2 name=\"MouseSensitivityFirstPerson\">\n\t\t\t\t<X>0.08</X>\n\t\t\t\t<Y>0.08</Y>\n\t\t\t</Vector2>\n\t\t</Properties></Item></roblox>";

    #[test]
    fn edits_only_what_was_asked() {
        let want = BTreeMap::from([("FramerateCap".to_string(), "165".to_string()), ("ReducedMotion".into(), "true".into()), ("MouseSensitivity".into(), "0.5".into())]);
        let out = apply_to(XML, &want);
        assert_eq!(value(&out, "FramerateCap"), Some("165"));
        assert_eq!(value(&out, "ReducedMotion"), Some("true"));
        assert!(out.contains("<X>0.5</X>") && out.contains("<Y>0.5</Y>") && !out.contains("0.08"));
        assert_eq!(apply_to(&out, &want), out);
        assert_eq!(out.matches("<Vector2").count(), out.matches("</Vector2>").count());
    }

    #[test]
    fn puts_the_old_values_back() {
        let dir = std::env::temp_dir().join(format!("firstlight-test-{}", std::process::id()));
        std::env::set_var("FIRSTLIGHT_HOME", dir.join("home"));
        std::env::set_var("FIRSTLIGHT_LOCALAPPDATA", &dir);
        let file = dir.join("Roblox").join(FILE);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, XML).unwrap();
        for v in ["165", "130"] {
            apply(&BTreeMap::from([("FramerateCap".to_string(), v.to_string())]));
            assert_eq!(read()["FramerateCap"], v);
        }
        restore();
        assert_eq!(fs::read_to_string(&file).unwrap(), XML);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_markup_in_values() {
        let want = BTreeMap::from([("FramerateCap".to_string(), "1</int><x>".to_string())]);
        assert_eq!(apply_to(XML, &want), XML);
    }
}
