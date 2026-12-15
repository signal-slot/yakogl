#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/pi4-session-tally-selftest.sh
#
# Hermetic check of tools/cts/pi4-session-tally.sh on a scratch copy of the
# testdata consoles: a tally per console, no absolute path in it, an unknown
# label refused with nothing written, no other file changed.
# gate-row: row: tools   pi4-session-tally-selftest.sh (a Pi 4 session directory tallied, aborts named, unknown labels refused)
# gate-row: run: selftest_row tools/cts/pi4-session-tally-selftest.sh
# gate-row: reads: tools/cts/deqp-uart-tally.py tools/cts/gles3-mustpass.txt
# gate-row:   tools/cts/pi4-gles3-tree.txt tools/cts/pi4-session-tally.sh
# gate-row:   tools/cts/testdata/gles3-notpass-pi4/** tools/cts/testdata/pi4-session-tally-rounds/**
set -u
unset BOARD BOARD_UART DEQP_MODULE DEQP_STAGE1 DEQP_STAGE1_GLES3 DEQP_WORK \
    IMX8MP_OUT MESA_V3D_TREE PI4_TREE PI4_MUSTPASS ZEPHYR_WS LANGUAGE LC_ALL
export LANG=C
HERE=$(cd "$(dirname "$0")" && pwd)
SRC=$HERE/testdata/gles3-notpass-pi4/s1-lo
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

T=$(mktemp -d "${TMPDIR:-/tmp}/pi4-session-tally-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
S=$T/session
mkdir "$S"
cp "$SRC/A1.console.txt" "$SRC/README.md" "$S/"
# B1: a finished image of two real mustpass cases, one failing
CASE=dEQP-GLES3.functional.fragment_ops.scissor.clear_int_buffer
{
    echo "deqp: Pass ${CASE}.a"
    echo "deqp: Fail ${CASE}.b"
    echo "deqp: done: 1 passed, 1 failed, 0 not supported, 0 warnings, complete=1"
    echo "deqp: summary: 2 cases begun, 2 with a result, 0 without"
} > "$S/B1.console.txt"
# C1: an image that did not finish, cut off before the summary
head -n 3 "$SRC/A1.console.txt" > "$S/C1.console.txt"

out=$(bash "$HERE/pi4-session-tally.sh" "$S" 2>&1); rc=$?
[ $rc -eq 0 ] && ok "session tallied" || bad "rc=$rc: $out"
for l in A1 B1 C1; do
    [ -s "$S/$l.tally.txt" ] && ok "$l.tally.txt written" || bad "$l.tally.txt missing"
done
case "$out" in *"B1: "[0-9]*" pass, "[0-9]*" fail, "[0-9]*" notsupported, "[0-9]*" other"*) ok "summary line of B1" ;; *) bad "B1 summary: $out" ;; esac
case "$out" in *"C1: aborted"*) ok "C1 reported aborted" ;; *) bad "C1 not aborted: $out" ;; esac
if grep -Eq '(^|[ :=(])/(home|tmp|Users|var|root)/' "$S"/*.tally.txt; then
    bad "an absolute path in a tally"
else ok "no absolute path in the tallies"; fi
grep -q 'A1.console.txt' "$S/A1.tally.txt" && ok "tally names the relative console" || bad "relative console name missing"
[ "$(ls "$S" | wc -l)" -eq 7 ] && ok "only the three tallies were added" || bad "files: $(ls "$S")"
cmp -s "$SRC/A1.console.txt" "$S/A1.console.txt" && ok "console unchanged" || bad "console changed"

# an unknown label is refused, naming it, and writes nothing
U=$T/unknown
mkdir "$U"
cp "$SRC/A1.console.txt" "$U/ZZ99.console.txt"
cp "$SRC/A1.console.txt" "$U/A1.console.txt"
out=$(bash "$HERE/pi4-session-tally.sh" "$U" 2>&1); rc=$?
[ $rc -ne 0 ] && ok "unknown label refused" || bad "unknown label accepted"
case "$out" in *ZZ99*) ok "message names ZZ99" ;; *) bad "no label in: $out" ;; esac
[ ! -e "$U/A1.tally.txt" ] && [ ! -e "$U/ZZ99.tally.txt" ] && ok "nothing written on refusal" || bad "tally written on refusal"

# ---- reTerminal (CM4) session dirs: month-only and day dates name the board;
# a Pi 4 dir does not, and no host, address or UART path reaches the tally
for nm in 2026-12-reterminal-pi4-gles3-81a89030-rows00-15 2026-12-03-reterminal-pi4-gles3-81a89030-rows00-15; do
    R=$T/$nm
    mkdir "$R"
    cp "$SRC/A1.console.txt" "$R/"
    cp "$S/B1.console.txt" "$R/"
    out=$(bash "$HERE/pi4-session-tally.sh" "$R" 2>&1); rc=$?
    [ $rc -eq 0 ] && ok "$nm tallied" || bad "$nm rc=$rc: $out"
    case "$out" in *"measured on the reTerminal (CM4)"*) ok "$nm: output names the reTerminal (CM4)" ;; *) bad "$nm: no board in: $out" ;; esac
    grep -q 'measured on the reTerminal (CM4)' "$R/B1.tally.txt" && ok "$nm: tally header names the board" || bad "$nm: tally lacks the board"
    if grep -Eqi '/dev/|tty|[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|@' "$R/B1.tally.txt" "$R/A1.tally.txt" 2>/dev/null; then
        bad "$nm: a host, address or UART path in a tally"
    else ok "$nm: no host, address or UART path"; fi
done
grep -q 'measured on the reTerminal' "$S/B1.tally.txt" && bad "Pi 4 dir names the reTerminal" || ok "Pi 4 dir output unchanged (no board named)"

# ---- a session built from several split rounds (testdata/pi4-session-tally-rounds)
# mustpass: shaders.g.c1-c4, texture.t.c1-c2. Round 1: S01 (all of shaders.g)
# passes c1, c2 is refused and dEQP stops. Round 2: S01a is c2 alone (refused,
# the run aborts after its one ResourceError), S01b is c3,c4 and stops at c3.
# Round 3: S01b1 is c3 alone (refused), S01b2 is c4. T01 is the texture group.
RD=$HERE/testdata/pi4-session-tally-rounds
export PI4_TREE=$RD/tree.txt PI4_MUSTPASS=$RD/mustpass.txt
G=dEQP-GLES3.functional.shaders.g
X=dEQP-GLES3.functional.texture.t
# console LABEL FILTER [STATUS CASE]...: complete=0 when the last case is a ResourceError
console() {
    local label=$1 filt=$2 n=0 last=Pass st c
    shift 2
    {
        echo "12:00:00 boot"
        echo "deqp: case filter '$filt'"
        while [ $# -gt 0 ]; do
            st=$1; c=$2; shift 2; n=$((n + 1)); last=$st
            echo "deqp: $st $c"
        done
        if [ "$last" = ResourceError ]; then
            echo "deqp: done: 0 passed, $n failed, 0 not supported, 0 warnings, complete=0"
        else
            echo "deqp: done: $n passed, 0 failed, 0 not supported, 0 warnings, complete=1"
        fi
        echo "deqp: summary: $n cases begun, $n with a result, 0 without"
    } > "$S2/$label.console.txt"
}
table() { python3 "$HERE/deqp-uart-tally.py" --table --mustpass "$RD/mustpass.txt" "$S2"/*.console.txt; }
# the none column of the TOTAL row, as `awk '/^TOTAL/{print $NF}'` reads it
none_of() { table | awk '/^TOTAL/{print $NF}'; }
S2=$T/rounds
mkdir "$S2"
# case 1: a one-case image that aborts after its single ResourceError has a result
console S01a "$G.c2" ResourceError $G.c2
out=$(bash "$HERE/pi4-session-tally.sh" "$S2" 2>&1)
case "$out" in *"S01a: aborted"*) ok "one-case image: tally.sh reports it aborted" ;; *) bad "S01a: $out" ;; esac
# (the scope of the table is the case filter, so a lone one-case image is a whole session of one case)
[ "$(none_of)" = 0 ] && ok "one-case ResourceError image alone: none is 0" || bad "one-case image: none=$(none_of)"
grep -q "^ResourceError $G.c2" "$S2/S01a.tally.txt" && ok "its ResourceError is listed in the tally" || bad "S01a tally lacks the ResourceError"
# case 2: the aborted image and all its later split images
console S01 "$G.*" Pass $G.c1 ResourceError $G.c2
[ "$(none_of)" = 2 ] && ok "S01 aborted, S01a ran: none is 2 (c3, c4 never begun)" || bad "S01+S01a: none=$(none_of)"
console S01b "$G.c3,$G.c4" ResourceError $G.c3
console S01b1 "$G.c3" ResourceError $G.c3
[ "$(none_of)" = 1 ] && ok "S01b1 ran, S01b2 not yet: none is 1 (c4)" || bad "S01b1 without S01b2: none=$(none_of)"
console S01b2 "$G.c4" Pass $G.c4
console T01 "$X.*" Pass $X.c1 Pass $X.c2
[ "$(none_of)" = 0 ] && ok "every image of the rounds ran: none is 0" || bad "all rounds: none=$(none_of)"
out=$(bash "$HERE/pi4-session-tally.sh" "$S2" 2>&1); rc=$?
[ $rc -eq 0 ] && ok "tally.sh tallies the round session" || bad "round session rc=$rc: $out"
for l in S01 S01a S01b S01b1; do
    case "$out" in *"$l: aborted"*) ok "$l reported aborted" ;; *) bad "$l not aborted: $out" ;; esac
done
case "$out" in *"S01b2: 1 pass, 0 fail"*) ok "S01b2 complete" ;; *) bad "S01b2: $out" ;; esac
# case 3: a missing image leaves none > 0
mv "$S2/S01b2.console.txt" "$T/S01b2.hold"
[ "$(none_of)" = 1 ] && ok "S01b2 missing: none is 1" || bad "missing image: none=$(none_of)"
# case 4: the TOTAL row is read by awk '/^TOTAL/{print $NF}': the last column is none
tot=$(table | grep '^TOTAL')
[ "$(printf '%s\n' "$tot" | awk '{print $7}')" = 1 ] && ok "TOTAL row: 7th and last field is none" || bad "TOTAL row: $tot"
table | grep -q '^group .* none$' && ok "table header ends in none" || bad "header does not end in none"
mv "$T/S01b2.hold" "$S2/S01b2.console.txt"
[ "$(none_of)" = 0 ] && ok "S01b2 back: TOTAL none is 0" || bad "restored: none=$(none_of)"
unset PI4_TREE PI4_MUSTPASS

# ---- a cut-shaped session: image K1 began with k.c1-c4 (the old block), the
# tree then cut it after its abort trigger (K1 holds c1,c2 now) and moved
# c3,c4 to the new label K2. Each tally keeps its own console and scope, and a
# label the tree no longer has is an error, not a skipped file.
CD=$T/cut-data
mkdir "$CD"
K=dEQP-GLES3.functional.shaders.k
printf '%s\n' "$K.c1" "$K.c2" "$K.c3" "$K.c4" > "$CD/mustpass.txt"
printf '%s\n' "# synthetic cut tree: only the '# image <LABEL>:' lines are read" \
    "# image K1: 2 (cut after the abort at c2)" \
    "# image K2: 2 (the moved cases)" > "$CD/tree.txt"
export PI4_TREE=$CD/tree.txt PI4_MUSTPASS=$CD/mustpass.txt
CS=$T/cut
mkdir "$CS"
printf '%s\n' "deqp: case filter '$K.*'" "deqp: Pass $K.c1" "deqp: ResourceError $K.c2" \
    "deqp: done: 1 passed, 1 failed, 0 not supported, 0 warnings, complete=0" \
    "deqp: summary: 2 cases begun, 2 with a result, 0 without" > "$CS/K1.console.txt"
printf '%s\n' "deqp: case filter '$K.c3,$K.c4'" "deqp: Pass $K.c3" "deqp: Pass $K.c4" \
    "deqp: done: 2 passed, 0 failed, 0 not supported, 0 warnings, complete=1" \
    "deqp: summary: 2 cases begun, 2 with a result, 0 without" > "$CS/K2.console.txt"
out=$(bash "$HERE/pi4-session-tally.sh" "$CS" 2>&1); rc=$?
[ $rc -eq 0 ] && ok "cut session tallied" || bad "cut session rc=$rc: $out"
case "$out" in *"K1: aborted"*) ok "K1 (cut image) reported aborted" ;; *) bad "K1: $out" ;; esac
case "$out" in *"K2: 2 pass, 0 fail"*) ok "K2 (moved cases) complete" ;; *) bad "K2: $out" ;; esac
grep -q "^ResourceError $K.c2" "$CS/K1.tally.txt" && ! grep -q "$K.c3" "$CS/K1.tally.txt" \
    && ok "K1 tally holds its own cases only" || bad "K1 tally scope"
grep -q 'mustpass cases with a result: 2 (of 2 seen)' "$CS/K2.tally.txt" && ! grep -q "$K.c1" "$CS/K2.tally.txt" \
    && ok "K2 tally holds the two moved cases only" || bad "K2 tally scope"
grep -q 'K1.console.txt' "$CS/K1.tally.txt" && grep -q 'K2.console.txt' "$CS/K2.tally.txt" \
    && ok "each tally names its relative console" || bad "console names in the cut tallies"
leak=0
for p in "$HOME" "$PWD" "$T" "${TMPDIR:-}" "$HERE"; do
    [ -n "$p" ] && [ "$p" != / ] || continue
    if grep -qF -- "$p" "$CS"/*.tally.txt; then leak=1; echo "    leaked: $p"; fi
done
[ $leak -eq 0 ] && ok "no HOME, workspace, TMPDIR or script path in any cut tally" || bad "a worker path in a cut tally"
# a label the cut removed from the tree: refused, nothing written
rm -f "$CS"/*.tally.txt
cp "$CS/K2.console.txt" "$CS/K3.console.txt"
out=$(bash "$HERE/pi4-session-tally.sh" "$CS" 2>&1); rc=$?
[ $rc -ne 0 ] && ok "label missing from the tree is an error" || bad "missing label accepted"
case "$out" in *K3*) ok "message names K3" ;; *) bad "no K3 in: $out" ;; esac
[ -z "$(ls "$CS"/*.tally.txt 2>/dev/null)" ] && ok "nothing written for the missing label" || bad "tally written despite the missing label"
unset PI4_TREE PI4_MUSTPASS

if [ $fail -eq 0 ]; then
    echo "pi4-session-tally-selftest: all checks passed"
else
    echo "pi4-session-tally-selftest: $fail failed"
    exit 1
fi
