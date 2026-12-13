#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/cts/slices.py cases/check read the common set's GM (glmark2-es2, every
# scene and the score) and GT (gl_test) run directories on synthetic
# fixtures (tools/cts/testdata/slices-common).
# gate-row: row: tools   slices-common-selftest.sh (slices.py reads the common set's GM and GT records)
# gate-row: run: no_board_env bash tools/cts/slices-common-selftest.sh
# gate-row: reads: tools/cts/glmark2-ms.py tools/cts/slices.py tools/cts/testdata/slices-common/**
#
# tools/cts/slices.py cases/check on the common set's records: the GM row
# (glmark2-es2 800x600, every scene and the score) and the GT row (gl_test),
# as board-stage.sh <board> common and x2-common.sh --rows leave them, a run
# directory <stamp>-GM|GT-<sha8>/ with console.txt beside INDEX.txt, meta.txt
# and an x2-common.log. Fixtures: tools/cts/testdata/slices-common/{gm,gt}
# (synthetic, redacted). Host only; no count is pinned: the expected cases
# are read off the fixtures' own lines.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/slices.py"
fx="$here/testdata/slices-common"
t=$(mktemp -d "${TMPDIR:-/tmp}/slices-common.XXXXXX")
trap 'rm -rf "$t"' EXIT
cd "$here/../.."
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
spdx='# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.'
C=$(git rev-parse HEAD)

mkslice() {  # mkslice <set> <GM|GT> <value line or empty> -> dir
  local d="$t/log/2026-12-09-am62p-$1-${C:0:8}"
  mkdir -p "$d/20261209-1200-$2-${C:0:8}"
  { echo "$spdx"; echo "# am62p $1 (synthetic)"; echo "board=am62p"; echo "set=$1"
    echo "commit=$C"; echo "date=2026-12-09"; echo "result=cases"; [ -n "$3" ] && echo "$3"; } > "$d/slice.txt"
  cp "$fx/$(echo "$2" | tr A-Z a-z)/console.txt" "$d/20261209-1200-$2-${C:0:8}/console.txt"
  printf 'verdict: done\n' > "$d/20261209-1200-$2-${C:0:8}/INDEX.txt"
  printf 'board=am62p\n' > "$d/20261209-1200-$2-${C:0:8}/meta.txt"
  printf 'x2-common.sh: row %s done\n' "$2" > "$d/x2-common.log"
  echo "$d"
}

gm=$(mkslice glmark2 GM value=ms)
if python3 -I "$tool" cases "$gm" >/dev/null && python3 -I "$tool" check "$gm" >/dev/null; then
  ok "glmark2 slice: cases then check pass"; else bad "glmark2 slice: cases/check"; fi
want=$(grep -cE '^[0-9:]+ \[[a-z0-9-]+\] .*: FPS: [0-9]+ FrameTime: ' "$fx/gm/console.txt")
got=$(grep -c '^glmark2 \[' "$gm/cases.tsv")
if [ "$want" -gt 0 ] && [ "$got" = "$want" ]; then ok "every scene line of the console is a 'glmark2 <scene>' case"
else bad "glmark2 scenes: console has $want, cases.tsv $got"; fi
if grep -qP '^glmark2 score\tPass\t187\t' "$gm/cases.tsv"; then ok "the glmark2 score case"; else bad "no glmark2 score case"; fi
if grep -qP '^glmark2 \[terrain\] <default>\tPass\t[0-9.]+\t' "$gm/cases.tsv"; then ok "a scene's value is its ms a frame"; else bad "terrain case"; fi

gt=$(mkslice gltest GT "")
if python3 -I "$tool" cases "$gt" >/dev/null && python3 -I "$tool" check "$gt" >/dev/null; then
  ok "gl_test slice: cases then check pass"; else bad "gl_test slice: cases/check"; fi
want=$(grep -cE 'gl_test: case [0-9]+ ' "$fx/gt/console.txt")
got=$(grep -c '^gl_test\.' "$gt/cases.tsv")
if [ "$want" -gt 0 ] && [ "$got" = "$want" ]; then ok "every gl_test case line is a case"; else bad "gl_test cases: $want vs $got"; fi
grep -qP '^gl_test\.3\.blend\tFail\t' "$gt/cases.tsv" && grep -qP '^gl_test\.2\.mrt\tNotSupported\t' "$gt/cases.tsv" &&
  ok "gl_test statuses: Fail and NotSupported" || bad "gl_test statuses"

[ "$fail" = 0 ] && echo "ok" || echo "slices-common-selftest: FAILED"
exit "$fail"
