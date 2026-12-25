//! Link handlers, shortcuts and per-game Windows options. Everything lives in HKCU and is undone on uninstall.

use crate::config::{Settings, State};
use crate::util::{self, log};
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows_registry::{Key, Result, CURRENT_USER};

const PLAYER: [&str; 2] = ["roblox", "roblox-player"];
const STUDIO: [&str; 3] = ["roblox-studio", "roblox-studio-auth", "Roblox.Place"];
const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Firstlight";
const LAYERS: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers";
const GPU: &str = "Software\\Microsoft\\DirectX\\UserGpuPreferences";

fn command_path(class: &str) -> String {
    format!("Software\\Classes\\{class}\\shell\\open\\command")
}

fn read_command(class: &str) -> Option<String> {
    CURRENT_USER.open(command_path(class)).ok()?.get_string("").ok()
}

fn ours() -> String {
    format!("\"{}\" \"%1\"", util::installed_exe().display())
}

/// Is a link type currently opened by Firstlight?
pub fn handles(studio: bool) -> bool {
    read_command(if studio { "roblox-studio" } else { "roblox-player" }).is_some_and(|c| c.eq_ignore_ascii_case(&ours()))
}

fn write_handler(class: &str, command: &str, icon: &str) -> Result<()> {
    let root: Key = CURRENT_USER.create(format!("Software\\Classes\\{class}"))?;
    if class == "Roblox.Place" {
        root.set_string("", "Roblox Place")?;
    } else {
        root.set_string("", "URL: Roblox Protocol")?;
        root.set_string("URL Protocol", "")?;
    }
    CURRENT_USER.create(format!("Software\\Classes\\{class}\\DefaultIcon"))?.set_string("", icon)?;
    CURRENT_USER.create(command_path(class))?.set_string("", command)
}

/// Take over or hand back a group of link types. Returns true when something changed.
pub fn set_handler(studio: bool, on: bool) -> bool {
    if util::is_portable() {
        return false;
    }
    let classes: &[&str] = if studio { &STUDIO } else { &PLAYER };
    let mine = ours();
    let icon = format!("{},0", util::installed_exe().display());
    let mut changed = false;
    for class in classes {
        let current = read_command(class);
        let is_ours = current.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&mine));
        if on && !is_ours {
            if let Some(old) = current {
                State::update(|s| {
                    s.previous_handlers.insert(class.to_string(), old);
                });
            }
            if let Err(e) = write_handler(class, &mine, &icon) {
                log(format!("could not register {class}: {e}"));
            }
            changed = true;
        } else if !on && is_ours {
            restore(class);
            changed = true;
        }
    }
    if on && studio {
        for ext in [".rbxl", ".rbxlx"] {
            if let Ok(k) = CURRENT_USER.create(format!("Software\\Classes\\{ext}")) {
                let _ = k.set_string("", "Roblox.Place");
            }
        }
    }
    if changed {
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
    changed
}

fn restore(class: &str) {
    give_back(class, State::load().previous_handlers.get(class).cloned());
}

/// The old program gets its links back if it still exists, otherwise the entry goes away.
fn give_back(class: &str, old: Option<String>) {
    match old.filter(|c| exe_of(c).is_some_and(|p| p.is_file())) {
        Some(cmd) => {
            let icon = exe_of(&cmd).map(|p| p.display().to_string()).unwrap_or_default();
            let _ = write_handler(class, &cmd, &icon);
        }
        None => {
            let _ = CURRENT_USER.remove_tree(format!("Software\\Classes\\{class}"));
        }
    }
}

fn exe_of(command: &str) -> Option<PathBuf> {
    let c = command.trim();
    let p = match c.strip_prefix('"') {
        Some(r) => r.split('"').next()?,
        None => c.split(" %").next()?,
    };
    Some(PathBuf::from(p.trim()))
}

/// Other installers like to take the links back. Called on every launch, costs two reads.
pub fn keep_handlers(set: &Settings) {
    if util::is_portable() || !util::installed_exe().is_file() {
        return;
    }
    if set.handle_player && !handles(false) {
        set_handler(false, true);
    }
    if set.handle_studio && !handles(true) {
        set_handler(true, true);
    }
}

/// Windows stores these per executable path, and the path changes with every Roblox version.
pub fn game_options(exe: &Path, set: &Settings) {
    let path = exe.display().to_string();
    let apply = |key: &str, on: bool, value: &str| -> Result<()> {
        if on {
            let k = CURRENT_USER.create(key)?;
            if k.get_string(&path).ok().as_deref() != Some(value) {
                k.set_string(&path, value)?;
            }
        } else if let Ok(k) = CURRENT_USER.options().read().write().open(key) {
            if k.get_string(&path).ok().as_deref() == Some(value) {
                k.remove_value(&path)?;
            }
        }
        Ok(())
    };
    let _ = apply(GPU, set.gpu_high, "GpuPreference=2;");
    let _ = apply(LAYERS, set.no_fso, "~ DISABLEDXMAXIMIZEDWINDOWEDMODE HIGHDPIAWARE");
}

fn start_menu() -> PathBuf {
    util::roaming_app_data().join("Microsoft\\Windows\\Start Menu\\Programs\\Firstlight.lnk")
}

/// Copy the program into its folder and connect it to Windows.
pub fn install_self(player: bool, studio: bool, desktop: bool) -> anyhow::Result<PathBuf> {
    let exe = util::installed_exe();
    let me = std::env::current_exe()?;
    if me != exe {
        std::fs::create_dir_all(util::home())?;
        // A running copy cannot be overwritten, but it can be moved aside.
        let old = exe.with_extension("old");
        let _ = std::fs::remove_file(&old);
        if exe.exists() {
            let _ = std::fs::rename(&exe, &old);
        }
        std::fs::copy(&me, &exe)?;
    }
    if !util::is_portable() {
        crate::win::create_shortcut(&start_menu(), &exe, "", "Firstlight")?;
        if desktop {
            if let Some(d) = crate::win::desktop_dir() {
                crate::win::create_shortcut(&d.join("Firstlight.lnk"), &exe, "", "Firstlight")?;
            }
        }
        let k = CURRENT_USER.create(UNINSTALL)?;
        k.set_string("DisplayName", "Firstlight")?;
        k.set_string("DisplayVersion", util::VERSION)?;
        k.set_string("DisplayIcon", exe.display().to_string())?;
        k.set_string("InstallLocation", util::home().display().to_string())?;
        k.set_string("UninstallString", format!("\"{}\" --uninstall", exe.display()))?;
        k.set_u32("NoModify", 1)?;
        k.set_u32("NoRepair", 1)?;
        set_handler(false, player);
        set_handler(true, studio);
    }
    Ok(exe)
}

/// Give every link type back, remove shortcuts and files.
pub fn uninstall_self() {
    set_handler(false, false);
    set_handler(true, false);
    crate::game::restore();
    let _ = std::fs::remove_file(start_menu());
    if let Some(d) = crate::win::desktop_dir() {
        let _ = std::fs::remove_file(d.join("Firstlight.lnk"));
    }
    let _ = CURRENT_USER.remove_tree(UNINSTALL);
    let home = util::home();
    for sub in ["versions", "logs", "mods", "icons"] {
        let _ = std::fs::remove_dir_all(home.join(sub));
    }
    for f in ["settings.json", "state.json", "flags.json", "history.json", "Firstlight.old"] {
        let _ = std::fs::remove_file(home.join(f));
    }
    // The running executable can only delete itself after it has exited. The folder is removed
    // without /s on purpose: files the user put there stay.
    let exe = util::installed_exe();
    if exe.is_file() && !home.to_string_lossy().contains(['%', '"', '&', '^']) {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd.exe")
            .raw_arg(format!("/d /c ping -n 3 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", exe.display(), home.display()))
            .creation_flags(0x0800_0000)
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handlers_go_back_to_their_owner() {
        let class = "Firstlight.SelfTest";
        let owner = format!("\"{}\" -player \"%1\"", std::env::current_exe().unwrap().display());
        write_handler(class, "\"C:\\x\\Firstlight.exe\" \"%1\"", "x").unwrap();
        assert!(read_command(class).unwrap().contains("Firstlight.exe"));
        give_back(class, Some(owner.clone()));
        assert_eq!(read_command(class), Some(owner));
        give_back(class, Some("\"C:\\gone\\Voidstrap.exe\" -player \"%1\"".into()));
        assert_eq!(read_command(class), None);
        assert!(CURRENT_USER.open(format!("Software\\Classes\\{class}")).is_err());
    }
}
