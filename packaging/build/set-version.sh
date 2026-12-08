#!/usr/bin/env bash
# Sets the version of Mendy CAD: Cargo.toml, and Cargo.lock to match (only
# our own crates change there, no dependency).
#
#   packaging/build/set-version.sh 0.8.3
set -euo pipefail
cd "$(dirname "$0")/../.."
new=${1:-}
if ! [[ "$new" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Give the new version, like: packaging/build/set-version.sh 0.8.3" >&2
  exit 1
fi
old=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
# The version of the workspace, which every crate of ours takes.
sed -i "/^\[workspace.package\]/,/^\[/s/^version = \".*\"/version = \"$new\"/" Cargo.toml
cargo update --workspace --offline --quiet
# The browser version keeps a copy of Cargo.lock (not in git): the same.
[ -f web/Cargo.lock ] && sed -i "/^name = \"mendy-\(cad\|document\|kernel\|photo\)\"$/{n;s/^version = \".*\"/version = \"$new\"/}" web/Cargo.lock
echo "Version $old -> $new"
git --no-pager diff --stat -- Cargo.toml Cargo.lock
