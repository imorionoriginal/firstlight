//! Discord Rich Presence over the local Discord pipes. No library.
//!
//! The card always belongs to Firstlight: its name on top, its picture large, the game small.
//! Every running Discord client gets the status, not just the first one.

use crate::util::{log, now};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// The large picture. Discord loads it through its own proxy, so nobody has to upload anything.
const LOGO: &str = "https://raw.githubusercontent.com/imorionoriginal/firstlight/main/docs/logo.png";

#[derive(Clone, Debug, PartialEq)]
pub enum Presence {
    /// Roblox or Firstlight is open, no game yet.
    Menu { since: u64 },
    Game { name: String, creator: String, icon: Option<String>, since: u64, place: u64, private: bool, join: Option<String> },
}

#[derive(Default)]
struct Shared {
    want: Option<Presence>,
    /// Discord ties the status to this process.
    pid: u32,
    /// Goes up with every change, so that each connection knows what it has sent.
    version: u64,
    connected: HashSet<u32>,
    stop: bool,
}

struct Core {
    app: String,
    shared: Mutex<Shared>,
    changed: Condvar,
}

pub struct Discord(Arc<Core>);

pub fn valid_id(app: &str) -> bool {
    (17..=20).contains(&app.len()) && app.bytes().all(|b| b.is_ascii_digit())
}

impl Discord {
    pub fn start(app: &str) -> Option<Self> {
        if !valid_id(app) {
            return None;
        }
        let core = Arc::new(Core { app: app.to_string(), shared: Mutex::default(), changed: Condvar::new() });
        let c = core.clone();
        std::thread::spawn(move || {
            // Discord clients come and go, so keep looking for new ones.
            while !c.shared.lock().unwrap().stop {
                scan(&c);
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        Some(Self(core))
    }

    pub fn set(&self, pid: u32, p: Option<Presence>) {
        self.0.update(|s| {
            s.want = p;
            s.pid = pid;
        });
    }
}

impl Drop for Discord {
    fn drop(&mut self) {
        self.0.update(|s| {
            s.want = None;
            s.stop = true;
        });
    }
}

impl Core {
    fn update(&self, f: impl FnOnce(&mut Shared)) {
        let mut s = self.shared.lock().unwrap();
        f(&mut s);
        s.version += 1;
        self.changed.notify_all();
    }
}

fn pipe_name(i: u32) -> String {
    // Tests answer on their own pipes instead of the real Discord.
    let base = std::env::var("FIRSTLIGHT_DISCORD_PIPE").unwrap_or_else(|_| "discord-ipc".into());
    format!(r"\\.\pipe\{base}-{i}")
}

fn scan(core: &Arc<Core>) {
    for i in 0..10 {
        if core.shared.lock().unwrap().connected.contains(&i) {
            continue;
        }
        let Ok(pipe) = OpenOptions::new().read(true).write(true).open(pipe_name(i)) else { continue };
        core.shared.lock().unwrap().connected.insert(i);
        let core = core.clone();
        // One thread per client: a silent one cannot hold up the others.
        std::thread::spawn(move || {
            if let Err(e) = serve(&core, pipe) {
                log(format!("discord {i}: {e:#}"));
            }
            core.shared.lock().unwrap().connected.remove(&i);
        });
    }
}

fn serve(core: &Core, mut pipe: File) -> Result<()> {
    frame(&mut pipe, 0, &json!({ "v": 1, "client_id": core.app }))?;
    answer(&mut pipe)?;
    let mut sent = 0;
    let mut empty = true;
    loop {
        let (msg, stop) = {
            let mut s = core.shared.lock().unwrap();
            while s.version == sent {
                s = core.changed.wait(s).unwrap();
            }
            sent = s.version;
            let activity = s.want.as_ref().map(|p| activity(p));
            if activity.is_none() && std::mem::replace(&mut empty, true) {
                if s.stop {
                    return Ok(());
                }
                continue;
            }
            empty = activity.is_none();
            (json!({ "cmd": "SET_ACTIVITY", "nonce": sent.to_string(), "args": { "pid": s.pid, "activity": activity } }), s.stop)
        };
        frame(&mut pipe, 1, &msg)?;
        answer(&mut pipe)?;
        if stop {
            return Ok(());
        }
    }
}

fn frame(pipe: &mut File, op: u32, body: &Value) -> Result<()> {
    let text = serde_json::to_vec(body)?;
    let mut msg = Vec::with_capacity(text.len() + 8);
    msg.extend(op.to_le_bytes());
    msg.extend((text.len() as u32).to_le_bytes());
    msg.extend(text);
    pipe.write_all(&msg)?;
    Ok(())
}

fn answer(pipe: &mut File) -> Result<()> {
    loop {
        let mut head = [0u8; 8];
        pipe.read_exact(&mut head)?;
        let op = u32::from_le_bytes(head[..4].try_into()?);
        let len = u32::from_le_bytes(head[4..].try_into()?) as usize;
        if len > 1 << 20 {
            bail!("oversized frame");
        }
        let mut body = vec![0; len];
        pipe.read_exact(&mut body)?;
        let body: Value = serde_json::from_slice(&body).unwrap_or_default();
        match op {
            2 => bail!("closed by Discord: {}", body["message"].as_str().unwrap_or("no reason given")),
            // Ping: answer and keep waiting for the real reply.
            3 => frame(pipe, 4, &body)?,
            _ => {
                if body["evt"] == "ERROR" {
                    log(format!("discord refused the status: {}", body["data"]["message"].as_str().unwrap_or("no reason given")));
                }
                return Ok(());
            }
        }
    }
}

/// Discord rejects fields outside of 2..128 characters.
fn clip(s: &str) -> String {
    let mut s: String = s.trim().chars().take(120).collect();
    while s.chars().count() < 2 {
        s.push('\u{2800}');
    }
    s
}

fn activity(p: &Presence) -> Value {
    let mut a = json!({
        "type": 0,
        "name": "Firstlight",
        "status_display_type": 0,
        "assets": { "large_image": LOGO, "large_text": "Firstlight" },
    });
    match p {
        Presence::Menu { since } => {
            a["details"] = "In the main menu".into();
            a["state"] = "Choosing a game".into();
            a["timestamps"] = json!({ "start": since });
        }
        Presence::Game { name, creator, icon, since, place, private, join } => {
            let page = format!("https://www.roblox.com/games/{place}");
            let name = if name.trim().is_empty() { "Roblox" } else { name };
            a["details"] = clip(name).into();
            a["details_url"] = page.clone().into();
            a["state"] = if *private {
                "In a private server".into()
            } else if creator.is_empty() {
                "In a game".into()
            } else {
                clip(&format!("by {creator}")).into()
            };
            a["timestamps"] = json!({ "start": since });
            if let Some(i) = icon {
                a["assets"]["small_image"] = i.clone().into();
                a["assets"]["small_text"] = clip(name).into();
            }
            let mut buttons = vec![json!({ "label": "View game", "url": page })];
            if let Some(j) = join {
                buttons.insert(0, json!({ "label": "Join", "url": j }));
            }
            a["buttons"] = buttons.into();
        }
    }
    a
}

pub fn menu() -> Presence {
    Presence::Menu { since: now() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Presence {
        Presence::Game { name: "Moonlit Harbor".into(), creator: "Someone".into(), icon: Some("https://tr.rbxcdn.com/x".into()), since: 5, place: 7, private: false, join: None }
    }

    #[test]
    fn firstlight_large_game_small() {
        let a = activity(&game());
        assert_eq!((a["name"].as_str(), a["details"].as_str(), a["state"].as_str()), (Some("Firstlight"), Some("Moonlit Harbor"), Some("by Someone")));
        assert_eq!((a["assets"]["large_image"].as_str(), a["assets"]["small_image"].as_str()), (Some(LOGO), Some("https://tr.rbxcdn.com/x")));
        let m = activity(&menu());
        assert_eq!((m["details"].as_str(), m["assets"]["large_image"].as_str()), (Some("In the main menu"), Some(LOGO)));
        assert!(m["assets"].get("small_image").is_none() && m.get("buttons").is_none());
    }

    #[test]
    fn ids() {
        assert!(valid_id("123456789012345678"));
        assert!(!valid_id("12345") && !valid_id("../../../../../evil/"));
    }
}
