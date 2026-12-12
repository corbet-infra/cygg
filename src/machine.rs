//! The selection logic as a pure state machine: no clock, no network. `tick` gets the time and what the probes saw.

use std::collections::{BTreeMap, HashMap};

use crate::config::Config;

/// What one round of probes saw.
#[derive(Debug, Default, Clone)]
pub struct Observation {
    /// gateway key -> did it answer over the mesh
    pub mesh: HashMap<String, bool>,
    /// site name -> did the routed-path probe answer (only for sites that have one, and only meaningful through the current gateway)
    pub path: HashMap<String, bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Switch {
    pub site: String,
    pub from: String,
    pub to: String,
    pub reason: String,
}

pub struct Machine {
    cfg: Config,
    /// site index -> index of the current gateway
    current: Vec<usize>,
    fails: HashMap<String, u32>,
    oks: HashMap<String, u32>,
    path_fails: HashMap<String, u32>,
    last_switch: Option<u64>,
}

impl Machine {
    /// `initial`: site name -> gateway key from the state file; unknown or missing entries start on the first gateway.
    pub fn new(cfg: Config, initial: &BTreeMap<String, String>) -> Machine {
        let current = cfg
            .sites
            .iter()
            .map(|s| {
                initial
                    .get(&s.name)
                    .and_then(|k| s.gateway.iter().position(|g| &g.key == k))
                    .unwrap_or(0)
            })
            .collect();
        Machine {
            cfg,
            current,
            fails: HashMap::new(),
            oks: HashMap::new(),
            path_fails: HashMap::new(),
            last_switch: None,
        }
    }

    /// site name -> (gateway name, gateway key)
    pub fn assignment(&self) -> BTreeMap<String, (String, String)> {
        self.cfg
            .sites
            .iter()
            .zip(&self.current)
            .map(|(s, &i)| {
                (
                    s.name.clone(),
                    (s.gateway[i].name.clone(), s.gateway[i].key.clone()),
                )
            })
            .collect()
    }

    pub fn tick(&mut self, now: u64, obs: &Observation) -> Vec<Switch> {
        for (k, &ok) in &obs.mesh {
            if ok {
                *self.oks.entry(k.clone()).or_default() += 1;
                self.fails.insert(k.clone(), 0);
            } else {
                *self.fails.entry(k.clone()).or_default() += 1;
                self.oks.insert(k.clone(), 0);
            }
        }
        for (site, &ok) in &obs.path {
            if ok {
                self.path_fails.insert(site.clone(), 0);
            } else {
                *self.path_fails.entry(site.clone()).or_default() += 1;
            }
        }
        if self
            .last_switch
            .is_some_and(|t| now < t + self.cfg.hold_secs)
        {
            return Vec::new();
        }
        let n = self.cfg.failures;
        let get = |m: &HashMap<String, u32>, k: &str| m.get(k).copied().unwrap_or(0);
        let mut plan = Vec::new();
        for (si, site) in self.cfg.sites.iter().enumerate() {
            let cur = &site.gateway[self.current[si]];
            let mesh_bad = get(&self.fails, &cur.key) >= n;
            let path_bad = get(&self.path_fails, &site.name) >= n;
            let target = if mesh_bad || path_bad {
                // the first other gateway that answered in the last round
                site.gateway
                    .iter()
                    .position(|g| g.key != cur.key && get(&self.oks, &g.key) >= 1)
                    .map(|i| {
                        let why = if mesh_bad {
                            "no answer from the gateway over the mesh"
                        } else {
                            "routed-path probe failed"
                        };
                        (i, format!("{why} ({} probes)", n))
                    })
            } else if self.cfg.return_to_preferred
                && self.current[si] != 0
                && get(&self.oks, &site.gateway[0].key) >= n
            {
                Some((0, "the preferred gateway answers again".to_string()))
            } else {
                None
            };
            if let Some((i, reason)) = target {
                plan.push((si, i, reason));
            }
        }
        if plan.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (si, i, reason) in plan {
            let site = &self.cfg.sites[si];
            out.push(Switch {
                site: site.name.clone(),
                from: site.gateway[self.current[si]].name.clone(),
                to: site.gateway[i].name.clone(),
                reason,
            });
            self.current[si] = i;
        }
        // the daemon restarts: what was counted before says nothing about the new session
        self.fails.clear();
        self.oks.clear();
        self.path_fails.clear();
        self.last_switch = Some(now);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K1: &str = "0b7250860b75c9705c16704ee30f13f9ecfe6b9d909068dee03677a0abc47438";
    const K2: &str = "fd1696da017bdcba47a3cab268ac20582f134f4a13872cdaff24dbb22cbe132e";
    const K3: &str = "9e783395bf1f17fd26fd3e06c83c5bd26cf15c62b7a77abf7bcd05cd5816a26e";

    fn cfg(extra: &str, second_site: bool) -> Config {
        let mut t = format!(
            "{extra}\n[[site]]\nname=\"lan\"\nsubnets=[\"10.20.0.0/24\"]\n[[site.gateway]]\nname=\"gw1\"\nkey=\"{K1}\"\n[[site.gateway]]\nname=\"gw2\"\nkey=\"{K2}\"\n"
        );
        if second_site {
            t += &format!("[[site]]\nname=\"inet\"\nsubnets=[\"inetv4\"]\n[[site.gateway]]\nname=\"gw1\"\nkey=\"{K1}\"\n[[site.gateway]]\nname=\"gw3\"\nkey=\"{K3}\"\n");
        }
        Config::parse(&t).unwrap()
    }

    fn obs(v: &[(&str, bool)]) -> Observation {
        Observation {
            mesh: v.iter().map(|(k, b)| (k.to_string(), *b)).collect(),
            path: HashMap::new(),
        }
    }

    fn cur(m: &Machine, site: &str) -> String {
        m.assignment()[site].0.clone()
    }

    #[test]
    fn switches_after_the_configured_number_of_failures_only() {
        let mut m = Machine::new(cfg("", false), &BTreeMap::new());
        assert!(m.tick(0, &obs(&[(K1, false), (K2, true)])).is_empty());
        assert!(m.tick(2, &obs(&[(K1, false), (K2, true)])).is_empty());
        let s = m.tick(4, &obs(&[(K1, false), (K2, true)]));
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].from.as_str(), s[0].to.as_str()), ("gw1", "gw2"));
        assert_eq!(cur(&m, "lan"), "gw2");
    }

    #[test]
    fn one_answer_resets_the_count() {
        let mut m = Machine::new(cfg("", false), &BTreeMap::new());
        for t in 0..2 {
            m.tick(t, &obs(&[(K1, false), (K2, true)]));
        }
        m.tick(2, &obs(&[(K1, true), (K2, true)]));
        assert!(m.tick(3, &obs(&[(K1, false), (K2, true)])).is_empty());
        assert!(m.tick(4, &obs(&[(K1, false), (K2, true)])).is_empty());
        assert_eq!(cur(&m, "lan"), "gw1");
    }

    #[test]
    fn hold_time_blocks_the_next_switch_and_nothing_flaps() {
        let mut m = Machine::new(cfg("hold_secs = 30", false), &BTreeMap::new());
        for t in 0..3 {
            m.tick(t, &obs(&[(K1, false), (K2, true)]));
        }
        assert_eq!(cur(&m, "lan"), "gw2");
        // now gw2 dies and gw1 is back, but the hold time has not passed
        for t in 3..20 {
            assert!(m.tick(t, &obs(&[(K1, true), (K2, false)])).is_empty());
        }
        assert_eq!(cur(&m, "lan"), "gw2");
        // after the hold time the dead gateway is left (its failures accumulated meanwhile)
        let s = m.tick(33, &obs(&[(K1, true), (K2, false)]));
        assert_eq!(s.len(), 1);
        assert_eq!(cur(&m, "lan"), "gw1");
    }

    #[test]
    fn all_gateways_down_keeps_the_current_one() {
        let mut m = Machine::new(cfg("", false), &BTreeMap::new());
        for t in 0..50 {
            assert!(m.tick(t, &obs(&[(K1, false), (K2, false)])).is_empty());
        }
        assert_eq!(cur(&m, "lan"), "gw1");
        // the first candidate that answers takes over at once
        assert_eq!(m.tick(50, &obs(&[(K1, false), (K2, true)])).len(), 1);
    }

    #[test]
    fn stays_put_when_the_preferred_gateway_returns_by_default() {
        let mut m = Machine::new(cfg("hold_secs = 1", false), &BTreeMap::new());
        for t in 0..3 {
            m.tick(t, &obs(&[(K1, false), (K2, true)]));
        }
        for t in 10..60 {
            assert!(m.tick(t, &obs(&[(K1, true), (K2, true)])).is_empty());
        }
        assert_eq!(cur(&m, "lan"), "gw2");
    }

    #[test]
    fn returns_to_the_preferred_gateway_when_asked_and_only_after_it_answered_n_times() {
        let mut m = Machine::new(
            cfg("hold_secs = 1\nreturn_to_preferred = true", false),
            &BTreeMap::new(),
        );
        for t in 0..3 {
            m.tick(t, &obs(&[(K1, false), (K2, true)]));
        }
        assert_eq!(cur(&m, "lan"), "gw2");
        assert!(m.tick(10, &obs(&[(K1, true), (K2, true)])).is_empty());
        assert!(m.tick(12, &obs(&[(K1, true), (K2, true)])).is_empty());
        let s = m.tick(14, &obs(&[(K1, true), (K2, true)]));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].reason, "the preferred gateway answers again");
        assert_eq!(cur(&m, "lan"), "gw1");
    }

    #[test]
    fn a_failing_path_probe_moves_the_site_although_the_mesh_answers() {
        let mut m = Machine::new(cfg("", false), &BTreeMap::new());
        let mut o = obs(&[(K1, true), (K2, true)]);
        o.path.insert("lan".into(), false);
        assert!(m.tick(0, &o).is_empty());
        assert!(m.tick(2, &o).is_empty());
        assert_eq!(m.tick(4, &o).len(), 1);
        assert_eq!(cur(&m, "lan"), "gw2");
    }

    #[test]
    fn two_sites_sharing_a_gateway_switch_together_in_one_restart() {
        let mut m = Machine::new(cfg("", true), &BTreeMap::new());
        let o = obs(&[(K1, false), (K2, true), (K3, true)]);
        m.tick(0, &o);
        m.tick(2, &o);
        let s = m.tick(4, &o);
        assert_eq!(s.len(), 2);
        assert_eq!(cur(&m, "lan"), "gw2");
        assert_eq!(cur(&m, "inet"), "gw3");
    }

    #[test]
    fn the_state_file_decides_where_it_starts() {
        let init = BTreeMap::from([
            ("lan".to_string(), K2.to_string()),
            ("gone".to_string(), K1.to_string()),
        ]);
        let m = Machine::new(cfg("", false), &init);
        assert_eq!(cur(&m, "lan"), "gw2");
        let m = Machine::new(
            cfg("", false),
            &BTreeMap::from([("lan".to_string(), "unknown".to_string())]),
        );
        assert_eq!(cur(&m, "lan"), "gw1");
    }

    #[test]
    fn a_subnet_that_would_end_up_under_two_keys_is_refused() {
        let t = format!(
            "[[site]]\nname=\"a\"\nsubnets=[\"10.20.0.0/24\"]\n[[site.gateway]]\nname=\"g1\"\nkey=\"{K1}\"\n[[site]]\nname=\"b\"\nsubnets=[\"10.20.0.0/24\"]\n[[site.gateway]]\nname=\"g2\"\nkey=\"{K2}\"\n"
        );
        assert!(Config::parse(&t).unwrap_err().contains("twice"));
        let t = t.replace("10.20.0.0/24", "inetv4");
        assert!(Config::parse(&t).is_err());
    }
}
