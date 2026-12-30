#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The X2 scene runner without a board. Host only.
# gate-row: row: tools   x2-glmark2-scenes-selftest.sh (the X2 glmark2 scene runner, dry run and collect)
# gate-row: run: no_board_env bash tools/cts/x2-glmark2-scenes-selftest.sh
#
#   tools/cts/x2-glmark2-scenes-selftest.sh
#
# Host-only checks of tools/cts/x2-glmark2-scenes.sh with a stub board.sh,
# west, zephyr-modules.sh and yakogl-tools, in a scratch git repository. No
# board, no network, nothing outside the scratch directory is written.
# The --collect mode (an earlier jump's record, no jump) is checked on a record
# directory made here, its --fetch against stub ssh and scp.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
SCRIPT=$HERE/x2-glmark2-scenes.sh
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
check()  { case "$3" in *"$2"*) ok "$1" ;; *) bad "$1: wanted '$2' in: $3" ;; esac; }
absent() { case "$3" in *"$2"*) bad "$1: found '$2' in: $3" ;; *) ok "$1" ;; esac; }
rc_is()  { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1: rc $3, wanted $2"; fi; }

T=$(mktemp -d "${TMPDIR:-/tmp}/x2gm-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT

# ---- the stubs -------------------------------------------------------------------
S=$T/stub
mkdir -p "$S"
cat > "$S/board.sh" <<'EOF'
#!/bin/bash
# stub board.sh: logs its arguments and the variables that must not leak,
# prints a verdict line shaped as the real one's
echo "args=$* SEL=${SEL-unset} NNW=${NETBOOT_NO_WATCHDOG-unset} UART=${BOARD_UART-unset}" >> "$STUB_LOG"
# the record directory as board.sh names it: <logdir>/<YYYYMMDD-HHMM>-<name>-<sha8 of the image>
a=("$@"); [ "${a[0]}" = --dry-run ] && a=("${a[@]:1}")
echo "rd=${a[3]}/$(date +%Y%m%d-%H%M)-${a[4]-x}-$(sha256sum "${a[2]}" | cut -c1-8)" >> "$STUB_LOG"
# STUB_CONSOLE: the run's console.txt, as board.sh writes it from X2_CONSOLE_LOG
if [ -n "${STUB_CONSOLE-}" ] && [ "$1" != --dry-run ]; then
    d=${a[3]}/$(date +%Y%m%d-%H%M)-${a[4]-x}-$(sha256sum "${a[2]}" | cut -c1-8)
    mkdir -p "$d" && cp "$STUB_CONSOLE" "$d/console.txt"
fi
[ "$1" = --dry-run ] && { echo "DRY host\$ would run"; exit 0; }
name=${5:-x}
rc=0 verdict=done rec=absent
case "${SEL-}" in
0x1000) rec=594b0c00,09c40064,00000000 ;;
0x1001) rec=594b0c01,00020001,00040003 ;;
0x1003) rec=594b0c03,00020001,00040003 ;;
0x1004) rec=594b0c04,00020001,00040003 ;;
"") rec=53450012,0000002a,20000000 ;;
esac
if [ "${STUB_FAIL_SEL-}" = "${SEL-}" ] && [ -n "${STUB_FAIL_SEL+x}" ]; then rc=5 verdict=no_record rec=absent; fi
echo "board.sh x2 $name rc=$rc verdict=$verdict boot=kexec-dev DEV boot_verdict=- result=none resets=0 record=$rec back_after=60s"
exit $rc
EOF
cat > "$S/west" <<'EOF'
#!/bin/bash
echo "west $*" >> "$STUB_LOG"
d=
while [ $# -gt 0 ]; do [ "$1" = -d ] && d=$2; shift; done
mkdir -p "$d/zephyr"
if [ -n "${STUB_NO_MARKER-}" ]; then echo "image" > "$d/zephyr/zephyr.bin"; else echo "image gc_wdog_arm: armed" > "$d/zephyr/zephyr.bin"; fi
EOF
cat > "$S/modules.sh" <<'EOF'
#!/bin/bash
echo stub-modules
EOF
cat > "$S/ytools" <<'EOF'
#!/bin/bash
# record --words 3 w0 w1 w2
[ "$1" = record ] || exit 2
shift 3
w0=$((16#$1)) w1=$((16#$2)) w2=$((16#$3))
if [ $((w0 >> 8)) = $((0x594b0c)) ]; then
    echo "experiment 0 page $((w0 & 7)): $((w1 & 0xffff)) $((w1 >> 16)) $((w2 & 0xffff)) $((w2 >> 16)) n/a n/a"
else
    echo "GLMARK2 record $1 $2 $3"
fi
EOF
chmod +x "$S"/*

# ---- a scratch repository: main, and a branch off it ----------------------------------
R=$T/repo
git init -q "$R"
git -C "$R" config user.email t@example.com
git -C "$R" config user.name t
mkdir -p "$R/driver/samples/zephyr/glmark2/src"
printf '#define GM_PERF_PAGES 4u\n' > "$R/driver/samples/zephyr/glmark2/src/gm_perf_page.h"
git -C "$R" add -A
git -C "$R" commit -q -m one
git -C "$R" branch -M main
MAIN1=$(git -C "$R" rev-parse HEAD)
git -C "$R" checkout -q -b topic
echo x > "$R/x"
git -C "$R" add x
git -C "$R" commit -q -m topic-only
git -C "$R" checkout -q main

export STUB_LOG=$T/calls.log
export X2SC_REPO=$R X2SC_MAIN_REF=main X2SC_BOARD_SH=$S/board.sh X2SC_WEST=$S/west
export X2SC_MODULES_SH=$S/modules.sh X2SC_YAKOGL_TOOLS=$S/ytools
export ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/gm
mkdir -p "$ZEPHYR_WS" "$GLMARK2_SRC"
# a caller that has these set must not get them through
export NETBOOT_NO_WATCHDOG=1 BOARD_UART=host:1234

run() { : > "$STUB_LOG"; out=$(bash "$SCRIPT" "$@" 2>&1); rc=$?; }

# ---- the table of a good run -----------------------------------------------------------
run "$T/o1" terrain
rc_is "good run: exit 0" 0 "$rc"
check "table header" "scene	commit	selector	verdict line	record words	decoded	ms/frame" "$out"
check "table: no-selector row" "terrain	${MAIN1:0:8}	none	board.sh x2 terrain-nosel rc=0 verdict=done" "$out"
check "table: page 0 row, decoded v0..v3" "page 0: v0=100 v1=2500 v2=0 v3=0" "$out"
check "table: page 0 ms a frame (2500 us)" "2.500" "$out"
check "table: page 1 row, record words" "594b0c01 00020001 00040003" "$out"
check "table: page 1 decoded" "page 1: v0=1 v1=2 v2=3 v3=4" "$out"
absent "no page 4 row when the sample has 4 pages" "0x1004" "$out"
n=$(grep -c 'x2 run' "$STUB_LOG")
[ "$n" = 4 ] && ok "four runs: no selector, 0x1000, 0x1001, 0x1003" || bad "runs: $n"
check "west: -b scene in the arguments" 'CONFIG_GLMARK2_ARGS="-b terrain"' "$(cat "$STUB_LOG")"
check "west: the X2 board" "armadillo_x2/mimx8ml8/a53" "$(cat "$STUB_LOG")"
log=$(cat "$STUB_LOG")
absent "NETBOOT_NO_WATCHDOG never passed on" "NNW=1" "$log"
absent "BOARD_UART never passed on" "UART=host" "$log"
check "SEL set for a page run" "SEL=0x1003" "$log"
check "SEL unset for the plain run" "args=x2 run" "$(grep 'SEL=unset' "$STUB_LOG" | head -1)"
[ -s "$T/o1/table.tsv" ] && ok "table.tsv written" || bad "table.tsv missing"

# ---- page 4 when the sample has it ---------------------------------------------------
printf '#define GM_PERF_PAGES 5u\n' > "$R/driver/samples/zephyr/glmark2/src/gm_perf_page.h"
git -C "$R" commit -q -am five-pages
MAIN2=$(git -C "$R" rev-parse HEAD)
run "$T/o2" shadow refract
rc_is "page 4: exit 0" 0 "$rc"
check "page 4: 0x1004 row" "0x1004" "$out"
n=$(grep -c 'x2 run' "$STUB_LOG")
[ "$n" = 10 ] && ok "two scenes, five runs each" || bad "runs: $n"
check "second scene row" "refract	${MAIN2:0:8}	0x1004" "$out"
# --commit of the older main commit
run --commit "$MAIN1" "$T/o3" terrain
rc_is "--commit on main: exit 0" 0 "$rc"
absent "--commit: the old sample has no page 4" "0x1004" "$out"
check "--commit: the commit shown" "${MAIN1:0:8}" "$out"

# ---- refusals ----------------------------------------------------------------------
git -C "$R" checkout -q topic
run "$T/o4" terrain
rc_is "HEAD not on origin/main: refused (exit 3)" 3 "$rc"
check "not on main: the message" "not an ancestor of main" "$out"
[ ! -s "$STUB_LOG" ] && ok "not on main: no build, no board call" || bad "not on main: stub was called: $(cat "$STUB_LOG")"
run --commit "$(git -C "$R" rev-parse topic)" "$T/o4b" terrain
rc_is "--commit not on main: refused" 3 "$rc"
git -C "$R" checkout -q main

echo dirty >> "$R/driver/samples/zephyr/glmark2/src/gm_perf_page.h"
run "$T/o5" terrain
rc_is "tracked changes: refused" 3 "$rc"
git -C "$R" checkout -q -- .

STUB_NO_MARKER=1 run "$T/o6" terrain
rc_is "no watchdog marker: refused (exit 3)" 3 "$rc"
check "no marker: the message" "gc_wdog_arm: armed" "$out"
absent "no marker: board.sh never called" "x2 run" "$(cat "$STUB_LOG")"

run "$T/o7"
rc_is "no scene: usage (exit 2)" 2 "$rc"
run "$T/o7" 'bad scene;rm'
rc_is "odd scene name: refused" 2 "$rc"

# ---- dry-run ------------------------------------------------------------------------
run --dry-run "$T/o8" terrain
rc_is "dry-run: exit 0" 0 "$rc"
check "dry-run: the image is built" "west build" "$(cat "$STUB_LOG")"
n=$(grep -c 'x2 run' "$STUB_LOG")
nd=$(grep -c 'args=--dry-run x2 run ' "$STUB_LOG")
[ "$n" = 5 ] && [ "$nd" = 5 ] && ok "dry-run: every board.sh call carries --dry-run" || bad "dry-run: $nd of $n calls"
check "dry-run: table still printed" "terrain	${MAIN2:0:8}	0x1000" "$out"

# ---- --conf: an allowlist, a tag in the commit column and the directory ------------------
run --dry-run --conf CONFIG_GLMARK2_GC_TILED_RT=y "$T/o10" terrain
rc_is "--conf accepted key: exit 0" 0 "$rc"
check "--conf: -D passed to west build" "-DCONFIG_GLMARK2_GC_TILED_RT=y" "$(grep '^west' "$STUB_LOG")"
check "--conf: commit column carries +tiled_rt" "terrain	${MAIN2:0:8}+tiled_rt	0x1000" "$out"
[ -d "$T/o10/terrain-tiled_rt" ] && ok "--conf: record dir suffixed" || bad "--conf: no $T/o10/terrain-tiled_rt"
run --dry-run "$T/o10" terrain
absent "no --conf: no -D of the knob" "GC_TILED_RT" "$(grep '^west' "$STUB_LOG")"
absent "no --conf: plain commit column" "+tiled_rt" "$out"
[ -d "$T/o10/terrain" ] && ok "off and on runs share one outdir" || bad "no plain record dir beside the tagged one"
run --dry-run --conf CONFIG_GLMARK2_GC_TILED_RT=y --conf CONFIG_GLMARK2_GC_TILED_RT=n "$T/o11" terrain
check "--conf repeated: both passed" "-DCONFIG_GLMARK2_GC_TILED_RT=n" "$(grep '^west' "$STUB_LOG")"
run --dry-run --conf CONFIG_GLMARK2_FRAME_DUMP=y "$T/o12" terrain
rc_is "--conf key outside the allowlist: refused (exit 2)" 2 "$rc"
check "--conf refusal: the message" "not in the allowlist" "$out"
[ ! -s "$STUB_LOG" ] && ok "--conf refused: no build, no board call" || bad "--conf refused: stub was called"
run --dry-run --conf 'CONFIG_GLMARK2_GC_TILED_RT=y;x' "$T/o12" terrain
rc_is "--conf odd value: refused" 2 "$rc"
run --dry-run --conf "$T/o12" terrain
rc_is "--conf without KEY=VAL: refused" 2 "$rc"

# ---- the board does not come back: stop, no retry -----------------------------------------
STUB_FAIL_SEL=0x1001 run "$T/o9" terrain refract
rc_is "board not back: exit 5" 5 "$rc"
check "board not back: the message" "needs a person" "$out"
n=$(grep -c 'x2 run' "$STUB_LOG")
[ "$n" = 3 ] && ok "stopped at the failing run: 3 board calls (no retry, no further selector, no next scene)" || bad "board calls: $n"
check "the failed row is in the table" "terrain	${MAIN2:0:8}	0x1001" "$out"
absent "next scene never built" "refract" "$(grep '^west' "$STUB_LOG")"

# ---- session A's run sheet (docs/notes/gc-tiled-wire.md, "The invocations") ---------------------
# Every line of the sheet, SHA the main tip, <outdir> outside the tree. rc 0 is the script
# accepting the arguments; the logged west line is the image's build options; the stub
# board.sh's rd= line is the record directory name the real one derives (board.sh, RD=).
SHA=$MAIN2
SH8=${MAIN2:0:8}
SA=$T/sa
sheet() { # <label> <args...>: one line of the sheet is accepted
    local label=$1
    shift
    run "$@"
    rc_is "sheet: $label: accepted" 0 "$rc"
}
sheet 'dry-run, off, terrain shadow refract' --dry-run --commit "$SHA" "$SA/dry" terrain shadow refract
w=$(grep '^west' "$STUB_LOG")
[ "$(grep -c '^west' "$STUB_LOG")" = 3 ] && ok "sheet: dry off: three images" || bad "sheet: dry off: west calls"
absent "sheet: dry off: no knob in any image" "GC_TILED_RT" "$w"
check "sheet: dry off: commit column" "shadow	$SH8	0x1000" "$out"
absent "sheet: dry off: no +tiled_rt" "+tiled_rt" "$out"
sheet 'dry-run, on, terrain shadow refract' --dry-run --commit "$SHA" --conf CONFIG_GLMARK2_GC_TILED_RT=y "$SA/dry" terrain shadow refract
[ "$(grep -c -- '-DCONFIG_GLMARK2_GC_TILED_RT=y' "$STUB_LOG")" = 3 ] && ok "sheet: dry on: knob in all three images" || bad "sheet: dry on: knob"
for sc in terrain shadow refract; do
    check "sheet: dry on: $sc commit column" "$sc	$SH8+tiled_rt	0x1000" "$out"
    if [ -d "$SA/dry/$sc-tiled_rt" ] && [ -d "$SA/dry/$sc" ]; then ok "sheet: $sc off and on directories share the outdir"; else bad "sheet: $sc directories"; fi
done
for sc in terrain shadow refract; do
    for arm in off on; do
        if [ $arm = on ]; then sheet "$sc on" --commit "$SHA" --conf CONFIG_GLMARK2_GC_TILED_RT=y "$SA/run" "$sc"
        else sheet "$sc off" --commit "$SHA" "$SA/run" "$sc"; fi
        log=$(cat "$STUB_LOG")
        d=$sc
        [ $arm = on ] && d=$sc-tiled_rt
        check "sheet: $sc $arm: scene argument of the image" "CONFIG_GLMARK2_ARGS=\"-b $sc\"" "$log"
        check "sheet: $sc $arm: X2 board" "armadillo_x2/mimx8ml8/a53" "$log"
        if [ $arm = on ]; then
            check "sheet: $sc on: image built with the knob" "-DCONFIG_GLMARK2_GC_TILED_RT=y" "$(grep '^west' "$STUB_LOG")"
            check "sheet: $sc on: commit column" "$SH8+tiled_rt" "$out"
        else
            absent "sheet: $sc off: image without the knob" "GC_TILED_RT" "$(grep '^west' "$STUB_LOG")"
            absent "sheet: $sc off: commit column" "+tiled_rt" "$out"
        fi
        [ "$(grep -c '^rd=' "$STUB_LOG")" = 5 ] && ok "sheet: $sc $arm: five runs (none, 0x1000, 0x1001, 0x1003, 0x1004)" || bad "sheet: $sc $arm: runs"
        if grep -Eq "^rd=$SA/run/$d/[0-9]{8}-[0-9]{4}-$sc-nosel-[0-9a-f]{8}\$" "$STUB_LOG"; then
            ok "sheet: $sc $arm: record dir <logdir>/<YYYYMMDD-HHMM>-<name>-<sha8>"
        else bad "sheet: $sc $arm: record dir: $(grep '^rd=' "$STUB_LOG" | head -1)"; fi
        absent "sheet: $sc $arm: NETBOOT_NO_WATCHDOG never set" "NNW=1" "$log"
    done
done
# the sheet reads <sha8> as the commit's; board.sh's is the image's sha256 (a mismatch of the note)
absent "sheet: the record dir's sha8 is the image's, not the commit's" "-nosel-$SH8" "$(grep '^rd=' "$STUB_LOG")"
# the gl_test boots, as the sheet writes them: the two unsets, SEL, the image, logdir and name
echo "image gc_wdog_arm: armed" > "$T/gt.bin"
for c in 3:gt-case3-off 3:gt-case3-on 44:gt-case44-off 44:gt-case44-on 25:gt-case169-off 25:gt-case169-on; do
    : > "$STUB_LOG"
    env -u NETBOOT_NO_WATCHDOG -u BOARD_UART SEL="${c%%:*}" "$S/board.sh" x2 run "$T/gt.bin" "$SA/gt" "${c#*:}" > /dev/null 2>&1
    check "sheet: SEL=${c%%:*} ${c#*:}: selector, name, no leaks" "args=x2 run $T/gt.bin $SA/gt ${c#*:} SEL=${c%%:*} NNW=unset UART=unset" "$(cat "$STUB_LOG")"
    if [[ ${c#*:} =~ ^[A-Za-z0-9_-]+$ ]]; then ok "sheet: name ${c#*:} passes board.sh's name rule"; else bad "name ${c#*:}"; fi
done
# the gl_test images, DRYRUN=1 (needs no variable): first case 0 for cases 3 and 44, 144 for 169
GB=$HERE/imx8mp-gltest-build.sh
for img in gt0:0 gt144:144; do
    for arm in off on; do
        args=()
        [ $arm = on ] && args=(-DCONFIG_GL_TEST_GC_TILED_RT=y)
        out=$(IMX8MP_BOARD=x2 DRYRUN=1 bash "$GB" "${img%%:*}-$arm" "${img#*:}" ${args[@]+"${args[@]}"} 2>&1)
        rc=$?
        rc_is "sheet: gl_test ${img%%:*} $arm: accepted" 0 "$rc"
        check "sheet: gl_test ${img%%:*} $arm: X2 board" "armadillo_x2/mimx8ml8/a53" "$out"
        check "sheet: gl_test ${img%%:*} $arm: first case" "CONFIG_GC_GL_TEST_SWEEP_FIRST=${img#*:}" "$out"
        check "sheet: gl_test ${img%%:*} $arm: watchdog option" "CONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$out"
        if [ $arm = on ]; then check "sheet: gl_test ${img%%:*} on: knob" "CONFIG_GL_TEST_GC_TILED_RT=y" "$out"
        else absent "sheet: gl_test ${img%%:*} off: no knob" "GC_TILED_RT" "$out"; fi
    done
done

# ---- --collect: an earlier jump's record, no build, no board.sh, no jump ---------------------
# The fixture is made here: an <outdir> as a normal run leaves it (a scene directory with
# board.sh's run directories, build/<scene>/zephyr/zephyr.bin, table.tsv), and the ssh and
# scp stubs --fetch is pointed at. No board, no network.
C=$T/collect
mkdir -p "$C/terrain" "$C/build/terrain/zephyr" "$C/shadow-tiled_rt" "$C/build/shadow-tiled_rt/zephyr"
echo "image one gc_wdog_arm: armed" > "$C/build/terrain/zephyr/zephyr.bin"
echo "image two, no marker" > "$C/build/shadow-tiled_rt/zephyr/zephyr.bin"
ISHA=$(sha256sum "$C/build/terrain/zephyr/zephyr.bin" | cut -d' ' -f1)
JSHA=$(sha256sum "$C/build/shadow-tiled_rt/zephyr/zephyr.bin" | cut -d' ' -f1)
TJUMP=$(($(date +%s) - 400))
mkrun() { # <scene dir> <HHMM> <name> <image sha256> <sel or ''> <verdict line or ''> [snvs words]
    local d=$C/$1/20261127-$2-$3-${4:0:8}
    mkdir -p "$d"
    {
        echo "board=x2"
        echo "board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP"
        echo "boot=kexec-dev"
        echo "name=$3"
        echo "image=zephyr.bin"
        echo "image_sha256=$4"
        echo "rec0=00000000 0000${5#0x} 00000000"
        [ -z "$5" ] || echo "sel=$5"
        echo "t_reboot=$TJUMP"
        echo "jump=ok"
    } > "$d/meta.txt"
    [ -z "$6" ] || printf 'board: x2\nverdict: %s\nrecords:\n' "$6" > "$d/INDEX.txt"
    [ -z "${7-}" ] || echo "$7" > "$d/snvs.txt"
    RUN=$d
}
NB="rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)"
mkrun terrain 0954 terrain-nosel "$ISHA" "" "board.sh x2 terrain-nosel rc=0 verdict=done boot=kexec-dev DEV boot_verdict=- result=none resets=0 record=53450012,0000002a,20000000 back_after=60s"
R_NOSEL=$RUN
mkrun terrain 0956 terrain-p0 "$ISHA" 0x1000 "board.sh x2 terrain-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=- result=none resets=0 record=594b0c00,09c40064,00000000 back_after=61s"
R_P0=$RUN
mkrun terrain 0958 terrain-p1 "$ISHA" 0x1001 "board.sh x2 terrain-p1 $NB"
R_P1=$RUN
mkrun shadow-tiled_rt 1003 shadow-p0 "$JSHA" 0x1000 "board.sh x2 shadow-p0 $NB" "594b0c00 1b580064 00000000"
R_S0=$RUN
printf 'scene\tcommit\tselector\tverdict line\trecord words\tdecoded\tms/frame\nterrain\t0123abcd\t0x1000\t%s\t594b0c00 09c40064 00000000\t-\t2.500\n' \
    "$(sed -n 's/^verdict: //p' "$R_P0/INDEX.txt")" > "$C/table.tsv"
TABLE_SUM=$(sha256sum "$C/table.tsv")
cat > "$S/ssh" <<'STUB'
#!/bin/bash
# stub ssh: the last argument is the board's command
cmd=${!#}
echo "ssh $cmd" >> "$STUB_LOG"
case $cmd in
*/proc/uptime*)
    echo "${STUB_UP:-300}.52"
    date +%s
    [ -z "${STUB_LEASE-}" ] || echo $(($(date +%s) + STUB_LEASE))
    ;;
*snvs_lpgpr*)
    # shellcheck disable=SC2086  # three words
    printf '0x30370090: 0x00000007\n0x30370094: 0x%s\n0x30370098: 0x%s\n0x3037009c: 0x%s\n' ${STUB_LPGPR:-594b0c01 00020001 00040003}
    ;;
esac
STUB
cat > "$S/scp" <<'STUB'
#!/bin/bash
echo "scp $*" >> "$STUB_LOG"
STUB
chmod +x "$S/ssh" "$S/scp"
mkdir -p "$T/x2tools"
echo tool > "$T/x2tools/snvs_lpgpr"
export X2SC_SSH=$S/ssh X2SC_SCP=$S/scp X2_TOOLS=$T/x2tools
# collect: no workspace, no glmark2 checkout, no board in the environment; collect_b: a board named
collect() { : > "$STUB_LOG"; out=$(cd "$T" && env -u ZEPHYR_WS -u GLMARK2_SRC -u BOARD_HOST bash "$SCRIPT" "$@" 2>&1); rc=$?; }
collect_b() { : > "$STUB_LOG"; out=$(cd "$T" && env -u ZEPHYR_WS -u GLMARK2_SRC BOARD_HOST=root@board.invalid bash "$SCRIPT" "$@" 2>&1); rc=$?; }

# one run directory whose record came back: the row of the normal table, from the files alone
collect --collect "$R_P0"
rc_is "collect: a done run: exit 0 (no ZEPHYR_WS, no GLMARK2_SRC, no BOARD_HOST)" 0 "$rc"
check "collect: the header is the normal table's" "scene	commit	selector	verdict line	record words	decoded	ms/frame" "$out"
check "collect: the row, scene/commit/selector from the outdir's table.tsv, the verdict line verbatim" \
    "terrain	0123abcd	0x1000	board.sh x2 terrain-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=- result=none resets=0 record=594b0c00,09c40064,00000000 back_after=61s	594b0c00 09c40064 00000000	page 0: v0=100 v1=2500 v2=0 v3=0	2.500" "$out"
check "collect: where the words came from" "collect: 20261127-0956-terrain-p0-${ISHA:0:8}: record words: the verdict line's record=" "$out"
check "collect: the watchdog check" "collect: 20261127-0956-terrain-p0-${ISHA:0:8}: gc_wdog_arm: armed (the run's image, sha256 ${ISHA:0:8})" "$out"
if [ ! -s "$STUB_LOG" ]; then ok "collect: no west, no board.sh, no ssh"; else bad "collect: a stub was called: $(cat "$STUB_LOG")"; fi

# a run with no table row: the name's scene, image:<sha8>, no ms for the plain run
collect --collect "$R_NOSEL"
check "collect: no table row: image:<sha8> in the commit column, selector none" \
    "terrain	image:${ISHA:0:8}	none	board.sh x2 terrain-nosel rc=0 verdict=done" "$out"
check "collect: the plain run's record decoded, ms '-'" "GLMARK2 record 53450012 0000002a 20000000	-" "$out"
collect --collect "$R_NOSEL" --commit 0123abcd4567
check "collect --commit: the commit column's text" "terrain	0123abcd	none	board.sh x2 terrain-nosel" "$out"
collect --collect "$R_NOSEL" --commit HEAD
rc_is "collect --commit: not hex: usage (exit 2)" 2 "$rc"

# the not_back run of the note: without --fetch the line as it stands, no words, exit 0
collect --collect "$R_P1"
rc_is "collect: not_back run: exit 0 (the stop was the earlier turn's)" 0 "$rc"
check "collect: not_back: the verdict line verbatim, no words" "terrain	image:${ISHA:0:8}	0x1001	board.sh x2 terrain-p1 $NB	-	-	-" "$out"
absent "collect: not_back: no shell error for the absent snvs.txt" "No such file" "$out"
check "collect: not_back: points at --fetch" "record words: none (the record has no words; --fetch reads the board's)" "$out"
if [ ! -s "$STUB_LOG" ]; then ok "collect: without --fetch no ssh"; else bad "collect: ssh without --fetch"; fi

# --fetch: LPGPR1..3 over ssh, a read only
collect_b --collect "$R_P1" --fetch
rc_is "collect --fetch: exit 0" 0 "$rc"
check "collect --fetch: the row with the board's words, decoded" \
    "terrain	image:${ISHA:0:8}	0x1001	board.sh x2 terrain-p1 $NB	594b0c01 00020001 00040003	page 1: v0=1 v1=2 v2=3 v3=4	-" "$out"
check "collect --fetch: the source line" "record words: LPGPR1..3 read from the board now (no jump, no reboot)" "$out"
log=$(cat "$STUB_LOG")
absent "collect --fetch: no kexec on the board" "kexec" "$log"
absent "collect --fetch: no reboot" "reboot" "$log"
absent "collect --fetch: no register write" "snvs_lpgpr write" "$log"
absent "collect --fetch: no register clear" "snvs_lpgpr clear" "$log"
absent "collect --fetch: no board.sh" "args=" "$log"
absent "collect --fetch: no west" "west " "$log"
check "collect --fetch: the tool copied into a fresh tmpfs directory" "scp -q -o BatchMode=yes -o ConnectTimeout=15 $T/x2tools/snvs_lpgpr root@board.invalid:/tmp/yakogl-collect." "$log"
check "collect --fetch: the copy removed" "rm -rf /tmp/yakogl-collect." "$log"
absent "collect --fetch: the board's name is not printed" "board.invalid" "$out"
if [ "$(sha256sum "$C/table.tsv")" = "$TABLE_SUM" ] && [ ! -e "$R_P1/snvs.txt" ]; then ok "collect: the record and the outdir are not written"; else bad "collect: wrote into the record"; fi
# a page-0 fetch gives ms a frame
mkrun terrain 0959 terrain-p0 "$ISHA" 0x1000 "board.sh x2 terrain-p0 $NB"
R_F0=$RUN
STUB_LPGPR="594b0c00 1b580064 00000000" collect_b --collect "$R_F0" --fetch
check "collect --fetch: page 0: ms a frame (7000 us)" "page 0: v0=100 v1=7000 v2=0 v3=0	7.000" "$out"
STUB_LPGPR="00000000 00001000 00000000" collect_b --collect "$R_F0" --fetch
check "collect --fetch: the cleared record is named" "equal to the cleared record (rec0): the image stored none" "$out"
rm -rf "$R_F0"
# refusals of --fetch: nothing read, the table still printed, exit 4
STUB_UP=5000 collect_b --collect "$R_P1" --fetch
rc_is "collect --fetch: a boot older than the jump: exit 4" 4 "$rc"
check "collect --fetch: older boot: the message" "not the boot that ended this run" "$out"
absent "collect --fetch: older boot: the tool never ran" "snvs_lpgpr" "$(cat "$STUB_LOG")"
check "collect --fetch: older boot: the row still printed, no words" "board.sh x2 terrain-p1 $NB	-	-	-" "$out"
sed -i "s/^t_reboot=.*/t_reboot=$(($(date +%s) - 9000))/" "$R_P1/meta.txt"
STUB_UP=300 collect_b --collect "$R_P1" --fetch
rc_is "collect --fetch: a boot long after the jump (a later run's): exit 4" 4 "$rc"
absent "collect --fetch: later boot: the tool never ran" "snvs_lpgpr" "$(cat "$STUB_LOG")"
sed -i "s/^t_reboot=.*/t_reboot=$TJUMP/" "$R_P1/meta.txt"
STUB_LEASE=600 collect_b --collect "$R_P1" --fetch
rc_is "collect --fetch: a lease held: exit 4" 4 "$rc"
check "collect --fetch: lease: the message" "a run holds the board's lease" "$out"
absent "collect --fetch: lease: the tool never ran" "snvs_lpgpr" "$(cat "$STUB_LOG")"
sed -i '/^jump=ok$/d' "$R_P1/meta.txt"
collect_b --collect "$R_P1" --fetch
rc_is "collect --fetch: a run that never jumped: exit 4" 4 "$rc"
if [ ! -s "$STUB_LOG" ]; then ok "collect --fetch: never jumped: no ssh at all"; else bad "collect --fetch: never jumped: ssh ran"; fi
echo "jump=ok" >> "$R_P1/meta.txt"
collect --collect "$R_P1" --fetch
rc_is "collect --fetch without BOARD_HOST: usage (exit 2)" 2 "$rc"
collect_b --collect "$R_P1" --fetch --dry-run
check "collect --fetch --dry-run: the commands shown" "DRY board\$ /tmp/yakogl-collect." "$out"
if [ ! -s "$STUB_LOG" ]; then ok "collect --fetch --dry-run: no ssh"; else bad "collect --fetch --dry-run: ssh ran"; fi
collect --collect "$R_P1" --dry-run
rc_is "collect --dry-run without --fetch: usage (exit 2)" 2 "$rc"

# a scene directory built with the knob: the tag, snvs.txt, and an image without the marker
collect --collect "$R_S0" --commit 0123abcd
rc_is "collect: an image without the marker: exit 3" 3 "$rc"
check "collect: the marker's absence is named" "gc_wdog_arm: MISSING (the run's image, sha256 ${JSHA:0:8}, has no 'gc_wdog_arm: armed')" "$out"
check "collect: +tiled_rt from the scene directory, words from snvs.txt, ms a frame" \
    "shadow	0123abcd+tiled_rt	0x1000	board.sh x2 shadow-p0 $NB	594b0c00 1b580064 00000000	page 0: v0=100 v1=7000 v2=0 v3=0	7.000" "$out"
check "collect: the snvs.txt source line" "record words: the run's snvs.txt" "$out"
# --image: another file than the run's is not taken for it; the run's own is
collect --collect "$R_S0" --image "$C/build/terrain/zephyr/zephyr.bin"
rc_is "collect --image: not the run's image: exit 4" 4 "$rc"
check "collect --image: the sha256 difference is named" "not checked (the image there has sha256 ${ISHA:0:8}, the run's is ${JSHA:0:8})" "$out"
cp "$C/build/terrain/zephyr/zephyr.bin" "$T/moved.bin"
mv "$C/build/terrain" "$C/build/terrain.away"
collect --collect "$R_P0"
rc_is "collect: the image gone: exit 4" 4 "$rc"
check "collect: the image gone: not checked" "gc_wdog_arm: not checked (the run's image is not at <outdir>/build/terrain/zephyr/zephyr.bin)" "$out"
collect --collect "$R_P0" --image "$T/moved.bin"
rc_is "collect --image: the run's image elsewhere: exit 0" 0 "$rc"
check "collect --image: armed" "gc_wdog_arm: armed (the run's image, sha256 ${ISHA:0:8})" "$out"
mv "$C/build/terrain.away" "$C/build/terrain"

# a container: one row a run in path order, the worst exit
collect --collect "$C"
rc_is "collect: the outdir: exit 3 (one image has no marker)" 3 "$rc"
if [ "$(grep -c '	board.sh x2 ' <<< "$out")" = 4 ]; then ok "collect: the outdir: four rows"; else bad "collect: outdir rows: $out"; fi
if [ "$(grep -c "^collect: .*: gc_wdog_arm: armed (" <<< "$out")" = 3 ]; then ok "collect: the outdir: three armed lines"; else bad "collect: outdir armed lines: $out"; fi
collect --collect "$C/terrain"
rc_is "collect: a scene directory: exit 0" 0 "$rc"
if [ "$(sed -n 's/^terrain\t[^\t]*\t[^\t]*\tboard.sh x2 \([^ ]*\) .*/\1/p' <<< "$out" | xargs)" = "terrain-nosel terrain-p0 terrain-p1" ]; then
    ok "collect: a scene directory: the rows in time order"
else bad "collect: scene directory order: $out"; fi
collect_b --collect "$C/terrain" --fetch
rc_is "collect --fetch on several runs: usage (exit 2)" 2 "$rc"
# a run that stopped before its verdict
rm "$R_NOSEL/INDEX.txt"
collect --collect "$R_NOSEL"
check "collect: no INDEX.txt verdict: a stop row" "terrain	image:${ISHA:0:8}	none	stop: no verdict line in INDEX.txt	-	-	-" "$out"
collect --collect "$T/nothing-here"
rc_is "collect: not a directory: usage (exit 2)" 2 "$rc"
mkdir -p "$T/empty"
collect --collect "$T/empty"
rc_is "collect: no run record: exit 1" 1 "$rc"
collect --collect "$R_P0" terrain
rc_is "collect: a scene argument is refused (exit 2)" 2 "$rc"
collect --collect "$R_P0" --help
check "collect --help: the mode's own text" "tools/cts/x2-glmark2-scenes.sh --collect <dir>" "$out"
# the jump path is as it was: no --collect, the same refusal as before the mode
run "$T/o7"
rc_is "without --collect: the jump path's usage (exit 2)" 2 "$rc"
check "without --collect: its usage text" "usage: x2-glmark2-scenes.sh [--dry-run] [--commit <rev>]" "$out"

# ---- the one-boot A/B image (CONFIG_GLMARK2_GC_TILED_RT_AB) ---------------------------------
# A console of the A/B image with "-b terrain -b shadow -b refract", in
# board.sh's console.txt form ('HH:MM:SS line'), the lines as the sample's
# printk strings make them (the numbers made up).
AB=$T/ab-console.txt
cat > "$AB" <<'EOF'
10:00:01 glmark2: upstream 1234abcd (2023.01), size 800x600, args "-b terrain -b shadow -b refract"
10:00:02 glmark2: arm=off: gc_debug_set_tiled_rt(0) (one boot, both arms; a measurement, not a score)
10:00:03 glmark2-mem: entry 0 arm=off before setup: carve-out 1 MiB live
10:00:13 [terrain] <default>: FPS: 9 FrameTime: 111.111 ms
10:00:13 glmark2-result: arm=off [terrain] <default>: FPS: 9 FrameTime: 111.111 ms
10:00:13 glmark2-frame: arm=off [terrain] <default>: 90 frames; us per frame: gl 60000, swap 1000, show 100, other 50000, frame 111100; g 111.000 ms
10:00:13 glmark2-picture: arm=off [terrain] <default>: 800x600; probes c ff102030, tl ff000000, tr ff000000, bl ff000000, br ff000000; crc16 1a2b, crc16q 3c4d; mean 10 20 30; black no
10:00:23 [shadow] <default>: FPS: 40 FrameTime: 25.000 ms
10:00:23 glmark2-result: arm=off [shadow] <default>: FPS: 40 FrameTime: 25.000 ms
10:00:23 glmark2-frame: arm=off [shadow] <default>: 400 frames; us per frame: gl 20000, swap 1000, show 100, other 3900, frame 25000; g 25.000 ms
10:00:23 glmark2-picture: arm=off [shadow] <default>: 800x600; probes c ff405060, tl ff000000, tr ff000000, bl ff000000, br ff000000; crc16 5555, crc16q 6666; mean 40 50 60; black no
10:00:33 [refract] <default>: FPS: 20 FrameTime: 50.000 ms
10:00:33 glmark2-result: arm=off [refract] <default>: FPS: 20 FrameTime: 50.000 ms
10:00:33 glmark2-frame: arm=off [refract] <default>: 200 frames; us per frame: gl 40000, swap 1000, show 100, other 8900, frame 50000; g 50.000 ms
10:00:33 glmark2-picture: arm=off [refract] <default>: 800x600; probes c ff708090, tl ff000000, tr ff000000, bl ff000000, br ff000000; crc16 7777, crc16q 8888; mean 70 80 90; black no
10:00:33 glmark2: arm=off: score 23, ran 3, failed 0, unsupported 0
10:00:34 glmark2: arm=on: gc_debug_set_tiled_rt(1) (one boot, both arms; a measurement, not a score)
10:00:44 [terrain] <default>: FPS: 10 FrameTime: 100.000 ms
10:00:44 glmark2-result: arm=on [terrain] <default>: FPS: 10 FrameTime: 100.000 ms
10:00:44 glmark2-frame: arm=on [terrain] <default>: 100 frames; us per frame: gl 50000, swap 1000, show 100, other 48900, frame 100000; g 100.000 ms
10:00:44 glmark2-picture: arm=on [terrain] <default>: 800x600; probes c ff102030, tl ff000000, tr ff000000, bl ff000000, br ff000000; crc16 1a2b, crc16q 3c4d; mean 10 20 30; black no
10:00:54 [shadow] <default>: FPS: 42 FrameTime: 23.810 ms
10:00:54 glmark2-result: arm=on [shadow] <default>: FPS: 42 FrameTime: 23.810 ms
10:00:54 glmark2-frame: arm=on [shadow] <default>: 420 frames; us per frame: gl 19000, swap 1000, show 100, other 3710, frame 23810; g 23.810 ms
10:00:54 glmark2-picture: arm=on [shadow] <default>: 800x600; probes c ff405060, tl ff000000, tr ff000000, bl ff000000, br ff000000; crc16 5555, crc16q 6666; mean 40 50 60; black no
10:01:04 [refract] <default>: FPS: 21 FrameTime: 47.619 ms
10:01:04 glmark2-result: arm=on [refract] <default>: FPS: 21 FrameTime: 47.619 ms
10:01:04 glmark2-frame: arm=on [refract] <default>: 210 frames; us per frame: gl 38000, swap 1000, show 100, other 8519, frame 47619; g 47.619 ms
10:01:04 glmark2-picture: arm=on [refract] <default>: 800x600; probes c ff708090, tl ff000000, tr ff000000, bl ff000000, br ff000000; crc16 7777, crc16q 8888; mean 70 80 90; black no
10:01:04 glmark2: arm=on: score 25, ran 3, failed 0, unsupported 0
10:01:04 glmark2: PASS
EOF
abc() { : > "$STUB_LOG"; out=$(cd "$T" && env -u ZEPHYR_WS -u GLMARK2_SRC bash "$SCRIPT" "$@" 2>&1); rc=$?; }
abc --ab-console "$AB" --commit "$MAIN2"
rc_is "ab-console: exit 0" 0 "$rc"
[ ! -s "$STUB_LOG" ] && ok "ab-console: no build, no board call" || bad "ab-console: a stub was called"
if [ "$(grep -c "+tiled_rt=o[nf]*	" <<< "$out")" = 6 ]; then ok "ab-console: six rows"; else bad "ab-console: rows: $out"; fi
check "ab-console: the header" "scene	commit	selector	verdict line	record words	decoded	ms/frame" "$out"
check "ab-console: terrain off" "terrain	${MAIN2:0:8}+tiled_rt=off	none	console only, no verdict line	-	console: 90 frames, FPS 9	111.100" "$out"
check "ab-console: terrain on" "terrain	${MAIN2:0:8}+tiled_rt=on	none	console only, no verdict line	-	console: 100 frames, FPS 10	100.000" "$out"
check "ab-console: shadow off" "shadow	${MAIN2:0:8}+tiled_rt=off	none	console only, no verdict line	-	console: 400 frames, FPS 40	25.000" "$out"
check "ab-console: shadow on" "shadow	${MAIN2:0:8}+tiled_rt=on	none	console only, no verdict line	-	console: 420 frames, FPS 42	23.810" "$out"
check "ab-console: refract off" "refract	${MAIN2:0:8}+tiled_rt=off	none	console only, no verdict line	-	console: 200 frames, FPS 20	50.000" "$out"
check "ab-console: refract on" "refract	${MAIN2:0:8}+tiled_rt=on	none	console only, no verdict line	-	console: 210 frames, FPS 21	47.619" "$out"
if [ "$(sed -n 's/^\([a-z]*\)\t[0-9a-f]*+tiled_rt=\(o[nf]*\)\t.*/\1-\2/p' <<< "$out" | xargs)" = \
    "terrain-off terrain-on shadow-off shadow-on refract-off refract-on" ]; then
    ok "ab-console: two rows a scene, off before on, in console order"
else bad "ab-console: row order: $out"; fi
if [ "$(grep -c '^picture: ' <<< "$out")" = 6 ]; then ok "ab-console: one picture line a row"; else bad "ab-console: picture lines: $out"; fi
check "ab-console: shadow on's picture" "picture: shadow ${MAIN2:0:8}+tiled_rt=on: 800x600; probes c ff405060, tl ff000000, tr ff000000, bl ff000000, br ff000000; crc16 5555, crc16q 6666; mean 40 50 60; black no" "$out"
check "ab-console: the off arm's outcome" "outcome: arm=off: score 23, ran 3, failed 0, unsupported 0" "$out"
check "ab-console: the on arm's outcome" "outcome: arm=on: score 25, ran 3, failed 0, unsupported 0" "$out"
abc --ab-console "$AB"
check "ab-console without --commit: console in the commit column" "terrain	console+tiled_rt=off" "$out"
grep -v 'glmark2-picture: arm=on .shadow' "$AB" > "$T/ab-nopic.txt"
abc --ab-console "$T/ab-nopic.txt" --commit "$MAIN2"
check "ab-console: a missing picture reads absent" "picture: shadow ${MAIN2:0:8}+tiled_rt=on: absent" "$out"
sed 's/ arm=o[nf]*//' "$AB" > "$T/ab-single.txt"
abc --ab-console "$T/ab-single.txt"
rc_is "ab-console: a single-arm console: exit 1" 1 "$rc"
abc --ab-console "$T/no-such-console"
rc_is "ab-console: no file: usage (exit 2)" 2 "$rc"
abc --ab-console "$AB" --commit HEAD
rc_is "ab-console: --commit not hex: usage (exit 2)" 2 "$rc"
# the jump path: one run a scene (no page selectors), the rows from console.txt
grep -v -e '\[shadow\]' -e '\[refract\]' "$AB" > "$T/ab-terrain.txt"
STUB_CONSOLE=$T/ab-terrain.txt run --conf CONFIG_GLMARK2_GC_TILED_RT_AB=y "$T/o20" terrain
rc_is "ab run: exit 0" 0 "$rc"
check "ab run: -D of the option to west" "-DCONFIG_GLMARK2_GC_TILED_RT_AB=y" "$(grep '^west' "$STUB_LOG")"
n=$(grep -c 'x2 run' "$STUB_LOG")
[ "$n" = 1 ] && ok "ab run: one board call a scene (no page selectors)" || bad "ab run: board calls: $n"
check "ab run: off row with the verdict line" "terrain	${MAIN2:0:8}+tiled_rt=off	none	board.sh x2 terrain-nosel rc=0 verdict=done" "$out"
check "ab run: on row with the verdict line" "terrain	${MAIN2:0:8}+tiled_rt=on	none	board.sh x2 terrain-nosel rc=0 verdict=done" "$out"
check "ab run: on row's ms a frame" "console: 100 frames, FPS 10	100.000" "$out"
check "ab run: the picture line" "picture: terrain ${MAIN2:0:8}+tiled_rt=off: 800x600; probes c ff102030" "$out"
[ -d "$T/o20/terrain-ab_tiled_rt" ] && ok "ab run: record dir suffixed -ab_tiled_rt" || bad "ab run: no $T/o20/terrain-ab_tiled_rt"
check "ab run: pictures.txt" "picture: terrain ${MAIN2:0:8}+tiled_rt=on" "$(cat "$T/o20/pictures.txt" 2> /dev/null)"
run --conf CONFIG_GLMARK2_GC_TILED_RT_AB=y "$T/o21" terrain
rc_is "ab run without a console: exit 0" 0 "$rc"
check "ab run without a console: one row, tagged ab" "terrain	${MAIN2:0:8}+tiled_rt=ab	none" "$out"
check "ab run without a console: the note" "ab: terrain: no arm-tagged glmark2-frame line" "$out"
run --dry-run --conf CONFIG_GLMARK2_GC_TILED_RT_AB=y --conf CONFIG_GLMARK2_GC_TILED_RT=y "$T/o22" terrain
rc_is "ab with the single-arm knob: refused (exit 2)" 2 "$rc"
check "ab with the single-arm knob: the message" "exclude each other" "$out"
[ ! -s "$STUB_LOG" ] && ok "ab refused: no build, no board call" || bad "ab refused: a stub was called"
# ---- the chain_open_kick one-boot A/B (CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB) -----------------
# the same console with the sample's chain_open_kick arm lines
CK=$T/ck-console.txt
sed -e 's/gc_debug_set_tiled_rt(/gc_debug_set_chain_open_kick(/' "$AB" > "$CK"
abc --ab-console "$CK" --commit "$MAIN2"
rc_is "ck-console: exit 0" 0 "$rc"
if [ "$(grep -c "+chain_open_kick=o[nf]*	" <<< "$out")" = 6 ]; then ok "ck-console: six rows"; else bad "ck-console: rows: $out"; fi
absent "ck-console: no tiled_rt arm tag" "+tiled_rt" "$out"
check "ck-console: terrain off" "terrain	${MAIN2:0:8}+chain_open_kick=off	none	console only, no verdict line	-	console: 90 frames, FPS 9	111.100" "$out"
check "ck-console: shadow on" "shadow	${MAIN2:0:8}+chain_open_kick=on	none	console only, no verdict line	-	console: 420 frames, FPS 42	23.810" "$out"
check "ck-console: picture line names the knob" "picture: refract ${MAIN2:0:8}+chain_open_kick=on: " "$out"
CKFULL=$(printf '%s' "${MAIN2:0:8}")$(printf 'b%.0s' $(seq 32))
CKF8=${CKFULL:0:8}
CKS=$T/ck-slices; mkdir -p "$CKS"
abc --ab-slice "$CK" --commit "$CKFULL" --date 2026-12-23 --suffix chainkick --out "$CKS/2026-12-23-x2-glmark2-$CKF8-chainkick" \
    --verdict "board.sh x2 ck rc=0 verdict=done boot=kexec-dev"
rc_is "ck-slice: exit 0" 0 "$rc"
CD=$CKS/2026-12-23-x2-glmark2-$CKF8-chainkick
check "ck-slice: terrain off row" "glmark2 terrain chain_open_kick=off	Pass	111.100" "$(cat "$CD/cases.tsv")"
check "ck-slice: terrain on row" "glmark2 terrain chain_open_kick=on	Pass	100.000" "$(cat "$CD/cases.tsv")"
absent "ck-slice: no gc_tiled_rt row" "gc_tiled_rt" "$(cat "$CD/cases.tsv")"
[ "$(grep -c '^glmark2 ' "$CD/cases.tsv")" = 6 ] && ok "ck-slice: a row a scene and arm" || bad "ck-slice: rows"
check "ck-slice: variant" "variant=chainkickab" "$(cat "$CD/slice.txt")"
check "ck-slice: README names the knob" "CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB" "$(cat "$CD/README.md")"
if python3 -I "$HERE/slices.py" check "$CD" > "$T/sl.out" 2>&1; then ok "ck-slice: slices.py check passes"; else bad "ck-slice: check: $(cat "$T/sl.out")"; fi
# the jump path: the image gets the option, the directories the suffix, the A/B knobs exclude each other
run --dry-run --conf CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y "$T/ock" terrain
rc_is "ck jump: dry run exit 0" 0 "$rc"
check "ck jump: option passed to west build" "-DCONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y" "$(grep '^west' "$STUB_LOG")"
[ -d "$T/ock/terrain-ab_chain_open_kick" ] && ok "ck jump: record dir suffixed" || bad "ck jump: no $T/ock/terrain-ab_chain_open_kick"
absent "ck jump: no tiled_rt tag" "+tiled_rt" "$out"
run --dry-run --conf CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y --conf CONFIG_GLMARK2_GC_TILED_RT_AB=y "$T/ock2" terrain
rc_is "ck jump with the tiled_rt A/B: refused (exit 2)" 2 "$rc"
check "ck jump with the tiled_rt A/B: the message" "exclude each other" "$out"
run --dry-run --conf CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y --conf CONFIG_GLMARK2_GC_TILED_RT=y "$T/ock3" terrain
rc_is "ck jump with the single-arm knob: refused (exit 2)" 2 "$rc"

# ---- the lane-z mode one-boot A/B (CONFIG_GLMARK2_GC_LANE_Z_MODE_AB, the DK) ------------------
# the same console with the sample's lane-z arm lines: mode 0, then mode 11
LZ=$T/lz-console.txt
sed -e 's/gc_debug_set_tiled_rt(0)/gc_debug_set_lane_z_literals(0)/' \
    -e 's/gc_debug_set_tiled_rt(1)/gc_debug_set_lane_z_literals(11)/' "$AB" > "$LZ"
abc --ab-console "$LZ" --commit "$MAIN2"
rc_is "lz-console: exit 0" 0 "$rc"
if [ "$(grep -cE "\+lane_z_mode=(0|11)	" <<< "$out")" = 6 ]; then ok "lz-console: six rows"; else bad "lz-console: rows: $out"; fi
absent "lz-console: no tiled_rt tag" "tiled_rt" "$out"
check "lz-console: terrain off is mode 0" "terrain	${MAIN2:0:8}+lane_z_mode=0	none	console only, no verdict line	-	console: 90 frames, FPS 9	111.100" "$out"
check "lz-console: terrain on is the arm line's mode" "terrain	${MAIN2:0:8}+lane_z_mode=11	none	console only, no verdict line	-	console: 100 frames, FPS 10	100.000" "$out"
check "lz-console: picture line names the mode" "picture: refract ${MAIN2:0:8}+lane_z_mode=11: " "$out"
abc --ab-slice "$LZ" --commit "$CKFULL" --date 2026-12-23 --out "$CKS/2026-12-23-x2-glmark2-$CKF8"
rc_is "lz-slice: a DK console is not written as an X2 slice (exit 2)" 2 "$rc"
check "lz-slice: the message" "lane-z mode A/B console" "$out"
[ ! -e "$CKS/2026-12-23-x2-glmark2-$CKF8" ] && ok "lz-slice: nothing written" || bad "lz-slice: wrote a directory"

# ---- --ab-slice: the console as a slice directory ----------------------------------------
FULL=$(printf '%s' "${MAIN2:0:8}" | cut -c1-8)$(printf 'a%.0s' $(seq 32))
F8=${FULL:0:8}
SL=$T/slices; mkdir -p "$SL"
abc --ab-slice "$AB" --commit "$FULL" --date 2026-12-09 --out "$SL/2026-12-09-x2-glmark2-$F8" \
    --verdict "board.sh x2 ab rc=0 verdict=done boot=kexec-dev"
rc_is "ab-slice: exit 0" 0 "$rc"
D=$SL/2026-12-09-x2-glmark2-$F8
check "ab-slice: slice.txt board" "board=x2" "$(cat "$D/slice.txt")"
check "ab-slice: slice.txt set" "set=glmark2" "$(cat "$D/slice.txt")"
check "ab-slice: terrain off row" "glmark2 terrain gc_tiled_rt=off	Pass	111.100" "$(cat "$D/cases.tsv")"
check "ab-slice: shadow on row" "glmark2 shadow gc_tiled_rt=on	Pass	23.810" "$(cat "$D/cases.tsv")"
[ "$(grep -c '^glmark2 ' "$D/cases.tsv")" = 6 ] && ok "ab-slice: a row a scene and arm" || bad "ab-slice: rows"
check "ab-slice: README names the X2" "Armadillo-X2" "$(cat "$D/README.md")"
check "ab-slice: README holds the verdict line" "board.sh x2 ab rc=0 verdict=done" "$(cat "$D/README.md")"
if python3 -I "$HERE/slices.py" check "$D" > "$T/sl.out" 2>&1; then ok "ab-slice: slices.py check passes"; else bad "ab-slice: slices.py check: $(cat "$T/sl.out")"; fi
# single arm: a plain console
PL=$T/plain-console.txt
cat > "$PL" <<'EOF'
10:00:13 [terrain] <default>: FPS: 9 FrameTime: 111.111 ms
10:00:23 [shadow] <default>: FPS: 40 FrameTime: 25.000 ms
10:00:33 [refract] <default>: FPS: 20 FrameTime: 50.000 ms
EOF
abc --ab-slice "$PL" --commit "$FULL" --date 2026-12-09 --suffix plain --out "$SL/2026-12-09-x2-glmark2-$F8-plain"
rc_is "ab-slice single arm: exit 0" 0 "$rc"
P=$SL/2026-12-09-x2-glmark2-$F8-plain
check "ab-slice single arm: refract row" "glmark2 refract	Pass	50.000	arm=none" "$(cat "$P/cases.tsv")"
check "ab-slice single arm: terrain row" "glmark2 terrain	Pass	111.111	arm=none" "$(cat "$P/cases.tsv")"
check "ab-slice single arm: shadow row" "glmark2 shadow	Pass	25.000	arm=none" "$(cat "$P/cases.tsv")"
check "ab-slice single arm: README names the X2" "Armadillo-X2" "$(cat "$P/README.md")"
check "ab-slice single arm: README names the glmark2-frame time" "frame time in us / 1000" "$(cat "$P/README.md")"
[ "$(grep -c '^glmark2 ' "$P/cases.tsv")" = 3 ] && ok "ab-slice single arm: a row a scene" || bad "ab-slice single arm: rows"
absent "ab-slice single arm: no variant" "variant=" "$(cat "$P/slice.txt")"
if python3 -I "$HERE/slices.py" check "$P" > "$T/sl.out" 2>&1; then ok "ab-slice single arm: slices.py check passes"; else bad "ab-slice single arm: check: $(cat "$T/sl.out")"; fi
# a console whose LCDIF error lines sit between a scene's FPS line and its tag
LC=$T/lcdif-console.txt
cat > "$LC" <<'EOF'
[terrain] <default>:glmark2: the window is double-buffered by EGL
E: the LCDIF is not scanning: nothing to adopt (this mode never brings a chain up)
E: the LCDIF is not scanning: nothing to adopt (this mode never brings a chain up)
 FPS: 4 FrameTime: 267.839 ms
glmark2-frame: [terrain] <default>: 38 frames; us per frame: gl 244805, swap 22032, show 146, other 2, frame 266985; gpu job times: absent
[shadow] <default>:E: the LCDIF is not scanning: nothing to adopt (this mode never brings a chain up)
E: the LCDIF is not scanning: nothing to adopt (this mode never brings a chain up)
 FPS: 2 FrameTime: 859.117 ms
glmark2-frame: [shadow] <default>: 12 frames; us per frame: gl 837116, swap 21130, show 0, other 1, frame 858247; gpu job times: absent
[refract] <default>:E: the LCDIF is not scanning: nothing to adopt (this mode never brings a chain up)
 FPS: 2 FrameTime: 894.308 ms
glmark2-frame: [refract] <default>: 12 frames; us per frame: gl 864327, swap 27545, show 0, other 1, frame 891873; gpu job times: absent
EOF
abc --ab-slice "$LC" --commit "$FULL" --date 2026-12-09 --suffix lcdif --out "$SL/2026-12-09-x2-glmark2-$F8-lcdif"
rc_is "ab-slice lcdif split: exit 0" 0 "$rc"
LD=$SL/2026-12-09-x2-glmark2-$F8-lcdif
check "ab-slice lcdif split: refract row" "glmark2 refract	Pass	891.873	arm=none; console: 12 frames, FPS 2" "$(cat "$LD/cases.tsv")"
check "ab-slice lcdif split: shadow row" "glmark2 shadow	Pass	858.247	arm=none; console: 12 frames, FPS 2" "$(cat "$LD/cases.tsv")"
check "ab-slice lcdif split: terrain row" "glmark2 terrain	Pass	266.985	arm=none; console: 38 frames, FPS 4" "$(cat "$LD/cases.tsv")"
# bad input
abc --ab-slice "$AB" --commit "$F8" --date 2026-12-09 --out "$SL/x"
rc_is "ab-slice: short commit refused" 2 "$rc"
abc --ab-slice "$AB" --commit "$FULL" --date 09.12.2026 --out "$SL/x"
rc_is "ab-slice: bad date refused" 2 "$rc"
abc --ab-slice "$AB" --commit "$FULL" --date 2026-12-09 --out "$SL/wrongname"
check "ab-slice: wrong directory name refused" "the directory must be named" "$out"
abc --ab-slice "$AB" --commit "$FULL" --date 2026-12-09 --out "$D"
check "ab-slice: existing directory refused" "exists and is not empty" "$out"
# the leak is built at run time: the line itself must not sit in the tree (redaction-scan)
printf '10:00:13 [terrain] <default>: FPS: 9 FrameTime: 111.111 ms\n10:00:14 ssh %s on /dev/%s\n' "host@$(printf '%s.%s.%s.%s' 10 1 2 3)" ttyUSB0 > "$T/leaky.txt"
abc --ab-slice "$T/leaky.txt" --commit "$FULL" --date 2026-12-10 --out "$SL/2026-12-10-x2-glmark2-$F8"
rc_is "ab-slice: a console with an address is refused" 2 "$rc"
check "ab-slice: the redaction message" "check-redaction.py flags" "$out"
[ ! -e "$SL/2026-12-10-x2-glmark2-$F8" ] && ok "ab-slice: a refused console writes nothing" || bad "ab-slice: wrote a directory"
printf '10:00:13 nothing here\n' > "$T/empty.txt"
abc --ab-slice "$T/empty.txt" --commit "$FULL" --date 2026-12-11 --out "$SL/2026-12-11-x2-glmark2-$F8"
rc_is "ab-slice: a console with no scene is refused (exit 1)" 1 "$rc"
abc --ab-slice "$AB" --commit "$FULL" --date 2026-12-12 --out "$SL/2026-12-12-x2-glmark2-$F8" --bogus
rc_is "ab-slice: unknown argument refused" 2 "$rc"

run --help
check "--help: the A/B mode's text" "--ab-console <log>" "$out"

echo
if [ "$fail" = 0 ]; then echo "x2-glmark2-scenes-selftest: all ok"; else echo "x2-glmark2-scenes-selftest: $fail failed"; exit 1; fi
