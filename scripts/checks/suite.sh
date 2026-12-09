#!/bin/sh
# TAP. The check every pull request must pass:
#   - the port builds offline and its unit tests pass;
#   - the safety lint passes;
#   - on two fixed cases per profile, every profile the port implements
#     gives exactly the reference's trace. A profile the port does not
#     implement yet (exit 3) is reported as SKIP; once a case passes, the
#     board fails any later PR that makes it fail or skip again.
set -u
root=$(cd "$(dirname "$0")/../.." && pwd)
PROFILES="math wad patch texture level view sim_move sim_combat game_attract game_play game_menus game_finish"
work=$(mktemp -d "$root/.suite.XXXXXX")
trap 'rm -rf "$work"' EXIT
n=0; out=""
add() { n=$((n+1)); out="$out
$1 $n - $2"; }

if bin=$(sh "$root/scripts/build_port.sh" 2>"$work/build.log"); then add ok "port builds offline"; else
  add "not ok" "port builds offline"; bin=""; sed 's/^/# /' "$work/build.log" | tail -40 >&2; fi

export CARGO_HOME="$root/.cargo-home" CARGO_TARGET_DIR="$root/port/target"
if (cd "$root/port" && cargo test --offline --locked -q --workspace --exclude doomrs-frontend >"$work/test.log" 2>&1); then
  add ok "unit tests pass"; else add "not ok" "unit tests pass"; tail -40 "$work/test.log" | sed 's/^/# /' >&2; fi

lint=$(sh "$root/scripts/checks/lint.sh")
if echo "$lint" | grep -q '^not ok'; then add "not ok" "safety lint"; echo "$lint" | sed 's/^/# /' >&2; else add ok "safety lint"; fi

if ! sh "$root/ref/build.sh"; then echo "Bail out! reference does not build"; exit 1; fi
for p in $PROFILES; do
  python3 "$root/ref/gen.py" "$p" 1 2 "$work/cases/$p"
  sh "$root/ref/run_cases.sh" "$root/ref/build/doomref" "$work/cases/$p" "$work/ref/$p"
  if [ -n "$bin" ]; then sh "$root/ref/run_cases.sh" "$bin" "$work/cases/$p" "$work/port/$p"; fi
  for c in "$work/cases/$p"/*; do
    name=$(basename "$c")
    if [ -z "$bin" ]; then add "not ok" "regress $name # port did not build"; continue; fi
    if [ "$(cat "$work/port/$p/$name.out")" = UNIMPLEMENTED ]; then add ok "regress $name # SKIP not implemented"
    elif cmp -s "$work/ref/$p/$name.out" "$work/port/$p/$name.out"; then add ok "regress $name"
    else add "not ok" "regress $name"
      diff "$work/ref/$p/$name.out" "$work/port/$p/$name.out" | head -5 | sed 's/^/# /' >&2; fi
  done
done
echo "1..$n$out"
