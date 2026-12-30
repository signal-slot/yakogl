#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pr-session-selftest.sh -- pr-session.sh's --dry-run output, refusals and
# the slice directory it writes.
# Host only: no board, no toolchain, no environment.
# gate-row: row: tools   pr-session-selftest.sh (pr-session.sh --dry-run output and refusals)
# gate-row: run: selftest_row tools/cts/pr-session-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
S=$HERE/pr-session.sh
fails=0
fail() { echo "FAIL: $1" >&2; fails=$((fails + 1)); }
has() { grep -qE -- "$2" <<< "$1" || fail "$3: no '$2' in: $1"; }
lacks() { ! grep -qE -- "$2" <<< "$1" || fail "$3: unexpected '$2'"; }

# a HEAD off origin/main is refused (only testable when this checkout is off it)
if ! git -C "$HERE" merge-base --is-ancestor HEAD origin/main 2> /dev/null; then
    out=$(env -i PATH="$PATH" "$S" t --knob off --dry-run 2>&1) && fail "no refusal off main"
    has "$out" 'not on origin/main' "refusal"
fi

run() { env -i PATH="$PATH" ${PR_CONFIGS_DIR:+PR_CONFIGS_DIR="$PR_CONFIGS_DIR"} BOARD_HOST=secret-user@10.9.8.7 "$S" "$@" --allow-local --dry-run 2>&1; }

off=$(run t --knob off) || fail "knob off failed"
has "$off" 'on origin/main' "off: the main line"
has "$off" 'CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=n' "off"
has "$off" 'CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=0' "off: cap"
has "$off" 'CONFIG_GL_TEST_CASES="175"' "off: default case"
has "$off" 'tools/board.sh am62p run .*gltest' "off: run"
has "$off" 'nothing is built or run' "off: dry"
lacks "$off" 'secret|10\.9\.8\.7' "off: the board address"
lacks "$off" 'GLMARK2' "off: no glmark2"

on=$(run t --knob on) || fail "knob on failed"
has "$on" 'CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y' "on"
has "$off" 'CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y' "off: case 175 refuses the grow"
has "$on" 'CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y' "on: case 175 refuses the grow"

cap=$(run t --knob on --cap-pages 512 --cases '175 176') || fail "cap failed"
has "$cap" 'CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512' "cap 512"
has "$cap" 'CONFIG_GL_TEST_CASES="175,176"' "cases"
has "$cap" '--cap-pages 512' "cap in the command"

glm=$(run t --knob on --glmark2 --one-in-flight) || fail "glmark2 failed"
has "$glm" 'CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y' "one in flight"
has "$glm" 'tools/board.sh am62p run .*glmark2' "glmark2 run"

# case 217 legs (acceptance c2); the fragments are a parallel item's, so the
# selftest points PR_CONFIGS_DIR at stand-ins
FD=$(mktemp -d) || exit 1
trap 'rm -rf "$FD"' EXIT
echo CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512 > "$FD/gl_test-217-off.conf"
echo CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512 > "$FD/gl_test-217-on.conf"
leg() { PR_CONFIGS_DIR=$FD run "$@"; }
for k in off on; do
    l=$(leg t --leg 217-$k) || fail "leg 217-$k failed"
    if [ $k = on ]; then K=y; ex=pr; else K=n; ex=stop; fi
    has "$l" "CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=$K" "217-$k: knob"
    has "$l" 'cap 512,' "217-$k: the fragment's cap"
    lacks "$l" '-DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES' "217-$k: no cap -D override"
    has "$l" 'CONFIG_GL_TEST_CASES="217"' "217-$k: case"
    has "$l" "-DEXTRA_CONF_FILE=$FD/gl_test-217-$k.conf" "217-$k: fragment"
    has "$l" 'CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y' "217-$k: watchdog self-arm"
    has "$l" 'CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n' "217-$k: watchdog feed"
    has "$l" 'tools/board.sh am62p run .*gltest' "217-$k: run"
    has "$l" "pr-verdict.py --expect $ex .*<label>[.]log 217" "217-$k: verdict command"
    has "$l" "pr-session.sh t --leg 217-$k" "217-$k: command line"
    lacks "$l" 'GLMARK2|secret|10[.]9[.]8[.]7' "217-$k: no glmark2/board address"
done
# the placement probe legs, against the committed fragments (no stand-ins):
# fragment found, verdict command found, and the control leg is 217-on's own
# line. A fragment's symbols are not looked up here: the real run builds with
# it (-DEXTRA_CONF_FILE), and Zephyr's Kconfig refuses an assignment to an
# undefined symbol in a hand-written fragment.
# effective LINE FRAGMENT WHAT: the configuration the leg's west line would
# build with -- the fragment's cap and no-reserve, overridden by any -D on the
# line (a -D wins over -DEXTRA_CONF_FILE in Zephyr) -- must equal what the
# fragment declares, and no -D for the cap may be passed outside a fragment.
effective() {
    local line w=$3 frag=$2 sym d v pre=CONFIG_YAKOGL_DRV_GPU_PVR
    line=$(grep -E 'west build .* -d [^ ]*/gltest ' <<< "$1")
    [ -n "$line" ] || { fail "$w: no west line"; return; }
    for sym in FL_PROBE_MAX_PAGES FL_PROBE_NO_RESERVE; do
        d=$(sed -n "s/^${pre}_$sym=//p" "$frag" | tail -1)
        v=$(grep -oE -- "-D${pre}_$sym=[^ )]*" <<< "$line" | tail -1)
        v=${v#*=}
        [ -n "$v" ] || v=$d
        [ "$v" = "$d" ] || fail "$w: $sym builds as '$v', the fragment declares '$d'"
    done
    ! grep -qE -- '-DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES' <<< "$line" || fail "$w: -D for FL_PROBE_MAX_PAGES outside a fragment"
    grep -qE -- "-DEXTRA_CONF_FILE=$frag( |\))" <<< "$line" || fail "$w: the line does not build with $frag"
}
for k in off on; do effective "$(leg t --leg 217-$k)" "$FD/gl_test-217-$k.conf" "217-$k"; done
# a fragment whose cap is not 512 is built with its own cap, not 512
echo CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=0 > "$FD/gl_test-217-on.conf"
echo CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y >> "$FD/gl_test-217-on.conf"
effective "$(leg t --leg 217-on)" "$FD/gl_test-217-on.conf" "stand-in cap 0"
has "$(leg t --leg 217-on)" 'cap 0,' "stand-in cap 0: the session line"
echo CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512 > "$FD/gl_test-217-on.conf"
real() { env -i PATH="$PATH" BOARD_HOST=secret-user@10.9.8.7 "$S" "$@" --allow-local --dry-run 2>&1; }
for lp in control:217-on:0 bgnd0-on:217-bgnd0-on:0 bgndA-on:217-bgndA-on:1 bgndB-on:217-bgndB-on:2 \
    bgndC-on:217-bgndC-on:3 bgndD-on:217-bgndD-on:4; do
    IFS=: read -r n frag pl <<< "$lp"
    l=$(real t --leg 217-$n) || { fail "leg 217-$n failed"; continue; }
    lacks "$l" 'warning|is missing' "217-$n: fragment found"
    has "$l" 'CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y' "217-$n: knob"
    lacks "$l" '-DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES' "217-$n: no cap -D override"
    fcap=$(sed -n 's/^CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=//p' "$HERE/pr-configs/gl_test-$frag.conf")
    [ -n "$fcap" ] || fail "217-$n: fragment states no FL_PROBE_MAX_PAGES"
    has "$l" "cap $fcap," "217-$n: the fragment's cap"
    has "$l" 'CONFIG_GL_TEST_CASES="217"' "217-$n: case"
    has "$l" "-DEXTRA_CONF_FILE=$HERE/pr-configs/gl_test-$frag.conf" "217-$n: fragment"
    has "$l" 'pr-verdict.py --expect pr .*<label>[.]log 217' "217-$n: verdict command"
    has "$l" "pr-session.sh t --leg 217-$n" "217-$n: command line"
    has "$l" 'results: tools/cts/log/[0-9-]+-am62p-gltest-[0-9a-f]{8}-pr-t/' "217-$n: log directory"
    [ -f "$HERE/pr-configs/gl_test-$frag.conf" ] || fail "217-$n: fragment file absent"
    has "$l" 'cap 512,' "217-$n: cap 512 (the fragment's)"
    effective "$l" "$HERE/pr-configs/gl_test-$frag.conf" "217-$n"
    if [ "$pl" != 0 ]; then
        grep -qx "CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=$pl" "$HERE/pr-configs/gl_test-$frag.conf" ||
            fail "217-$n: fragment lacks placement $pl"
    fi
done
[ -f "$HERE/pr-verdict.py" ] || fail "pr-verdict.py not found"
diff -q <(real t --leg 217-on | grep -v 'command:\|session t\|^results') <(real t --leg 217-control | grep -v 'command:\|session t\|^results') > /dev/null || fail "217-control differs from 217-on"
# a missing fragment: a clear refusal in a real run, a warning in a dry run
miss=$(env -i PATH="$PATH" PR_CONFIGS_DIR="$FD/none" "$S" t --leg 217-on --allow-local 2>&1) && fail "a missing fragment was accepted"
has "$miss" 'gl_test-217-on.conf is missing' "missing fragment"
miss=$(PR_CONFIGS_DIR=$FD/none run t --leg 217-on) || fail "dry run with a missing fragment failed"
has "$miss" 'warning: .*gl_test-217-on.conf is missing' "missing fragment warning"
leg t --leg 217-on --knob off > /dev/null && fail "--leg with a disagreeing knob was accepted"
leg t --leg 217-off --cap-pages 512 > /dev/null && fail "--leg with a cap override was accepted"
# every fragment a leg names states its cap (also the 175 and run C ones)
for f in "$HERE"/pr-configs/gl_test-*.conf; do
    grep -q '^CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=[0-9]' "$f" || fail "$(basename "$f"): no explicit FL_PROBE_MAX_PAGES"
done
# a fragment without a cap is refused
echo CONFIG_GL_TEST_CASES=217 > "$FD/gl_test-217-on.conf"
leg t --leg 217-on > /dev/null && fail "a fragment without a cap was accepted"
echo CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512 > "$FD/gl_test-217-on.conf"
leg t --leg 217-on --cases 175 > /dev/null && fail "--leg with --cases was accepted"
leg t --leg 218-on > /dev/null && fail "a bad leg was accepted"
leg t --leg 217-on --knob on > /dev/null || fail "--leg with agreeing options failed"

run t --knob maybe > /dev/null && fail "a bad knob was accepted"
run t > /dev/null && fail "a missing knob was accepted"
run t --knob on --cap-pages x > /dev/null && fail "a bad cap was accepted"
run t --knob on --one-in-flight > /dev/null && fail "--one-in-flight without --glmark2 was accepted"

# the board.sh record is <logdir>/<date>-<name>-<sha8>/console.txt: the session
# must find it there (it looked at <logdir>/console.txt and kept no log)
RL=$FD/run-gltest
mkdir -p "$RL/20261127-1439-pr-t-gltest-b9766cf5" "$RL/20261127-1501-pr-t-gltest-aaaaaaaa"
echo "14:39:01 old" > "$RL/20261127-1439-pr-t-gltest-b9766cf5/console.txt"
echo "15:01:02 case 216 per frame: 40.00 kicks" > "$RL/20261127-1501-pr-t-gltest-aaaaaaaa/console.txt"
got=$("$S" --find-console "$RL") || fail "find-console: no record found"
[ "$got" = "$RL/20261127-1501-pr-t-gltest-aaaaaaaa/console.txt" ] || fail "find-console: wrong file: $got"
mkdir -p "$FD/flat" && echo x > "$FD/flat/console.txt"
[ "$("$S" --find-console "$FD/flat")" = "$FD/flat/console.txt" ] || fail "find-console: flat dir"
mkdir -p "$FD/empty"
"$S" --find-console "$FD/empty" > /dev/null && fail "find-console: empty dir accepted"

# the session's directory is a slice slices.py accepts: made by the script's
# own code (--make-slice), its name the one --dry-run prints
sha=$(git -C "$HERE" rev-parse HEAD)
for n in t regress bgndA-on A_b.2- deadbeef; do
    res=$(run "$n" --knob on | sed -n 's/^results: //p')
    res=${res%/}
    day=${res##*/}
    day=${day:0:10}
    d=$("$S" --make-slice "$FD/log" "$n" "$sha" "$day") || { fail "slice $n: not made"; continue; }
    [ "${d##*/}" = "${res##*/}" ] || fail "slice $n: made '${d##*/}', --dry-run prints '$res'"
    [[ ${d##*/} == *-pr-"$n" ]] || fail "slice $n: the name does not end in -pr-$n"
    out=$(python3 -I "$HERE/slices.py" check "$d" 2>&1) || fail "slice $n: $out"
    grep -qx "commit=$sha" "$d/slice.txt" || fail "slice $n: not the full commit"
done
"$S" --make-slice "$FD/log" 'a/b' "$sha" 2026-12-29 > /dev/null 2>&1 && fail "slice: a name with a slash was accepted"
run 'a b' --knob on > /dev/null && fail "a name with a space was accepted"

if [ "$fails" = 0 ]; then
    echo "pr-session-selftest: ok"
else
    echo "pr-session-selftest: $fails failed" >&2
    exit 1
fi
