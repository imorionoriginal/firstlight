//! FastFlags. Since September 2025 the Roblox client ignores every local flag that is not on
//! Roblox's allowlist, and it says so in its log. Firstlight reads that verdict back and shows it.

use crate::config::{Flags, State, Verdicts};
use crate::util::{self, now};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::PathBuf;

/// Published by Roblox: devforum.roblox.com/t/3966569
pub const ALLOWLIST: [&str; 18] = [
    "DFIntCSGLevelOfDetailSwitchingDistance",
    "DFIntCSGLevelOfDetailSwitchingDistanceL12",
    "DFIntCSGLevelOfDetailSwitchingDistanceL23",
    "DFIntCSGLevelOfDetailSwitchingDistanceL34",
    "FFlagHandleAltEnterFullscreenManually",
    "DFFlagTextureQualityOverrideEnabled",
    "DFIntTextureQualityOverride",
    "FIntDebugForceMSAASamples",
    "DFFlagDisableDPIScale",
    "FFlagDebugGraphicsPreferD3D11",
    "FFlagDebugSkyGray",
    "DFFlagDebugPauseVoxelizer",
    "DFIntDebugFRMQualityLevelOverride",
    "FIntFRMMaxGrassDistance",
    "FIntFRMMinGrassDistance",
    "FFlagDebugGraphicsPreferVulkan",
    "FFlagDebugGraphicsPreferOpenGL",
    "FIntGrassMovementReducedMotionFactor",
];

/// A refusal is trusted this long, then the flag gets another chance.
const RETEST_AFTER: u64 = 14 * 86400;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Roblox accepted it on the last launch.
    Works,
    /// Roblox refused it on the last launch.
    Refused,
    /// On the allowlist, not launched with it yet.
    Expected,
    /// Not on the allowlist, not launched with it yet.
    Doubtful,
}

pub fn verdict(name: &str, v: &Verdicts) -> Verdict {
    if v.denied.iter().any(|d| d == name) {
        Verdict::Refused
    } else if v.accepted.iter().any(|d| d == name) {
        Verdict::Works
    } else if ALLOWLIST.contains(&name) {
        Verdict::Expected
    } else {
        Verdict::Doubtful
    }
}

/// The flags worth handing to the player: everything not already known to be refused.
pub fn effective(flags: &Map<String, Value>, v: &Verdicts, only_working: bool) -> Map<String, Value> {
    let trust = only_working && now().saturating_sub(v.time) < RETEST_AFTER;
    let denied: HashSet<&str> = if trust { v.denied.iter().map(String::as_str).collect() } else { HashSet::new() };
    flags.iter().filter(|(k, _)| !denied.contains(k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

pub fn valid_name(name: &str) -> bool {
    ["FFlag", "DFFlag", "SFFlag", "FInt", "DFInt", "FString", "DFString", "FLog", "DFLog"].iter().any(|p| name.starts_with(p))
        && name.len() < 200
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Accept a ClientAppSettings.json object. Returns the valid entries.
pub fn parse(text: &str) -> Option<Map<String, Value>> {
    let Value::Object(m) = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()? else { return None };
    Some(
        m.into_iter()
            .filter(|(k, _)| valid_name(k))
            .map(|(k, v)| {
                let s = match v {
                    Value::String(s) => s,
                    Value::Bool(b) => if b { "True".into() } else { "False".into() },
                    other => other.to_string(),
                };
                (k, Value::String(s))
            })
            .collect(),
    )
}

/// Flag files of other launchers on this PC: (launcher name, path).
pub fn foreign() -> Vec<(&'static str, PathBuf)> {
    let base = util::local_app_data();
    let mut out = Vec::new();
    for n in ["Voidstrap", "Bloxstrap", "Corestrap", "Fishstrap", "Froststrap"] {
        for sub in ["Mods", "Modifications"] {
            let p = base.join(n).join(sub).join("ClientSettings").join("ClientAppSettings.json");
            if p.is_file() {
                out.push((n, p));
            }
        }
    }
    out
}

/// Record what Roblox said. `sent` are the flags that were in the file it loaded.
pub fn record(sent: &[String], denied: HashSet<String>) {
    let accepted: Vec<String> = sent.iter().filter(|s| !denied.contains(*s)).cloned().collect();
    State::update(|s| {
        let v = &mut s.verdicts;
        let sent: HashSet<&String> = sent.iter().collect();
        // Refusals of flags that were held back this time stay on record.
        let mut all: Vec<String> = v.denied.iter().filter(|d| !sent.contains(d)).cloned().collect();
        let held_back = !all.is_empty();
        all.extend(denied);
        all.sort();
        all.dedup();
        v.denied = all;
        v.accepted = accepted;
        if !held_back || v.time == 0 {
            v.time = now();
        }
    });
}

pub fn get<'a>(flags: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    flags.get(name).and_then(Value::as_str)
}

pub fn set(flags: &mut Map<String, Value>, name: &str, value: Option<&str>) {
    match value {
        Some(v) => {
            flags.insert(name.into(), Value::String(v.into()));
        }
        None => {
            flags.shift_remove(name);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    Stock,
    Competitive,
    Balanced,
    Cinematic,
}

/// Replace only the flags that Firstlight has controls for; the rest of the list is untouched.
pub fn apply_preset(f: &mut Flags, p: Preset) {
    let m = &mut f.player;
    for k in ALLOWLIST {
        set(m, k, None);
    }
    let list: &[(&str, &str)] = match p {
        Preset::Stock => &[],
        Preset::Competitive => &[
            ("DFFlagTextureQualityOverrideEnabled", "True"),
            ("DFIntTextureQualityOverride", "0"),
            ("FIntDebugForceMSAASamples", "1"),
            ("DFFlagDebugPauseVoxelizer", "True"),
            ("FIntFRMMinGrassDistance", "0"),
            ("FIntFRMMaxGrassDistance", "0"),
            ("DFIntCSGLevelOfDetailSwitchingDistance", "250"),
            ("DFIntCSGLevelOfDetailSwitchingDistanceL12", "500"),
            ("DFIntCSGLevelOfDetailSwitchingDistanceL23", "750"),
            ("DFIntCSGLevelOfDetailSwitchingDistanceL34", "1000"),
            ("FFlagHandleAltEnterFullscreenManually", "False"),
        ],
        Preset::Balanced => &[
            ("DFFlagTextureQualityOverrideEnabled", "True"),
            ("DFIntTextureQualityOverride", "2"),
            ("FIntDebugForceMSAASamples", "2"),
            ("FFlagHandleAltEnterFullscreenManually", "False"),
        ],
        Preset::Cinematic => &[
            ("DFFlagTextureQualityOverrideEnabled", "True"),
            ("DFIntTextureQualityOverride", "3"),
            ("FIntDebugForceMSAASamples", "8"),
            ("DFIntDebugFRMQualityLevelOverride", "21"),
            ("DFIntCSGLevelOfDetailSwitchingDistance", "2000"),
            ("DFIntCSGLevelOfDetailSwitchingDistanceL12", "3000"),
            ("DFIntCSGLevelOfDetailSwitchingDistanceL23", "4000"),
            ("DFIntCSGLevelOfDetailSwitchingDistanceL34", "5000"),
        ],
    };
    for (k, v) in list {
        set(m, k, Some(v));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_flags_are_held_back_and_retested() {
        let m = parse(r#"{"FFlagGood":true,"DFIntBad":5,"nonsense":1}"#).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m["FFlagGood"], "True");
        let mut v = Verdicts { denied: vec!["DFIntBad".into()], accepted: vec![], time: now() };
        assert_eq!(effective(&m, &v, true).len(), 1);
        assert_eq!(effective(&m, &v, false).len(), 2);
        v.time = now() - RETEST_AFTER - 1;
        assert_eq!(effective(&m, &v, true).len(), 2);
    }
}
