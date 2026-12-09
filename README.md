# cygg

A small agent for a closed Yggdrasil-ng mesh. The mesh routes an IPv4/IPv6 network (a home LAN, an exit node) through one
gateway node, chosen by the client's configuration, and the daemon neither reloads that configuration nor accepts the same
subnet under two gateways. cygg is the missing piece on the client: it notices a dead gateway and moves the network to the
next one.

What it does:

- every `interval_secs` (2) it sends one ICMPv6 echo to each gateway's mesh address (derived from its key, no listener needed on the gateway);
- optionally it also pings an address inside a site's range through the tunnel, which checks the routed path of the current gateway;
- after `failures` (3) missed rounds of the current gateway it picks the first other gateway that answered, writes the choice to its state file and the daemon is restarted with the new configuration; at most one switch per `hold_secs` (30);
- it stays on the new gateway when the old one returns, unless `return_to_preferred = true`;
- if no other gateway answers, it keeps the current one and tries again.

`cygg render <config> <node.toml>` merges the chosen gateways into the daemon's configuration (`tunnel_routing.remote_subnets`) and
refuses a configuration in which a subnet would be listed twice. The NixOS module of nixnet runs it before the daemon starts, so
the daemon never starts with a configuration the agent has not written.

It cannot tell a gateway whose daemon is up but whose forwarding or masquerade is broken (set `path_probe` to catch a broken
routed path), and every switch cuts the open connections.

Run `cygg check <config>`, `cygg run <config>`; tests with `cargo test`. Licence: MIT OR Apache-2.0.

## Design direction

Design decisions for the system this repository is part of.

- Predictable administrative traffic uses the mesh; scaling traffic uses the relay, with a mesh fallback.
