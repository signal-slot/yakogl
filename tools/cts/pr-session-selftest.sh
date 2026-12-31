#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pr-session-selftest.sh -- pr-session.sh's --dry-run output, refusals and
# the slice directory it writes: slice.txt, the kept log's redaction and the
# SPDX lines.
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
# the case 268 legs, against the committed fragments: ordinary frames, judged
# --expect none
for k in off on; do
    l=$(real t --leg 268-$k) || { fail "leg 268-$k failed"; continue; }
    if [ $k = on ]; then K=y; else K=n; fi
    f=$HERE/pr-configs/gl_test-268-$k.conf
    lacks "$l" 'warning|is missing' "268-$k: fragment found"
    has "$l" "CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=$K" "268-$k: knob"
    has "$l" "knob $k, cap 0, cases 268," "268-$k: the session line"
    lacks "$l" '-DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE' "268-$k: no cap or reserve -D"
    has "$l" 'CONFIG_GL_TEST_CASES="268"' "268-$k: case"
    has "$l" "-DEXTRA_CONF_FILE=$f" "268-$k: fragment"
    has "$l" 'tools/board.sh am62p run .*gltest' "268-$k: run"
    has "$l" 'pr-verdict.py --expect none [^ ]*<label>[.]log 268 ' "268-$k: verdict command"
    has "$l" "command: tools/cts/pr-session.sh t --leg 268-$k" "268-$k: command line"
    has "$l" 'results: tools/cts/log/[0-9-]+-am62p-gltest-[0-9a-f]{8}-pr-t/' "268-$k: log directory"
    lacks "$l" 'GLMARK2|secret|10[.]9[.]8[.]7' "268-$k: no glmark2/board address"
    effective "$l" "$f" "268-$k"
    ! grep -q '^CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=' "$f" || fail "268-$k: the fragment sets the grow reserve"
    real t --leg 268-$k --cases 217 > /dev/null && fail "268-$k: --cases was accepted"
    real t --leg 268-$k --cap-pages 512 > /dev/null && fail "268-$k: a cap override was accepted"
done
real t --leg 268-on --knob off > /dev/null && fail "268-on with a disagreeing knob was accepted"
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

# the kept log and README (--keep-log, --write-readme: the script's own code).
# Every value is made up; those a scan class would flag are joined here, so
# this file does not carry them.
K=$FD/keep
mkdir -p "$K/slice"
sn=Q7R8 && sn+=S9T1
mac=02:11:22 && mac+=:33:44:55
ip=10.20 && ip+=.30.40
con=$K/console.txt
{
    echo '10:00:00 Model: Made-up Board, Serial# FAKE0001'
    printf '10:00:01 Model: Made-up Board, Serial# %s\r\n' "$sn"
    echo "10:00:02 serial#=$sn"
    echo "10:00:03 eth0 $mac addr $ip on fake-board-host via fake-bridge"
    echo "10:00:04 the 'Serial#' value"
    echo '10:00:05 gl_test: case 175 refusehang: PASS'
    echo '10:00:06 render freelists: 4 grow requests, 3 served, 1 unserved, 64 KiB taken on demand; GPU recoveries 0 (HWR counter 0)'
    echo '10:00:07 firmware UPDATE_STATS: partial renders 1, out of memory 1, other'
} > "$con"
log=$K/slice/gltest.log
env -i PATH="$PATH" BOARD_HOST=someone@fake-board-host BOARD_UART=fake-bridge:1 \
    "$S" --keep-log "$con" "$log" 2026-12-30 || fail "keep-log failed"
printf 'body line\n' | "$S" --write-readme "$K/slice" t 2026-12-30 || fail "write-readme failed"
kept=$(cat "$log")
has "$kept" 'Board, Serial# <serial>' "kept log: the banner"
lacks "$kept" "FAKE0001|$sn" "kept log: a serial value"
has "$kept" 'serial#=<serial>' "kept log: serial#="
has "$kept" "the 'Serial#' value" "kept log: prose kept"
has "$kept" 'eth0 02:00:00:00:00:00 addr 192[.]0[.]2[.]0 on <board-host> via <board-host>' "kept log: addresses and host"
[ "$(wc -l < "$log")" = $(($(wc -l < "$con") + 2)) ] || fail "kept log: line count"
[ "$(head -2 "$log")" = $'# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.' ] ||
    fail "kept log: no SPDX lines at the top"
[ "$(head -5 "$K/slice/README.md")" = $'<!-- SPDX-License-Identifier: Apache-2.0 -->\n<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->\n# pr-t (2026-12-30)\n\nbody line' ] ||
    fail "README: no SPDX lines, title and body at the top"
"$S" --keep-log "$K/absent" "$K/absent.log" 2026-12-30 2> /dev/null && fail "keep-log of a missing console succeeded"
[ ! -e "$K/absent.log" ] || fail "keep-log of a missing console left a log"
# the parser reads the kept log as it read the console
want=$(python3 -I "$HERE/pr-verdict.py" "$con" 175) || fail "pr-verdict on the console: $want"
got=$(python3 -I "$HERE/pr-verdict.py" "$log" 175) || fail "pr-verdict on the kept log: $got"
[ "$got" = "$want" ] || fail "pr-verdict differs on the kept log: $got"
has "$got" 'pr-verdict: OK' "pr-verdict on the kept log"
# the gate's own licence audit and redaction scan on the kept files; the raw
# console beside them is the control that both do look
audit() { python3 -I "$HERE/../license_audit.py" --root "$1" --no-git --fail-on missing-spdx 2>&1; }
g() { git -C "$1" -c user.name=t -c user.email=t -c commit.gpgsign=false "${@:2}"; }
scan() { # scan DIR: the scan's exit status on DIR's files (0 or 3 is clean)
    g "$1" init -q && g "$1" add -A && g "$1" commit -q -m slice || return 2
    (cd "$1" && python3 -I "$HERE/../release/redaction-scan.py" HEAD 2>&1)
}
mkdir -p "$K/raw" && cp "$con" "$K/raw/gltest.log"
out=$(audit "$K/slice") || fail "licence audit on the slice: $out"
audit "$K/raw" > /dev/null && fail "licence audit passed a log without SPDX lines"
out=$(scan "$K/slice")
case $? in 0 | 3) ;; *) fail "redaction scan on the slice: $out" ;; esac
out=$(scan "$K/raw")
[ $? = 1 ] && grep -q 'gltest[.]log:2 ' <<< "$out" || fail "redaction scan missed the raw serial: $out"

if [ "$fails" = 0 ]; then
    echo "pr-session-selftest: ok"
else
    echo "pr-session-selftest: $fails failed" >&2
    exit 1
fi
