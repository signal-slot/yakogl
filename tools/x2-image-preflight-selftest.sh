#!/usr/bin/env bash
# Board-free selftest of tools/x2-image-preflight.py: synthetic ELF64 files in
# a temporary directory, no Zephyr build needed.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/x2-image-preflight.py"
tmp=$(mktemp -d -t x2pf.XXXXXX) || exit 2
trap 'rm -rf "$tmp"' EXIT
pass=0; fail=0
mk() { python3 -I "$tool" --make-fixture "$@"; }

# case NAME EXPECTED_EXIT EXPECTED_TEXT ELF [BIN]
case_() {
  local name=$1 want=$2 text=$3; shift 3
  local out rc
  out=$(python3 -I "$tool" "$@" 2>&1); rc=$?
  if [ "$rc" = "$want" ] && grep -qF -- "$text" <<<"$out"; then
    echo "ok   $name"; pass=$((pass+1))
  else
    echo "FAIL $name (exit $rc, want $want, text '$text')"; echo "$out" | sed 's/^/     /'
    fail=$((fail+1))
  fi
}

mk "$tmp/good.elf"
case_ "good image" 0 "preflight: PASS" "$tmp/good.elf"

mk "$tmp/arm.elf" machine=62
case_ "wrong machine" 1 "preflight: elf FAIL" "$tmp/arm.elf"

mk "$tmp/low.elf" paddr=0x40000000
case_ "linked at 0x40000000" 1 "preflight: link FAIL" "$tmp/low.elf"

mk "$tmp/big.elf" memsz=0x10001000
case_ "ends past 0x70000000" 1 "preflight: window FAIL" "$tmp/big.elf"

mk "$tmp/nomark.elf" payload=nothing-here
case_ "marker missing" 1 "preflight: marker FAIL" "$tmp/nomark.elf"

printf 'gc_wdog_arm: armed' > "$tmp/ok.bin"
case_ "good image with bin" 0 "preflight: PASS" "$tmp/good.elf" "$tmp/ok.bin"

truncate -s 0x10000001 "$tmp/big.bin"
case_ ".bin too big" 1 "preflight: window FAIL" "$tmp/good.elf" "$tmp/big.bin"

printf 'no marker' > "$tmp/nomark.bin"
case_ ".bin without marker" 1 "preflight: marker FAIL" "$tmp/good.elf" "$tmp/nomark.bin"

mk "$tmp/trunc.elf" truncate=100
case_ "truncated file" 2 "preflight: input FAIL" "$tmp/trunc.elf"

case_ "missing file" 2 "preflight: input FAIL" "$tmp/none.elf"

echo "$pass ok, $fail failed"
[ "$fail" = 0 ]
