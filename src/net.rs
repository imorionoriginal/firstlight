//! HTTPS through the Windows TLS stack, with pooled connections.

use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

pub fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        Agent::config_builder()
            .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
            .user_agent("Firstlight/1.0")
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_response(Some(Duration::from_secs(15)))
            .max_idle_connections_per_host(16)
            .build()
            .into()
    })
}

pub fn get_bytes(url: &str, limit: u64) -> Result<Vec<u8>> {
    let mut resp = agent().get(url).call().with_context(|| short(url))?;
    let mut out = Vec::new();
    resp.body_mut().as_reader().take(limit + 1).read_to_end(&mut out)?;
    if out.len() as u64 > limit {
        return Err(anyhow!("response too large: {}", short(url)));
    }
    Ok(out)
}

pub fn get_text(url: &str) -> Result<String> {
    Ok(String::from_utf8(get_bytes(url, 8 << 20)?)?)
}

pub fn get_json(url: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&get_bytes(url, 8 << 20)?)?)
}

/// Same as `get_json` with an overall deadline, for checks that must not hold up a launch.
pub fn get_json_within(url: &str, limit: Duration) -> Result<Value> {
    let mut resp = agent().get(url).config().timeout_global(Some(limit)).build().call().with_context(|| short(url))?;
    let mut out = Vec::new();
    resp.body_mut().as_reader().take(1 << 20).read_to_end(&mut out)?;
    Ok(serde_json::from_slice(&out)?)
}

/// Never put query strings in the log.
fn short(url: &str) -> String {
    url.split('?').next().unwrap_or(url).to_string()
}
