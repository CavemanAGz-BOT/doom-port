#!/bin/sh
# Builds the port's harness offline (release) and prints the binary's path.
# Fails if the safety rules in scripts/checks/lint.sh are broken.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
sh "$root/scripts/checks/lint.sh" >/dev/null || { echo "lint failed: run scripts/checks/lint.sh" >&2; exit 1; }
export CARGO_HOME="$root/.cargo-home" CARGO_TARGET_DIR="$root/port/target" CARGO_NET_OFFLINE=true
cd "$root/port"
cargo build --release --offline --locked -q -p doomrs-harness >&2
echo "$root/port/target/release/doomrs-harness"
