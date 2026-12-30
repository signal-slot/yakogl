#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# es2-tree-gate.py (the five stage-1 fields of a whole dEQP-GLES2 tree
# record) on synthetic records. Host only. Every check line must run
# (tools/selftest_checks.sh).
# gate-row: row: tools   es2-tree-gate-selftest.sh (the ES 2.0 tree record gate, synthetic records)
# gate-row: run: no_board_env bash tools/cts/es2-tree-gate-selftest.sh
#
#   tools/cts/es2-tree-gate-selftest.sh
#
# Host-only check of tools/cts/es2-tree-gate.py on synthetic tree records under
# $TMPDIR: a Pi 4 form record (one console per row) that passes; the same with
# one Fail, one Crash, one mustpass case without a result, one NotSupported
# case that is not accepted, and an accepted one that passed instead; an
# i.MX8MP selector form record (results.tsv and consoles) that passes, one
# whose results.tsv disagrees with its console and one whose row has no
# console; and a directory that is no record (exit 2). The Armadillo-X2's own
# tree (--board x2, records/x2/<YYYYMMDD-HHMM>-deqp-gles2-<sha8>, the 29 entries
# of tools/cts/imx8mp-full-tree.txt, boot=uboot-mmc): a pass with its x2-own
# line, one Fail, a missing entry, an entry from another commit, and a kexec-dev
# tree refused (exit 2) that the plain gate still reads as before. And the
# accepted lists by board (--accepted-for), on the real lists. Each must
# give the exit status and the fields named here.
set -u

HERE=$(dirname "$0")
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites ok run x2run listrun
GATE=$HERE/es2-tree-gate.py
D=$(mktemp -d "${TMPDIR:-.}/es2-tree-gate.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
fail=0
pass=0
ok()  { checks_ran; printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

P=dEQP-GLES2.functional
printf '%s\n' "$P.clip_control.errors  # not claimed" "$P.multisample.depth  # no multisample surface" > "$D/accepted.txt"
printf '%s\n' "$P.a.one" "$P.a.two" "$P.b.one" "$P.b.two" "$P.clip_control.errors" "$P.multisample.depth" > "$D/mustpass.txt"

# row DIR NAME STATUS_AND_CASE...: a run directory whose console holds the
# "deqp: <Status> <case>" lines and the image's own done/summary lines
row() {
    local rec=$1 name=$2 d n=0 s c line
    shift 2
    d=$rec/20261112-1200-$name-abcd1234
    mkdir -p "$d"
    {
        echo "12:00:00 deqp: case filter '$P.*'"
        for line in "$@"; do
            s=${line%% *}
            c=${line#* }
            echo "12:00:01 deqp: $s $c"
            n=$((n + 1))
        done
        echo "12:00:09 deqp: done: $n passed, 0 failed, 0 not supported, 0 warnings, complete=1"
        echo "12:00:09 deqp: summary: $n cases begun, $n with a result, 0 without"
    } > "$d/console.txt"
}

# pi4_rec DIR LINES...: image A passes, image B holds LINES (the Pi 4 form: tree.txt, a run per image)
pi4_rec() {
    local rec=$1
    shift
    mkdir -p "$rec"
    printf 'A\t-\t-\t%s.a.*\nB\t-\t-\t%s.b.*\n' "$P" "$P" > "$rec/tree.txt"
    row "$rec" A "Pass $P.a.one" "Pass $P.a.two"
    row "$rec" B "$@"
}
NS1="NotSupported $P.clip_control.errors"
NS2="NotSupported $P.multisample.depth"

# run NAME WANT_RC REGEX... DIR
run() {
    local name=$1 want=$2 rec out rc pat
    shift 2
    rec=${!#}
    out=$(python3 "$GATE" --accepted "$D/accepted.txt" --mustpass "$D/mustpass.txt" "$rec" 2>&1)
    rc=$?
    if [ "$rc" != "$want" ]; then
        bad "$name: exit $rc, wanted $want"
        printf '%s\n' "$out" | sed 's/^/        /'
        return
    fi
    for pat in "${@:1:$#-1}"; do
        if ! grep -qE -- "$pat" <<<"$out"; then
            bad "$name: no line matching '$pat'"
            printf '%s\n' "$out" | sed 's/^/        /'
            return
        fi
    done
    ok "$name"
}

pi4_rec "$D/pass" "Pass $P.b.one" "Pass $P.b.two" "$NS1" "$NS2"
run "pass: exit 0, all fields" 0 '^Fail 0$' '^NoResult 0$' '^crashes 0$' '^NotSupported 2$' \
    '^NotSupported names: all in es2-accepted.txt$' '^stage1: PASS$' "$D/pass"

pi4_rec "$D/fail" "Pass $P.b.one" "Fail $P.b.two" "$NS1" "$NS2"
run "Fail: exit 1" 1 '^Fail 1$' '^stage1: FAIL \(.*Fail 1' "$D/fail"

pi4_rec "$D/crash" "Pass $P.b.one" "Crash $P.b.two" "$NS1" "$NS2"
run "crash: exit 1" 1 '^crashes 1$' '^stage1: FAIL \(.*crashes 1' "$D/crash"

pi4_rec "$D/noresult" "Pass $P.b.one" "$NS1" "$NS2"
run "NoResult: exit 1" 1 '^NoResult 1$' '^stage1: FAIL \(.*NoResult 1' "$D/noresult"

pi4_rec "$D/ns" "Pass $P.b.one" "NotSupported $P.b.two" "$NS1" "$NS2"
run "unaccepted NotSupported: exit 1" 1 '^NotSupported 3$' "^NotSupported names: not in es2-accepted.txt: $P.b.two$" \
    '^stage1: FAIL' "$D/ns"

pi4_rec "$D/passed" "Pass $P.b.one" "Pass $P.b.two" "Pass $P.clip_control.errors" "$NS2"
run "an accepted case that passed: exit 1" 1 '^NotSupported 1$' '^stage1: FAIL \(.*accepted name' "$D/passed"

# a row dEQP ended itself: every case has a result line here, and the row is still not finished
pi4_rec "$D/stopped" "Pass $P.b.one" "Pass $P.b.two" "$NS1" "$NS2"
sed -i 's/complete=1$/complete=0/' "$D"/stopped/*-B-*/console.txt
run "a row dEQP ended early (complete=0): exit 1" 1 '^stage1: FAIL \(.*row\(s\) not finished: B STOPPED' "$D/stopped"

# i.MX8MP selector form: one table image, rows e00 and e01 (selectors 0 and 1), results.tsv beside the consoles.
# imx_rec DIR FAILED_COUNT_OF_ROW_1 (the Fail column of results.tsv's second row)
imx_rec() {
    local rec=$1
    mkdir -p "$rec"
    printf 'e00\timg.bin\t0\t%s.a.*\ne01\timg.bin\t1\t%s.b.*\n' "$P" "$P" > "$rec/tree.txt"
    row "$rec" e00 "Pass $P.a.one" "Pass $P.a.two"
    row "$rec" e01 "Pass $P.b.one" "Pass $P.b.two" "$NS1" "$NS2"
    printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names\n' > "$rec/results.tsv"
    printf '0\t%s.a.*\t2\t2\t0\t0\t0\t0\t-\n' "$P" >> "$rec/results.tsv"
    printf '1\t%s.b.*\t4\t2\t%s\t2\t0\t0\t-\n' "$P" "$2" >> "$rec/results.tsv"
}
imx_rec "$D/imx" 0
run "i.MX8MP selector form: exit 0" 0 '^Fail 0$' '^NotSupported 2$' '^stage1: PASS$' "$D/imx"
imx_rec "$D/imx-bad" 1
run "i.MX8MP results.tsv disagrees with the console: exit 1" 1 '^stage1: FAIL \(.*results.tsv says Fail 1' "$D/imx-bad"

# the row's console is gone: results.tsv numbers alone cannot prove the NotSupported names
imx_rec "$D/imx-nocon" 0
rm -r "$D"/imx-nocon/*-e01-*
run "i.MX8MP row without a console: names not checkable, exit 1" 1 '^NotSupported 2$' \
    '^stage1: FAIL \(.*names not checkable' "$D/imx-nocon"

mkdir -p "$D/empty"
run "no record: exit 2" 2 "$D/empty"

# The Armadillo-X2's own tree: one image, the selector picks entry i of the 29 of imx8mp-full-tree.txt.
# x2_rec DIR BOOT: e00 and e01 hold the mustpass cases and the accepted NotSupported ones, the
# others one Pass each; every run directory has the meta.txt and INDEX.txt board.sh writes.
X2N=$(grep -cvE '^[[:space:]]*(#|$)' "$HERE/imx8mp-full-tree.txt")
x2_rec() {
    local rec=$1 boot=$2 i n row=row commit=c0ffee12 d
    [ "$boot" = kexec-dev ] && row=DEV
    mkdir -p "$rec"
    : > "$rec/tree.txt"
    for i in $(seq 0 $((X2N - 1))); do
        n=$(printf 'e%02d' "$i")
        printf '%s	img.bin	%d	%s.x.%s.*\n' "$n" "$i" "$P" "$n" >> "$rec/tree.txt"
        case $i in
        0) row "$rec" "$n" "Pass $P.a.one" "Pass $P.a.two" ;;
        1) row "$rec" "$n" "Pass $P.b.one" "Pass $P.b.two" "$NS1" "$NS2" ;;
        *) row "$rec" "$n" "Pass $P.x.$n.one" ;;
        esac
        d=$rec/20261112-1200-$n-abcd1234
        printf 'board=x2\nboot=%s\nname=%s\nimage=zephyr.bin\nimage_build=YAKOGL_SAMPLE_TREE=%s\n' "$boot" "$n" "$commit" > "$d/meta.txt"
        printf 'board: x2\nboot: %s\nverdict: board.sh x2 %s rc=0 verdict=done boot=%s %s boot_verdict=ok result=legacy:summary resets=0 record=absent back_after=60s\n' \
            "$boot" "$n" "$boot" "$row" > "$d/INDEX.txt"
    done
}
# x2run NAME WANT_RC REGEX... DIR: run with --board x2 (the default table, imx8mp-full-tree.txt)
x2run() {
    local name=$1 want=$2 rec out rc pat
    shift 2
    rec=${!#}
    out=$(python3 "$GATE" --board x2 --accepted "$D/accepted.txt" --mustpass "$D/mustpass.txt" "$rec" 2>&1)
    rc=$?
    if [ "$rc" != "$want" ]; then
        bad "$name: exit $rc, wanted $want"
        printf '%s\n' "$out" | sed 's/^/        /'
        return
    fi
    for pat in "${@:1:$#-1}"; do
        if ! grep -qE -- "$pat" <<<"$out"; then
            bad "$name: no line matching '$pat'"
            printf '%s\n' "$out" | sed 's/^/        /'
            return
        fi
    done
    ok "$name"
}
X2R=$D/x2pass/records/x2/20261203-1200-deqp-gles2-c0ffee12
x2_rec "$X2R" uboot-mmc
x2run "x2 own tree, uboot-mmc: exit 0, the x2-own line" 0 '^Fail 0$' '^NotSupported 2$' '^stage1: PASS$' \
    "^x2-own: PASS records/x2/20261203-1200-deqp-gles2-c0ffee12/ boot=uboot-mmc commit=c0ffee12 entries $X2N/$X2N Fail 0 NotSupported 2\$" "$X2R"

X2R=$D/x2fail/records/x2/20261203-1200-deqp-gles2-c0ffee12
x2_rec "$X2R" uboot-mmc
sed -i "s/deqp: Pass $P.x.e07.one/deqp: Fail $P.x.e07.one/" "$X2R"/*-e07-*/console.txt
x2run "x2 own tree with one Fail: exit 1" 1 '^Fail 1$' '^stage1: FAIL \(.*Fail 1' '^x2-own: FAIL \(.*stage 1 FAIL' "$X2R"

X2R=$D/x2missing/records/x2/20261203-1200-deqp-gles2-c0ffee12
x2_rec "$X2R" uboot-mmc
rm -r "$X2R"/*-e17-*
x2run "x2 own tree with an entry missing: exit 1" 1 '^x2-own: FAIL \(1 entry missing: e17' "$X2R"

X2R=$D/x2mixed/records/x2/20261203-1200-deqp-gles2-c0ffee12
x2_rec "$X2R" uboot-mmc
sed -i 's/YAKOGL_SAMPLE_TREE=c0ffee12/YAKOGL_SAMPLE_TREE=deadbeef/' "$X2R"/*-e20-*/meta.txt
x2run "x2 own tree from two commits: exit 1" 1 '^stage1: PASS$' '^x2-own: FAIL \(not one image commit c0ffee12: c0ffee12 .*; deadbeef e20' "$X2R"

X2R=$D/x2dev/records/x2/20261203-1200-deqp-gles2-c0ffee12
x2_rec "$X2R" kexec-dev
x2run "x2 kexec-dev tree refused: exit 2" 2 'development run, not a row' "$X2R"
# the same tree without --board x2 (tools/board.sh x2 tally's call): stage 1 as before
run "x2 kexec-dev tree, plain gate (board.sh x2 tally): unchanged, exit 0" 0 '^stage1: PASS$' "$X2R"

# The i.MX 8M Nano EVK (imx8mn): the plain call (tools/board/lib/tree.sh es2_stage1) on a fixture
# record in the selector form: a pass, and one unaccepted NotSupported.
imx_rec "$D/imx8mn" 0
run "imx8mn tree record, plain call: exit 0" 0 '^Fail 0$' '^NotSupported 2$' \
    '^NotSupported names: all in es2-accepted.txt$' '^stage1: PASS$' "$D/imx8mn"
imx_rec "$D/imx8mn-ns" 0
sed -i "s/deqp: Pass $P.b.one/deqp: NotSupported $P.b.one/" "$D"/imx8mn-ns/*-e01-*/console.txt
run "imx8mn tree record, unaccepted NotSupported: exit 1" 1 "not in es2-accepted.txt: $P.b.one" '^stage1: FAIL' "$D/imx8mn-ns"

# The real lists and mustpass: a Vivante board's tree has the common list's cases and the
# Vivante addition's NotSupported; the addition is not accepted on any other board.
# listrun NAME WANT_RC BOARD DIR REGEX...: BOARD '-' names none; sets out
listrun() {
    local name=$1 want=$2 board=$3 rec=$4 rc pat args=()
    shift 4
    [ "$board" = - ] || args=(--accepted-for "$board")
    out=$(python3 "$GATE" "${args[@]}" "$rec" 2>&1)
    rc=$?
    if [ "$rc" != "$want" ]; then
        bad "$name: exit $rc, wanted $want"
        printf '%s\n' "$out" | tail -8 | cut -c1-200 | sed 's/^/        /'
        return
    fi
    for pat in "$@"; do
        if ! grep -qE -- "$pat" <<<"$out"; then
            bad "$name: no line matching '$pat'"
            printf '%s\n' "$out" | tail -8 | cut -c1-200 | sed 's/^/        /'
            return
        fi
    done
    ok "$name"
}
listed() { grep -oE '^dEQP-[^ #]+' "$HERE/$1"; }
VIV=$(listed es2-accepted-vivante.txt)
VIV1=${VIV%%$'\n'*}
NVIV=$(grep -c . <<<"$VIV")
V=$D/vivante
mkdir -p "$V"
printf 'A\t-\t-\tdEQP-GLES2.*\n' > "$V/tree.txt"
mapfile -t lines < <(awk 'FNR == NR { ns[$1] = 1; next } /^dEQP-/ { print ($1 in ns ? "NotSupported " : "Pass ") $1 }' \
    <(listed es2-accepted.txt; listed es2-accepted-vivante.txt) "$HERE/gles2-mustpass.txt")
row "$V" A "${lines[@]}"
for b in imx8mp x2 imx8mn stm32mp257f-dk; do
    listrun "$b, separate depth and stencil NotSupported: exit 0" 0 "$b" "$V" \
        '^NotSupported names: all in es2-accepted.txt \+ es2-accepted-vivante.txt$' '^stage1: PASS$'
done
for b in pi4 -; do
    listrun "board $b, the same record: exit 1" 1 "$b" "$V" \
        '^NotSupported names: not in es2-accepted.txt: ' "^stage1: FAIL \($NVIV NotSupported not accepted\)$"
    named=$(sed -n 's/^NotSupported names: not in es2-accepted.txt: //p' <<<"$out" | sed 's/, /\n/g')
    if [ "$named" = "$(LC_ALL=C sort <<<"$VIV")" ]; then ok "board $b names exactly the Vivante list's cases"
    else bad "board $b does not name exactly the Vivante list's cases"; fi
done
sed -i "s/deqp: NotSupported $VIV1\$/deqp: Fail $VIV1/" "$V"/*-A-*/console.txt
listrun "imx8mn, one of the addition's cases Fail: exit 1" 1 imx8mn "$V" \
    '^Fail 1$' "^  Fail: $VIV1$" '^stage1: FAIL \(Fail 1; 1 accepted name\(s\) not NotSupported'

checks_end || fail=$((fail + 1))
echo "es2-tree-gate-selftest: $pass ok, $fail failed"
[ "$fail" = 0 ]
