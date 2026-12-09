#!/bin/sh
# Runs a harness binary on every case in a directory, each in a fresh empty
# working directory (config files and savegames land there).
#   ref/run_cases.sh <binary> <cases-dir> <out-dir>
# Writes <out-dir>/<case>.out (the trace) for each case file <case>. A binary that exits 3 for a case
# (mode not implemented) leaves "UNIMPLEMENTED" as the trace.
set -u
bin=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
cases=$(cd "$2" && pwd)
mkdir -p "$3"; out=$(cd "$3" && pwd)
wads=$(cd "$(dirname "$0")/wads" && pwd)
scratch=$(mktemp -d "${TMPDIR:-$out}/.run.XXXXXX")
for c in "$cases"/*; do
  [ -f "$c" ] || continue
  name=$(basename "$c")
  dir="$scratch/$name"; mkdir -p "$dir"
  ( cd "$dir" && timeout 600 "$bin" "$wads" "$c" "$out/$name.out" >"$dir/log" 2>&1 )
  rc=$?
  if [ $rc -eq 3 ]; then echo UNIMPLEMENTED > "$out/$name.out"; fi
  if [ ! -s "$out/$name.out" ]; then echo "NO TRACE exit=$rc" > "$out/$name.out"; fi
done
rm -rf "$scratch"
