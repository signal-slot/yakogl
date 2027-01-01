#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# selftest.sh -- the partial-render Kconfig fragments (tools/cts/pr-configs/)
# against the Kconfig files that declare their symbols and against
# tools/cts/pr-session.sh, the script whose -D options they mirror.
#
# For each fragment:
#   1. an SPDX header in its first lines;
#   2. every CONFIG_<SYM>=<value> line names a <SYM> declared as `config <SYM>`
#      in driver/zephyr/Kconfig, zephyr/Kconfig,
#      driver/samples/zephyr/glmark2/Kconfig or
#      driver/samples/zephyr/gl_test/Kconfig;
#   3. the values equal the -DCONFIG_... options of the image's west line in
#      `pr-session.sh <name> --knob off|on [--glmark2 --one-in-flight] --dry-run`
#      or `pr-session.sh <name> --leg 217-off|217-on --dry-run` (the gltest
#      line for gl_test-*.conf, the glmark2 line for glmark2-*.conf), and each
#      -DCONFIG_ option of that line is in the fragment, so neither side can
#      gain a setting the other lacks -- except case 217's own settings
#      (GL_TEST_FORCEDPR_LAYERS=1220 in every gl_test-217-* fragment,
#      FL_PROBE_NO_RESERVE=y in the gl_test-217-runC-* pair and the
#      gl_test-217-bgnd{0,A,B,C,D}-on probes, PR_BGND_PLACEMENT in those probes), which
#      pr-session.sh has no -D option for and which only these fragments may
#      carry. The dry run reads no board or toolchain environment
#      (GLMARK2_SRC only names a path in the printed line); --allow-local lets
#      it print on a topic branch. A --leg line builds with a fragment file:
#      the check keeps that it names exactly the pair's committed file.
# gl_test-270-{abd,c,e,f,g,h,i}-on.conf (case 271, prvariants) carry their arms, the
# 512-page cap and, for arm c, size 704 and MSAA FBOs: these are pinned, no
# layers or no-reserve line, and the leg is judged `--expect pr --arms <arms>`
# on case 271 (arm f, a frame without partial-render state: `--expect stop`).
# The knob differs only between each -off/-on pair (every other setting equal).
# gl_test-217-on.conf sets no placement and means Kconfig's default, which must
# be D (4); the placement-0 control gl_test-217-bgnd0-on.conf sets 0 itself.
# Each gl_test-217-bgnd{0,A,B,C,D}-on.conf is gl_test-217-on.conf plus
# FL_PROBE_NO_RESERVE=y and one CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT
# line (A = 1, B = 2, C = 3, D = 4), compared against its --leg dry run (a leg's cap comes
# from the fragment: pr-session.sh passes no -D for it).
# Also: README.md here has its SPDX header and names every fragment.
#
# Exit 0 when every check passes, 1 otherwise (each failure is one line).
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../../.." && pwd)
SESSION=$REPO/tools/cts/pr-session.sh
KCONFIGS=(driver/zephyr/Kconfig zephyr/Kconfig driver/samples/zephyr/glmark2/Kconfig driver/samples/zephyr/gl_test/Kconfig)
EXPECTED=(gl_test-175-off.conf gl_test-175-on.conf gl_test-217-bgnd0-on.conf gl_test-217-bgndA-on.conf gl_test-217-bgndB-on.conf
    gl_test-217-bgndC-on.conf gl_test-217-bgndD-on.conf
    gl_test-217-off.conf gl_test-217-on.conf
    gl_test-217-runC-off.conf gl_test-217-runC-on.conf gl_test-270-abd-on.conf gl_test-270-c-on.conf
    gl_test-270-e-on.conf gl_test-270-f-on.conf gl_test-270-g-on.conf gl_test-270-h-on.conf
    gl_test-270-i-on.conf
    glmark2-d320c8a5-off.conf glmark2-d320c8a5-on.conf)
KNOB=YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER
PLACEMENT=YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT

fails=0
passes=0
ok() { echo "ok   $*"; passes=$((passes + 1)); }
bad() { echo "FAIL $*"; fails=$((fails + 1)); }

cd "$REPO" || { echo "selftest.sh: no repository at $REPO"; exit 1; }
[ -x "$SESSION" ] || { bad "tools/cts/pr-session.sh is missing or not executable"; echo "$passes ok, $fails failed"; exit 1; }

spdx_ok() { # spdx_ok FILE: the two SPDX lines in the first three (after a #! line, any comment syntax)
    head -3 "$1" | grep -q 'SPDX-License-Identifier: Apache-2.0' &&
        head -3 "$1" | grep -q 'SPDX-FileCopyrightText: 2026 Signal Slot, Inc.'
}

# declared SYM: `config SYM` in one of the Kconfig files
declared() { grep -qE "^(menu)?config[[:space:]]+$1[[:space:]]*$" "${KCONFIGS[@]}"; }

# dry_opts IMAGE OPTIONS...: the -DCONFIG_X=V tokens of IMAGE's west line in
# the dry run, one `CONFIG_X=V` per output line. The west line is the one
# with `-d .../IMAGE ` after `west build`.
dry_opts() {
    local image=$1
    shift
    local out
    out=$("$SESSION" selftest "$@" --allow-local --dry-run 2>&1) ||
        { echo "pr-session.sh --dry-run failed: $out" >&2; return 1; }
    grep -E "west build .* -d [^ ]*/$image " <<< "$out" |
        grep -oE -- '-DCONFIG_[A-Za-z0-9_]+=("[^"]*"|[^ )]*)' | sed 's/^-D//'
}

# the directory holds exactly the expected fragments
mapfile -t present < <(cd "$HERE" && ls -- *.conf 2> /dev/null | LC_ALL=C sort)
if [ "${present[*]}" = "${EXPECTED[*]}" ]; then
    ok "fragments: ${EXPECTED[*]}"
else
    bad "fragments present (${present[*]:-none}) are not the expected set (${EXPECTED[*]})"
fi

for f in "${EXPECTED[@]}"; do
    path=$HERE/$f
    [ -f "$path" ] || { bad "$f: missing"; continue; }
    if spdx_ok "$path"; then ok "$f: SPDX header"; else bad "$f: no SPDX header on lines 1-3"; fi

    # the settings: CONFIG_X=V lines, nothing else but comments and blanks
    mapfile -t lines < <(grep -vE '^[[:space:]]*(#|$)' "$path")
    declare -A frag=()
    nbad=0
    for l in "${lines[@]}"; do
        if [[ $l =~ ^CONFIG_([A-Za-z0-9_]+)=(\"[^\"]*\"|[yn]|[0-9]+)$ ]]; then
            sym=${BASH_REMATCH[1]}
            frag[$sym]=${BASH_REMATCH[2]}
            if declared "$sym"; then
                ok "$f: CONFIG_$sym declared"
            else
                bad "$f: CONFIG_$sym is declared in none of ${KCONFIGS[*]}"
            fi
        else
            bad "$f: line is not CONFIG_<SYM>=<\"string\"|y|n|number>: $l"
            nbad=$((nbad + 1))
        fi
    done
    [ "${#frag[@]}" -gt 0 ] || bad "$f: sets nothing"

    # the matching pr-session.sh options (leg legs for the committed 217 pair,
    # plain options for the rest; runC has no leg: its cap is 0)
    image= opts=(); leg=
    case "$f" in
    gl_test-175-off.conf) image=gltest opts=(--knob off) ;;
    gl_test-175-on.conf) image=gltest opts=(--knob on) ;;
    gl_test-217-off.conf) image=gltest opts=(--leg 217-off) leg=217-off ;;
    gl_test-217-on.conf) image=gltest opts=(--leg 217-on) leg=217-on ;;
    gl_test-217-runC-off.conf) image=gltest opts=(--knob off --cap-pages 0 --cases 217) ;;
    gl_test-217-runC-on.conf) image=gltest opts=(--knob on --cap-pages 0 --cases 217) ;;
    gl_test-217-bgnd0-on.conf) image=gltest opts=(--leg 217-bgnd0-on) leg=217-bgnd0-on ;;
    gl_test-217-bgndA-on.conf) image=gltest opts=(--leg 217-bgndA-on) leg=217-bgndA-on ;;
    gl_test-217-bgndB-on.conf) image=gltest opts=(--leg 217-bgndB-on) leg=217-bgndB-on ;;
    gl_test-217-bgndC-on.conf) image=gltest opts=(--leg 217-bgndC-on) leg=217-bgndC-on ;;
    gl_test-217-bgndD-on.conf) image=gltest opts=(--leg 217-bgndD-on) leg=217-bgndD-on ;;
    gl_test-270-abd-on.conf) image=gltest opts=(--leg 270-abd-on) leg=270-abd-on ;;
    gl_test-270-c-on.conf) image=gltest opts=(--leg 270-c-on) leg=270-c-on ;;
    gl_test-270-e-on.conf) image=gltest opts=(--leg 270-e-on) leg=270-e-on ;;
    gl_test-270-f-on.conf) image=gltest opts=(--leg 270-f-on) leg=270-f-on ;;
    gl_test-270-g-on.conf) image=gltest opts=(--leg 270-g-on) leg=270-g-on ;;
    gl_test-270-h-on.conf) image=gltest opts=(--leg 270-h-on) leg=270-h-on ;;
    gl_test-270-i-on.conf) image=gltest opts=(--leg 270-i-on) leg=270-i-on ;;
    glmark2-d320c8a5-off.conf) image=glmark2 opts=(--knob off --glmark2 --one-in-flight) ;;
    glmark2-d320c8a5-on.conf) image=glmark2 opts=(--knob on --glmark2 --one-in-flight) ;;
    esac
    mapfile -t dry < <(dry_opts "$image" "${opts[@]}")
    if [ "${#dry[@]}" -eq 0 ]; then
        bad "$f: pr-session.sh ${opts[*]} --dry-run printed no -DCONFIG_ option for the $image image"
        unset frag
        continue
    fi
    declare -A want=()
    for kv in "${dry[@]}"; do
        sym=${kv%%=*}
        sym=${sym#CONFIG_}
        want[$sym]=${kv#*=}
    done
    # pr-session.sh's board arguments (common-images.sh's watchdog arm) are the
    # board's, not the session's: they are documented in README.md, not in a
    # fragment, and are not compared here.
    board_arg() { case "$1" in YAKOGL_AM62P_RTI_SELF_ARM | SOC_AM62PX_A53_FEED_INHERITED_WDT) return 0 ;; esac; return 1; }
    # case 217's own settings, which pr-session.sh has no option for
    # (a leg's cap is its fragment's own: pr-session.sh passes no -D for it)
    extra_ok() { case "$f:$1" in gl_test-270-*:YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES | gl_test-270-*:GL_TEST_PRVARIANTS_ARMS | gl_test-270-c-on.conf:GL_TEST_PRVARIANTS_MSAA_SIZE | gl_test-270-c-on.conf:YAKOGL_MSAA_FBO) return 0 ;;
        gl_test-217-*:GL_TEST_FORCEDPR_LAYERS | gl_test-217-off.conf:YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES | gl_test-217-on.conf:YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES | gl_test-217-bgnd[0ABCD]-on.conf:YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES | gl_test-217-runC-*:YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE) return 0 ;;
        gl_test-217-bgnd[0ABCD]-on.conf:YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE | gl_test-217-bgnd[0ABCD]-on.conf:$PLACEMENT) return 0 ;; esac; return 1; }
    for sym in "${!frag[@]}"; do
        if [ -z "${want[$sym]+x}" ] && extra_ok "$sym"; then
            ok "$f: CONFIG_$sym=${frag[$sym]} (the case's own setting)"
        elif [ -z "${want[$sym]+x}" ]; then
            bad "$f: CONFIG_$sym=${frag[$sym]} is not among pr-session.sh ${opts[*]}'s -D options"
        elif [ "${want[$sym]}" = "${frag[$sym]}" ]; then
            ok "$f: CONFIG_$sym=${frag[$sym]} as pr-session.sh ${opts[*]}"
        else
            bad "$f: CONFIG_$sym=${frag[$sym]}, but pr-session.sh ${opts[*]} passes ${want[$sym]}"
        fi
    done
    for sym in "${!want[@]}"; do
        board_arg "$sym" && continue
        [ -n "${frag[$sym]+x}" ] || bad "$f: pr-session.sh ${opts[*]} passes CONFIG_$sym=${want[$sym]}, which the fragment lacks"
    done
    if [ -n "$leg" ]; then
        # the leg builds with PR_CONFIGS_DIR/gl_test-<leg>.conf: pin it to this file
        line=$(PR_CONFIGS_DIR="$HERE" "$SESSION" selftest --leg "$leg" --allow-local --dry-run 2>&1 |
            grep -E "west build .* -d [^ ]*/gltest ")
        grep -qF -- "-DEXTRA_CONF_FILE=$path" <<< "$line" &&
            ok "$f: pr-session.sh --leg $leg builds with this file" ||
            bad "$f: pr-session.sh --leg $leg's west line does not name this file in -DEXTRA_CONF_FILE"
    fi
    case "$f" in gl_test-217-runC-* | gl_test-217-bgnd[0ABCD]-on.conf) [ "${frag[YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE]:-}" = y ] || bad "$f: run C needs FL_PROBE_NO_RESERVE=y" ;; esac
    case "$f" in
    gl_test-217-bgnd0-on.conf) [ "${frag[$PLACEMENT]:-}" = 0 ] && ok "$f: placement 0 (control)" || bad "$f: CONFIG_$PLACEMENT is not 0 (placement 0)" ;;
    gl_test-217-bgndA-on.conf) [ "${frag[$PLACEMENT]:-}" = 1 ] && ok "$f: placement A (1)" || bad "$f: CONFIG_$PLACEMENT is not 1 (placement A)" ;;
    gl_test-217-bgndB-on.conf) [ "${frag[$PLACEMENT]:-}" = 2 ] && ok "$f: placement B (2)" || bad "$f: CONFIG_$PLACEMENT is not 2 (placement B)" ;;
    gl_test-217-bgndC-on.conf) [ "${frag[$PLACEMENT]:-}" = 3 ] && ok "$f: placement C (3)" || bad "$f: CONFIG_$PLACEMENT is not 3 (placement C)" ;;
    gl_test-217-bgndD-on.conf) [ "${frag[$PLACEMENT]:-}" = 4 ] && ok "$f: placement D (4)" || bad "$f: CONFIG_$PLACEMENT is not 4 (placement D)" ;;
    *) [ -z "${frag[$PLACEMENT]+x}" ] || bad "$f: sets CONFIG_$PLACEMENT (only the bgnd probes may)" ;;
    esac
    case "$f" in gl_test-217-*) [ "${frag[GL_TEST_FORCEDPR_LAYERS]:-}" = 1220 ] || bad "$f: layers are not 1220" ;; esac
    case "$f" in
    gl_test-270-*)
        ex=pr
        case "$f" in
        gl_test-270-abd-on.conf) arms=abd size= fbo= ;;
        gl_test-270-e-on.conf) arms=e size= fbo= ;;
        gl_test-270-f-on.conf) arms=f size= fbo= ex=stop ;;
        gl_test-270-g-on.conf) arms=g size= fbo= ;;
        gl_test-270-h-on.conf) arms=h size= fbo= ;;
        gl_test-270-i-on.conf) arms=i size= fbo= ;;
        *) arms=c size=704 fbo=y ;;
        esac
        [ "${frag[GL_TEST_PRVARIANTS_ARMS]:-}" = "\"$arms\"" ] && [ "${frag[GL_TEST_PRVARIANTS_MSAA_SIZE]:-}" = "$size" ] &&
            [ "${frag[YAKOGL_MSAA_FBO]:-}" = "$fbo" ] &&
            ok "$f: arms $arms, size ${size:-default}, MSAA FBO ${fbo:-off}" ||
            bad "$f: wants arms $arms, size ${size:-default}, MSAA FBO ${fbo:-off}"
        [ "${frag[GL_TEST_CASES]:-}" = '"271"' ] && [ "${frag[$KNOB]:-}" = y ] &&
            [ "${frag[YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES]:-}" = 512 ] &&
            [ -z "${frag[GL_TEST_FORCEDPR_LAYERS]+x}" ] && [ -z "${frag[YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE]+x}" ] &&
            ok "$f: case 271, knob on, cap 512, default layers and reserve" ||
            bad "$f: wants case 271, knob on, cap 512, no layers and no no-reserve line"
        out=$(PR_CONFIGS_DIR="$HERE" "$SESSION" selftest --leg "$leg" --allow-local --dry-run 2>&1)
        grep -qE "pr-verdict[.]py --expect $ex --arms $arms [^ ]*<label>[.]log 271 " <<< "$out" &&
            ok "$f: --leg $leg is judged --expect $ex --arms $arms, case 271" ||
            bad "$f: --leg $leg's verdict command is not --expect $ex --arms $arms with case 271"
        ;;
    esac
    unset frag want
done

# the knob differs only between the off and on pairs: every other line equal
for pair in gl_test-175 gl_test-217 gl_test-217-runC glmark2-d320c8a5; do
    a=$HERE/${pair}-off.conf
    b=$HERE/${pair}-on.conf
    [ -f "$a" ] && [ -f "$b" ] || continue
    da=$(grep -vE '^[[:space:]]*(#|$)' "$a" | grep -v "^CONFIG_$KNOB=" | LC_ALL=C sort)
    db=$(grep -vE '^[[:space:]]*(#|$)' "$b" | grep -v "^CONFIG_$KNOB=" | LC_ALL=C sort)
    ka=$(grep -c "^CONFIG_$KNOB=n$" "$a")
    kb=$(grep -c "^CONFIG_$KNOB=y$" "$b")
    if [ "$da" = "$db" ] && [ "$ka" = 1 ] && [ "$kb" = 1 ]; then
        ok "$pair: off and on differ only in CONFIG_$KNOB (n, y)"
    else
        bad "$pair: off and on differ in more than CONFIG_$KNOB (n in off, y in on)"
    fi
done

# 217-on carries no placement line (checked above): the default it takes is D
def=$(awk -v s="config $PLACEMENT" '$0 == s { on = 1; next } on && /^(menu)?config / { exit }
    on && $1 == "default" { print $2; exit }' driver/zephyr/Kconfig)
[ "$def" = 4 ] && ok "gl_test-217-on: Kconfig's default placement is D (4)" ||
    bad "gl_test-217-on: CONFIG_$PLACEMENT defaults to ${def:-nothing}, not D (4)"

# the placement probes: the 217-on leg's fragment plus the no-reserve line and the one placement line
for p in 0 A B C D; do
    a=$HERE/gl_test-217-on.conf
    b=$HERE/gl_test-217-bgnd$p-on.conf
    [ -f "$a" ] && [ -f "$b" ] || continue
    da=$( (grep -vE '^[[:space:]]*(#|$)' "$a"; echo CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y) | LC_ALL=C sort)
    db=$(grep -vE '^[[:space:]]*(#|$)' "$b" | grep -v "^CONFIG_$PLACEMENT=" | LC_ALL=C sort)
    if [ "$da" = "$db" ] && [ "$(grep -c "^CONFIG_$PLACEMENT=" "$b")" = 1 ]; then
        ok "gl_test-217-bgnd$p-on: gl_test-217-on plus no-reserve and CONFIG_$PLACEMENT only"
    else
        bad "gl_test-217-bgnd$p-on: differs from gl_test-217-on in more than the no-reserve and CONFIG_$PLACEMENT lines"
    fi
done

# README.md: SPDX header, every fragment named
readme=$HERE/README.md
if [ -f "$readme" ]; then
    if spdx_ok "$readme"; then ok "README.md: SPDX header"; else bad "README.md: no SPDX header on lines 1-3"; fi
    for f in "${EXPECTED[@]}"; do
        grep -q -- "$f" "$readme" && ok "README.md names $f" || bad "README.md does not name $f"
    done
else
    bad "README.md: missing"
fi
spdx_ok "$0" && ok "selftest.sh: SPDX header" || bad "selftest.sh: no SPDX header"

echo "$passes ok, $fails failed"
[ "$fails" -eq 0 ]
