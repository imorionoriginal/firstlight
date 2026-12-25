//! Names, icons and server locations from public Roblox endpoints.

use crate::{net, util};
use anyhow::{Context, Result};
use std::path::PathBuf;

pub struct Info {
    pub name: String,
    pub creator: String,
    pub icon_url: Option<String>,
}

pub fn icon_path(universe: u64) -> PathBuf {
    util::home().join("icons").join(format!("{universe}.png"))
}

pub fn info(universe: u64) -> Result<Info> {
    let v = net::get_json(&format!("https://games.roblox.com/v1/games?universeIds={universe}"))?;
    let g = v["data"].get(0).context("unknown game")?;
    let icon_url = net::get_json(&format!(
        "https://thumbnails.roblox.com/v1/games/icons?universeIds={universe}&returnPolicy=PlaceHolder&size=128x128&format=Png&isCircular=false"
    ))
    .ok()
    .and_then(|v| Some(v["data"].get(0)?["imageUrl"].as_str()?.to_string()))
    .filter(|u| u.starts_with("https://") && u.contains(".rbxcdn.com/"));
    if let Some(u) = &icon_url {
        if let Ok(png) = net::get_bytes(u, 2 << 20) {
            let _ = util::write_atomic(&icon_path(universe), &png);
        }
    }
    Ok(Info {
        name: g["name"].as_str().unwrap_or("Roblox").trim().to_string(),
        creator: g["creator"]["name"].as_str().unwrap_or_default().to_string(),
        icon_url,
    })
}

/// City and country of a game server. Only the server's address is sent.
pub fn region(ip: &str) -> Result<String> {
    let ip: std::net::Ipv4Addr = ip.parse()?;
    if ip.is_private() || ip.is_loopback() {
        anyhow::bail!("internal address");
    }
    let v = net::get_json(&format!("https://ipinfo.io/{ip}/json"))?;
    let (city, country) = (v["city"].as_str().unwrap_or_default(), v["country"].as_str().unwrap_or_default());
    Ok(match (city.is_empty(), country.is_empty()) {
        (false, false) => format!("{city}, {country}"),
        (true, false) => country.to_string(),
        _ => anyhow::bail!("no location"),
    })
}
