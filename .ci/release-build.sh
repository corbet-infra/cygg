#!/usr/bin/env bash
# The files of a cygg release, made by the release run (`ccid release build`; the tests ran on the commit): three static x86_64 Linux
# executables (musl, linked by the toolchain's own rust-lld), named <binary>-v<version>-x86_64-unknown-linux-musl:
#   cygg              the gateway failover agent of this repository
#   yggdrasil         the mesh node of OUR build of Yggdrasil-ng: the upstream commit and the patches named in patches/yggdrasil-ng
#   yggdrasil-proxy   the library-mode proxy of the same build (no TUN, no root)
# The version and the output directory come from the release run; promotion adds SHA256SUMS.
set -euo pipefail
: "${CCID_RELEASE_DIR:?run by ccid release build}"
: "${CCID_RELEASE_VERSION:?run by ccid release build}"
target=x86_64-unknown-linux-musl
root=$(git rev-parse --show-toplevel)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git -C "$root" archive HEAD | tar -x -C "$work"
mkdir -p "$work/out"

sysroot=$(rustc --print sysroot)
host=$(rustc -vV | sed -n 's/^host: //p')
cargo_home=${CARGO_HOME:-$HOME/.cargo}
# Build paths end up in panic messages and C objects: map every local prefix to a neutral one, so the binaries name no machine.
remap=(--remap-path-prefix="$work=/src" --remap-path-prefix="$sysroot=/rustc")
for src in "$cargo_home"/registry/src/*/ "$cargo_home"/git/checkouts/; do
  [ -d "$src" ] && remap+=(--remap-path-prefix="${src%/}=/cargo")
done
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="$sysroot/lib/rustlib/$host/bin/rust-lld"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C linker-flavor=ld.lld -C target-feature=+crt-static -C strip=symbols ${remap[*]}"
# The TLS library (ring) of the mesh node compiles a little C, for which the build uses the machine's C compiler.
export CC_x86_64_unknown_linux_musl="${CC_x86_64_unknown_linux_musl:-cc}"
export CFLAGS_x86_64_unknown_linux_musl="-ffile-prefix-map=$work=/src -ffile-prefix-map=${cargo_home}=/cargo"

# 1. The agent.
(cd "$work" && CARGO_TARGET_DIR="$work/target-cygg" cargo build --locked --release --target "$target")
install -m 0755 "$work/target-cygg/$target/release/cygg" "$work/out/cygg"

# 2. The mesh node and the proxy: the pinned upstream commit, our patches in the listed order, the same cargo selection as ever.
# shellcheck disable=SC1091
. "$root/patches/yggdrasil-ng/upstream"
ygg="$work/yggdrasil-ng"
git init -q "$ygg"
git -C "$ygg" fetch -q --depth 1 "$UPSTREAM_URL" "$UPSTREAM_REV"
git -C "$ygg" checkout -q --detach FETCH_HEAD
[ "$(git -C "$ygg" rev-parse HEAD)" = "$UPSTREAM_REV" ] || { echo "the fetched commit is not $UPSTREAM_REV" >&2; exit 1; }
[ "$(git -C "$ygg" rev-parse 'HEAD^{tree}')" = "$UPSTREAM_TREE" ] || { echo "the tree of $UPSTREAM_REV is not $UPSTREAM_TREE" >&2; exit 1; }
grep -v -e '^#' -e '^$' "$root/patches/yggdrasil-ng/series" | while read -r patch; do
  git -C "$ygg" apply -p1 "$root/patches/yggdrasil-ng/$patch"
done
(cd "$ygg" && CARGO_TARGET_DIR="$work/target-ygg" cargo build --locked --release --target "$target" \
  -p yggdrasil -p yggdrasil-stack --features yggdrasil-stack/cli)
install -m 0755 "$work/target-ygg/$target/release/yggdrasil" "$work/out/yggdrasil"
install -m 0755 "$work/target-ygg/$target/release/yggdrasil-proxy" "$work/out/yggdrasil-proxy"

# 3. Every release file must be a static binary that runs anywhere, name no build path, and answer as expected: cygg with the released
# version, yggdrasil with the version of the pinned upstream, the proxy with its usage line. The mesh binaries must carry the patches
# (the names of the two environment variables of ng-notsent and ng-tcp-congestion, the unix socket of ng-admin-unix).
for bin in cygg yggdrasil yggdrasil-proxy; do
  out="$CCID_RELEASE_DIR/$bin-v${CCID_RELEASE_VERSION}-$target"
  install -m 0755 "$work/out/$bin" "$out"
  file -b "$out" | grep -q 'static' || { echo "$bin is not statically linked: $(file -b "$out")" >&2; exit 1; }
  if grep -a -q -E "$work|$cargo_home|$sysroot" "$out"; then echo "a build path is left in $bin" >&2; exit 1; fi
done
want() { [ "$(env -i "$1" "$2" 2>&1 | head -n1)" = "$3" ] || { echo "$1 $2 does not answer '$3'" >&2; exit 1; }; }
want "$CCID_RELEASE_DIR/cygg-v${CCID_RELEASE_VERSION}-$target" --version "cygg $CCID_RELEASE_VERSION"
want "$CCID_RELEASE_DIR/yggdrasil-v${CCID_RELEASE_VERSION}-$target" --version "yggdrasil $UPSTREAM_VERSION"
want "$CCID_RELEASE_DIR/yggdrasil-proxy-v${CCID_RELEASE_VERSION}-$target" --help "Usage: yggdrasil-proxy [options]"
for bin in yggdrasil yggdrasil-proxy; do
  for needle in YGG_NOTSENT_LOWAT YGG_TCP_CONGESTION unix://; do
    grep -a -q "$needle" "$CCID_RELEASE_DIR/$bin-v${CCID_RELEASE_VERSION}-$target" || { echo "$bin lacks the patched code ($needle)" >&2; exit 1; }
  done
done
