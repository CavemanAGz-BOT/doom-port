#!/bin/sh
# command of the differential checks: runs the PORT on every case in
# $SWARM_CASES and writes $SWARM_OUT/<case>.out. A port that exits 3 for a
# mode writes UNIMPLEMENTED, which never equals the reference's trace.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
bin=$(sh "$root/scripts/build_port.sh")
sh "$root/ref/run_cases.sh" "$bin" "$SWARM_CASES" "$SWARM_OUT"
