//! User settings and app state, stored as readable JSON next to the executable.

use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    #[default]
    Player,
    Store,
    Studio,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Splash {
    #[default]
    Full,
    Off,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum SceneMode {
    #[default]
    Clock,
    Dawn,
    Night,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    #[default]
    Normal,
    Above,
    High,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Cursor {
    #[default]
    Default,
    Pixel,
    Dot,
    Cross,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub target: Target,
    /// Which app opens links clicked on roblox.com: `player` or `store`.
    pub web_links: Target,
    pub handle_player: bool,
    pub handle_studio: bool,
    pub turbo: bool,
    pub play_first: bool,
    pub prefetch: bool,
    pub splash: Splash,
    pub scene: SceneMode,
    pub activity: bool,
    pub notify_region: bool,
    pub discord: bool,
    pub discord_app: String,
    pub discord_join: bool,
    pub priority: Priority,
    pub gpu_high: bool,
    pub no_fso: bool,
    /// No search for other Wi-Fi networks while a game runs.
    pub quiet_wifi: bool,
    pub only_working_flags: bool,
    pub cursor: Cursor,
    pub font: Option<PathBuf>,
    pub death_sound: Option<PathBuf>,
    /// Values forced into Roblox's own GlobalBasicSettings file.
    pub game: BTreeMap<String, String>,
    pub close_on_launch: bool,
    /// Firstlight icon on the Roblox window.
    pub brand: bool,
    pub clean: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target: Target::Player,
            web_links: Target::Player,
            handle_player: true,
            handle_studio: false,
            turbo: true,
            play_first: true,
            prefetch: true,
            splash: Splash::Full,
            scene: SceneMode::Clock,
            activity: true,
            notify_region: true,
            discord: false,
            discord_app: String::new(),
            discord_join: false,
            priority: Priority::Normal,
            gpu_high: false,
            no_fso: false,
            quiet_wifi: false,
            only_working_flags: true,
            cursor: Cursor::Default,
            font: None,
            death_sound: None,
            game: BTreeMap::new(),
            close_on_launch: true,
            brand: true,
            clean: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Flags {
    pub player: Map<String, Value>,
    pub studio: Map<String, Value>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Install {
    pub guid: String,
    pub version: String,
    /// When Roblox last confirmed that this is the current version.
    pub checked: u64,
}

/// What Roblox itself said about the flags on the last launch.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Verdicts {
    pub accepted: Vec<String>,
    pub denied: Vec<String>,
    pub time: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct State {
    pub player: Install,
    pub studio: Install,
    pub last_launch_ms: u32,
    pub launches: u32,
    pub verdicts: Verdicts,
    /// Roblox's own values from before Firstlight wrote its first one, per settings file.
    pub game_before: BTreeMap<String, BTreeMap<String, String>>,
    /// Protocol handlers that were registered before Firstlight took over.
    pub previous_handlers: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Session {
    pub place: u64,
    pub universe: u64,
    pub job: String,
    pub name: String,
    pub creator: String,
    pub region: String,
    pub joined: u64,
    pub seconds: u64,
    pub private: bool,
    /// Address of the game's picture, only needed while it is running.
    #[serde(skip)]
    pub icon: Option<String>,
}

fn load<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    let path = util::home().join(name);
    let Ok(text) = std::fs::read(&path) else { return T::default() };
    serde_json::from_slice(&text).unwrap_or_else(|e| {
        // Keep the unreadable file so nothing is lost, then start clean.
        util::log(format!("{name} is not readable ({e}), starting with defaults"));
        let _ = std::fs::copy(&path, path.with_extension("broken.json"));
        T::default()
    })
}

fn save<T: Serialize>(name: &str, v: &T) {
    if let Ok(text) = serde_json::to_vec_pretty(v) {
        if let Err(e) = util::write_atomic(&util::home().join(name), &text) {
            util::log(format!("could not save {name}: {e}"));
        }
    }
}

macro_rules! stored {
    ($t:ty, $file:literal) => {
        impl $t {
            pub fn load() -> Self {
                load($file)
            }
            pub fn save(&self) {
                save($file, self)
            }
        }
    };
}

stored!(Settings, "settings.json");
stored!(Flags, "flags.json");
stored!(State, "state.json");

impl Settings {
    /// When the file was last written.
    pub fn changed() -> Option<std::time::SystemTime> {
        std::fs::metadata(util::home().join("settings.json")).ok()?.modified().ok()
    }
}

impl State {
    /// Read, change and write in one step, because launcher, watcher and window share the file.
    pub fn update(f: impl FnOnce(&mut State)) -> State {
        let _guard = crate::win::NamedMutex::acquire("Firstlight-State", 2000);
        let mut s = State::load();
        f(&mut s);
        s.save();
        s
    }

    pub fn install(&self, studio: bool) -> &Install {
        if studio { &self.studio } else { &self.player }
    }

    pub fn install_mut(&mut self, studio: bool) -> &mut Install {
        if studio { &mut self.studio } else { &mut self.player }
    }
}

pub fn load_history() -> Vec<Session> {
    load("history.json")
}

pub fn push_history(s: Session) {
    let _guard = crate::win::NamedMutex::acquire("Firstlight-History", 2000);
    let mut all = load_history();
    all.push(s);
    let extra = all.len().saturating_sub(800);
    all.drain(..extra);
    save("history.json", &all);
}
