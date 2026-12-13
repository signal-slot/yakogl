#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/glmark2-pictures.txt tools/cts/imx8mp-glmark2-dumps.sh
# gate-reads: tools/cts/imx8mp-glmark2-note-fill.py tools/cts/imx8mp-glmark2-verdicts.py
# gate-reads: tools/cts/testdata/imx8mp-glmark2-verdicts/skeleton.md
# Self-test of imx8mp-glmark2-note-fill.py on a copy of the by-eye note.
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$(dirname "$HERE")")"
FILL="$HERE/imx8mp-glmark2-note-fill.py"
NOTE="$HERE/testdata/imx8mp-glmark2-verdicts/skeleton.md"  # fixture, not the live docs/notes note
T="$(mktemp -d "${TMPDIR:-$ROOT}/notefill.XXXXXX")" || exit 2
trap 'rm -rf "$T"' EXIT
fail=0
ok() { echo "  ok    $1"; }
bad() { echo "  FAIL  $1"; fail=1; }

C=0123456789abcdef0123456789abcdef01234567
R=records/imx8mp/20261124-1200-dumps-a-01234567/
# a skeleton copy: every row reset, so the test also works on a finished note
python3 - "$NOTE" "$T/orig.md" <<'PY'
import re, sys
s = open(sys.argv[1]).read()
s = re.sub(r"^(\| \[[a-z0-9]+\] [^|]*)\|.*$",
           r"\1| - | - | - | not yet looked at |", s, flags=re.M)
open(sys.argv[2], "w").write(s)
PY
cp "$T/orig.md" "$T/n.md"
fill() { python3 "$FILL" --note "$T/n.md" --commit "$C" --record "$R" "$@"; }

# one fill of each kind: the diff is one line per fill
check_one() { # label scene route verdict
  cp "$T/n.md" "$T/before.md"
  if ! fill --scene "$2" --route "$3" --verdict "$4" >/dev/null; then
    bad "$1: refused"; return
  fi
  n=$(diff "$T/before.md" "$T/n.md" | grep -c '^>')
  m=$(diff "$T/before.md" "$T/n.md" | grep -c '^<')
  if [ "$n" = 1 ] && [ "$m" = 1 ]; then ok "$1: one line changed"
  else bad "$1: diff $m/$n lines"; fi
}
check_one "label dump right" gm01 dump right
check_one "cell both right" "[build] use-vbo=true" both right
check_one "photograph" gm03 photograph "seen without a value"
check_one "photograph+probes right" gm04 photograph+probes right
check_one "photograph+probes wrong" gm06 photograph+probes wrong
check_one "wrong" gm13 dump wrong
check_one "effect2d cell" "[effect2d] kernel=0,1,0;1,-4,1;0,1,0;" dump right
if grep -q "^| \[build\] use-vbo=false | 01234567 | $R | dump | right |$" "$T/n.md"; then
  ok "row text"; else bad "row text"; fi

# an X2 record (KVM screenshots, board=x2): the route is photograph+probes
X2R=records/imx8mp/20261128-1200-x2-eye-a1b2c3d4/
cp "$T/n.md" "$T/before.md"
cp "$T/orig.md" "$T/n.md"
if python3 "$FILL" --note "$T/n.md" --scene gm07 --commit "$C" --record "$X2R" \
    --route photograph+probes --verdict right >/dev/null 2>&1 \
  && python3 "$FILL" --note "$T/n.md" --scene "[texture] texture-filter=mipmap" \
    --commit "$C" --record "$X2R" --route dump --verdict right >/dev/null 2>&1 \
  && grep -q "| 01234567 | $X2R | photograph+probes | right |$" "$T/n.md" \
  && grep -q "^| \[texture\] texture-filter=mipmap | 01234567 | $X2R | dump | right |$" "$T/n.md" \
  && python3 "$HERE/imx8mp-glmark2-verdicts.py" "$T/n.md" | grep -qx 'ok: 33 rows, 2 filled'
then ok "X2 KVM record: photograph+probes and mipmap dump rows accepted"
else bad "X2 KVM record rows"; fi
cp "$T/before.md" "$T/n.md"

# the record's sha8 is the image's, not the commit's (as on the Pi 4 note)
cp "$T/n.md" "$T/before.md"
if python3 "$FILL" --note "$T/n.md" --scene gm05 --commit d4f95c29 \
    --record records/imx8mp/20261125-1200-gm05-texture-0a1b2c3d/ \
    --route dump --verdict right >/dev/null 2>&1 \
  && grep -q "| d4f95c29 | records/imx8mp/20261125-1200-gm05-texture-0a1b2c3d/ |" "$T/n.md"
then ok "sha8 differs from commit: accepted"; else bad "sha8 differs from commit: refused"; fi
cp "$T/before.md" "$T/n.md"

# refusals: each must exit nonzero with a message, and leave the file alone
cp "$T/n.md" "$T/before.md"
G=(--scene gm02 --commit "$C" --record "$R" --route dump --verdict right)
refuse() { # label option value   (G with that option replaced)
  local l="$1" o=("${G[@]}") i
  for ((i = 0; i < ${#o[@]}; i++)); do
    if [ "${o[i]}" = "$2" ]; then o[i+1]="$3"; fi
  done
  if python3 "$FILL" --note "$T/n.md" "${o[@]}" >/dev/null 2>"$T/err"; then
    bad "refusal $l: accepted"
  elif [ -s "$T/err" ]; then ok "refusal $l"
  else bad "refusal $l: no message"; fi
}
refuse "unknown scene" --scene "[nope] x=1"
refuse "unknown label" --scene gm99
refuse "commit non-hex" --commit 0123zz789abc
refuse "commit too short" --commit 012345
refuse "commit too long" --commit "${C}0"
refuse "record bad name" --record records/imx8mp/2026-1200-x-01234567/
refuse "record bad dir" --record records/pi4/20261124-1200-x-01234567/
refuse "record short sha" --record records/imx8mp/20261124-1200-x-0123456/
refuse "record sha8 upper case" --record records/imx8mp/20261124-1200-x-DEADBEEF/
refuse "record sha8 not hex" --record records/imx8mp/20261124-1200-x-deadbeeg/
refuse "bad route" --route camera
refuse "bad verdict" --verdict fine
PICLINE='mean |diff| 1.20 0.80 0.90; 3.1% of pixels differ by more than 8'
refuse "picdiff line in verdict" --verdict "right: $PICLINE"
refuse "picdiff line in record" --record "records/imx8mp/20261124-1200-a|diff|-01234567/"
refuse "picdiff line in route" --route "$PICLINE"
refuse "verdict todo" --verdict "not yet looked at"
refuse "dump with seen" --verdict "seen without a value"
refuse "photograph with right" --route photograph
if python3 "$FILL" --note "$T/n.md" --scene gm02 --commit "$C" --record "$R" \
    --route photograph+probes --verdict "seen without a value" >/dev/null 2>"$T/err"
then bad "refusal photograph+probes with seen: accepted"
elif [ -s "$T/err" ]; then ok "refusal photograph+probes with seen"
else bad "refusal photograph+probes with seen: no message"; fi
# --check-main --main REF: a local sha, no origin/main needed
HEADSHA=$(git -C "$ROOT" rev-parse HEAD)
if python3 "$FILL" --note "$T/n.md" --scene gm02 --commit "$HEADSHA" --record "$R" \
    --route dump --verdict right --check-main --main "$HEADSHA" >/dev/null 2>&1
then ok "check-main --main <sha> passes"; else bad "check-main --main <sha>"; fi
cp "$T/before.md" "$T/n.md"
# a commit that is not an ancestor of REF
if python3 "$FILL" --note "$T/n.md" --scene gm02 --commit "$HEADSHA" --record "$R" \
    --route dump --verdict right --check-main --main "$(git -C "$ROOT" rev-parse HEAD~1)" >/dev/null 2>&1
then bad "refusal check-main: accepted"; else ok "refusal check-main (non-ancestor)"; fi
if cmp -s "$T/n.md" "$T/before.md"; then ok "refusals left the file alone"
else bad "refusals changed the file"; fi

# all 33 rows, then the completeness check
cp "$T/orig.md" "$T/n.md"
n=0
while read -r label _; do
  n=$((n + 1))
  fill --scene "$label" --route dump --verdict right >/dev/null || bad "fill $label"
done < <(bash "$HERE/imx8mp-glmark2-dumps.sh" scenes)
if [ "$n" = 33 ]; then ok "33 scenes listed"; else bad "$n scenes listed"; fi
d=$(diff "$T/orig.md" "$T/n.md" | grep -c '^>')
if [ "$d" = 33 ]; then ok "33 lines changed"; else bad "$d lines changed"; fi
# note-fill writes table rows only; --complete also wants the 'What was
# looked at' bullets and no placeholder text, so the rows are checked without it
if python3 "$HERE/imx8mp-glmark2-verdicts.py" "$T/n.md" | grep -qx 'ok: 33 rows, 33 filled'; then
  ok "verdicts.py: 33 rows, 33 filled on the filled copy"
else bad "verdicts.py on the filled copy"; fi

if [ "$fail" = 0 ]; then echo "== note-fill self-test: all passed"
else echo "== note-fill self-test: FAILED"; fi
exit "$fail"
