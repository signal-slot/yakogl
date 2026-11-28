#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/pi4-tally-selftest.sh
#
# Host-only check that tools/board.sh pi4 tally of a whole dEQP-GLES2 tree
# record (one image per row, tools/cts/pi4-full-tree.txt) ends with stage 1's
# fields from tools/cts/es2-tree-gate.py and exits with the gate's status:
#   1. bash -n tools/board.sh;
#   2. sample records built under $TMPDIR (a run directory per image: meta.txt,
#      console.txt): a clean one (exit 0), one with a Fail, one with a case
#      missing, one with an extra NotSupported (each exit 1, the count or the
#      name shown);
#   3. a record built from the real tools/cts/gles2-mustpass.txt and
#      es2-accepted.txt, read with the defaults: Fail 0, NoResult 0,
#      crashes 0, NotSupported 34, exit 0;
#   4. x2 and imx8mp are untouched: an imx8mp-form record prints no stage-1 block.
# Needs cargo (yakogl-tools, as tools/board_selftest.sh builds it).
set -u
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
B=$REPO/tools/board.sh
D=$(mktemp -d "${TMPDIR:-.}/pi4-tally-selftest.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
pass=0
fail=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
want() { if eval "$2"; then ok "$1"; else bad "$1"; printf '%s\n' "$3" | tail -30 | sed 's/^/        /'; fi; }

unset BOARD_HOST BOARD_UART BOARD_BOOT SEL TREE_IMAGE TREE_IMAGE_DIR TREE_TAG TREE_ROWS TREE_PREV \
    BOARD_MUSTPASS BOARD_ACCEPTED RUN_BOUND RETURN_BOUND
(cd "$REPO" && cargo build -q -p yakogl-tools) || { echo "pi4-tally-selftest: cannot build yakogl-tools"; exit 2; }
td=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
export YAKOGL_TOOLS=$td/debug/yakogl-tools
[ -x "$YAKOGL_TOOLS" ] || { echo "pi4-tally-selftest: no $YAKOGL_TOOLS"; exit 2; }

echo "== 1. bash -n tools/board.sh"
if o=$(bash -n "$B" 2>&1); then ok "bash -n tools/board.sh"; else bad "bash -n tools/board.sh"; echo "$o"; fi

echo "== 2. sample records"
P=dEQP-GLES2.functional
printf '%s\n' "$P.clip_control.errors  # not claimed" "$P.multisample.depth  # no multisample surface" > "$D/accepted.txt"
printf '%s\n' "$P.a.one" "$P.a.two" "$P.b.one" "$P.b.two" "$P.clip_control.errors" "$P.multisample.depth" > "$D/mustpass.txt"
NS1="NotSupported $P.clip_control.errors"
NS2="NotSupported $P.multisample.depth"

# prow REC NAME BOARD STATUS_AND_CASE...: one finished Pi 4 image run (run directory with
# meta.txt, INDEX.txt and the console's "deqp: <Status> <case>" lines)
prow() {
    local rec=$1 name=$2 brd=$3 d n=0 np=0 nf=0 nn=0 s c line
    shift 3
    d=$rec/20261128-1200-$name-abcd1234
    mkdir -p "$d"
    printf '%s\n' "board=$brd" boot=tryboot "name=$name" probe=0 back=1 lost=0 up=40 t_reboot=100 t_back=200 > "$d/meta.txt"
    {
        echo "12:00:00 deqp: case filter '$P.*'"
        for line in "$@"; do
            s=${line%% *}
            c=${line#* }
            echo "12:00:01 deqp: $s $c"
            n=$((n + 1))
            case "$s" in Pass) np=$((np + 1)) ;; Fail) nf=$((nf + 1)) ;; NotSupported) nn=$((nn + 1)) ;; esac
        done
        echo "12:00:09 deqp: done: $np passed, $nf failed, $nn not supported, 0 warnings, complete=1"
        echo "12:00:09 deqp: summary: $n cases begun, $n with a result, 0 without"
    } > "$d/console.txt"
    : > "$d/INDEX.txt"
}
# prec REC BOARD LINES...: image A passes, image B holds LINES (tree.txt: name, image, '-', filter)
prec() {
    local rec=$1 brd=$2
    shift 2
    mkdir -p "$rec"
    printf 'A\t%s/A/zephyr/zephyr.bin\t-\t%s.a.*\nB\t%s/B/zephyr/zephyr.bin\t-\t%s.b.*,%s.clip_control.*,%s.multisample.*\n' \
        "$D" "$P" "$D" "$P" "$P" "$P" > "$rec/tree.txt"
    prow "$rec" A "$brd" "Pass $P.a.one" "Pass $P.a.two"
    prow "$rec" B "$brd" "$@"
}
# tally BOARD REC: board.sh's tally with the fixture lists; sets out and rc
tally() { out=$(BOARD_ACCEPTED=$D/accepted.txt BOARD_MUSTPASS=$D/mustpass.txt "$B" "$1" tally "$2" 2>&1); rc=$?; }

prec "$D/clean" pi4 "Pass $P.b.one" "Pass $P.b.two" "$NS1" "$NS2"
tally pi4 "$D/clean"
want "clean: exit 0, Fail 0, NoResult 0, crashes 0, NotSupported 2, all accepted, stage1: PASS" \
    '[ "$rc" = 0 ] && grep -qx "Fail 0" <<<"$out" && grep -qx "NoResult 0" <<<"$out" && grep -qx "crashes 0" <<<"$out" &&
     grep -qx "NotSupported 2" <<<"$out" && grep -qx "NotSupported names: all in es2-accepted.txt" <<<"$out" &&
     grep -qx "stage1: PASS" <<<"$out"' "$out"

prec "$D/fail" pi4 "Pass $P.b.one" "Fail $P.b.two" "$NS1" "$NS2"
tally pi4 "$D/fail"
want "a Fail: exit 1, Fail 1 with its name, stage1: FAIL" \
    '[ "$rc" = 1 ] && grep -qx "Fail 1" <<<"$out" && grep -qx "  Fail: $P.b.two" <<<"$out" && grep -q "^stage1: FAIL (" <<<"$out"' "$out"

prec "$D/missing" pi4 "Pass $P.b.one" "$NS1" "$NS2"
tally pi4 "$D/missing"
want "a missing case: exit 1, NoResult 1, stage1: FAIL" \
    '[ "$rc" = 1 ] && grep -qx "NoResult 1" <<<"$out" && grep -q "^stage1: FAIL (.*NoResult 1" <<<"$out"' "$out"

prec "$D/extra" pi4 "Pass $P.b.one" "NotSupported $P.b.two" "$NS1" "$NS2"
tally pi4 "$D/extra"
want "an extra NotSupported: exit 1, NotSupported 3, the name shown, stage1: FAIL" \
    '[ "$rc" = 1 ] && grep -qx "NotSupported 3" <<<"$out" &&
     grep -qx "NotSupported names: not in es2-accepted.txt: $P.b.two" <<<"$out" && grep -q "^stage1: FAIL (" <<<"$out"' "$out"

echo "== 3. the real lists, the defaults"
R=$D/real
mkdir -p "$R"
printf 'A\t%s/A/zephyr/zephyr.bin\t-\tdEQP-GLES2.*\n' "$D" > "$R/tree.txt"
mapfile -t lines < <(python3 -I - "$REPO/tools/cts/gles2-mustpass.txt" "$REPO/tools/cts/es2-accepted.txt" <<'PYEOF'
import fnmatch, sys
def names(p):
    return [l.split("#", 1)[0].strip() for l in open(p, encoding="utf-8") if l.split("#", 1)[0].strip()]
acc = names(sys.argv[2])
for c in names(sys.argv[1]):
    print(("NotSupported " if any(fnmatch.fnmatchcase(c, p) for p in acc) else "Pass ") + c)
PYEOF
)
prow "$R" A pi4 "${lines[@]}"
out=$("$B" pi4 tally "$R" 2>&1)
rc=$?
want "real lists (${#lines[@]} cases): exit 0, Fail 0, NoResult 0, crashes 0, NotSupported 34, stage1: PASS" \
    '[ "$rc" = 0 ] && grep -qx "Fail 0" <<<"$out" && grep -qx "NoResult 0" <<<"$out" && grep -qx "crashes 0" <<<"$out" &&
     grep -qx "NotSupported 34" <<<"$out" && grep -qx "NotSupported names: all in es2-accepted.txt" <<<"$out" &&
     grep -qx "stage1: PASS" <<<"$out"' "$out"

echo "== 4. other boards unchanged"
sed -i 's/^board=pi4$/board=am62p/' "$D"/clean/*/meta.txt
tally am62p "$D/clean"
want "am62p: no stage-1 block, exit 0" '[ "$rc" = 0 ] && ! grep -q "^== stage 1\|^stage1:" <<<"$out"' "$out"

echo "pi4-tally-selftest: $pass ok, $fail failed"
[ "$fail" = 0 ]
