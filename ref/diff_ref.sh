#!/bin/sh
# reference_command of the differential checks: runs the ORIGINAL on every
# case in $SWARM_CASES and writes $SWARM_OUT/<case>.out.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
sh "$here/build.sh"
sh "$here/run_cases.sh" "$here/build/doomref" "$SWARM_CASES" "$SWARM_OUT"
