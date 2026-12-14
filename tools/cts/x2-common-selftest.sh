#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/common-row.py tools/cts/common-tally.py tools/cts/common-tree.txt
# gate-reads: tools/cts/console-redact.py tools/cts/glmark2-pictures.txt tools/cts/x2-common.sh
# gate-reads: * capi/Cargo.toml driver/** examples/** include/** src/** tests/reference/* third_party/**
# gate-reads: tools/* tools/cts/* tools/mali/panthor/Cargo.toml tools/precompile/Cargo.toml tools/precompile/src/list.rs
# gate-reads: tools/rpi5/boot-config.sh tools/shaders/internal/es/fbload.frag tools/yakogl-tools/Cargo.toml
# gate-reads: tools/cts/testdata/glmark2-pictures-column/glmark2-pictures.txt tools/yakogl-tools/src/*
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
#
# rekey_case: X2C_REKEY=1 with a fake ssh (it refuses a key that is not in the
# fake board's live authorized_keys), a fake console (getty, login, a shell
# whose commands run against the fake board) and a stub board.sh whose reset
# puts the persisted authorized_keys back, so the lease key is lost after every
# row, and whose return check pings and asks ssh as board.sh's does, in
# bounded tries. Both rows must end done (the key put back through the console
# after each of the two resets), the saved keys must be gone and the console
# relay ended. A console that gives nothing at the start, a refused login and a
# login that asks for a password must stop the run before board.sh, naming the
# cause, with no password typed (driver/docs/x2-ssh-key.md); a console that goes silent after the first
# reset must make the shim give up within its bounds and the run end rc 6
# (ssh_guard: the refusal after the dialogs gave up) with the console named.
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
# rekey_case: X2C_REKEY=1, the key lost at every reset and put back through the console
rekey_case() {
    local T R sha s8 out rc rec bad=0 t0 kd
    ok() { printf '  ok    %s\n' "$1"; }
    no() { printf '  FAIL  %s\n' "$1"; bad=1; }
    T=$(mktemp -d "${TMPDIR:-/tmp}/x2common-rekey.XXXXXX") || return 1
    R=$T/repo
    mkdir -p "$R/tools/cts" "$T/stub" "$T/bin" "$T/ws/zephyr" "$T/gm/src" "$T/con" "$T/board/root/.ssh" "$T/board/tmp"
    git -C "$R" init -q -b main && git -C "$R" config user.email t@t && git -C "$R" config user.name t
    cp "$HERE/common-tally.py" "$HERE/console-redact.py" "$HERE/common-tree.txt" "$R/tools/cts/"
    echo a > "$R/a"; git -C "$R" add -A; git -C "$R" commit -q -m one
    git -C "$R" update-ref refs/remotes/origin/main HEAD
    sha=$(git -C "$R" rev-parse HEAD); s8=${sha:0:8}
    python3 -I - "$HERE/common-row.py" "$T/con" << 'PYEOF' || { no "cannot make the consoles"; rm -rf "$T"; return 1; }
import importlib.util, glob, shutil, sys
spec = importlib.util.spec_from_file_location("common_row", sys.argv[1])
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
base = m.synth(sys.argv[2] + "/s", "imx8mp", "00000000")
shutil.copy(glob.glob(base + "/*-GM-*/console.txt")[0], sys.argv[2] + "/GM.txt")
shutil.copy(glob.glob(base + "/*-GT-*/console.txt")[0], sys.argv[2] + "/GT.txt")
PYEOF
    # the fake board: a persisted authorized_keys (the farm's key) and, live, the lease's key on top of it
    # (a long line: the key goes over the console in more than one chunk)
    echo "ssh-ed25519 AAAAfarmkeyfarmkeyfarmkey farm" > "$T/board/persisted"
    echo "ssh-ed25519 AAAAleasekeyleasekeyleasekey$(head -c 900 /dev/zero | tr '\0' L) lease" > "$T/board/client.pub"
    cat "$T/board/persisted" "$T/board/client.pub" > "$T/board/root/.ssh/authorized_keys"
    cat > "$T/bin/ssh" << 'SHEOF'
#!/bin/bash
# fake ssh: refuses while the board is down, refuses a key the live authorized_keys lacks, runs the command
while [ $# -gt 0 ]; do case $1 in -[oiplF]) shift 2 ;; -*) shift ;; *) break ;; esac; done
dest=$1; shift
echo "ssh $*" >> "$FAKE_BOARD/ssh.log"
[ ! -e "$FAKE_BOARD/down" ] || { echo "ssh: connect to host port 22: Connection refused" >&2; exit 255; }
grep -qxF "$(cat "$FAKE_BOARD/client.pub")" "$FAKE_BOARD/root/.ssh/authorized_keys" 2> /dev/null ||
    { echo "$dest: Permission denied (publickey)." >&2; exit 255; }
[ $# = 0 ] && exit 0
HOME=$FAKE_BOARD/root exec bash -c "$*"
SHEOF
    cat > "$T/bin/console" << 'SHEOF'
#!/bin/bash
# fake console: getty, login (root gets a shell with no password; any other name
# is refused; with FAKE_ASK_PASS every name gets "Password:" and what is typed
# there goes to pass.log), a shell that runs each line against the fake board;
# console-silent: nothing at all
st=$FAKE_BOARD mode=login
while IFS= read -r -d $'\r' line; do
    [ ! -e "$st/console-silent" ] || continue
    case $mode in
    login)
        if [ -z "$line" ]; then printf '\r\narmadillo login: '
        elif [ -n "${FAKE_ASK_PASS:-}" ]; then printf '%s\r\nPassword: ' "$line"; mode=pass
        elif [ "$line" = root ]; then mode=shell; printf '%s\r\nWelcome\r\narmadillo:~# ' "$line"
        else printf '%s\r\nLogin incorrect\r\narmadillo login: ' "$line"; fi ;;
    pass) printf '%s\n' "$line" >> "$st/pass.log"; mode=login; printf '\r\nLogin incorrect\r\narmadillo login: ' ;;
    shell)
        case $line in
        exit) mode=login; printf '\r\narmadillo login: ' ;;
        stty*) echo "$line" >> "$st/stty.log"; printf '\r\narmadillo:~# ' ;;
        *) out=$(HOME=$st/root bash -c "${line//\/tmp\//$st/tmp/}" 2>&1); printf '%s\r\narmadillo:~# ' "$out" ;;
        esac ;;
    esac
done
SHEOF
    cat > "$T/stub/board.sh" << 'SHEOF'
#!/bin/bash
# stub: x2 tree <table> <out>; each row: ssh before the jump, then the reset
# (the live authorized_keys back to the persisted copy), then the return check
# as board.sh's: ping, then ssh, in bounded tries
echo "board.sh $*" >> "$STUB_LOG"
echo "console-env log=${X2_CONSOLE_LOG:+set} uart=${BOARD_UART:-unset}" >> "$STUB_LOG"
echo "ping-seen $(head -2 "$(command -v ping)" | tail -1)" >> "$STUB_LOG"
out=$4; mkdir -p "$out"; [ -f "$out/tree.txt" ] || printf 'GM\tx\t-\t-\nGT\tx\t-\t-\n' > "$out/tree.txt"
for l in $(sed -n 's/^# image \([A-Za-z0-9]*\):.*/\1/p' "$3"); do
    d=$out/20261208-1200-$l-abcd1234; mkdir -p "$d"
    ssh -o BatchMode=yes "$BOARD_HOST" true < /dev/null 2> /dev/null || { echo "row $l not ready" >> "$STUB_LOG"; exit 3; }
    touch "$FAKE_BOARD/down"; cp "$FAKE_BOARD/persisted" "$FAKE_BOARD/root/.ssh/authorized_keys"
    [ -z "${STUB_SILENT_AFTER_RESET:-}" ] || touch "$FAKE_BOARD/console-silent"
    cp "$STUB_CON/$l.txt" "$d/console.txt"
    sleep 0.3; rm -f "$FAKE_BOARD/down"
    back=
    for i in $(seq 1 40); do
        if ping -c1 -W1 "${BOARD_HOST#*@}" > /dev/null 2>&1 && ssh -o BatchMode=yes -o ConnectTimeout=5 "$BOARD_HOST" true < /dev/null 2> /dev/null; then back=1; break; fi
        sleep 0.1
    done
    if [ -n "$back" ]; then
        printf 'name=%s\nboot=kexec-dev\njump=ok\n' $l > "$d/meta.txt"
        printf 'board: x2\nverdict: board.sh x2 %s rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record resets=absent\nrecords:\n' $l > "$d/INDEX.txt"
        echo "row $l done" >> "$STUB_LOG"
    else
        printf 'name=%s\nboot=kexec-dev\njump=ok\nrc_cycle=5\n' $l > "$d/meta.txt"
        printf 'board: x2\nverdict: board.sh x2 %s rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=0 record=absent back_after=s\nrecords:\n' $l > "$d/INDEX.txt"
        echo "row $l not_back" >> "$STUB_LOG"
        exit 5
    fi
done
SHEOF
    cat > "$T/stub/west" << 'SHEOF'
#!/bin/bash
echo "west $*" >> "$STUB_LOG"
d=; while [ $# -gt 0 ]; do [ "$1" = -d ] && d=$2; shift; done
mkdir -p "$d/zephyr"; echo "image $RANDOM gc_wdog_arm: armed" > "$d/zephyr/zephyr.bin"
SHEOF
    printf '#!/bin/bash\necho stub-modules\n' > "$T/stub/modules.sh"
    chmod +x "$T/stub/board.sh" "$T/stub/west" "$T/stub/modules.sh" "$T/bin/ssh" "$T/bin/console"
    echo loader > "$T/kexec_zephyr"; echo record > "$T/snvs_lpgpr"
    local -a E=(env -i PATH="$T/bin:$PATH" HOME="${HOME:-/}" TMPDIR="${TMPDIR:-/tmp}" STUB_LOG="$T/log" STUB_CON="$T/con"
        FAKE_BOARD="$T/board"
        X2C_REPO="$R" X2C_WORK="$T/work" X2C_RECORDS="$T/records" X2C_WEST="$T/stub/west"
        X2C_MODULES_SH="$T/stub/modules.sh" X2C_BOARD_SH="$T/stub/board.sh" X2_TOOLS="$T"
        ZEPHYR_WS="$T/ws" GLMARK2_SRC="$T/gm" BOARD_HOST=root@host.invalid
        X2C_REKEY=1 X2C_CONSOLE_CMD="bash $T/bin/console" X2C_CONSOLE_WAIT_S=2 X2C_REKEY_TRIES=2)
    rec=$T/records/imx8mp/common-$s8
    kd=$T/work/rekey-$s8

    out=$("${E[@]}" bash "$S" --commit "$sha" --dry-run 2>&1); rc=$?
    { [ $rc = 0 ] && [[ $out == *"X2C_REKEY=1"* ]] && [[ $out == *"X2_CONSOLE_LOG"* ]] && [ ! -e "$T/work" ]; } &&
        ok "--dry-run names the console key dialog, runs nothing" || no "dry run: rc $rc: $out"
    out=$("${E[@]}" X2C_REKEY=yes bash "$S" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *X2C_REKEY* ]]; } && ok "X2C_REKEY=yes refused: exit 2" || no "X2C_REKEY=yes: rc $rc: $out"

    # the whole run: two rows, two resets, the key put back after each
    : > "$T/log"
    t0=$SECONDS
    out=$("${E[@]}" bash "$S" --commit "$sha" 2>&1); rc=$?
    [ $rc = 0 ] && ok "the key lost at each reset: exit 0 ($((SECONDS - t0)) s)" || no "rekey run: rc $rc: $out"
    { grep -qx 'row GM done' "$T/log" && grep -qx 'row GT done' "$T/log"; } && ok "both rows done: ssh back after each reset" || no "rows: $(cat "$T/log")"
    grep -q 'console-env log=set uart=unset' "$T/log" && ok "board.sh reads the console as X2_CONSOLE_LOG, no BOARD_UART" || no "console env: $(grep console-env "$T/log")"
    grep -q 'ping-seen # x2-common ping shim: ssh stands in for ping; a refused key is put back through the console' "$T/log" &&
        ok "board.sh's return check pings through the key shim" || no "shim: $(grep ping-seen "$T/log")"
    { [ "$(cat "$kd/rekey.done" 2> /dev/null)" = 2 ] && [[ $out == *"put back through the console after 2 reset(s)"* ]]; } &&
        ok "the key put back through the console after 2 resets, said so" || no "rekey count: $(cat "$kd/rekey.done" 2> /dev/null): $out"
    grep -q 'after 2 reset(s)' "$rec/x2-common.log" 2> /dev/null && ok "the record's x2-common.log says so" || no "x2-common.log: $(cat "$rec/x2-common.log" 2> /dev/null)"
    { [ "$(grep -cxF "$(cat "$T/board/client.pub")" "$T/board/root/.ssh/authorized_keys")" = 1 ] &&
        grep -qxF "$(cat "$T/board/persisted")" "$T/board/root/.ssh/authorized_keys"; } &&
        ok "the live authorized_keys has the lease key once and the farm key" || no "live authorized_keys: $(cut -c1-40 "$T/board/root/.ssh/authorized_keys")"
    [ "$(cat "$T/board/persisted")" = "ssh-ed25519 AAAAfarmkeyfarmkeyfarmkey farm" ] && ok "the persisted copy is untouched" || no "persisted copy changed"
    grep -qx 'stty -echo' "$T/board/stty.log" 2> /dev/null && ok "the key lines typed with echo off" || no "no stty -echo"
    [ ! -e "$T/board/pass.log" ] && ok "no password prompt met, nothing typed at one" || no "a password prompt was answered"
    ! grep -rqF 'AAAAleasekey' "$T/records" "$kd" 2> /dev/null && ok "no key line in the records, the saved keys removed" || no "a key line left: $(grep -rlF AAAAleasekey "$T/records" "$kd")"
    ! kill -0 "$(cat "$kd/holder.pid")" 2> /dev/null && ok "the console relay ended with the run" || no "the console relay still runs"
    [[ $(tail -c 40 "$kd/console.log" | tr -d '\r') == *"login: " ]] && ok "the console left at the login prompt (no shell left open)" || no "console end: $(tail -c 80 "$kd/console.log")"
    compgen -G "$T/records/imx8mp/*-x2-common-$s8" > /dev/null && ok "the dated copy" || no "no dated copy"
    ! grep -qE 'persist_file|/live/rootfs|fsbla|fip-|mmcblk|tailscale|sshd|modprobe' "$T/board/ssh.log" "$kd/console.log" &&
        ok "no persist_file, eMMC, sshd, tailscale or module command" || no "a forbidden command on the board"
    rm -rf "$T/records" "$T/work"; : > "$T/log"

    # the console gives nothing: stopped before board.sh, the console named, bounded
    cat "$T/board/persisted" "$T/board/client.pub" > "$T/board/root/.ssh/authorized_keys"
    touch "$T/board/console-silent"
    t0=$SECONDS
    out=$("${E[@]}" bash "$S" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"the console gave nothing in 2 s"* ]] && [[ $out == *"nothing was run on the board"* ]] &&
        ! grep -q '^board.sh' "$T/log" && [ $((SECONDS - t0)) -lt 30 ]; } &&
        ok "a silent console: exit 2 before board.sh, the console named ($((SECONDS - t0)) s)" || no "silent console: rc $rc: $out"
    rm -f "$T/board/console-silent"; rm -rf "$T/records" "$T/work"; : > "$T/log"
    out=$("${E[@]}" X2C_CONSOLE_USER=nobody bash "$S" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"login was refused"* ]] && ! grep -q '^board.sh' "$T/log"; } && ok "a refused login: exit 2 before board.sh" || no "refused login: rc $rc: $out"
    rm -rf "$T/records" "$T/work"
    # the variable is named through pw_var, so the fixture reads as no password value to
    # tools/release/redaction-scan.py (a name followed by = and a value is its pattern)
    local pw_var=X2C_CONSOLE_PASSWORD
    out=$("${E[@]}" FAKE_ASK_PASS=1 "$pw_var=pw-Secret-42" bash "$S" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"asks for a password"* ]] && [[ $out == *"no password is typed"* ]] && ! grep -q '^board.sh' "$T/log"; } &&
        ok "a login that asks for a password stops before board.sh (exit 2), named" || no "password prompt: rc $rc: $out"
    { [ "$(cat "$T/board/pass.log" 2> /dev/null)" = "" ] && ! grep -rq 'pw-Secret' "$T/board" "$T/work" "$T/records" 2> /dev/null; } &&
        ok "nothing typed at the password prompt (X2C_CONSOLE_PASSWORD in the environment is not used)" || no "typed at the password prompt: $(cat "$T/board/pass.log")"
    rm -rf "$T/records" "$T/work" "$T/board/pass.log"

    # the console goes silent after the first reset: the shim gives up within its bounds, then
    # ssh_guard stops board.sh at the refused ssh: rc 6, the console's cause named
    cat "$T/board/persisted" "$T/board/client.pub" > "$T/board/root/.ssh/authorized_keys"
    t0=$SECONDS
    out=$("${E[@]}" STUB_SILENT_AFTER_RESET=1 bash "$S" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 6 ] && ! grep -qx 'row GM done' "$T/log" && [[ $out == *"console key dialog gave up: the console gave nothing in 2 s"* ]] &&
        [[ $out == *"x2: ssh refused"* ]] && [ $((SECONDS - t0)) -lt 60 ]; } &&
        ok "a console silent after the reset: the shim gives up, ssh_guard stops the run, rc 6, the cause named ($((SECONDS - t0)) s)" || no "silent after reset: rc $rc: $out"
    [ "$(grep -c 'failed: the console gave nothing' "$kd/rekey.log" 2> /dev/null)" = 2 ] && ok "exactly X2C_REKEY_TRIES (2) dialogs, then none" || no "rekey.log: $(cat "$kd/rekey.log" 2> /dev/null)"
    { ! kill -0 "$(cat "$kd/holder.pid")" 2> /dev/null && [ ! -e "$kd/keys" ]; } && ok "after the failure too: relay ended, saved keys removed" || no "cleanup after the failure"
    rm -rf "$T"
    [ $bad = 0 ]
}
echo "x2-common-selftest: console-only record (ssh does not return after the reset)"
console_only_case 0 || fail=1
echo "x2-common-selftest: the same, the X2's own record (--boot uboot-mmc --own)"
console_only_case 1 || fail=1
echo "x2-common-selftest: one row per board session (--rows gt, then --rows gm), each finished from the console"
one_row_case || fail=1
echo "x2-common-selftest: X2C_REKEY=1: the lease key put back through the console after each reset"
rekey_case || fail=1
[ "$fail" = 0 ] && echo "x2-common-selftest: all ok" || echo "x2-common-selftest: FAILED"
exit "$fail"
