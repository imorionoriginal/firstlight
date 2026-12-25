//! Understands the Roblox client log: which flags were refused, what is being played and where.

use std::collections::HashSet;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Game {
    pub place: u64,
    pub universe: u64,
    pub job: String,
    pub ip: String,
    pub private: bool,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// Flags are loaded; these were refused.
    Flags(HashSet<String>),
    Joined(Game),
    Left,
}

#[derive(Default)]
pub struct Parser {
    denied: HashSet<String>,
    flags_loaded: bool,
    flags_done: bool,
    joining: Option<Game>,
    playing: bool,
    reserved_next: bool,
}

fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    s.find(key).map(|i| &s[i + key.len()..])
}

fn digits(s: &str) -> u64 {
    s.bytes().take_while(u8::is_ascii_digit).fold(0u64, |n, b| n.wrapping_mul(10).wrapping_add((b - b'0') as u64))
}

fn is_ip(s: &str) -> bool {
    s.parse::<std::net::Ipv4Addr>().is_ok()
}

impl Parser {
    pub fn feed(&mut self, line: &str) -> Option<Event> {
        if !self.flags_done {
            if let Some(name) = after(line, "Denied local configuration for: ") {
                self.denied.insert(name.trim().to_string());
                return None;
            }
            if line.contains("] Successfully loaded flags") {
                self.flags_loaded = true;
                return None;
            }
            // The refusals follow in one block. The first other flag-free line after it closes the report.
            if self.flags_loaded && line.contains("[FLog::") && !line.contains("FlagFetching") {
                self.flags_done = true;
                return Some(Event::Flags(std::mem::take(&mut self.denied)));
            }
        }
        if let Some(rest) = after(line, "! Joining game '") {
            let job = rest.split('\'').next().unwrap_or_default().to_string();
            let place = after(rest, "place ").map(digits).unwrap_or(0);
            let ip = after(rest, " at ").map(|s| s.trim().to_string()).unwrap_or_default();
            let left = std::mem::take(&mut self.playing);
            self.joining = (place != 0).then(|| Game { place, job, ip, universe: 0, private: std::mem::take(&mut self.reserved_next) });
            return left.then_some(Event::Left);
        }
        if let Some(g) = self.joining.as_mut() {
            if line.contains("Report game_join_loadtime:") {
                g.universe = after(line, "universeid:").map(digits).unwrap_or(0);
                if after(line, "referral_page:").is_some_and(|r| r.starts_with("RequestPrivateGame")) {
                    g.private = true;
                }
                return None;
            }
            if let Some(rest) = after(line, "UDMUX Address = ") {
                let ip = rest.split(',').next().unwrap_or_default().trim();
                if is_ip(ip) {
                    g.ip = ip.into();
                }
                return None;
            }
            if line.contains("[FLog::Network] serverId: ") || line.contains("[FLog::Network] Replicator created: ") {
                self.playing = true;
                return self.joining.take().map(Event::Joined);
            }
        }
        if self.playing {
            if line.contains("UgcExperienceController: doTeleport: joinScriptUrl") {
                // 11 = reserved server, 12 = private server.
                self.reserved_next = ["JoinTypeId\"%3a11%2c", "JoinTypeId\"%3a12%2c"].iter().any(|k| line.contains(k));
                return None;
            }
            if line.contains("[FLog::Network] Time to disconnect replication data:")
                || line.contains("leaveUGCGameInternal")
            {
                self.playing = false;
                return Some(Event::Left);
            }
        } else if line.contains("leaveUGCGameInternal") {
            self.joining = None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r#"2026-01-01T12:00:14.511Z,0.511196,5930,6,Warning [FLog::FlagFetchingStarterModule] Successfully loaded flags
2026-01-01T12:00:14.515Z,0.515236,5930,6,Warning [FLog::FlagFetchingStarterModule] Denied local configuration for: FFlagRenderLightGridEnableGPU
2026-01-01T12:00:14.518Z,0.518267,5930,6,Warning [FLog::FlagFetchingStarterModule] Denied local configuration for: DFIntAssetPreloading
2026-01-01T12:00:14.679Z,0.679682,0870,6,Info [FLog::WindowsNativeAdsProtocol] Creating WindowsNativeAdsImpl instance
2026-01-01T12:00:30.685Z,16.685200,29d8,6 [FLog::Output] ! Joining game '00000000-1111-2222-3333-444444444444' place 1111111111 at 10.34.8.89
2026-01-01T12:00:30.685Z,16.685200,29d8,6 [FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1111111111, join_time:0.61944533500004439475, universeid:3333333333, referral_page:, sid:aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee, clienttime:1798194631.0899999142, userid:1,
2026-01-01T12:00:30.692Z,16.692234,29d8,7 [FLog::Network] UDMUX Address = 128.116.31.33, Port = 49318 | RCC Server Address = 10.34.8.89, Port = 49318
2026-01-01T12:00:31.001Z,17.001324,3f8c,7 [FLog::Network] serverId: 128.116.31.33|49318
2026-01-01T12:00:45.596Z,31.596088,06dc,6,Info [DFLog::NetworkClient] Client:Disconnect
2026-01-01T12:00:45.602Z,31.602148,297c,7 [FLog::Network] Time to disconnect replication data: 0.322500
2026-01-01T12:00:45.711Z,31.711182,297c,6 [FLog::Output] ! Joining game '55555555-6666-7777-8888-999999999999' place 2222222222 at 10.34.5.93
2026-01-01T12:00:45.896Z,31.896048,297c,7 [FLog::Network] serverId: 128.116.31.33|63410
2026-01-01T12:00:45.967Z,31.967875,3f8c,6,Info [DFLog::NetworkClient] Client:Disconnect"#;

    #[test]
    fn follows_a_real_session() {
        let mut p = Parser::default();
        let ev: Vec<Event> = LOG.lines().filter_map(|l| p.feed(l)).collect();
        assert_eq!(ev.len(), 4);
        assert!(matches!(&ev[0], Event::Flags(d) if d.len() == 2 && d.contains("DFIntAssetPreloading")));
        assert_eq!(
            ev[1],
            Event::Joined(Game { place: 1111111111, universe: 3333333333, job: "00000000-1111-2222-3333-444444444444".into(), ip: "128.116.31.33".into(), private: false })
        );
        assert_eq!(ev[2], Event::Left);
        assert!(matches!(&ev[3], Event::Joined(g) if g.place == 2222222222));
        assert!(p.playing);
    }
}
