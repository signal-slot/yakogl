#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   bash tools/cts/pi4-slice-selftest.sh
#
# gate-row: row: tools   pi4-slice-selftest.sh (a reTerminal session or gl_test record as a slice)
# gate-row: run: no_board_env bash tools/cts/pi4-slice-selftest.sh
# gate-row: reads: README.md tools/cts/check-redaction.py tools/cts/deqp-uart-tally.py
# gate-row:   tools/cts/pi4-full-tree.txt tools/cts/pi4-gles3-tree.txt tools/cts/pi4-slice.py
# gate-row:   tools/cts/slices.py tools/cts/testdata/pi4-slice/** tools/redact-diff-scan.py
#
# Host-only check of tools/cts/pi4-slice.py on the synthetic reTerminal (CM4)
# runs of tools/cts/testdata/pi4-slice/ (no board data: a two-image GLES3
# session, a two-image GLES2 session, one gl_test record, one glmark2 GM record). Each makes a slice
# under $TMPDIR that `slices.py check` and `check-redaction.py --files`
# accept, with board=reterminal and the README's title naming the reTerminal
# (CM4). Then the refusals, each of which must leave no slice behind: a README
# without a commit line, a README commit whose sha8 is not the directory's, a
# console of another build or of none, a session of another set or of the
# Pi 4, a gl_test record without --commit or of another board, a private
# detail in a console, and a slice directory that exists. Exit 0 when every
# check holds; nothing here counts the cases.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
PY=$HERE/pi4-slice.py
FX=$HERE/testdata/pi4-slice
SHA=0123456789abcdef0123456789abcdef01234567
G3=2026-12-08-reterminal-pi4-gles3-01234567-rows01-02
G2=2026-12-08-reterminal-pi4-gles2-01234567-rows01-02
REC=records/20261208-1010-GT-89abcdef
GM=records/20261208-1020-GM-89abcdef
T=$(mktemp -d "${TMPDIR:-.}/pi4-slice.XXXXXX") || exit 2
if [ -n "${SELFTEST_KEEP:-}" ]; then echo "fixture: $T" >&2; else trap 'rm -rf "$T"' EXIT; fi
fails=0
ok() { echo "  ok    $1"; }
bad() { echo "  FAIL  $1"; fails=$((fails + 1)); }

# good: SET SLICE-NAME ARGS...: a slice is made, checked and names the reTerminal
good() {
    local set=$1 name=$2 out=$T/log-$1 d
    shift 2
    mkdir -p "$out"
    if ! python3 -I "$PY" --set "$set" --out "$out" "$@" >"$T/o" 2>&1; then
        bad "$set: the fixture makes a slice ($(cat "$T/o"))"
        return
    fi
    d=$out/$name
    [ -d "$d" ] && ok "$set: slice $name" || { bad "$set: no $name ($(cat "$T/o"))"; return; }
    python3 -I "$HERE/slices.py" check "$d" >"$T/c" 2>&1 \
        && ok "$set: slices.py check accepts it" || bad "$set: slices.py check: $(cat "$T/c")"
    python3 -I "$HERE/check-redaction.py" --files "$d"/* >"$T/c" 2>&1 \
        && ok "$set: check-redaction.py --files is clean" || bad "$set: check-redaction: $(cat "$T/c")"
    grep -qx 'board=reterminal' "$d/slice.txt" && grep -qx "set=$set" "$d/slice.txt" \
        && grep -qx "commit=$SHA" "$d/slice.txt" && grep -qx 'result=cases' "$d/slice.txt" \
        && ok "$set: slice.txt keys" || bad "$set: slice.txt keys"
    sed -n 3p "$d/README.md" | grep -q '^# .*measured on the reTerminal (CM4)' \
        && ok "$set: README title names the reTerminal (CM4)" || bad "$set: README title"
    grep -qx "commit: $SHA" "$d/README.md" && ok "$set: README commit line" || bad "$set: README commit line"
    local f bad_hdr=
    for f in "$d"/*.txt; do
        [ "$(sed -n 1p "$f")" = '# SPDX-License-Identifier: Apache-2.0' ] && sed -n 3p "$f" | grep -q '^# ' \
            || bad_hdr="$bad_hdr ${f##*/}"
    done
    [ -z "$bad_hdr" ] && ok "$set: every .txt starts with the SPDX lines and a title" || bad "$set: header of$bad_hdr"
}

good gles3 2026-12-08-reterminal-gles3-01234567-rows01-02 "$FX/$G3"
grep -q $'^dEQP-GLES3.functional.fixture.a.fail\tFail\t-\tImage comparison failed$' \
    "$T/log-gles3/2026-12-08-reterminal-gles3-01234567-rows01-02/cases.tsv" \
    && ok "gles3: a case's status and message" || bad "gles3: cases.tsv content"
[ -f "$T/log-gles3/2026-12-08-reterminal-gles3-01234567-rows01-02/A1.tally.txt" ] \
    && ok "gles3: the tally is kept" || bad "gles3: no tally"
# B1.console.txt of the fixture has its header already: it is not added twice
[ "$(grep -c '^# SPDX-License-Identifier' "$T/log-gles3/2026-12-08-reterminal-gles3-01234567-rows01-02/B1.console.txt")" = 1 ] \
    && ok "gles3: a header that is there is not added twice" || bad "gles3: header added twice"
good gles2 2026-12-08-reterminal-gles2-01234567-rows01-02 "$FX/$G2"
grep -q '^scope=rows01-02: images AL D of tools/cts/pi4-full-tree.txt$' \
    "$T/log-gles2/2026-12-08-reterminal-gles2-01234567-rows01-02/slice.txt" \
    && ok "gles2: scope names the rows and images" || bad "gles2: scope"
good gltest 2026-12-08-reterminal-gltest-01234567 --commit "$SHA" "$FX/$REC"
D=$T/log-gltest/2026-12-08-reterminal-gltest-01234567
grep -q $'^gl_test.206.fixtureskip\tNotSupported\t' "$D/cases.tsv" \
    && ok "gltest: a SKIP is NotSupported" || bad "gltest: cases.tsv content"
grep -qF 'verdict=done' "$D/README.md" && ok "gltest: README has the verdict line" || bad "gltest: verdict line"

# refused: CASE EXPECT-TEXT ARGS...: exit 2 (or 1), the text, no slice left
refused() {
    local what=$1 text=$2 out=$T/refused
    shift 2
    rm -rf "$out"
    mkdir -p "$out"
    python3 -I "$PY" --out "$out" "$@" >"$T/o" 2>&1
    local rc=$?
    if [ "$rc" = 0 ]; then
        bad "$what: refused (it made $(cat "$T/o"))"
    elif ! grep -qF -- "$text" "$T/o"; then
        bad "$what: refusal names '$text' ($(cat "$T/o"))"
    elif [ -n "$(ls -A "$out")" ]; then
        bad "$what: the refusal left $(ls "$out")"
    else
        ok "$what: refused, nothing written"
    fi
}

# glmark2: the GM row's record of a common run (value=ms, the score a case)
good glmark2 2026-12-08-reterminal-glmark2-01234567 --commit "$SHA" "$FX/$GM"
D=$T/log-glmark2/2026-12-08-reterminal-glmark2-01234567
grep -qx 'value=ms' "$D/slice.txt" && grep -q '^glmark2 \[jellyfish\] <default>	Pass	50' "$D/cases.tsv" \
    && ok "glmark2: value=ms and a scene line" || bad "glmark2: slice.txt value / cases.tsv"
refused "glmark2 without --commit" "needs --commit" --set glmark2 "$FX/$GM"
refused "glmark2 of two records" "takes one GM run record" --set glmark2 --commit "$SHA" "$FX/$GM" "$FX/$GM"

# a copy of the GLES3 session to break, under the name NAME
copy() { rm -rf "$T/src"; mkdir -p "$T/src"; cp -r "$FX/$G3" "$T/src/${1:-$G3}"; S=$T/src/${1:-$G3}; }

copy; sed -i '/^commit: /d' "$S/README.md"
refused "README without a commit line" "no 'commit: <full sha>' line" --set gles3 "$S"
copy 2026-12-08-reterminal-pi4-gles3-89abcdef-rows01-02
refused "README commit is not the directory's sha8" "is not the directory's 89abcdef" --set gles3 "$S"
copy; sed -i 's/v3d_deqp: build 01234567/v3d_deqp: build 89abcdef/' "$S/B1.console.txt"
refused "console of another build" "B1.console.txt names build 89abcdef" --set gles3 "$S"
copy; sed -i '/v3d_deqp: build/d' "$S/A1.console.txt"
refused "console naming no build" "A1.console.txt names no build" --set gles3 "$S"
refused "session of another set" "a gles3 session, not --set gles2" --set gles2 "$FX/$G3"
copy 2026-12-08-pi4-gles3-01234567-rows01-02
refused "a Pi 4 session" "not a reTerminal session directory" --set gles3 "$S"
copy; addr=$(printf '%s.%s.%s.%s' 10 20 30 40)
printf '10:00:05 net: up as %s\n' "$addr" >>"$S/A1.console.txt"
refused "a private address in a console" "check-redaction.py --files found" --set gles3 "$S"
copy; tt=tty; printf '10:00:05 console on %s\n' "/dev/${tt}USB0" >>"$S/B1.console.txt"
refused "a tty path in a console" "check-redaction.py --files found" --set gles3 "$S"
refused "gltest without --commit" "needs --commit" --set gltest "$FX/$REC"
refused "gltest of another commit" "names build 01234567, not the commit 89abcdef" \
    --set gltest --commit 89abcdef0123456789abcdef0123456789abcdef "$FX/$REC"
rm -rf "$T/rec"; mkdir -p "$T/rec"; cp -r "$FX/$REC" "$T/rec/"; R=$T/rec/${REC#records/}
sed -i 's/^board=reterminal$/board=pi4/' "$R/meta.txt"
refused "gltest record of another board" "board=pi4, not reterminal" --set gltest --commit "$SHA" "$R"
refused "--commit given to a session" "are for --set gltest" --set gles3 --commit "$SHA" "$FX/$G3"

# a rerun slice: --replaces and --scope write the replaces= and scope= lines,
# slices.py check accepts it and the replaced slice leaves slices.py state
RR=$T/log-rerun
mkdir -p "$RR"
python3 -I "$PY" --set gltest --out "$RR" --commit "$SHA" "$FX/$REC" >/dev/null 2>&1
OLD=2026-12-08-reterminal-gltest-01234567
python3 -I "$PY" --set gltest --out "$RR" --commit "$SHA" --suffix rerun --replaces "$OLD" \
    --scope "rerun: the cases of $OLD" "$FX/$REC" >"$T/o" 2>&1 \
    && ok "rerun: a slice is made with --replaces and --scope" || bad "rerun: $(cat "$T/o")"
RD=$RR/$OLD-rerun
grep -qx "replaces=$OLD" "$RD/slice.txt" && grep -qx "scope=rerun: the cases of $OLD" "$RD/slice.txt" \
    && ok "rerun: slice.txt has replaces= and scope=" || bad "rerun: slice.txt lines"
python3 -I "$HERE/slices.py" check "$RD" >"$T/c" 2>&1 \
    && ok "rerun: slices.py check accepts it" || bad "rerun: slices.py check: $(cat "$T/c")"
python3 -I "$HERE/slices.py" state --log "$RR" >"$T/c" 2>&1
grep -q "^    $OLD-rerun (" "$T/c" && ! grep -q "^    $OLD (" "$T/c" \
    && ok "rerun: the replaced slice leaves slices.py state" || bad "rerun: slices.py state: $(cat "$T/c")"
mkdir -p "$T/rr2"
refused "--replaces of a slice that is not there" "no such slice" --set gltest --commit "$SHA" \
    --replaces 2026-12-01-reterminal-gltest-01234567 "$FX/$REC"
cp -r "$RR/$OLD" "$T/rr2/2026-12-07-reterminal-gles3-01234567"
sed -i 's/^set=gltest$/set=gles3/' "$T/rr2/2026-12-07-reterminal-gles3-01234567/slice.txt"
python3 -I "$PY" --set gltest --out "$T/rr2" --commit "$SHA" --replaces 2026-12-07-reterminal-gles3-01234567 \
    "$FX/$REC" >"$T/o" 2>&1 && bad "--replaces of another set is refused" \
    || { grep -qF 'set=gles3, not gltest' "$T/o" && ok "--replaces of another set is refused" \
        || bad "another-set refusal text: $(cat "$T/o")"; }

# an existing slice directory is never overwritten
mkdir -p "$T/again"
python3 -I "$PY" --set gles3 --out "$T/again" "$FX/$G3" >/dev/null 2>&1
python3 -I "$PY" --set gles3 --out "$T/again" "$FX/$G3" >"$T/o" 2>&1 && bad "an existing slice is refused" \
    || { grep -qF 'exists: a slice is never overwritten' "$T/o" && ok "an existing slice is refused" \
        || bad "existing-slice refusal text: $(cat "$T/o")"; }

if [ "$fails" -ne 0 ]; then
    echo "pi4-slice-selftest: $fails check(s) failed"
    exit 1
fi
echo "pi4-slice-selftest: ok"
