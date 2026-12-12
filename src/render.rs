//! Writing the agent's part of the daemon's configuration: `tunnel_routing.remote_subnets`.

use std::collections::{BTreeMap, BTreeSet};

use crate::config::Config;

/// key (hex) -> subnets, for the assignment `site -> gateway key`. Refuses any prefix that would be listed twice.
pub fn remote_subnets(
    cfg: &Config,
    assignment: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for s in &cfg.sites {
        let key = assignment
            .get(&s.name)
            .ok_or_else(|| format!("no gateway for site {}", s.name))?;
        if !s.gateway.iter().any(|g| &g.key == key) {
            return Err(format!("site {}: {key} is not one of its gateways", s.name));
        }
        for n in &s.subnets {
            if !seen.insert(n.trim().to_ascii_lowercase()) {
                return Err(format!("subnet {n} would be listed twice"));
            }
            out.entry(key.clone()).or_default().push(n.clone());
        }
    }
    Ok(out)
}

/// Merge the agent's subnets into the text of the daemon's `node.toml`. Static entries of the module stay; a prefix present in
/// both is an error (the daemon would refuse it at start).
pub fn merge_node_toml(
    node: &str,
    subnets: &BTreeMap<String, Vec<String>>,
) -> Result<String, String> {
    let mut doc: toml::Table = node.parse().map_err(|e| format!("node.toml: {e}"))?;
    let tr = doc
        .entry("tunnel_routing")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or("tunnel_routing is not a table")?;
    let rs = tr
        .entry("remote_subnets")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or("remote_subnets is not a table")?;
    let mut seen: BTreeSet<String> = rs
        .values()
        .filter_map(|v| v.as_array())
        .flatten()
        .filter_map(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    for (key, list) in subnets {
        let arr = rs
            .entry(key.clone())
            .or_insert_with(|| toml::Value::Array(Vec::new()));
        let arr = arr
            .as_array_mut()
            .ok_or("remote_subnets entry is not a list")?;
        for n in list {
            if !seen.insert(n.trim().to_ascii_lowercase()) {
                return Err(format!(
                    "subnet {n} is already in the daemon's configuration"
                ));
            }
            arr.push(toml::Value::String(n.clone()));
        }
    }
    toml::to_string(&doc).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const K1: &str = "0b7250860b75c9705c16704ee30f13f9ecfe6b9d909068dee03677a0abc47438";
    const K2: &str = "fd1696da017bdcba47a3cab268ac20582f134f4a13872cdaff24dbb22cbe132e";

    fn cfg() -> Config {
        Config::parse(&format!(
            "[[site]]\nname=\"lan\"\nsubnets=[\"10.20.0.0/24\"]\n[[site.gateway]]\nname=\"g1\"\nkey=\"{K1}\"\n[[site.gateway]]\nname=\"g2\"\nkey=\"{K2}\"\n"
        ))
        .unwrap()
    }

    #[test]
    fn merges_into_an_empty_table_and_keeps_static_entries() {
        let a = BTreeMap::from([("lan".to_string(), K2.to_string())]);
        let subnets = remote_subnets(&cfg(), &a).unwrap();
        let out = merge_node_toml(
            "private_key = \"x\"\n[tunnel_routing]\nenable = true\nremote_subnets = {}\n",
            &subnets,
        )
        .unwrap();
        let v: toml::Table = out.parse().unwrap();
        assert_eq!(
            v["tunnel_routing"]["remote_subnets"][K2][0].as_str(),
            Some("10.20.0.0/24")
        );
        assert_eq!(v["tunnel_routing"]["enable"].as_bool(), Some(true));
        let with_static =
            format!("[tunnel_routing.remote_subnets]\n\"{K1}\" = [\"192.168.0.0/16\"]\n");
        let out = merge_node_toml(&with_static, &subnets).unwrap();
        assert!(out.contains("192.168.0.0/16") && out.contains("10.20.0.0/24"));
    }

    #[test]
    fn refuses_a_prefix_that_is_already_there() {
        let a = BTreeMap::from([("lan".to_string(), K2.to_string())]);
        let subnets = remote_subnets(&cfg(), &a).unwrap();
        let node = format!("[tunnel_routing.remote_subnets]\n\"{K1}\" = [\"10.20.0.0/24\"]\n");
        assert!(merge_node_toml(&node, &subnets).is_err());
    }

    #[test]
    fn refuses_a_key_that_is_not_a_gateway_of_the_site() {
        let a = BTreeMap::from([("lan".to_string(), "00".repeat(32))]);
        assert!(remote_subnets(&cfg(), &a).is_err());
    }
}
