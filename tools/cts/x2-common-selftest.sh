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

console_only_case() {
    local T R sha s8 rec out rc n0 d bad=0
    ok() { printf '  ok    %s\n' "$1"; }
    no() { printf '  FAIL  %s\n' "$1"; bad=1; }
    T=$(mktemp -d "${TMPDIR:-/tmp}/x2common-con.XXXXXX") || return 1
    R=$T/repo
    mkdir -p "$R/tools/cts" "$T/stub" "$T/ws/zephyr" "$T/gm/src" "$T/con"
    git -C "$R" init -q -b main && git -C "$R" config user.email t@t && git -C "$R" config user.name t
    cp "$HERE/common-tally.py" "$HERE/console-redact.py" "$R/tools/cts/"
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
for l in GM GT; do
    if ls -d "$out"/*-$l-* > /dev/null 2>&1; then echo "skip $l" >> "$STUB_LOG"; continue; fi
    echo "row $l" >> "$STUB_LOG"
    d=$out/20261202-1200-$l-$(sha256sum "$TREE_IMAGE_DIR/$l/zephyr/zephyr.bin" | cut -c1-8); mkdir -p "$d"
    printf 'name=%s\nboot=kexec-dev\nt_reboot=1\njump=ok\nlost=4\nrc_cycle=5\n' $l > "$d/meta.txt"
    printf 'board: x2\nverdict: board.sh x2 %s rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=0 record=absent back_after=s\nrecords:\n' $l > "$d/INDEX.txt"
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
    rec=$T/records/imx8mp/common-$s8
    : > "$T/log"

    out=$("${E[@]}" bash "$S" --commit "$sha" --continue 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"no earlier record"* ]]; } && ok "--continue without an earlier record: exit 2" || no "--continue first: rc $rc: $out"
    out=$("${E[@]}" bash "$S" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 5 ] && [[ $out == *"--continue"* ]]; } && ok "GM finished from the console, GT not run: exit 5, --continue named" || no "first run: rc $rc: $out"
    d=$(ls -d "$rec"/*-GM-* 2> /dev/null | head -1)
    grep -qx 'snvs=not read, ssh did not return after reset' "$d/meta.txt" 2> /dev/null && grep -q '^console_only=1 ' "$d/meta.txt" &&
        ok "GM meta.txt: snvs not read, console_only=1" || no "GM meta.txt: $(cat "$d/meta.txt" 2> /dev/null)"
    ! ls -d "$T"/records/imx8mp/*-x2-common-"$s8" > /dev/null 2>&1 && ok "no dated copy of a record without GT" || no "a dated copy of the GM-only record"
    out=$("${E[@]}" bash "$S" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *exists* ]]; } && ok "without --continue the kept record is never overwritten" || no "rerun: rc $rc: $out"
    n0=$(grep -c '^west ' "$T/log")
    out=$("${E[@]}" bash "$S" --commit "$sha" --continue 2>&1); rc=$?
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
    ls -d "$T"/records/imx8mp/*-x2-common-"$s8" > /dev/null 2>&1 && grep -qx 'measured-on: armadillo-x2' "$rec/measured-on" &&
        ok "dated copy and measured-on marker" || no "dated copy or marker"
    out=$(python3 -I "$HERE/common-row.py" "$rec" 2>&1); rc=$?
    { [ $rc = 0 ] && [[ $out == *"VERDICT: pass"* ]] && [[ $out == *"console-only GM run"* ]] && [[ $out == *"console-only GT run"* ]] &&
        [[ $out == *"verdict=not_back (console-only)"* ]]; } && ok "common-row.py accepts the console-only record and says so" || no "common-row.py: rc $rc: $out"
    rm -rf "$T"
    [ $bad = 0 ]
}
echo "x2-common-selftest: console-only record (ssh does not return after the reset)"
console_only_case || fail=1
[ "$fail" = 0 ] && echo "x2-common-selftest: all ok" || echo "x2-common-selftest: FAILED"
exit "$fail"
