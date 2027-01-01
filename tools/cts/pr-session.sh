#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pr-session.sh -- one AM62P board session of the PowerVR partial render
# (issue #2, #3; driver/docs/pvr-render-pool.md "Design: the firmware's
# partial render"): build the gl_test image from HEAD with the knob and
# the probe settings, run it through tools/board.sh, keep the serial log and
# the verdict.
#
#   tools/cts/pr-session.sh <name> --knob off|on [--cap-pages N] [--one-in-flight]
#                           [--cases 'list'] [--glmark2] [--allow-local] [--dry-run]
#   tools/cts/pr-session.sh <name> --leg 217-off|217-on|217-control|217-bgnd0-on|217-bgndA-on|217-bgndB-on|217-bgndC-on|217-bgndD-on|270-abd-on|270-c-on|270-e-on|270-f-on|270-g-on|270-h-on|270-i-on [--allow-local] [--dry-run]
#
# <name>         names the session: results go to the slice
#                tools/cts/log/<YYYY-MM-DD>-am62p-gltest-<sha8>-pr-<name>/
#                (tools/cts/log/README.md) with its slice.txt (board=am62p,
#                set=gltest, the full commit, result=none); the gl_test and, with
#                --glmark2, the glmark2 log both go there
# --knob         CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=n|y
# --cap-pages N  CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=N (512: the
#                lists cannot grow, the firmware asks for no grow). Default
#                0, the probe off. Refused with --leg.
# --one-in-flight  CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y (d320c8a5's
#                configuration, docs/notes/pvr-render-pool.md). That option
#                belongs to the glmark2 sample, so it needs --glmark2.
# --cases        the gl_test cases, comma or space separated, in order, on one
#                context (CONFIG_GL_TEST_CASES). Default 175 (refusehang).
# --glmark2      after gl_test, build and run the glmark2 image too, with the
#                same knob and cap (GLMARK2_SRC as tools/cts/common-images.sh).
# --leg L        a case-217 leg of acceptance c2 (the forced partial render with
#                pixel read-back, 512-page cap): 217-off is knob off, cap 512,
#                case 217, built with tools/cts/pr-configs/gl_test-217-off.conf
#                (-DEXTRA_CONF_FILE) and judged `pr-verdict.py --expect stop`
#                (must reproduce the stop, cause 2 or 4); 217-on is knob on,
#                same, gl_test-217-on.conf, judged `--expect pr` (PASS, partial
#                renders >= 1, pixel read-back). --leg sets knob, cap and cases;
#                --knob, if given, must agree; --cap-pages (the cap is the
#                fragment's) and --cases/--glmark2/--one-in-flight are refused. The
#                fragment is refused with a clear message when missing (a dry
#                run only warns). The watchdog arguments are the ordinary
#                legs'. The exit status is pr-verdict's. PR_CONFIGS_DIR
#                overrides the fragments' directory (the selftest uses it).
#                Board-session order for the pds_pr_bgnd placement probes
#                (all knob on, cap 512, case 217, judged `--expect pr`):
#                217-control (= 217-on), 217-bgnd0-on (placement 0, none: the probes'
#                control, fragment gl_test-217-bgnd0-on.conf), 217-bgndA-on (fragment
#                gl_test-217-bgndA-on.conf, PR_BGND_PLACEMENT=1) and
#                217-bgndB-on (placement B = 2), 217-bgndC-on (C = 3, the
#                scratch load in the final 3D's own background slot, a
#                diagnostic) and 217-bgndD-on (D = 4, the two background
#                triples swapped in both commands). The probes' fragments carry
#                case 217's settings (cap 512, no reserve); a leg's cap and
#                no-reserve come from its fragment alone (the script passes
#                no -D for them), and the image's .config is checked for the
#                fragment's cap, no-reserve and the placement. Give each leg its own <name> (the log
#                directory ends in -pr-<name>, and pr-c2-check.sh scans
#                *-pr-*).
#                The variant legs (gl_test case 271, prvariants; the legs keep
#                the number 270 of the plan that named them, before the case
#                was renumbered when it landed): 270-abd-on runs arms "abd" and
#                270-c-on arm "c" alone (4 samples at 704x704, MSAA FBOs on), in
#                a boot of its own. Both are knob on, cap 512, case 271, built
#                with gl_test-270-abd-on.conf (-c-on.conf) and judged
#                `pr-verdict.py --expect pr --arms abd` (`--arms c`): each arm
#                of the leg must PASS. The image's .config is checked for the
#                fragment's arms, size and MSAA FBO lines. 270-e-on runs arm
#                "e" (RGBA16UI) alone, built and judged the same way (`--arms
#                e`). 270-f-on runs arm "f" alone: two colour attachments, a
#                frame without partial-render state, so the knob is on and the
#                expected outcome is a stop that names the kick, judged
#                `pr-verdict.py --expect stop --arms f`. 270-g-on runs arm
#                "g" alone (RGBA8 in a scratch slot that other sizes had in
#                between), judged as 270-e-on is (`--arms g`). 270-h-on runs arm
#                "h" alone (a depth texture and no colour attachment, the depth
#                read back), judged the same way (`--arms h`). 270-i-on runs arm
#                "i" alone (RGBA8 in a reused scratch slot that kept its
#                memory), judged the same way (`--arms i`). --leg, its refusals
#                and its exit status are as for the case-217 legs, with case 271.
# --allow-local  build a HEAD that is not on origin/main (the log says so);
#                without it the session refuses
# --dry-run      print the build and run commands, build and run nothing; the
#                board and the toolchain environment are not read
#
# The build is common-images.sh's west command (its board arguments, the
# watchdog self-arm, zephyr-modules.sh) plus the Kconfig overlay above. The
# run is `tools/board.sh am62p run <image> <logdir> <name>`.
#
# Environment (nothing is written to a file or a commit):
#   BOARD_HOST (or RESOURCE_AM62P_SSH)       user@host of the board's Linux
#   BOARD_UART (or RESOURCE_AM62P_CONSOLE_HOST:..._PORT)  the serial bridge
#   ZEPHYR_WS, WEST_VENV, ZEPHYR_SDK_INSTALL_DIR, GLMARK2_SRC, PVR_FW_BLOB as
#   tools/cts/board-stage.sh and tools/cts/deps-env.sh am62p set them.
# The kept log has IPv4 addresses, MACs and the board's host name redacted as
# tools/board.sh does (192.0.2.n, 02:00:00:00:00:nn, <board-host>), and the
# board's serial number ('Serial# <serial>') by console-redact.py's rule. The
# kept logs and README.md start with their SPDX lines, so the slice passes
# tools/release/redaction-scan.py and the licence audit as written.
#
# Exit: 0 session ran and its verdict is done; 1 build or run failed or the
# verdict is not done; 2 refused or could not start.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
die() { echo "pr-session.sh: $1" >&2; exit "${2:-2}"; }
usage() {
    echo "usage: tools/cts/pr-session.sh <name> --knob off|on [--cap-pages N] [--one-in-flight] [--cases 'list'] [--glmark2] [--allow-local] [--dry-run]
       tools/cts/pr-session.sh <name> --leg 217-off|217-on|217-control|217-bgnd0-on|217-bgndA-on|217-bgndB-on|217-bgndC-on|217-bgndD-on|270-abd-on|270-c-on|270-e-on|270-f-on|270-g-on|270-h-on|270-i-on [--allow-local] [--dry-run]" >&2
    exit 2
}

# board.sh run writes its record to <logdir>/<YYYYMMDD-HHMM>-<name>-<sha8>/
# (console.txt inside), not to <logdir> itself: find_console DIR prints the
# console.txt of the newest such record, or DIR/console.txt if it is there.
find_console() {
    local d=$1 f
    if [ -f "$d/console.txt" ]; then echo "$d/console.txt"; return 0; fi
    # the names start with the date, so the last in sort order is the newest
    f=$(LC_ALL=C ls -d "$d"/*/console.txt 2> /dev/null | sort | tail -1)
    [ -n "$f" ] || return 1
    echo "$f"
}
# internal, for the selftest: pr-session.sh --find-console <logdir>
if [ "${1:-}" = --find-console ]; then [ $# -eq 2 ] || usage; find_console "$2"; exit; fi

# The session's directory is a slice (tools/cts/log/README.md): slice_name's
# name and write_slice's slice.txt, as `slices.py check` wants them. Any <name>
# check_name accepts is a valid suffix.
check_name() {
    [[ $1 =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*$ ]] || die "name '$1' must be letters, digits, _ . -"
}
slice_name() { # slice_name DATE COMMIT NAME
    echo "$1-am62p-gltest-${2:0:8}-pr-$3"
}
write_slice() { # write_slice DIR DATE COMMIT
    printf '%s\n' \
        '# SPDX-License-Identifier: Apache-2.0' \
        '# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.' \
        "# $(basename "$1"): AM62P partial-render session (tools/cts/pr-session.sh)" \
        'board=am62p' 'set=gltest' "commit=$3" "date=$2" 'result=none' > "$1/slice.txt"
}
# internal, for the selftest: pr-session.sh --make-slice <logroot> <name> <commit> <date>
# makes the session's directory under <logroot> with its slice.txt and prints it
if [ "${1:-}" = --make-slice ]; then
    [ $# -eq 5 ] || usage
    check_name "$3"
    d=$2/$(slice_name "$5" "$4" "$3")
    mkdir -p "$d" && write_slice "$d" "$5" "$4" || die "cannot write $d" 1
    echo "$d"
    exit 0
fi

# keep_log CONSOLE DST DATE: the session's copy of a serial console, its SPDX
# lines first. The board's serial number goes by console-redact.py's own rule
# (imported: the tool's address and MAC rules would rewrite the forms below).
keep_log() {
    local src=$1 dst=$2 day=$3 s esc host=${BOARD_HOST:-} uart=${BOARD_UART:-}
    {
        printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: %s Signal Slot, Inc.\n' "${day:0:4}"
        python3 -I -B -c '
import importlib.util, sys
spec = importlib.util.spec_from_file_location("console_redact", sys.argv[1])
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)
sys.stdout.buffer.write(tool.SERIAL.sub(tool.serial, sys.stdin.buffer.read()))
' "$HERE/console-redact.py" < "$src"
    } > "$dst" || { rm -f "$dst"; return 1; }
    for s in "${host#*@}" "${uart%%:*}"; do
        [ ${#s} -ge 6 ] || continue
        esc=$(printf '%s' "$s" | sed 's/[][\\.*^$/|(){}+?]/\\&/g')
        LC_ALL=C sed -i -E "s/$esc/<board-host>/g" "$dst"
    done
    LC_ALL=C sed -i -E 's/\b([0-9]{1,3}\.){3}[0-9]{1,3}\b/192.0.2.0/g; s/\b([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}\b/02:00:00:00:00:00/g' "$dst"
}
# write_readme DIR NAME DATE: the slice's README.md, SPDX lines and title,
# then stdin
write_readme() {
    {
        printf '<!-- SPDX-License-Identifier: Apache-2.0 -->\n<!-- SPDX-FileCopyrightText: %s Signal Slot, Inc. -->\n' "${3:0:4}"
        printf '# pr-%s (%s)\n\n' "$2" "$3"
        cat
    } > "$1/README.md"
}
# internal, for the selftest: pr-session.sh --keep-log <console> <dst> <date>
# and pr-session.sh --write-readme <dir> <name> <date> (the body on stdin)
if [ "${1:-}" = --keep-log ]; then [ $# -eq 4 ] || usage; keep_log "$2" "$3" "$4"; exit; fi
if [ "${1:-}" = --write-readme ]; then [ $# -eq 4 ] || usage; write_readme "$2" "$3" "$4"; exit; fi

KNOB= CAP= ONE=0 CASES= GLM=0 LOCAL=0 DRY=0 LEG= CASES_SET=0
[ $# -ge 1 ] || usage
case "$1" in -*) usage ;; esac
NAME=$1
shift
check_name "$NAME"
while [ $# -gt 0 ]; do
    case "$1" in
    --knob) [ $# -ge 2 ] || usage; KNOB=$2; shift 2 ;;
    --knob=*) KNOB=${1#--knob=}; shift ;;
    --cap-pages) [ $# -ge 2 ] || usage; CAP=$2; shift 2 ;;
    --cap-pages=*) CAP=${1#--cap-pages=}; shift ;;
    --cases) [ $# -ge 2 ] || usage; CASES=$2; CASES_SET=1; shift 2 ;;
    --cases=*) CASES=${1#--cases=}; CASES_SET=1; shift ;;
    --leg) [ $# -ge 2 ] || usage; LEG=$2; shift 2 ;;
    --leg=*) LEG=${1#--leg=}; shift ;;
    --one-in-flight) ONE=1; shift ;;
    --glmark2) GLM=1; shift ;;
    --allow-local) LOCAL=1; shift ;;
    --dry-run) DRY=1; shift ;;
    *) usage ;;
    esac
done
FRAG=
PLACE=
FLEG=
LCASE=
LARMS=
LEXP=
if [ -n "$LEG" ]; then
    case "$LEG" in
    217-off) LKNOB=off ;;
    217-on | 217-control) LKNOB=on ;;
    217-bgnd0-on) LKNOB=on PLACE=0 ;;
    217-bgndA-on) LKNOB=on PLACE=1 ;;
    217-bgndB-on) LKNOB=on PLACE=2 ;;
    217-bgndC-on) LKNOB=on PLACE=3 ;;
    217-bgndD-on) LKNOB=on PLACE=4 ;;
    270-abd-on) LKNOB=on LCASE=271 LARMS=abd ;;
    270-c-on) LKNOB=on LCASE=271 LARMS=c ;;
    270-e-on) LKNOB=on LCASE=271 LARMS=e ;;
    270-f-on) LKNOB=on LCASE=271 LARMS=f LEXP=stop ;;
    270-g-on) LKNOB=on LCASE=271 LARMS=g ;;
    270-h-on) LKNOB=on LCASE=271 LARMS=h ;;
    270-i-on) LKNOB=on LCASE=271 LARMS=i ;;
    *) die "--leg takes 217-off, 217-on, 217-control, 217-bgnd0-on, 217-bgndA-on, 217-bgndB-on, 217-bgndC-on, 217-bgndD-on, 270-abd-on, 270-c-on, 270-e-on, 270-f-on, 270-g-on, 270-h-on or 270-i-on, not '$LEG'" ;;
    esac
    LCASE=${LCASE:-217}
    FLEG=$LEG
    [ "$LEG" != 217-control ] || FLEG=217-on
    [ -z "$KNOB" ] || [ "$KNOB" = "$LKNOB" ] || die "--leg $LEG is knob $LKNOB; --knob $KNOB disagrees"
    [ "$CASES_SET" = 0 ] || die "--leg $LEG runs case $LCASE only; drop --cases"
    [ "$GLM" = 0 ] && [ "$ONE" = 0 ] || die "--leg $LEG is a gl_test leg; drop --glmark2/--one-in-flight"
    KNOB=$LKNOB CASES=$LCASE
    FRAG=${PR_CONFIGS_DIR:-$HERE/pr-configs}/gl_test-$FLEG.conf
    # the fragment is the only source of the leg's cap (it must state it) and
    # no-reserve (an absent line is Kconfig's default: reserve on)
    FRAGCAP=0 FRAGNORES=n
    if [ -f "$FRAG" ]; then
        v=$(sed -n 's/^CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=\([0-9]*\)$/\1/p' "$FRAG" | tail -1)
        [ -n "$v" ] || die "fragment ${FRAG#"$HERE"/} states no CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES"
        FRAGCAP=$v
        v=$(sed -n 's/^CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=\([yn]\)$/\1/p' "$FRAG" | tail -1)
        FRAGNORES=${v:-n}
    fi
    [ -z "$CAP" ] || die "--leg $LEG takes its cap from the fragment; drop --cap-pages"
    CAP=$FRAGCAP
    if [ ! -f "$FRAG" ]; then
        MSG="Kconfig fragment tools/cts/pr-configs/gl_test-$FLEG.conf is missing; nothing was built"
        [ "$DRY" = 1 ] || die "$MSG"
        echo "pr-session.sh: warning: $MSG" >&2
    fi
fi
CAP=${CAP:-0}
CASES=${CASES:-175}
case "$KNOB" in off) KCFG=n ;; on) KCFG=y ;; *) die "--knob off|on is required" ;; esac
[[ $CAP =~ ^[0-9]+$ ]] || die "--cap-pages takes a number, not '$CAP'"
CASES=$(tr -s ' ,' ',' <<< "$CASES" | sed 's/^,//; s/,$//')
[[ $CASES =~ ^[0-9]+(,[0-9]+)*$ ]] || die "--cases takes case numbers, not '$CASES'"
[ "$ONE" = 0 ] || [ "$GLM" = 1 ] || die "--one-in-flight is the glmark2 sample's option: add --glmark2"

cd "$REPO" || die "no repository"
HEADSHA=$(git rev-parse HEAD) || die "not a git checkout"
H8=${HEADSHA:0:8}

# HEAD is on origin/main, or --allow-local says so
if git merge-base --is-ancestor HEAD origin/main 2> /dev/null; then
    ONMAIN="HEAD $H8 is on origin/main"
elif [ "$LOCAL" = 1 ]; then
    ONMAIN="HEAD $H8 is NOT on origin/main (--allow-local): a local build"
else
    die "HEAD $H8 is not on origin/main (git merge-base --is-ancestor); --allow-local builds it anyway"
fi

DAY=$(date +%Y-%m-%d)
OUT=tools/cts/log/$(slice_name "$DAY" "$HEADSHA" "$NAME")
BUILD=build/pr/$NAME-$H8
CMD="pr-session.sh $NAME --knob $KNOB"
[ "$CAP" = 0 ] || CMD+=" --cap-pages $CAP"
[ "$ONE" = 0 ] || CMD+=" --one-in-flight"
CMD+=" --cases '$CASES'"
if [ -n "$LEG" ]; then CMD="pr-session.sh $NAME --leg $LEG"; fi
[ "$GLM" = 0 ] || CMD+=" --glmark2"
[ "$LOCAL" = 0 ] || CMD+=" --allow-local"

# the Kconfig overlay, one -D per option (the knob and the cap are for both images)
# (a leg's cap comes from its fragment alone; only a session without a leg
# passes --cap-pages as a -D)
OVERLAY=("-DCONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=$KCFG")
CAPSYM=CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES
[ -n "$LEG" ] || OVERLAY+=("-D$CAPSYM=$CAP")
# common-images.sh's am62p arguments
ZBOARD=verdin_am62p/am62p54/a53
ARM=(-DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n)

# images: label, sample, extra cmake arguments
LABELS=(gltest)
SAMPLES=(gl_test)
EXTRA_0="-DCONFIG_GL_TEST_CASES=\"$CASES\""
EXTRA_1=
[ -z "$FRAG" ] || EXTRA_0+=" -DEXTRA_CONF_FILE=$FRAG"
# case 175 (refusehang) needs the free-list refusal: every grow answered with
# zero pages (the neg175 images' FL_PROBE_NO_RESERVE=y)
if [ -z "$LEG" ] && [[ ,$CASES, == *,175,* ]]; then
    EXTRA_0+=" -DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y"
fi
# glmark2's arguments, from GLMARK2_SRC as it is when called: again after the
# layout is read below, so the build takes the layout's tree, not the caller's
glm_extra() {
    EXTRA_1="-DGLMARK2_SRC=${GLMARK2_SRC:-<GLMARK2_SRC>}"
    [ "$ONE" = 0 ] || EXTRA_1+=" -DCONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y"
}
if [ "$GLM" = 1 ]; then
    LABELS+=(glmark2)
    SAMPLES+=(glmark2)
    glm_extra
fi

build_cmd() { # build_cmd I: the west command of image I
    local i=$1 e=EXTRA_$1
    echo "(cd \$ZEPHYR_WS && west build -p always -b $ZBOARD -d $BUILD/${LABELS[i]} $REPO/driver/samples/zephyr/${SAMPLES[i]} -- -DZEPHYR_MODULES=\$MODS -DYAKOGL_DIR=$REPO ${ARM[*]} ${OVERLAY[*]} ${!e}) > $BUILD/${LABELS[i]}.log"
}
run_cmd() { echo "tools/board.sh am62p run $BUILD/$1/zephyr/zephyr.bin $BUILD/run-$1 pr-$NAME-$1"; }

echo "pr-session.sh: $ONMAIN"
# the verdict's arguments: a leg names its case and what it expects (a stop
# with the knob off, a partial render with it on, unless the leg says so)
PVEXP=()
if [ -n "$LEG" ]; then
    if [ "$KNOB" = on ]; then PVEXP=(--expect "${LEXP:-pr}"); else PVEXP=(--expect stop); fi
fi
[ -z "$LARMS" ] || PVEXP+=(--arms "$LARMS")
pv_cmd() { echo "python3 tools/cts/pr-verdict.py ${PVEXP[*]} $1 $LCASE"; }
echo "pr-session.sh: session $NAME at $H8, knob $KNOB, cap $CAP, cases $CASES, glmark2 $GLM, one-in-flight $ONE"
if [ "$DRY" = 1 ]; then
    echo "pr-session.sh: dry run: nothing is built or run"
    echo "command: tools/cts/$CMD"
    echo "MODS=\$(tools/cts/zephyr-modules.sh \$ZEPHYR_WS)"
    for i in "${!LABELS[@]}"; do build_cmd "$i"; done
    for l in "${LABELS[@]}"; do run_cmd "$l"; done
    echo "$(pv_cmd "$OUT/<label>.log")   # when the file exists"
    echo "results: $OUT/"
    exit 0
fi

# the environment, as board-stage.sh
set -a
eval "$(tools/cts/deps-env.sh am62p)" || die "the dependency layout is incomplete (tools/cts/deps-env.sh --check am62p)"
set +a
export RUSTUP_TOOLCHAIN=${RUSTUP_TOOLCHAIN:-nightly}
: "${ZEPHYR_WS:?set ZEPHYR_WS to the west workspace}"
[ -z "${WEST_VENV:-}" ] || PATH=$WEST_VENV/bin:$PATH
command -v west > /dev/null || die "west not on PATH (set WEST_VENV)"
if [ ! -e driver/src/fw/pvr_fw_blob.h ]; then
    mkdir -p driver/src/fw && cp "$PVR_FW_BLOB" driver/src/fw/ || die "cannot copy PVR_FW_BLOB to driver/src/fw/"
fi
export BOARD_HOST=${BOARD_HOST:-${RESOURCE_AM62P_SSH:-}}
[ -n "$BOARD_HOST" ] || die "no board: set BOARD_HOST or lease target:am62p (RESOURCE_AM62P_SSH)"
if [ -z "${BOARD_UART:-}" ] && [ -n "${RESOURCE_AM62P_CONSOLE_HOST:-}" ] && [ -n "${RESOURCE_AM62P_CONSOLE_PORT:-}" ]; then
    BOARD_UART=$RESOURCE_AM62P_CONSOLE_HOST:$RESOURCE_AM62P_CONSOLE_PORT
fi
export BOARD_UART=${BOARD_UART:-}
[ -n "$BOARD_UART" ] || die "no console: set BOARD_UART or lease target:am62p-console"
export BOARD_BOOT=${BOARD_BOOT:-uboot-mmc}
export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
MODS=$(tools/cts/zephyr-modules.sh "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
if [ "$GLM" = 1 ] && [ ! -f "${GLMARK2_SRC:-}/src/default-benchmarks.h" ]; then
    die "set GLMARK2_SRC to the glmark2 checkout"
fi
[ "$GLM" = 0 ] || glm_extra

mkdir -p "$OUT" "$BUILD" || die "cannot create $OUT"
BUILD=$(cd "$BUILD" && pwd)
# first, so that a run which stops part-way leaves a valid slice too
write_slice "$OUT" "$DAY" "$HEADSHA" || die "cannot write $OUT/slice.txt"
rc=0
VERDICTS=()
for i in "${!LABELS[@]}"; do
    l=${LABELS[i]}
    e=EXTRA_$i
    echo "pr-session.sh\$ $(build_cmd "$i")"
    # shellcheck disable=SC2086  # the extra arguments are words
    (cd "$ZEPHYR_WS" && west build -p always -b "$ZBOARD" -d "$BUILD/$l" "$REPO/driver/samples/zephyr/${SAMPLES[i]}" -- \
        "-DZEPHYR_MODULES=$MODS" "-DYAKOGL_DIR=$REPO" "${ARM[@]}" "${OVERLAY[@]}" ${!e}) > "$BUILD/$l.log" 2>&1 < /dev/null ||
        die "$l build failed ($BUILD/$l.log)" 1
    # the knob and cap in the image's .config, not only on the command line
    CHK=("CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=$KCFG" "CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=$CAP")
    [ -z "$LEG" ] || CHK+=("CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=$FRAGNORES")
    [ -z "$PLACE" ] || CHK+=("CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=$PLACE")
    if [ -n "$LARMS" ]; then
        mapfile -t -O "${#CHK[@]}" CHK < <(grep -E '^CONFIG_(GL_TEST_PRVARIANTS_[A-Z_]+|YAKOGL_MSAA_FBO)=' "$FRAG")
    fi
    for kv in "${CHK[@]}"; do
        want=$kv
        [ "${kv##*=}" != n ] || want="# ${kv%=n} is not set"
        grep -qxF "$want" "$BUILD/$l/zephyr/.config" || die "$l: .config lacks '$want' (the overlay did not take)" 1
    done
    echo "pr-session.sh\$ $(run_cmd "$l")"
    tools/board.sh am62p run "$BUILD/$l/zephyr/zephyr.bin" "$BUILD/run-$l" "pr-$NAME-$l" | tee "$BUILD/run-$l.out"
    VERDICTS+=("$l: $(grep -a 'verdict=' "$BUILD/run-$l.out" | tail -1)")
    [ -n "$LEG" ] || grep -aq 'verdict=done' "$BUILD/run-$l.out" || rc=1
    # the serial log, redacted again as board.sh does (its copy already is)
    CONSOLE=$(find_console "$BUILD/run-$l") || CONSOLE=
    if [ -z "$CONSOLE" ]; then
        echo "pr-session.sh: no console log for $l" >&2
        rc=1
    elif ! keep_log "$CONSOLE" "$OUT/$l.log" "$DAY"; then
        echo "pr-session.sh: cannot keep the console log of $l" >&2
        rc=1
    fi
done

# the verdict lines, when the tool exists
PV=
if [ -f tools/cts/pr-verdict.py ]; then
    for l in "${LABELS[@]}"; do
        [ -f "$OUT/$l.log" ] || continue
        PV+="### $l"$'\n'"$(python3 -I tools/cts/pr-verdict.py "${PVEXP[@]}" "$OUT/$l.log" $LCASE 2>&1)"$'\n'
        # a leg's exit status is the verdict's
        if [ -n "$LEG" ]; then python3 -I tools/cts/pr-verdict.py "${PVEXP[@]}" "$OUT/$l.log" "$LCASE" > /dev/null 2>&1 || rc=1; fi
    done
else
    PV="tools/cts/pr-verdict.py is absent: no partial-render verdict lines"$'\n'
    echo "pr-session.sh: $PV"
fi

{
    echo "- commit: $H8 ($ONMAIN)"
    echo "- command: \`tools/cts/$CMD\`"
    echo "- Kconfig overlay: \`${OVERLAY[*]//-D/}\`${FRAG:+, fragment \`${FRAG#"$REPO"/}\` (cap $CAP)}"
    [ "$ONE" = 0 ] || echo "  - glmark2 image also \`CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y\`"
    echo "- cases: $CASES"
    echo "- serial logs: ${LABELS[*]/%/.log}"
    echo
    echo "## board.sh verdict lines"
    echo
    printf '%s\n' "${VERDICTS[@]}" | sed 's/^/    /'
    echo
    echo "## pr-verdict"
    echo
    printf '%s' "$PV" | sed 's/^/    /'
} | write_readme "$OUT" "$NAME" "$DAY" || die "cannot write $OUT/README.md" 1
echo "pr-session.sh: results in $OUT/"
exit "$rc"
