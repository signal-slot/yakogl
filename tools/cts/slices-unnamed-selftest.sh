#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# slices.py state --mustpass L --cases Unnamed lists exactly the cases of L
# that no slice names: three synthetic rows, the middle one has no slice.
# Host only; no count is pinned.
# gate-row: row: tools   slices-unnamed-selftest.sh (slices.py state names the mustpass cases that no slice names)
# gate-row: run: no_board_env bash tools/cts/slices-unnamed-selftest.sh
# gate-row: reads: tools/cts/slices-unnamed-selftest.sh tools/cts/slices.py
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/slices.py"
t=$(mktemp -d "${TMPDIR:-/tmp}/slices-unnamed.XXXXXX")
trap 'rm -rf "$t"' EXIT
cd "$here/../.."
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
C=$(git rev-parse HEAD)
spdx='# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.'

mkrow() {  # mkrow <name> <case>...
  local n=$1 d; shift
  d="$t/log/2026-12-09-am62p-gles3-${C:0:8}-$n"; mkdir -p "$d"
  { echo "$spdx"; echo "# synthetic"; echo board=am62p; echo set=gles3; echo "commit=$C"
    echo date=2026-12-09; echo result=cases; } > "$d/slice.txt"
  { echo "$spdx"; echo "# synthetic"; printf 'case\tstatus\tvalue\tdetail\n'
    for c in "$@"; do printf '%s\tPass\t-\t\n' "$c"; done; } > "$d/cases.tsv"
}
mkrow r0 dEQP-GLES3.a.one dEQP-GLES3.a.two
mkrow r2 dEQP-GLES3.c.one
printf '%s\n' '# list' dEQP-GLES3.a.one dEQP-GLES3.a.two dEQP-GLES3.b.one dEQP-GLES3.b.two dEQP-GLES3.c.one > "$t/mp.txt"

s() { python3 -I "$tool" state --log "$t/log" --board am62p --set gles3 --mustpass "$t/mp.txt" "$@"; }
got=$(s --cases Unnamed | grep -P '^  Unnamed\t' | cut -f2)
want=$(printf '%s\n' dEQP-GLES3.b.one dEQP-GLES3.b.two)
[ "$got" = "$want" ] && ok "Unnamed lists exactly the missing row's cases" || bad "Unnamed gave: $got"
s | grep -q 'with no result' && ok "summary line still counts them" || bad "summary line"
s --cases | grep -q 'Unnamed' && bad "plain --cases lists Unnamed" || ok "plain --cases unchanged"
s --cases Pass | grep -q 'Unnamed' && bad "--cases Pass lists Unnamed" || ok "--cases Pass unchanged"
python3 -I "$tool" state --log "$t/log" --cases Unnamed >/dev/null 2>&1 && bad "Unnamed without --mustpass accepted" || ok "Unnamed needs --mustpass"
[ "$fail" = 0 ] && echo ok || echo "slices-unnamed-selftest: FAILED"
exit "$fail"
