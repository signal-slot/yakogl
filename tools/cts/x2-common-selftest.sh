#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/x2-common-selftest.sh
#
# Host-only checks of tools/cts/x2-common.sh (its --self-test: arguments, the
# ancestor check, the record layout and the measured-on marker, with stub
# board.sh and west in a scratch git repository), plus a syntax check and
# shellcheck when it is installed. No board, no network, no environment.
#
# console_only_case: ssh does not return after a row's reset (a lent task
# machine loses its lease's ssh key with the reset). The stub board.sh ends
# each row as the real one does then (verdict=not_back, rc 5, no SNVS words,
# the tree stops) while the console has the whole row. The first run must keep
# the GM record and ask for --continue (exit 5, no dated copy); --continue must
# reuse the images, skip GM, run GT and finish a record that common-row.py
# accepts (VERDICT: pass, console-only), with the marks in meta.txt and tally.txt.
#
# one_row_case: the same board, one row per board session (--rows gt, then
# --rows gm, each started while ssh answers and ended from the console). Each
# run must exit 0 with its own record common-<sha8>-<row> and dated copy
# <YYYYMMDD-HHMM>-x2-<row>-<sha8> (measured-on, tally.txt, x2-common.log; GM's
# ms-per-scene.tsv), build only its image, give board.sh a one-row table, and
# common-row.py --gm-dir/--gt-dir must make the board's row from the two dated
# copies (VERDICT: pass, console-only). The default (gm,gt) is console_only_case.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
S=$HERE/x2-common.sh
fail=0
bash -n "$S" || fail=1
if command -v shellcheck > /dev/null; then
    shellcheck -x "$S" "$0" || fail=1
else
    echo "x2-common-selftest: shellcheck not installed, skipped"
fi
env -i PATH="$PATH" HOME="${HOME:-/}" TMPDIR="${TMPDIR:-/tmp}" bash "$S" --self-test || fail=1

# console_only_case OWN: OWN=0 the stand-in record (records/imx8mp, kexec-dev),
# OWN=1 the X2's own (records/x2, --boot uboot-mmc --own)
console_only_case() {
    local own=$1 T R sha s8 rec out rc n0 d bad=0 rd=imx8mp boot=kexec-dev
    local -a F=()
    if [ "$own" = 1 ]; then rd=x2 boot=uboot-mmc F=(--boot uboot-mmc --own); fi
    ok() { printf '  ok    %s\n' "$1"; }
    no() { printf '  FAIL  %s\n' "$1"; bad=1; }
    T=$(mktemp -d "${TMPDIR:-/tmp}/x2common-con.XXXXXX") || return 1
    R=$T/repo
    mkdir -p "$R/tools/cts" "$T/stub" "$T/ws/zephyr" "$T/gm/src" "$T/con"
    git -C "$R" init -q -b main && git -C "$R" config user.email t@t && git -C "$R" config user.name t
    cp "$HERE/common-tally.py" "$HERE/console-redact.py" "$HERE/common-tree.txt" "$R/tools/cts/"
    echo a > "$R/a"; git -C "$R" add -A; git -C "$R" commit -q -m one
    git -C "$R" update-ref refs/remotes/origin/main HEAD
    sha=$(git -C "$R" rev-parse HEAD); s8=${sha:0:8}
    # the two consoles: common-row.py's own synthetic GM (33 scenes, the imx8mp pictures) and GT
    python3 -I - "$HERE/common-row.py" "$T/con" << 'EOF' || { no "cannot make the consoles"; rm -rf "$T"; return 1; }
import importlib.util, glob, shutil, sys
spec = importlib.util.spec_from_file_location("common_row", sys.argv[1])
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
base = m.synth(sys.argv[2] + "/s", "imx8mp", "00000000")
shutil.copy(glob.glob(base + "/*-GM-*/console.txt")[0], sys.argv[2] + "/GM.txt")
shutil.copy(glob.glob(base + "/*-GT-*/console.txt")[0], sys.argv[2] + "/GT.txt")
EOF
    cat > "$T/stub/board.sh" << 'EOF'
#!/bin/bash
# stub: x2 tree <table> <out>; ssh never returns after a row's reset: the row
# ends not_back (rc 5, no snvs.txt), the console has it all, the tree stops
echo "board.sh $*" >> "$STUB_LOG"
out=$4; mkdir -p "$out"; [ -f "$out/tree.txt" ] || printf 'GM\tx\t-\t-\nGT\tx\t-\t-\n' > "$out/tree.txt"
for l in $(sed -n 's/^# image \([A-Za-z0-9]*\):.*/\1/p' "$3"); do
    if ls -d "$out"/*-$l-* > /dev/null 2>&1; then echo "skip $l" >> "$STUB_LOG"; continue; fi
    echo "row $l" >> "$STUB_LOG"
    d=$out/20261202-1200-$l-$(sha256sum "$TREE_IMAGE_DIR/$l/zephyr/zephyr.bin" | cut -c1-8); mkdir -p "$d"
    printf 'name=%s\nboot=%s\nt_reboot=1\njump=ok\nlost=4\nrc_cycle=5\n' $l "${STUB_BOOT:-${BOARD_BOOT:-kexec-dev}}" > "$d/meta.txt"
    printf 'board: x2\nverdict: board.sh x2 %s rc=5 verdict=not_back boot=%s DEV boot_verdict=not_back result=none resets=0 record=absent back_after=s\nrecords:\n' $l "${STUB_BOOT:-${BOARD_BOOT:-kexec-dev}}" > "$d/INDEX.txt"
    cp "$STUB_CON/$l.txt" "$d/console.txt"
    exit 5
done
EOF
    cat > "$T/stub/west" << 'EOF'
#!/bin/bash
echo "west $*" >> "$STUB_LOG"
d=; while [ $# -gt 0 ]; do [ "$1" = -d ] && d=$2; shift; done
mkdir -p "$d/zephyr"; echo "image $RANDOM gc_wdog_arm: armed" > "$d/zephyr/zephyr.bin"
EOF
    printf '#!/bin/bash\necho stub-modules\n' > "$T/stub/modules.sh"
    chmod +x "$T/stub/board.sh" "$T/stub/west" "$T/stub/modules.sh"
    echo loader > "$T/kexec_zephyr"; echo record > "$T/snvs_lpgpr"
    local -a E=(env -i PATH="$PATH" HOME="${HOME:-/}" TMPDIR="${TMPDIR:-/tmp}" STUB_LOG="$T/log" STUB_CON="$T/con"
        X2C_REPO="$R" X2C_WORK="$T/work" X2C_RECORDS="$T/records" X2C_WEST="$T/stub/west"
        X2C_MODULES_SH="$T/stub/modules.sh" X2C_BOARD_SH="$T/stub/board.sh" X2_TOOLS="$T"
        ZEPHYR_WS="$T/ws" GLMARK2_SRC="$T/gm" BOARD_HOST=user@host.invalid BOARD_UART=uart.invalid:1)
    rec=$T/records/$rd/common-$s8
    # a verdict (not_back, console-only) that does not name the boot: exit 3, redacted, no marker, no dated copy
    if [ "$own" = 1 ]; then
        out=$("${E[@]}" STUB_BOOT=kexec-dev bash "$S" --commit "$sha" "${F[@]}" 2>&1); rc=$?
        { [ $rc = 3 ] && [ -d "$rec" ] && [ ! -e "$rec/board.txt" ] && [ ! -e "$rec/measured-on" ] && ! ls -d "$T"/records/*/*-x2-common-"$s8" > /dev/null 2>&1; } &&
            ok "console-only row naming another boot: exit 3, no marker, no dated copy" || no "console-only boot mismatch: rc $rc: $out"
        ! grep -rqE 'host\.invalid|uart\.invalid' "$rec" && ok "console-only boot mismatch: record redacted" || no "mismatch record not redacted"
        rm -rf "$T/records" "$T/work"
    fi
    : > "$T/log"

    out=$("${E[@]}" bash "$S" --commit "$sha" "${F[@]}" --continue 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"no earlier record"* ]]; } && ok "--continue without an earlier record: exit 2" || no "--continue first: rc $rc: $out"
    out=$("${E[@]}" bash "$S" --commit "$sha" "${F[@]}" 2>&1); rc=$?
    { [ $rc = 5 ] && [[ $out == *"--continue"* ]]; } && ok "GM finished from the console, GT not run: exit 5, --continue named" || no "first run: rc $rc: $out"
    d=$(ls -d "$rec"/*-GM-* 2> /dev/null | head -1)
    grep -qx 'snvs=not read, ssh did not return after reset' "$d/meta.txt" 2> /dev/null && grep -q '^console_only=1 ' "$d/meta.txt" &&
        ok "GM meta.txt: snvs not read, console_only=1" || no "GM meta.txt: $(cat "$d/meta.txt" 2> /dev/null)"
    ! ls -d "$T"/records/*/*-x2-common-"$s8" > /dev/null 2>&1 && ok "no dated copy of a record without GT" || no "a dated copy of the GM-only record"
    out=$("${E[@]}" bash "$S" --commit "$sha" "${F[@]}" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *exists* ]]; } && ok "without --continue the kept record is never overwritten" || no "rerun: rc $rc: $out"
    grep -q "boot=$boot " "$d/INDEX.txt" && ok "the kept record's INDEX names boot=$boot" || no "kept INDEX: $(cat "$d/INDEX.txt")"
    if [ "$own" = 1 ]; then
        { grep -qx 'board: armadillo-x2' "$rec/board.txt" && grep -qx 'boot: uboot-mmc' "$rec/board.txt" && [ ! -e "$rec/measured-on" ]; } &&
            ok "the exit-5 kept record has the own marker" || no "kept record marker"
        out=$("${E[@]}" bash "$S" --commit "$sha" --continue 2>&1); rc=$?
        { [ $rc = 2 ] && [[ $out == *"--own"* ]]; } && ok "--continue without --own refuses an own record" || no "--continue w/o --own: rc $rc: $out"
        sed -i 's/^boot: .*/boot: kexec-dev/' "$rec/board.txt"
        out=$("${E[@]}" bash "$S" --commit "$sha" "${F[@]}" --continue 2>&1); rc=$?
        { [ $rc = 2 ] && [[ $out == *"another --boot"* ]]; } && ok "--continue refuses an own record marked with another boot" || no "--continue other boot marker: rc $rc: $out"
        printf 'board: armadillo-x2\nboot: uboot-mmc\n' > "$rec/board.txt"
    else
        grep -qx 'measured-on: armadillo-x2' "$rec/measured-on" && ok "the exit-5 kept record has the stand-in marker" || no "kept record marker"
        out=$("${E[@]}" bash "$S" --commit "$sha" --boot uboot-mmc --continue 2>&1); rc=$?
        { [ $rc = 2 ] && [[ $out == *"another --boot"* ]]; } && ok "--continue refuses a record made with another --boot" || no "--continue other boot: rc $rc: $out"
        out=$("${E[@]}" bash "$S" --commit "$sha" --boot uboot-mmc --own --continue 2>&1); rc=$?
        { [ $rc = 2 ] && [[ $out == *"--own setting"* ]]; } && ok "--continue --own refuses a record made without --own" || no "--continue --own: rc $rc: $out"
    fi
    n0=$(grep -c '^west ' "$T/log")
    out=$("${E[@]}" bash "$S" --commit "$sha" "${F[@]}" --continue 2>&1); rc=$?
    [ $rc = 0 ] && ok "--continue: GT finished from the console, exit 0" || no "--continue: rc $rc: $out"
    [ "$(grep -c '^west ' "$T/log")" = "$n0" ] && ok "--continue builds nothing (the same images)" || no "--continue rebuilt"
    { grep -qx 'skip GM' "$T/log" && [ "$(grep -c '^row GM' "$T/log")" = 1 ] && grep -qx 'row GT' "$T/log"; } &&
        ok "--continue: board.sh skips the finished GM run and runs GT" || no "rows: $(cat "$T/log")"
    d=$(ls -d "$rec"/*-GT-* 2> /dev/null | head -1)
    grep -qx 'snvs=not read, ssh did not return after reset' "$d/meta.txt" 2> /dev/null && grep -q '^console_only=1 ' "$d/meta.txt" &&
        ok "GT meta.txt: snvs not read, console_only=1" || no "GT meta.txt"
    { grep -q 'console-only rows' "$rec/tally.txt" &&
        grep -q 'GM .*snvs: not read, ssh did not return after reset; console: score 468, 33 scenes ran, 0 failed, 0 unsupported; 33 per-scene ms/frame lines; GL errors 0; out-of-memory scenes 0' "$rec/tally.txt" &&
        grep -q 'GT .*snvs: not read, ssh did not return after reset; console: gl_test 50 of 50 passed' "$rec/tally.txt"; } &&
        ok "tally.txt: the console-only rows with score, counts and gl_test pass/total" || no "tally.txt: $(cat "$rec/tally.txt" 2> /dev/null)"
    [ "$(grep -c 'FrameTime\|^\[' "$rec/ms-per-scene.tsv" 2> /dev/null)" = 33 ] && grep -q '^# score 468, 33 scenes' "$rec/ms-per-scene.tsv" &&
        ok "ms-per-scene.tsv: 33 scenes from the console" || no "ms table: $(cat "$rec/ms-per-scene.tsv" 2> /dev/null)"
    ls -d "$T"/records/"$rd"/*-x2-common-"$s8" > /dev/null 2>&1 &&
        if [ "$own" = 1 ]; then grep -qx 'board: armadillo-x2' "$rec/board.txt" && [ ! -e "$rec/measured-on" ] && [ ! -e "$T/records/imx8mp" ]
        else grep -qx 'measured-on: armadillo-x2' "$rec/measured-on" && [ ! -e "$T/records/x2" ]; fi &&
        ok "dated copy and marker in $rd" || no "dated copy or marker"
    out=$(python3 -I "$HERE/common-row.py" "$rec" 2>&1); rc=$?
    { [ $rc = 0 ] && [[ $out == *"VERDICT: pass"* ]] && [[ $out == *"console-only GM run"* ]] && [[ $out == *"console-only GT run"* ]] &&
        [[ $out == *"verdict=not_back (console-only)"* ]]; } && ok "common-row.py accepts the console-only record and says so" || no "common-row.py: rc $rc: $out"
    rm -rf "$T"
    [ $bad = 0 ]
}
# one_row_case: --rows gt, then --rows gm, console-only each, and the board's row from the pair
one_row_case() {
    local T R sha s8 out rc r L d rec dated smp bad=0 gmd= gtd=
    ok() { printf '  ok    %s\n' "$1"; }
    no() { printf '  FAIL  %s\n' "$1"; bad=1; }
    T=$(mktemp -d "${TMPDIR:-/tmp}/x2common-row.XXXXXX") || return 1
    R=$T/repo
    mkdir -p "$R/tools/cts" "$T/stub" "$T/ws/zephyr" "$T/gm/src" "$T/con"
    git -C "$R" init -q -b main && git -C "$R" config user.email t@t && git -C "$R" config user.name t
    cp "$HERE/common-tally.py" "$HERE/console-redact.py" "$HERE/common-tree.txt" "$R/tools/cts/"
    echo a > "$R/a"; git -C "$R" add -A; git -C "$R" commit -q -m one
    git -C "$R" update-ref refs/remotes/origin/main HEAD
    sha=$(git -C "$R" rev-parse HEAD); s8=${sha:0:8}
    python3 -I - "$HERE/common-row.py" "$T/con" << 'EOF' || { no "cannot make the consoles"; rm -rf "$T"; return 1; }
import importlib.util, glob, shutil, sys
spec = importlib.util.spec_from_file_location("common_row", sys.argv[1])
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
base = m.synth(sys.argv[2] + "/s", "imx8mp", "00000000")
shutil.copy(glob.glob(base + "/*-GM-*/console.txt")[0], sys.argv[2] + "/GM.txt")
shutil.copy(glob.glob(base + "/*-GT-*/console.txt")[0], sys.argv[2] + "/GT.txt")
EOF
    # the stub ends every row not_back (ssh gone after the reset, rc 5) and logs the table's rows
    cat > "$T/stub/board.sh" << 'EOF'
#!/bin/bash
echo "board.sh $*" >> "$STUB_LOG"
out=$4; mkdir -p "$out"
labels=$(sed -n 's/^# image \([A-Za-z0-9]*\):.*/\1/p' "$3" | tr '\n' ' ')
echo "table-rows ${labels% }" >> "$STUB_LOG"
for l in $labels; do
    printf '%s\tx\t-\t-\n' $l >> "$out/tree.txt"
    echo "row $l" >> "$STUB_LOG"
    d=$out/20261204-1200-$l-$(sha256sum "$TREE_IMAGE_DIR/$l/zephyr/zephyr.bin" | cut -c1-8); mkdir -p "$d"
    printf 'name=%s\nboot=%s\nt_reboot=1\njump=ok\nlost=4\nrc_cycle=5\n' $l "${BOARD_BOOT:-kexec-dev}" > "$d/meta.txt"
    printf 'board: x2\nverdict: board.sh x2 %s rc=5 verdict=not_back boot=%s DEV boot_verdict=not_back result=none resets=0 record=absent back_after=s\nrecords:\n' $l "${BOARD_BOOT:-kexec-dev}" > "$d/INDEX.txt"
    cp "$STUB_CON/$l.txt" "$d/console.txt"
    exit 5
done
EOF
    cat > "$T/stub/west" << 'EOF'
#!/bin/bash
echo "west $*" >> "$STUB_LOG"
d=; while [ $# -gt 0 ]; do [ "$1" = -d ] && d=$2; shift; done
mkdir -p "$d/zephyr"; echo "image $RANDOM gc_wdog_arm: armed" > "$d/zephyr/zephyr.bin"
EOF
    printf '#!/bin/bash\necho stub-modules\n' > "$T/stub/modules.sh"
    chmod +x "$T/stub/board.sh" "$T/stub/west" "$T/stub/modules.sh"
    echo loader > "$T/kexec_zephyr"; echo record > "$T/snvs_lpgpr"
    local -a E=(env -i PATH="$PATH" HOME="${HOME:-/}" TMPDIR="${TMPDIR:-/tmp}" STUB_LOG="$T/log" STUB_CON="$T/con"
        X2C_REPO="$R" X2C_WORK="$T/work" X2C_RECORDS="$T/records" X2C_WEST="$T/stub/west"
        X2C_MODULES_SH="$T/stub/modules.sh" X2C_BOARD_SH="$T/stub/board.sh" X2_TOOLS="$T"
        ZEPHYR_WS="$T/ws" BOARD_HOST=user@host.invalid BOARD_UART=uart.invalid:1)
    for r in gt gm; do
        L=${r^^}
        smp=gl_test
        [ "$r" = gm ] && smp=glmark2
        : > "$T/log"
        # the GT session needs no glmark2 checkout (E has no GLMARK2_SRC); the GM session does
        if [ "$r" = gm ]; then
            out=$("${E[@]}" bash "$S" --commit "$sha" --rows gm 2>&1); rc=$?
            { [ $rc = 2 ] && [[ $out == *GLMARK2_SRC* ]]; } && ok "--rows gm without GLMARK2_SRC: exit 2, named" || no "--rows gm no GLMARK2_SRC: rc $rc: $out"
            out=$("${E[@]}" GLMARK2_SRC="$T/gm" bash "$S" --commit "$sha" --rows gm 2>&1); rc=$?
        else
            out=$("${E[@]}" bash "$S" --commit "$sha" --rows gt 2>&1); rc=$?
        fi
        [ $rc = 0 ] && ok "--rows $r: ssh gone after the reset, finished from the console: exit 0" || no "--rows $r: rc $rc: $out"
        { [ "$(grep -c '^west ' "$T/log")" = 1 ] && grep -q "^west .*/$smp " "$T/log" &&
            grep -qx "table-rows $L" "$T/log" && [ "$(grep -c '^row ' "$T/log")" = 1 ]; } &&
            ok "--rows $r: one build ($smp), a one-row table, one row run" || no "--rows $r log: $(cat "$T/log")"
        rec=$T/records/imx8mp/common-$s8-$r
        dated=$(compgen -G "$T/records/imx8mp/*-x2-$r-$s8" | head -1)
        [[ $dated =~ /[0-9]{8}-[0-9]{4}-x2-$r-$s8$ ]] && ok "--rows $r: dated copy <YYYYMMDD-HHMM>-x2-$r-<sha8>" || no "--rows $r: no dated copy"
        for d in "$rec" "$dated"; do
            if { grep -qx 'measured-on: armadillo-x2' "$d/measured-on" && [ -f "$d/x2-common.log" ] && grep -q 'console-only rows' "$d/tally.txt"; } 2> /dev/null; then
                ok "--rows $r: measured-on, x2-common.log, tally.txt with the console-only block in ${d##*/}"
            else
                no "--rows $r: files in ${d##*/}: $(ls "$d" 2> /dev/null)"
            fi
            if [ "$r" = gm ]; then
                { grep -q '^# score 468, 33 scenes' "$d/ms-per-scene.tsv" &&
                    grep -q 'GM .*console: score 468, 33 scenes ran, 0 failed, 0 unsupported; 33 per-scene ms/frame lines; GL errors 0; out-of-memory scenes 0' "$d/tally.txt"; } 2> /dev/null &&
                    ok "--rows gm: ms-per-scene.tsv (33 scenes) and the GM console figures in ${d##*/}" || no "--rows gm figures in ${d##*/}: $(cat "$d/tally.txt" 2> /dev/null)"
            else
                { [ ! -e "$d/ms-per-scene.tsv" ] && grep -q 'GT .*console: gl_test 50 of 50 passed' "$d/tally.txt"; } 2> /dev/null &&
                    ok "--rows gt: gl_test 50 of 50 in tally.txt, no ms-per-scene.tsv in ${d##*/}" || no "--rows gt figures in ${d##*/}: $(cat "$d/tally.txt" 2> /dev/null)"
            fi
        done
        grep -q '^console_only=1 ' "$rec"/*-"$L"-*/meta.txt 2> /dev/null && ok "--rows $r: meta.txt console_only=1" || no "--rows $r meta.txt"
        ! grep -rqE 'host\.invalid|uart\.invalid' "$rec" && ok "--rows $r: redacted" || no "--rows $r: not redacted"
        if [ "$r" = gm ]; then gmd=$dated; else gtd=$dated; fi
    done
    [ ! -e "$T/records/imx8mp/common-$s8" ] && ok "no two-row record common-<sha8>" || no "a common-<sha8> record appeared"
    out=$(python3 -I "$HERE/common-row.py" --gm-dir "$gmd" --gt-dir "$gtd" 2>&1); rc=$?
    { [ $rc = 0 ] && [[ $out == *"VERDICT: pass"* ]] && [[ $out == *"console-only GM run"* ]] && [[ $out == *"console-only GT run"* ]] &&
        [[ $out == *"records/imx8mp/${gtd##*/}/"*"-GT-"* ]] && [[ $out == *"records/imx8mp/${gmd##*/}/"*"-GM-"* ]]; } &&
        ok "common-row.py --gm-dir/--gt-dir makes the board's row from the two dated copies" || no "common-row.py pair: rc $rc: $out"
    out=$(python3 -I "$HERE/common-row.py" "$gtd" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"--gm-dir GMREC --gt-dir GTREC"* ]]; } && ok "common-row.py: a one-row record alone points at the pair" || no "common-row.py one-row: rc $rc: $out"
    rm -rf "$T"
    [ $bad = 0 ]
}
echo "x2-common-selftest: console-only record (ssh does not return after the reset)"
console_only_case 0 || fail=1
echo "x2-common-selftest: the same, the X2's own record (--boot uboot-mmc --own)"
console_only_case 1 || fail=1
echo "x2-common-selftest: one row per board session (--rows gt, then --rows gm), each finished from the console"
one_row_case || fail=1
[ "$fail" = 0 ] && echo "x2-common-selftest: all ok" || echo "x2-common-selftest: FAILED"
exit "$fail"
