#!/bin/sh
# TAP. The port's own crates (port/crates/*) must be safe Rust, must not run
# other programs or link C, and must not have build scripts.
set -u
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root/port/crates" || { echo "1..1"; echo "not ok 1 - port/crates exists"; exit 0; }
n=0; out=""
t() { n=$((n+1)); if [ "$1" = 0 ]; then out="$out
ok $n - $2"; else out="$out
not ok $n - $2"; fi; }
for c in */; do
  c=${c%/}
  roots=$(ls "$c"/src/lib.rs "$c"/src/main.rs "$c"/src/bin/*.rs 2>/dev/null || true)
  bad=0
  [ -n "$roots" ] || bad=1
  for r in $roots; do grep -q '^#!\[forbid(unsafe_code)\]' "$r" || bad=1; done
  t $bad "$c: every crate root has #![forbid(unsafe_code)]"
  if grep -rnwE 'unsafe' --include='*.rs' "$c" >/dev/null 2>&1 \
     && grep -rnE '(^|[^_[:alnum:]])unsafe([^_[:alnum:]]|$)' --include='*.rs' "$c" | grep -vE 'forbid\(unsafe_code\)' >/dev/null; then
    t 1 "$c: no unsafe"
  else t 0 "$c: no unsafe"; fi
  if grep -rnE 'std::process::Command|process::Command|Command::new|std::os::unix::process|extern[[:space:]]+"C"|#\[link|libc::|dlopen|libloading' --include='*.rs' "$c" >/dev/null 2>&1; then
    t 1 "$c: runs no other programs and links no C"
  else t 0 "$c: runs no other programs and links no C"; fi
  if [ -e "$c/build.rs" ] || grep -qE '^[[:space:]]*build[[:space:]]*=' "$c/Cargo.toml"; then
    t 1 "$c: no build script"
  else t 0 "$c: no build script"; fi
done
echo "1..$n$out"
