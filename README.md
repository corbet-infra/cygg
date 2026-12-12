# cygg

<!-- ccid:security:begin (rendered by ccid render; do not edit by hand) -->
**Security and dependencies:** watched by Renovate (with OSV vulnerability alerts); an update is merged only when its tests pass. See the [security policy](SECURITY.md).
<!-- ccid:security:end -->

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

Run `cygg check <config>`, `cygg run <config>`; tests with `cargo test`; `cygg --version` names the release.

## The patched Yggdrasil-ng

This repository is also the home of our build of the mesh node. The build is not a fork: [`patches/yggdrasil-ng/upstream`](patches/yggdrasil-ng/upstream)
pins one upstream commit (Yggdrasil-ng v0.3.2 plus the library mode of its pull request 43: a userspace TCP/IP stack, so a node can run without a TUN
adapter or root, and the `yggdrasil-proxy` binary with SOCKS5 and port forwards), and [`patches/yggdrasil-ng/series`](patches/yggdrasil-ng/series)
lists, in order, the small patches of ours that are applied to it. Each is an upstream candidate.

| Patch | What it does |
|---|---|
| `ng-notsent.patch` | `TCP_NOTSENT_LOWAT` on the peer sockets, set from `YGG_NOTSENT_LOWAT` (bytes): bounds the unsent data an outer TCP link buffers, which on a 10 to 40 Mbit/s uplink is seconds of queue (measured: median latency under load down by 40 %, and on a fast Wi-Fi LAN from 23 ms to 5 ms). |
| `ng-tcp-congestion.patch` | The congestion control of the peer sockets by name (`YGG_TCP_CONGESTION`, for example `bbr`), logged; unset means the host's default. |
| `ng-admin-framing.patch` | The admin API reads one JSON value from the stream, not one line: `yggdrasilctl` and `yggdrasil-jumper` send no newline and wait for the answer. |
| `ng-admin-unix.patch` | The admin API can listen on a unix socket (`unix:///path`, mode 0600) instead of only TCP, so no loopback listener is needed. |
| `ng-reconnect-quick.patch` | The first redial after a peering that stayed up 30 s waits 100 ms instead of 2 s (a reverse proxy that resets long-lived connections then costs one short gap). |
| `ng-accept-wakeup.patch` | A TCP listener of the userspace stack kept accepting only while the sockets `accept` last saw changed state: a socket added for a new SYN never woke it, so one half-open handshake in the backlog (a client that vanished after its SYN) wedged the port silently until the backlog filled. New listening sockets carry the accept waker, and a half-open handshake is reset after the connect timeout (30 s) instead of retransmitting its SYN-ACK forever. |

## Releases

Each release is three static Linux binaries, `cygg-v<version>-x86_64-unknown-linux-musl`, `yggdrasil-v<version>-x86_64-unknown-linux-musl` and
`yggdrasil-proxy-v<version>-x86_64-unknown-linux-musl`, with a `SHA256SUMS` file, on the forge's release page. They need no libraries at run time:
download them, compare the checksums, and run them. `cygg --version` names the release; `yggdrasil --version` names the upstream version it was built from
(the release version of this repository counts the agent and the patch series together, so a changed patch is a new release). A release is built from the
tagged commit by `.ci/release-build.sh`, only when one is dispatched: it fetches the pinned upstream commit, checks its commit and tree ids, applies the
series, builds, and refuses a binary that is not static, names a build path, or lacks the patched code.

Licence: MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE).
