//! The agent's configuration (TOML, no secrets) and its validation.

use serde::Deserialize;
use std::collections::BTreeSet;
use std::net::Ipv6Addr;

use crate::addr::{addr_for_key, parse_key};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gateway {
    pub name: String,
    /// public key of the gateway node, hex
    pub key: String,
    /// mesh address to probe; derived from the key when absent
    pub probe: Option<Ipv6Addr>,
}

impl Gateway {
    pub fn probe_addr(&self) -> Ipv6Addr {
        self.probe
            .unwrap_or_else(|| addr_for_key(&parse_key(&self.key).expect("validated")))
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub name: String,
    pub subnets: Vec<String>,
    /// optional address inside the site's range that the current gateway answers (checks the routed path itself)
    pub path_probe: Option<std::net::Ipv4Addr>,
    /// in order of preference
    pub gateway: Vec<Gateway>,
}

fn d_interval() -> u64 {
    2
}
fn d_failures() -> u32 {
    3
}
fn d_hold() -> u64 {
    30
}
fn d_timeout() -> u64 {
    1000
}
fn d_grace() -> u64 {
    10
}
fn d_state() -> String {
    "/var/lib/cygg/state.json".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "d_interval")]
    pub interval_secs: u64,
    #[serde(default = "d_failures")]
    pub failures: u32,
    /// minimum time between two switches (every switch restarts the daemon and cuts connections)
    #[serde(default = "d_hold")]
    pub hold_secs: u64,
    /// after the agent starts, nothing is judged for this long (the daemon and its peerings are still coming up)
    #[serde(default = "d_grace")]
    pub startup_grace_secs: u64,
    #[serde(default)]
    pub return_to_preferred: bool,
    #[serde(default = "d_timeout")]
    pub probe_timeout_ms: u64,
    #[serde(default = "d_state")]
    pub state_file: String,
    #[serde(default, rename = "site")]
    pub sites: Vec<Site>,
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let c: Config = toml::from_str(text).map_err(|e| format!("config: {e}"))?;
        c.validate()?;
        Ok(c)
    }

    /// A subnet may appear in one site only: the daemon refuses one prefix under two keys, and a site's subnets
    /// follow its gateway as a whole, so two sites with the same prefix could end up under two keys.
    pub fn validate(&self) -> Result<(), String> {
        if self.failures == 0 || self.interval_secs == 0 {
            return Err("failures and interval_secs must be at least 1".into());
        }
        let mut names = BTreeSet::new();
        let mut subnets = BTreeSet::new();
        for s in &self.sites {
            if !names.insert(&s.name) {
                return Err(format!("duplicate site name {}", s.name));
            }
            if s.subnets.is_empty() || s.gateway.is_empty() {
                return Err(format!(
                    "site {} needs subnets and at least one gateway",
                    s.name
                ));
            }
            let mut gws = BTreeSet::new();
            for g in &s.gateway {
                parse_key(&g.key)?;
                if !gws.insert(&g.name) {
                    return Err(format!(
                        "site {}: duplicate gateway name {}",
                        s.name, g.name
                    ));
                }
            }
            for n in &s.subnets {
                if !subnets.insert(n.trim().to_ascii_lowercase()) {
                    return Err(format!(
                        "subnet {n} is listed twice (it would end up under two keys)"
                    ));
                }
            }
        }
        Ok(())
    }
}
