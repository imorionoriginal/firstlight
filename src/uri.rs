//! Roblox links. They come from web pages, so everything here treats them as hostile input.

/// Make a link safe to put on a command line: nothing that could end the argument survives.
pub fn sanitize(link: &str) -> Option<String> {
    let scheme = link.split(':').next()?.to_ascii_lowercase();
    if !["roblox", "roblox-player", "roblox-studio", "roblox-studio-auth"].contains(&scheme.as_str()) || link.len() > 16_384 {
        return None;
    }
    let mut out = String::with_capacity(link.len());
    for c in link.chars() {
        match c {
            '"' | '\\' | '<' | '>' | '^' | '`' => out.push_str(&format!("%{:02X}", c as u32)),
            c if c.is_control() || c.is_whitespace() => out.push_str("%20"),
            c => out.push(c),
        }
    }
    Some(out)
}

pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    url.split_once('?')?.1.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k.eq_ignore_ascii_case(key) && !v.is_empty()).then_some(v)
    })
}

/// Keep only characters that ids, codes and GUIDs are made of.
fn token(v: &str) -> Option<&str> {
    (v.len() <= 256 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))).then_some(v)
}

pub fn join_link(place: u64, job: Option<&str>) -> String {
    match job.and_then(token).filter(|j| !j.is_empty()) {
        Some(j) => format!("roblox://experiences/start?placeId={place}&gameInstanceId={j}"),
        None => format!("roblox://experiences/start?placeId={place}"),
    }
}

/// The Store app only understands `roblox://`. Turn a website `roblox-player:` link into one.
pub fn for_store(link: &str) -> Option<String> {
    if link.to_ascii_lowercase().starts_with("roblox:") {
        return Some(link.to_string());
    }
    let launcher = link.split('+').find_map(|p| p.strip_prefix("placelauncherurl:"))?;
    let url = decode(launcher);
    let place = query(&url, "placeId").and_then(token);
    let user = query(&url, "userId").and_then(token);
    let mut out = match (place, user) {
        (Some(p), _) => format!("roblox://experiences/start?placeId={p}"),
        (None, Some(u)) => return Some(format!("roblox://experiences/start?userId={u}")),
        _ => return None,
    };
    for (from, to) in [("gameId", "gameInstanceId"), ("accessCode", "accessCode"), ("linkCode", "linkCode")] {
        if let Some(v) = query(&url, from).and_then(token) {
            out.push_str(&format!("&{to}={v}"));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_cannot_break_out() {
        let evil = "roblox-player:1+launchmode:play\" --evil \"x";
        let s = sanitize(evil).unwrap();
        assert!(!s.contains('"') && !s.contains(' '));
        assert!(sanitize("file:///c:/x").is_none());
        assert!(sanitize("").is_none());
    }

    #[test]
    fn website_link_to_store_link() {
        let l = "roblox-player:1+launchmode:play+gameinfo:SECRET+launchtime:1+placelauncherurl:https%3A%2F%2Fwww.roblox.com%2FGame%2FPlaceLauncher.ashx%3Frequest%3DRequestGameJob%26placeId%3D1818%26gameId%3D00000000-1111-2222-3333-444444444444+robloxLocale:tr_tr";
        assert_eq!(for_store(l).unwrap(), "roblox://experiences/start?placeId=1818&gameInstanceId=00000000-1111-2222-3333-444444444444");
        assert!(!for_store(l).unwrap().contains("SECRET"));
        assert!(for_store("roblox-player:1+launchmode:app").is_none());
    }

    #[test]
    fn hostile_ids_are_dropped() {
        let l = "roblox-player:1+placelauncherurl:https%3A%2F%2Fx%3FplaceId%3D1%2526x";
        assert!(for_store(l).is_none());
        assert_eq!(join_link(5, Some("a b")), "roblox://experiences/start?placeId=5");
    }
}
