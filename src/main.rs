use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cygg::config::Config;
use cygg::machine::{Machine, Observation};
use cygg::{probe, render};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
struct State {
    /// site -> gateway key
    current: BTreeMap<String, String>,
    /// site -> gateway name, for people
    names: BTreeMap<String, String>,
    since_unix: u64,
    reason: String,
}

fn load_state(path: &str) -> State {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn load_config(path: &str) -> Result<Config, String> {
    Config::parse(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?)
}

fn unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `cygg render`: merge the chosen gateways into the daemon's node.toml (run by the daemon unit before it starts).
fn cmd_render(cfg: &Config, node: &str) -> Result<(), String> {
    let state = load_state(&cfg.state_file);
    let m = Machine::new(cfg.clone(), &state.current);
    let assignment: BTreeMap<String, String> = m
        .assignment()
        .into_iter()
        .map(|(s, (_, k))| (s, k))
        .collect();
    let subnets = render::remote_subnets(cfg, &assignment)?;
    let text = std::fs::read_to_string(node).map_err(|e| format!("{node}: {e}"))?;
    let merged = render::merge_node_toml(&text, &subnets)?;
    std::fs::write(node, merged).map_err(|e| format!("{node}: {e}"))?;
    for (site, (gw, _)) in m.assignment() {
        eprintln!("cygg: site {site} through {gw}");
    }
    Ok(())
}

fn observe(cfg: &Config, m: &Machine) -> Observation {
    let timeout = Duration::from_millis(cfg.probe_timeout_ms);
    let mut gws: Vec<(String, std::net::Ipv6Addr)> = Vec::new();
    for s in &cfg.sites {
        for g in &s.gateway {
            if !gws.iter().any(|(k, _)| k == &g.key) {
                gws.push((g.key.clone(), g.probe_addr()));
            }
        }
    }
    let cur = m.assignment();
    let paths: Vec<(String, std::net::Ipv4Addr)> = cfg
        .sites
        .iter()
        .filter_map(|s| s.path_probe.map(|a| (s.name.clone(), a)))
        .collect();
    let mut obs = Observation {
        mesh: HashMap::new(),
        path: HashMap::new(),
    };
    std::thread::scope(|sc| {
        let hs: Vec<_> = gws
            .iter()
            .enumerate()
            .map(|(i, (k, a))| {
                (
                    k.clone(),
                    sc.spawn(move || probe::echo_v6(*a, 0x4300 + i as u16, timeout)),
                )
            })
            .collect();
        let ps: Vec<_> = paths
            .iter()
            .enumerate()
            .map(|(i, (s, a))| {
                (
                    s.clone(),
                    sc.spawn(move || probe::echo_v4(*a, 0x4400 + i as u16, timeout)),
                )
            })
            .collect();
        for (k, h) in hs {
            obs.mesh.insert(k, matches!(h.join(), Ok(Ok(true))));
        }
        for (s, h) in ps {
            // a site's routed-path probe only counts while the mesh link to its current gateway is up, else the mesh probe says it already
            if cur.contains_key(&s) {
                obs.path.insert(s, matches!(h.join(), Ok(Ok(true))));
            }
        }
    });
    obs
}

fn cmd_run(cfg: Config) -> Result<(), String> {
    let state = load_state(&cfg.state_file);
    let mut m = Machine::new(cfg.clone(), &state.current);
    for (site, (gw, _)) in m.assignment() {
        eprintln!("cygg: start, site {site} on {gw}");
    }
    let start = Instant::now();
    loop {
        let t0 = Instant::now();
        let obs = observe(&cfg, &m);
        let switches = if start.elapsed().as_secs() < cfg.startup_grace_secs {
            Vec::new()
        } else {
            m.tick(start.elapsed().as_secs(), &obs)
        };
        if !switches.is_empty() {
            let a = m.assignment();
            let reason = switches
                .iter()
                .map(|s| format!("{}: {} -> {} ({})", s.site, s.from, s.to, s.reason))
                .collect::<Vec<_>>()
                .join("; ");
            let st = State {
                current: a.iter().map(|(s, (_, k))| (s.clone(), k.clone())).collect(),
                names: a.iter().map(|(s, (n, _))| (s.clone(), n.clone())).collect(),
                since_unix: unix(),
                reason: reason.clone(),
            };
            // written in place: the path unit that restarts the daemon watches this file
            let text = serde_json::to_string_pretty(&st).map_err(|e| e.to_string())?;
            std::fs::write(&cfg.state_file, text)
                .map_err(|e| format!("{}: {e}", cfg.state_file))?;
            eprintln!("cygg: switch {reason}");
        }
        let used = t0.elapsed();
        std::thread::sleep(Duration::from_secs(cfg.interval_secs).saturating_sub(used));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if matches!(
        args.get(1).map(String::as_str),
        Some("--version" | "-V" | "version")
    ) && args.len() == 2
    {
        println!("cygg {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let usage = "usage: cygg run <config.toml> | cygg render <config.toml> <node.toml> | cygg check <config.toml> | cygg --version";
    let res = match (args.get(1).map(String::as_str), args.get(2), args.get(3)) {
        (Some("run"), Some(c), None) => load_config(c).and_then(cmd_run),
        (Some("render"), Some(c), Some(n)) => load_config(c).and_then(|c| cmd_render(&c, n)),
        (Some("check"), Some(c), None) => load_config(c).map(|c| {
            let _ = Path::new(&c.state_file);
            println!("ok: {} site(s)", c.sites.len());
        }),
        _ => Err(usage.to_string()),
    };
    if let Err(e) = res {
        eprintln!("cygg: {e}");
        std::process::exit(1);
    }
}
