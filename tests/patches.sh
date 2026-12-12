#!/usr/bin/env bash
# The patch directory is consistent: every patch file is listed once in `series`, every listed file exists, and `upstream` names
# a commit, a tree and a version. (That the series applies to the pinned tree is proved by the release build, which fetches it.)
set -euo pipefail
dir=$(cd "$(dirname "$0")/../patches/yggdrasil-ng" && pwd)
listed=$(grep -v -e '^#' -e '^$' "$dir/series")
[ -n "$listed" ] || { echo "series lists no patch" >&2; exit 1; }
dups=$(printf '%s\n' "$listed" | sort | uniq -d)
[ -z "$dups" ] || { echo "listed twice: $dups" >&2; exit 1; }
for p in $listed; do [ -s "$dir/$p" ] || { echo "series names $p, which is missing or empty" >&2; exit 1; }; done
for f in "$dir"/*.patch; do
  printf '%s\n' "$listed" | grep -qx "$(basename "$f")" || { echo "$(basename "$f") is not in series" >&2; exit 1; }
done
# shellcheck disable=SC1091
. "$dir/upstream"
[[ $UPSTREAM_REV =~ ^[0-9a-f]{40}$ ]] || { echo "UPSTREAM_REV is not a full commit id" >&2; exit 1; }
[[ $UPSTREAM_TREE =~ ^[0-9a-f]{40}$ ]] || { echo "UPSTREAM_TREE is not a full tree id" >&2; exit 1; }
[[ $UPSTREAM_VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "UPSTREAM_VERSION is not a version" >&2; exit 1; }
echo "patches: $(printf '%s\n' "$listed" | wc -l) listed, all present"
