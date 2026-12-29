#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/x2-glmark2-scenes.sh [--dry-run] [--commit <rev>] [--conf KEY=VAL]... <outdir> <scene>...
#
# Per-scene glmark2 PERF runs on the Armadillo-X2 (kexec-dev, a development
# run) in one command. For each scene: one glmark2 image for
# armadillo_x2/mimx8ml8/a53 with CONFIG_GLMARK2_ARGS="-b <scene>", run through
# `tools/board.sh x2 run` once without a selector and once per PERF page
# selector (SEL=0x1000, 0x1001, 0x1003, and 0x1004 when the sample's
# gm_perf_page.h has a page 4). The record words are decoded with
# `yakogl-tools record --words 3` (the X2 stores w0..w2 only, so a page shows
# v0..v3). One table at the end, one row a run:
#
#   scene  commit  selector  verdict line  record words  decoded  ms/frame
#
# --conf KEY=VAL (repeatable): passed to the west build as -DKEY=VAL. Only
# CONFIG_GLMARK2_GC_TILED_RT is accepted (the gc_tiled_rt test knob of
# docs/notes/gc-tiled-wire.md, session A); any other key is refused (exit 2).
# The table's commit column then reads <sha8>+tiled_rt (=VAL when VAL is not
# y), and the build and record directories of a scene get a -tiled_rt suffix,
# so an off and an on run share one <outdir>.
#
# --conf CONFIG_GLMARK2_GC_TILED_RT_AB=y: the glmark2 sample's one-boot A/B
# image (its Kconfig): one boot runs the scene with gc_tiled_rt off, then on.
# With CONFIG_GLMARK2_GC_TILED_RT=y as well it is refused (exit 2). The build
# and record directories get -ab_tiled_rt.
# CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y is the same for the chain_open_kick
# knob (gc_debug_set_chain_open_kick): the rows read <sha8>+chain_open_kick=off|on,
# the directories get -ab_chain_open_kick; it excludes the two gc_tiled_rt
# options. A console is read by its arm line, so --ab-console and --ab-slice
# take either knob's (cases.tsv rows 'glmark2 <scene> chain_open_kick=off|on',
# slice.txt variant=chainkickab). One run a scene, without a
# selector: a PERF page would hold the on arm only, the console holds both.
# A console of a CONFIG_GLMARK2_GC_LANE_Z_MODE_AB image (the STM32MP257F-DK
# only: its Kconfig depends on YAKOGL_VIVANTE_ST, so no --conf here) is read
# by --ab-console: the rows read <sha8>+lane_z_mode=<n>, n the mode the arm's
# line passed to gc_debug_set_lane_z_literals (0 in the off arm). --ab-slice
# refuses it (exit 2): its slice says board=x2.
# The scene's rows are read from the run's console, board.sh's
# <run dir>/console.txt (board.sh fills it from X2_CONSOLE_LOG, which is passed
# through): one row an arm, the commit column <sha8>+tiled_rt=off and
# <sha8>+tiled_rt=on, ms/frame the arm's glmark2-frame 'frame' us / 1000,
# decoded 'console: <n> frames, FPS <fps>', record words '-' (the verdict
# line's record= is the on arm's alone). After the table, one 'picture:
# <scene> <commit>: <text>' line a row (the arm's glmark2-picture line,
# 'absent' without one) and one 'outcome: arm=off|on: ...' line an arm; they
# also go into <outdir>/pictures.txt. A run whose console has no arm-tagged
# glmark2-frame line is one row as without the option (ms/frame '-'), and an
# 'ab: ' line below the table says why.
#
#   tools/cts/x2-glmark2-scenes.sh --ab-console <log> [--commit <sha>] [--selector <label>] [--verdict <line>]
#
# The same rows from a console log alone, with no build and no board: the
# console.txt of an earlier run, or any capture of an A/B image, one scene or
# several (one image with "-b terrain -b shadow -b refract" gives six rows).
# The scene column is glmark2's -b form of the console's scene ("[shadow]
# <default>" -> shadow, "[build] use-vbo=false" -> build:use-vbo=false); the
# commit column reads <sha8>+tiled_rt=off|on with --commit (8 to 40 hex
# digits), else console+tiled_rt=off|on; selector and verdict line are
# --selector (default none) and --verdict (default 'console only, no verdict
# line'). Exit 0 with at least one row, 1 when the log has no arm-tagged
# glmark2-frame line, 2 usage.
#
#   tools/cts/x2-glmark2-scenes.sh --ab-slice <console> --commit <40 hex> --date YYYY-MM-DD --out <dir> [--suffix <word>] [--verdict <line>]...
#
# The console as a slice directory (tools/cts/log/README.md): slice.txt
# (board=x2, set=glmark2), cases.tsv (a scene and arm a row: 'glmark2 <scene>
# gc_tiled_rt=off|on', ms a frame; a plain single-arm console gives 'glmark2
# <scene>' with arm=none in the detail), console.txt and a README.md that says
# the run was measured on the Armadillo-X2 and lists the --verdict lines. <dir>
# must be named <date>-x2-glmark2-<sha8>[-<suffix>]. A console that
# check-redaction.py flags is refused (exit 2), nothing is redacted by hand;
# the result must pass slices.py check.
#
# ms/frame is page 0's v1 (the frame, t2 - t0, in us) / 1000; '-' elsewhere.
# These are X2 development numbers: they go into commit messages, docs/notes/
# and issue comments, never into a document.
#
# Refusals (exit 3, before any build or board step):
#   - HEAD (or --commit <rev>) is not an ancestor of origin/main;
#   - tracked changes in the work tree when building HEAD;
#   - an image without the watchdog marker 'gc_wdog_arm: armed'.
# NETBOOT_NO_WATCHDOG and BOARD_UART are unset for every board.sh call; board
# addresses (BOARD_HOST) come from the environment, never from here. The first
# run whose board does not come back (board.sh rc 5, or rc 6) stops the whole
# command (exit 5), without a retry: the board needs a person. A refused run
# (rc 3) stops it too. Any other not-done verdict (rc 4) is a row and the next
# run goes on.
#
# --dry-run: builds the images, then passes --dry-run to board.sh, which
# prints what it would do and touches nothing.
#
# Environment (all but ZEPHYR_WS and GLMARK2_SRC have a default):
#   ZEPHYR_WS        the west workspace (required)
#   GLMARK2_SRC      the glmark2 checkout of the sample (required)
#   BOARD_HOST       the X2 (read by board.sh)
#   X2SC_BOARD_SH    board.sh (default tools/board.sh of the checkout)
#   X2SC_WEST        west
#   X2SC_YAKOGL_TOOLS  the yakogl-tools binary (default YAKOGL_TOOLS, else
#                    built with cargo from the checkout)
#   X2SC_MODULES_SH  zephyr-modules.sh (default: the one beside this script)
#   X2SC_REPO        the checkout (default: this script's)
#   X2SC_MAIN_REF    the ref HEAD must be on (default origin/main)
#
# Row to add to tools/check.sh later (not added here: another plan owns it):
#   tools/cts/x2-glmark2-scenes-selftest.sh, in the host-script rows with the
#   other tools/cts/*-selftest.sh.
#
# ---- collect mode (added; the jump path below is not changed by it) -----------
#
#   tools/cts/x2-glmark2-scenes.sh --collect <dir> [--commit <sha>] [--image <zephyr.bin>]
#                                  [--fetch [--dry-run]]
#
# Prints the table of an earlier jump from its record, with no build, no
# kexec and no reboot. Why: on the X2 a task machine's ssh key lives in the
# board's tmpfs and goes with the reset that ends a run, so board.sh ends that
# run 'verdict=not_back record=absent' although the image ran, and the key is
# back only at the next turn. The procedure is one jump a turn, then, at the
# start of the next turn and before any other jump:
#
#   tools/cts/x2-glmark2-scenes.sh --collect <outdir>/<scene>/<run dir> --fetch
#
# <dir> is one run directory of tools/board.sh (<YYYYMMDD-HHMM>-<name>-<sha8>/
# with its meta.txt), or a directory holding some at any depth (a scene's
# directory, the <outdir> of a normal run, records/x2/<session>): one row a
# run, in path order. The columns are the normal table's:
#   scene, commit, selector  from the <outdir>'s table.tsv row with the same
#              verdict line when there is one; else the run's name without
#              -nosel/-p<N>, 'image:<sha8>' (the record names the image, not
#              the commit) and meta.txt's sel. --commit <sha> (8 to 40 hex
#              digits) gives the commit column instead; the +tiled_rt tag is
#              read from the scene directory's suffix.
#   verdict line  INDEX.txt's 'verdict: ' line verbatim (board.sh's own line;
#              it is not recomputed, and a collected record never changes it).
#   record words  the verdict line's record=, else the run's snvs.txt, else
#              (--fetch) LPGPR1..3 as the board holds them now; decoded and
#              turned into ms/frame as in a normal run.
# Before the table, one 'collect: <run>: ...' line a run says where the words
# came from, and one gives the watchdog check: 'gc_wdog_arm: armed' when the
# run's image (--image, default <outdir>/build/<scene dir>/zephyr/zephyr.bin)
# has the sha256 meta.txt recorded and carries the marker; 'MISSING' when it
# does not carry it; 'not checked' when the run's image is not there.
#
# --fetch (one run directory only; BOARD_HOST from the environment): reads
# LPGPR1..3 over ssh when the record has no words. It copies snvs_lpgpr
# (X2_TOOLS, default driver/tools/kexec-zephyr) into a fresh directory under
# the board's /tmp (a tmpfs), runs it without arguments (a read) and removes
# the directory. It writes no register, loads no kernel, stops nothing and
# never reboots. It refuses, reading nothing, when: meta.txt has no
# 'jump=ok' and t_reboot (nothing jumped); a run holds the board's lease; or
# the board's current boot did not begin within 1560 s after the jump (the
# boot is not the one that ended this run: a later run may have rewritten the
# words). --dry-run prints the ssh commands instead of running them.
# Nothing is written into the record directory or the <outdir>.
#
# Exit: 0 every row printed and every image 'armed'; 2 usage; 3 an image
# without the marker; 4 an image not checked, or --fetch refused or failed
# (the table is printed all the same). A collected not_back line does not
# make the exit 5: that stop was the earlier turn's.
#   X2SC_SSH, X2SC_SCP   ssh and scp of --fetch (the self-test's stubs)
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=${X2SC_REPO:-$(cd "$HERE/../.." && pwd)}
MAIN_REF=${X2SC_MAIN_REF:-origin/main}
BOARD_SH=${X2SC_BOARD_SH:-$REPO/tools/board.sh}
WEST=${X2SC_WEST:-west}
ZBOARD=armadillo_x2/mimx8ml8/a53
MARKER='gc_wdog_arm: armed'

die() { echo "x2-glmark2-scenes: $1" >&2; exit "${2:-2}"; }

# ---- the one-boot A/B console (CONFIG_GLMARK2_GC_TILED_RT_AB) -------------------

# ab_scene INFO: glmark2's -b form of a console scene name ("[terrain] <default>")
ab_scene() {
    local info=$1 name opts re='^\[([^]]*)\] ?(.*)$'
    [[ $info =~ $re ]] || { printf '%s' "$info"; return; }
    name=${BASH_REMATCH[1]} opts=${BASH_REMATCH[2]}
    if [ -z "$opts" ] || [ "$opts" = '<default>' ]; then printf '%s' "$name"; else printf '%s:%s' "$name" "$opts"; fi
}

# ab_knob CONSOLE: the knob a one-boot A/B console switched, from the sample's
# arm line ("glmark2: arm=off: gc_debug_set_<knob>(0) ..."): chain_open_kick
# (CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB), lane_z_mode
# (CONFIG_GLMARK2_GC_LANE_Z_MODE_AB, setter gc_debug_set_lane_z_literals),
# else tiled_rt (the first A/B image, whose lines are unchanged). Sets KNOB,
# and ARMV, the value each arm's rows carry after 'KNOB=': off|on, but for
# lane_z_mode the mode the arm's line names ('?' without that line).
KNOB=tiled_rt
declare -A ARMV
ab_knob() {
    local arm v
    KNOB=tiled_rt ARMV=([off]=off [on]=on)
    if grep -a -q 'glmark2: arm=[a-z]*: gc_debug_set_lane_z_literals(' "$1" 2> /dev/null; then
        KNOB=lane_z_mode
        for arm in off on; do
            v=$(sed -n "s/.*glmark2: arm=$arm: gc_debug_set_lane_z_literals(\([0-9]*\)).*/\1/p" "$1" | tail -1)
            ARMV[$arm]=${v:-?}
        done
    fi
    if grep -a -q 'glmark2: arm=[a-z]*: gc_debug_set_chain_open_kick(' "$1" 2> /dev/null; then KNOB=chain_open_kick; fi
}

# ab_rows CONSOLE COMMIT8 SELECTOR VERDICT: one row an arm and scene into ROWS
# (scene order of first appearance, off before on), one line a row and an arm
# into PICS. 1 when the console has no arm-tagged glmark2-frame line.
ab_rows() {
    local log=$1 c8=$2 sel=$3 verdict=$4 l arm info key us ms sc
    local -A frame=() frames=() fps=() pic=()
    local -a order=() outc=()
    ab_knob "$log"
    local re_frame='glmark2-frame: arm=(off|on) (.*): ([0-9]+) frames; us per frame: .*, frame ([0-9]+)'
    local re_result='glmark2-result: arm=(off|on) (.*): FPS: ([0-9]+) '
    local re_pic='glmark2-picture: arm=(off|on) (.*): ([^:]*)$'
    local re_out='glmark2: (arm=(off|on): score .*)$'
    while IFS= read -r l; do
        if [[ $l =~ $re_frame ]]; then
            arm=${BASH_REMATCH[1]} info=${BASH_REMATCH[2]}
            key=$info
            [ -n "${frame[off:$key]+x}${frame[on:$key]+x}" ] || order+=("$key")
            frames[$arm:$key]=${BASH_REMATCH[3]} frame[$arm:$key]=${BASH_REMATCH[4]}
        elif [[ $l =~ $re_result ]]; then
            fps[${BASH_REMATCH[1]}:${BASH_REMATCH[2]}]=${BASH_REMATCH[3]}
        elif [[ $l =~ $re_pic ]]; then
            pic[${BASH_REMATCH[1]}:${BASH_REMATCH[2]}]=${BASH_REMATCH[3]}
        elif [[ $l =~ $re_out ]]; then
            outc+=("outcome: ${BASH_REMATCH[1]}")
        fi
    done < <(grep -a -e 'glmark2-frame: arm=' -e 'glmark2-result: arm=' -e 'glmark2-picture: arm=' -e 'glmark2: arm=' "$log" 2> /dev/null | tr -d '\r')
    [ "${#order[@]}" -gt 0 ] || return 1
    for key in "${order[@]}"; do
        sc=$(ab_scene "$key")
        for arm in off on; do
            if [ -n "${frame[$arm:$key]+x}" ]; then
                us=${frame[$arm:$key]}
                ms=$(printf '%d.%03d' $((us / 1000)) $((us % 1000)))
                ROWS+=("$(printf '%s\t' "$sc" "$c8+$KNOB=${ARMV[$arm]}" "$sel" "$verdict" - \
                    "console: ${frames[$arm:$key]} frames, FPS ${fps[$arm:$key]:--}" "$ms")")
            else
                ROWS+=("$(printf '%s\t' "$sc" "$c8+$KNOB=${ARMV[$arm]}" "$sel" "$verdict" - \
                    "console: no arm=$arm glmark2-frame line for $key" -)")
            fi
            PICS+=("picture: $sc $c8+$KNOB=${ARMV[$arm]}: ${pic[$arm:$key]:-absent}")
        done
    done
    PICS+=(${outc[@]+"${outc[@]}"})
    return 0
}

ab_console_main() {
    local log='' c8=console sel=none verdict='console only, no verdict line'
    while [ $# -gt 0 ]; do
        case $1 in
        --ab-console) [ $# -ge 2 ] || die "--ab-console needs a console log"; log=$2; shift 2 ;;
        --commit)
            [ $# -ge 2 ] || die "--commit needs a commit"
            [[ $2 =~ ^[0-9a-f]{8,40}$ ]] || die "--ab-console --commit '$2': 8 to 40 lowercase hex digits (the column's text; nothing is checked out)"
            c8=${2:0:8}; shift 2 ;;
        --selector) [ $# -ge 2 ] || die "--selector needs a label"; sel=$2; shift 2 ;;
        --verdict) [ $# -ge 2 ] || die "--verdict needs a line"; verdict=$2; shift 2 ;;
        *) die "--ab-console: unknown argument '$1' (--ab-console <log> [--commit <sha>] [--selector <label>] [--verdict <line>])" ;;
        esac
    done
    [ -f "$log" ] || die "--ab-console: $log is not a file"
    ROWS=() PICS=()
    ab_rows "$log" "$c8" "$sel" "$verdict" || die "--ab-console: no arm-tagged glmark2-frame line in $log (not a CONFIG_GLMARK2_GC_TILED_RT_AB console)" 1
    printf 'scene\tcommit\tselector\tverdict line\trecord words\tdecoded\tms/frame\n'
    printf '%s\n' "${ROWS[@]}" | sed 's/\t$//'
    printf '%s\n' "${PICS[@]}"
    exit 0
}

# ---- --ab-slice: a console as a slice directory (tools/cts/log/README.md)
# ab_slice_main: --ab-slice <console> --commit <40 hex> --date YYYY-MM-DD --out <dir>
#   [--suffix <word>] [--verdict <line>]...
ab_slice_main() {
    local log='' commit='' date='' out='' suffix='' name sha8 here=${BASH_SOURCE[0]%/*}
    local -a verdicts=() rows=()
    local usage="--ab-slice <console> --commit <40 hex> --date YYYY-MM-DD --out <dir> [--suffix <word>] [--verdict <line>]..."
    while [ $# -gt 0 ]; do
        case $1 in
        --ab-slice) [ $# -ge 2 ] || die "--ab-slice needs a console log"; log=$2; shift 2 ;;
        --commit) [ $# -ge 2 ] || die "--commit needs a commit"; commit=$2; shift 2 ;;
        --date) [ $# -ge 2 ] || die "--date needs a day"; date=$2; shift 2 ;;
        --out) [ $# -ge 2 ] || die "--out needs a directory"; out=$2; shift 2 ;;
        --suffix) [ $# -ge 2 ] || die "--suffix needs a word"; suffix=$2; shift 2 ;;
        --verdict) [ $# -ge 2 ] || die "--verdict needs a line"; verdicts+=("$2"); shift 2 ;;
        *) die "--ab-slice: unknown argument '$1' ($usage)" ;;
        esac
    done
    [ -f "$log" ] || die "--ab-slice: $log is not a file"
    [[ $commit =~ ^[0-9a-f]{40}$ ]] || die "--ab-slice --commit: the full 40 lowercase hex digits (slice.txt's commit=)"
    [[ $date =~ ^20[0-9]{2}-[01][0-9]-[0-3][0-9]$ ]] || die "--ab-slice --date: YYYY-MM-DD"
    [ -n "$out" ] || die "--ab-slice needs --out ($usage)"
    [ -z "$suffix" ] || [[ $suffix =~ ^[a-z0-9]+$ ]] || die "--ab-slice --suffix: lower case letters and digits"
    sha8=${commit:0:8}
    name=$(basename "$out")
    [ "$name" = "$date-x2-glmark2-$sha8${suffix:+-$suffix}" ] ||
        die "--ab-slice: the directory must be named $date-x2-glmark2-$sha8${suffix:+-$suffix} (is '$name')"
    if [ -e "$out" ]; then
        { [ -d "$out" ] && [ -z "$(ls -A "$out")" ]; } || die "--ab-slice: $out exists and is not empty"
    fi
    # a console holding an address or a UART path is refused, never edited by hand
    python3 -I "$here/check-redaction.py" --files "$log" > /dev/null 2>&1 ||
        die "--ab-slice: $log holds something check-redaction.py flags (address, UART path, ...); redact it (tools/cts/console-redact.py) first"
    ab_knob "$log"
    [ "$KNOB" != lane_z_mode ] ||
        die "--ab-slice: $log is a lane-z mode A/B console, which only an STM32MP257F-DK image prints; this writes an X2 slice (read its rows with --ab-console)"
    ROWS=() PICS=()
    local chk mode=ab l ms f arm sc dec r st kn
    if ab_rows "$log" x x none x; then
        for r in "${ROWS[@]}"; do
            IFS=$'\t' read -r sc f _ _ _ dec ms <<< "$r"
            arm=${f#*+$KNOB=}
            kn=$KNOB; [ "$KNOB" = chain_open_kick ] || kn=gc_tiled_rt
            st=Pass; [ "$ms" != - ] || st=NoResult
            rows+=("$(printf 'glmark2 %s %s=%s\t%s\t%s\t%s' "$sc" "$kn" "$arm" "$st" "$ms" "arm=$arm; $dec")")
        done
    else
        mode=single
        # A plain console: the scene's "glmark2-frame: [scene] ...: N frames; ... frame US"
        # line carries the tag and the ms a frame; the unlabelled " FPS: n FrameTime: x ms"
        # line comes before it, with other lines (LCDIF errors, ...) in between, so the FPS
        # is the last one seen when a frame line arrives, not a neighbour of the tag.
        local re_pf='^glmark2-frame: (\[[^]]*\] ?.*): ([0-9]+) frames; us per frame: .*, frame ([0-9]+)' fps=- us
        local re_fps='^ *FPS: ([0-9]+) FrameTime: [0-9]+\.[0-9]+ ms *$'
        while IFS= read -r l; do
            l=$(sed -E 's/^[0-9]{2}:[0-9]{2}:[0-9]{2} //' <<< "${l%$'\r'}")
            if [[ $l =~ $re_fps ]]; then
                fps=${BASH_REMATCH[1]}
            elif [[ $l =~ $re_pf ]]; then
                us=${BASH_REMATCH[3]}
                ms=$(printf '%d.%03d' $((us / 1000)) $((us % 1000)))
                rows+=("$(printf 'glmark2 %s\tPass\t%s\tarm=none; console: %s frames, FPS %s' "$(ab_scene "${BASH_REMATCH[1]}")" "$ms" "${BASH_REMATCH[2]}" "$fps")")
                fps=-
            fi
        done < <(grep -a -v -e 'arm=' "$log")
        if [ "${#rows[@]}" -eq 0 ]; then
            # no glmark2-frame lines: the FPS line with the scene tag on it
            local re='^(\[[^]]*\] ?.*): FPS: ([0-9]+) FrameTime: ([0-9]+\.[0-9]+) ms *$'
            while IFS= read -r l; do
                l=$(sed -E 's/^[0-9]{2}:[0-9]{2}:[0-9]{2} //' <<< "${l%$'\r'}")
                [[ $l =~ $re ]] || continue
                rows+=("$(printf 'glmark2 %s\tPass\t%s\tarm=none; FPS %s' "$(ab_scene "${BASH_REMATCH[1]}")" "${BASH_REMATCH[3]}" "${BASH_REMATCH[2]}")")
            done < <(grep -a -v -e 'arm=' "$log")
        fi
        [ "${#rows[@]}" -gt 0 ] || die "--ab-slice: no 'glmark2-frame:' or 'FPS: n FrameTime: x ms' scene line in $log" 1
    fi
    mkdir -p "$out"
    hdr() { printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# %s\n' "$1"; }
    {
        hdr "$name: what ran, against which commit, when (tools/cts/log/README.md, \"The slice format\")"
        printf 'board=x2\nset=glmark2\ncommit=%s\ndate=%s\nresult=cases\nvalue=ms\n' "$commit" "$date"
        if [ "$mode" = ab ]; then
            if [ "$KNOB" = chain_open_kick ]; then printf 'variant=chainkickab\n'; else printf 'variant=tiledrtab\n'; fi
        fi
    } > "$out/slice.txt"
    {
        hdr "$name: one line per scene and arm, ms a frame, read from the console by tools/cts/x2-glmark2-scenes.sh --ab-slice"
        printf 'case\tstatus\tvalue\tdetail\n'
        printf '%s\n' "${rows[@]}" | LC_ALL=C sort -t "$(printf '\t')" -k1,1
    } > "$out/cases.tsv"
    { hdr "$name: the console of the run (check-redaction.py found nothing in it)"; cat "$log"; } > "$out/console.txt"
    {
        printf '<!-- SPDX-License-Identifier: Apache-2.0 -->\n<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->\n'
        printf '# %s\n\n' "$name"
        printf 'Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.\n\n'
        printf -- '- commit: %s (%s), an origin/main commit; the board images were built from it.\n' "$sha8" "$commit"
        if [ "$mode" = ab ] && [ "$KNOB" = chain_open_kick ]; then
            printf -- '- A one-boot A/B image (CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB): each scene ran with chain_open_kick (gc_debug_set_chain_open_kick) off, then on. cases.tsv has one row per scene and arm, `glmark2 <scene> chain_open_kick=off|on`; value = ms a frame (the glmark2-frame line, frame us / 1000); slice.txt has `variant=chainkickab`.\n'
        elif [ "$mode" = ab ]; then
            printf -- '- A one-boot A/B image (CONFIG_GLMARK2_GC_TILED_RT_AB): each scene ran with gc_tiled_rt off, then on. cases.tsv has one row per scene and arm, `glmark2 <scene> gc_tiled_rt=off|on`; value = ms a frame (the glmark2-frame line, frame us / 1000); slice.txt has `variant=tiledrtab`.\n'
        else
            printf -- '- A plain single-arm console: no arm. cases.tsv has one row per scene, `glmark2 <scene>`; value = ms a frame (the glmark2-frame line'"'"'s frame time in us / 1000; a console without glmark2-frame lines gives the ms of the scene FPS line); the detail says arm=none.\n'
        fi
        printf -- '- console.txt is the console as given, whole (not split by position), after check-redaction.py found nothing in it.\n'
        printf -- '- Written by `tools/cts/x2-glmark2-scenes.sh --ab-slice`; a development measurement, no score.\n\n'
        printf '## Verdict lines (tools/board.sh, verbatim)\n\n'
        if [ "${#verdicts[@]}" -gt 0 ]; then printf -- '- `%s`\n' "${verdicts[@]}"; else printf 'None given (console only, no verdict line).\n'; fi
    } > "$out/README.md"
    if ! chk=$(python3 -I "$here/slices.py" check "$out" 2>&1); then
        printf '%s\n' "$chk" >&2
        rm -rf "$out"
        die "--ab-slice: the slice does not pass slices.py check" 1
    fi
    echo "x2-glmark2-scenes: wrote $out ($mode, ${#rows[@]} case(s))"
    exit 0
}

# ---- collect mode: everything of it is in this block; with --collect among
# the arguments nothing below the block runs, without it nothing of the block
collect_main() {
    local dir='' fetch=0 dry=0 ccommit='' image='' d rc=0 n one
    local -a runs=()
    while [ $# -gt 0 ]; do
        case $1 in
        --collect) [ $# -ge 2 ] || die "--collect needs a record directory"; dir=$2; shift 2 ;;
        --commit)
            [ $# -ge 2 ] || die "--commit needs a commit"
            [[ $2 =~ ^[0-9a-f]{8,40}$ ]] || die "--collect --commit '$2': 8 to 40 lowercase hex digits (the column's text; nothing is checked out)"
            ccommit=${2:0:8}; shift 2 ;;
        --image) [ $# -ge 2 ] || die "--image needs a file"; image=$2; shift 2 ;;
        --fetch) fetch=1; shift ;;
        --dry-run) dry=1; shift ;;
        -h | --help) sed -n '/^# ---- collect mode (added/,/^set -u$/{/^set -u$/!p}' "$0"; exit 0 ;;
        *) die "--collect: unknown argument '$1' (--collect <dir> [--commit <sha>] [--image <file>] [--fetch [--dry-run]])" ;;
        esac
    done
    [ -d "$dir" ] || die "--collect: $dir is not a directory"
    dir=$(cd "$dir" && pwd)
    if [ -f "$dir/meta.txt" ]; then
        runs=("$dir")
    else
        while IFS= read -r d; do
            d=${d%/meta.txt}
            [[ ${d##*/} =~ ^[0-9]{8}-[0-9]{4}-.+-([0-9a-f]{8}|probe)$ ]] && runs+=("$d")
        done < <(find "$dir" -name meta.txt -type f 2> /dev/null | LC_ALL=C sort)
    fi
    n=${#runs[@]}
    [ "$n" -gt 0 ] || die "--collect: no run record (a <YYYYMMDD-HHMM>-<name>-<sha8>/meta.txt) in $dir" 1
    if [ "$n" != 1 ]; then
        [ "$fetch" = 0 ] || die "--fetch reads the board's one record: give the one run directory of the last jump, not $n runs"
        [ -z "$image" ] || die "--image is one run's image: give one run directory, not $n runs"
    fi
    [ "$dry" = 0 ] || [ "$fetch" = 1 ] || die "--collect --dry-run goes with --fetch (a collect without --fetch touches no board)"
    # the decoder, as the jump path defines it further down (one definition)
    eval "$(sed -n '/^ytools() {$/,/^}$/p' "$0")"
    declare -F ytools > /dev/null || die "--collect: no ytools function in $0"
    ROWS=()
    for d in "${runs[@]}"; do
        collect_one "$d" "$fetch" "$dry" "$ccommit" "$image"
        one=$?
        # the worst of the runs: 3 (no marker) over 4 (not checked, no fetch) over 0
        if [ "$one" = 3 ] || { [ "$one" != 0 ] && [ "$rc" = 0 ]; }; then rc=$one; fi
    done
    printf 'scene\tcommit\tselector\tverdict line\trecord words\tdecoded\tms/frame\n'
    printf '%s\n' "${ROWS[@]}" | sed 's/\t$//'
    exit "$rc"
}

cmget() { sed -n "s/^$2=//p" "$1/meta.txt" 2> /dev/null | tail -1; }

# collect_fetch RUN DRY: LPGPR1..3 of the board as "w0 w1 w2" into C_WORDS; a
# read only (no write, no kexec, no reboot). 1: refused or failed, C_WHY says why.
collect_fetch() {
    local run=$1 dry=$2 t tool rdir st up bnow exp now age out l
    local -a ssh=("${X2SC_SSH:-ssh}" -o BatchMode=yes -o ConnectTimeout=15)
    C_WORDS='' C_WHY=''
    [ -n "${BOARD_HOST:-}" ] || die "--fetch: set BOARD_HOST (the X2, as board.sh reads it)"
    t=$(cmget "$run" t_reboot)
    if [ "$(cmget "$run" jump)" != ok ] || ! [[ $t =~ ^[0-9]+$ ]]; then
        C_WHY="meta.txt has no jump=ok with a t_reboot: this run never jumped, the board holds no record of it"
        return 1
    fi
    tool=${X2_TOOLS:-$REPO/driver/tools/kexec-zephyr}/snvs_lpgpr
    rdir=/tmp/yakogl-collect.$$
    if [ "$dry" = 1 ]; then
        echo "DRY board\$ cut -d' ' -f1 /proc/uptime; date +%s; sed -n 's/^expires=//p' /tmp/yakogl-board.lease   # no lease held, and this boot began within 1560 s after the jump"
        echo "DRY host\$ scp snvs_lpgpr <BOARD_HOST>:$rdir/   # a fresh directory on the board's tmpfs"
        echo "DRY board\$ $rdir/snvs_lpgpr; rm -rf $rdir   # LPGPR0..3 read (no write), the copy removed"
        C_WHY="dry run: nothing was read"
        return 1
    fi
    [ -f "$tool" ] || { C_WHY="no snvs_lpgpr binary in ${X2_TOOLS:-driver/tools/kexec-zephyr} (X2_TOOLS)"; return 1; }
    st=$("${ssh[@]}" "$BOARD_HOST" "cut -d' ' -f1 /proc/uptime; date +%s; sed -n 's/^expires=//p' /tmp/yakogl-board.lease 2>/dev/null" < /dev/null 2> /dev/null) ||
        { C_WHY="ssh to the board failed: nothing was read"; return 1; }
    { read -r up; read -r bnow; read -r exp; } <<< "$st"
    up=${up%.*}
    if ! [[ $up =~ ^[0-9]+$ ]] || ! [[ $bnow =~ ^[0-9]+$ ]]; then C_WHY="the board's uptime and clock did not read as numbers"; return 1; fi
    if [[ ${exp:-} =~ ^[0-9]+$ ]] && [ "$exp" -gt "$bnow" ]; then
        C_WHY="a run holds the board's lease: nothing was read"
        return 1
    fi
    now=$(date +%s)
    age=$((now - up - t))
    if [ "$age" -lt -60 ] || [ "$age" -gt 1560 ]; then
        C_WHY="the board's current boot began ${age} s after the jump, not within 0..1560 s: it is not the boot that ended this run, a later run may have rewritten LPGPR1..3; nothing was read"
        return 1
    fi
    "${ssh[@]}" "$BOARD_HOST" "mkdir -m 700 $rdir" < /dev/null 2> /dev/null || { C_WHY="cannot create $rdir on the board"; return 1; }
    if ! "${X2SC_SCP:-scp}" -q -o BatchMode=yes -o ConnectTimeout=15 "$tool" "$BOARD_HOST:$rdir/" < /dev/null 2> /dev/null; then
        "${ssh[@]}" "$BOARD_HOST" "rm -rf $rdir" < /dev/null > /dev/null 2>&1
        C_WHY="scp of snvs_lpgpr failed"
        return 1
    fi
    out=$("${ssh[@]}" "$BOARD_HOST" "$rdir/snvs_lpgpr; rc=\$?; rm -rf $rdir; exit \$rc" < /dev/null 2> /dev/null)
    l=$(sed -n 's/^0x303700[9][048c]: 0x\([0-9a-f]\{8\}\)$/\1/p' <<< "$out" | xargs)
    # shellcheck disable=SC2086  # four words
    set -- $l
    [ $# = 4 ] || { C_WHY="snvs_lpgpr did not print the four LPGPR words"; return 1; }
    C_WORDS="$2 $3 $4"
}

# collect_one RUN FETCH DRY COMMIT IMAGE: one row into ROWS, two 'collect:'
# lines; returns 0, 3 (an image without the marker) or 4 (not checked, no fetch)
collect_one() {
    local run=$1 fetch=$2 dry=$3 ccommit=$4 image=$5
    local base name us sel label line parent out dsuf tag='' part scene commit trow rec words=- dec=- ms=- src v1 rc=0 img want got w
    base=${run##*/}
    name=$(cmget "$run" name)
    [ -n "$name" ] || { name=${base#*-}; name=${name#*-}; name=${name%-*}; }
    us=$name
    [[ $us =~ ^(.+)-(nosel|p[0-9]+)$ ]] && us=${BASH_REMATCH[1]}
    sel=$(cmget "$run" sel)
    label=${sel:-none}
    line=$(sed -n 's/^verdict: //p' "$run/INDEX.txt" 2> /dev/null | tail -1)
    parent=$(dirname "$run")
    out=$(dirname "$parent")
    parent=${parent##*/}
    # the directory suffix --conf gave the scene's directory, back into the commit column's tag
    dsuf=
    case $parent in "$us"-*) dsuf=${parent#"$us"-} ;; esac
    for part in ${dsuf//-/ }; do
        if [[ $part =~ ^(tiled_rt)_(.+)$ ]]; then tag+="+${BASH_REMATCH[1]}=${BASH_REMATCH[2]}"; else tag+="+$part"; fi
    done
    scene=$us commit="image:${base##*-}$tag"
    if [ -n "$line" ] && [ -f "$out/table.tsv" ]; then
        trow=$(awk -F'\t' -v l="$line" '$4 == l { print $1 "\t" $2 "\t" $3; exit }' "$out/table.tsv")
        if [ -n "$trow" ]; then IFS=$'\t' read -r scene commit label <<< "$trow"; fi
    fi
    [ -z "$ccommit" ] || commit=$ccommit$tag
    # the record words: the verdict line's, the run's snvs.txt, the board's (--fetch)
    rec=$(sed -n 's/.* record=\([^ ]*\).*/\1/p' <<< "$line")
    if [ -n "$rec" ] && [ "$rec" != absent ]; then
        words=${rec//,/ } src="the verdict line's record="
    else
        w=
        [ ! -f "$run/snvs.txt" ] || w=$(xargs < "$run/snvs.txt")
        # three words on the X2 (w0..w2); a fourth, never stored, reads zero
        if [[ $w =~ ^([0-9a-f]{8}\ [0-9a-f]{8}\ [0-9a-f]{8})(\ 00000000)?$ ]]; then
            words=${BASH_REMATCH[1]} src="the run's snvs.txt"
        elif [ "$fetch" = 1 ]; then
            if collect_fetch "$run" "$dry"; then
                words=$C_WORDS src="LPGPR1..3 read from the board now (no jump, no reboot)"
                [ "$words" != "$(cmget "$run" rec0)" ] || src+="; equal to the cleared record (rec0): the image stored none"
            else
                src="none (--fetch: $C_WHY)" rc=4
            fi
        else
            src="none (the record has no words; --fetch reads the board's)"
        fi
    fi
    echo "collect: $base: record words: $src"
    if [ "$words" != - ]; then
        # as run_one: three hex words through yakogl-tools, page 0's v1 is the frame in us
        # shellcheck disable=SC2086  # three hex words
        dec=$(ytools record --words 3 ${words//0x/} 2> /dev/null | tr '\n' ' ' | sed 's/ *$//')
        [ -n "$dec" ] || dec=-
        if [[ $dec =~ page\ ([0-9]+):\ ([0-9]+)\ ([0-9]+)\ ([0-9]+)\ ([0-9]+) ]]; then
            dec="page ${BASH_REMATCH[1]}: v0=${BASH_REMATCH[2]} v1=${BASH_REMATCH[3]} v2=${BASH_REMATCH[4]} v3=${BASH_REMATCH[5]}"
            if [ "${BASH_REMATCH[1]}" = 0 ] && [ "$label" != none ]; then
                v1=${BASH_REMATCH[3]}
                ms=$(printf '%d.%03d' $((v1 / 1000)) $((v1 % 1000)))
            fi
        fi
    fi
    # the watchdog marker of the run's own image
    img=${image:-$out/build/$parent/zephyr/zephyr.bin}
    want=$(cmget "$run" image_sha256)
    [ -n "$want" ] || want=${base##*-}
    if [ ! -f "$img" ]; then
        echo "collect: $base: gc_wdog_arm: not checked (the run's image is not at ${image:+--image }${image:-<outdir>/build/$parent/zephyr/zephyr.bin})"
        [ "$rc" != 0 ] || rc=4
    else
        got=$(sha256sum "$img" | cut -d' ' -f1)
        if [ "${got:0:${#want}}" != "$want" ]; then
            echo "collect: $base: gc_wdog_arm: not checked (the image there has sha256 ${got:0:8}, the run's is ${want:0:8})"
            [ "$rc" != 0 ] || rc=4
        elif grep -aqF "$MARKER" "$img"; then
            echo "collect: $base: $MARKER (the run's image, sha256 ${got:0:8})"
        else
            echo "collect: $base: gc_wdog_arm: MISSING (the run's image, sha256 ${got:0:8}, has no '$MARKER')"
            rc=3
        fi
    fi
    ROWS+=("$(printf '%s\t' "$scene" "$commit" "$label" "${line:-stop: no verdict line in INDEX.txt}" "$words" "$dec" "$ms")")
    return "$rc"
}

for a in "$@"; do
    [ "$a" = -- ] && break
    [ "$a" != --collect ] || collect_main "$@"
    [ "$a" != --ab-console ] || ab_console_main "$@"
    [ "$a" != --ab-slice ] || ab_slice_main "$@"
done
unset a

DRY=0 COMMIT=HEAD
CONFS=() TAG= DSUF=
CONF_ALLOW=(CONFIG_GLMARK2_GC_TILED_RT CONFIG_GLMARK2_GC_TILED_RT_AB CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB)
AB=0 KNOB1=0 ABK=tiled_rt ABN=0
while [ $# -gt 0 ]; do
    case $1 in
    --dry-run) DRY=1; shift ;;
    --commit) [ $# -ge 2 ] || die "--commit needs a revision"; COMMIT=$2; shift 2 ;;
    --conf)
        [ $# -ge 2 ] || die "--conf needs KEY=VAL"
        [[ $2 =~ ^([A-Za-z0-9_]+)=([A-Za-z0-9_]+)$ ]] || die "--conf '$2': KEY=VAL, letters, digits and _ only"
        ckey=${BASH_REMATCH[1]} cval=${BASH_REMATCH[2]}
        case " ${CONF_ALLOW[*]} " in
        *" $ckey "*) ;;
        *) die "refused: --conf key '$ckey' is not in the allowlist (${CONF_ALLOW[*]})" ;;
        esac
        CONFS+=("-D$ckey=$cval")
        if [ "$ckey" = CONFIG_GLMARK2_GC_TILED_RT_AB ] && [ "$cval" = y ]; then
            # the commit column's tag is the arm's, per row (ab_rows)
            AB=1 ABN=$((ABN + 1)) DSUF=$DSUF-ab_tiled_rt
            shift 2
            continue
        fi
        if [ "$ckey" = CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB ] && [ "$cval" = y ]; then
            AB=1 ABN=$((ABN + 1)) ABK=chain_open_kick DSUF=$DSUF-ab_chain_open_kick
            shift 2
            continue
        fi
        [ "$ckey$cval" != CONFIG_GLMARK2_GC_TILED_RTy ] || KNOB1=1
        ctag=${ckey#CONFIG_GLMARK2_GC_}
        ctag=$(tr '[:upper:]' '[:lower:]' <<< "$ctag")
        [ "$cval" = y ] || ctag=$ctag=$cval
        TAG=$TAG+$ctag
        DSUF=$DSUF-${ctag//=/_}
        shift 2 ;;
    -h | --help) sed -n '5,/^# ---- collect mode (added/p' "$0" | sed '$d'; exit 0 ;;
    --) shift; break ;;
    -*) die "unknown option $1" ;;
    *) break ;;
    esac
done
[ "$ABN" -le 1 ] || die "refused: CONFIG_GLMARK2_GC_TILED_RT_AB=y and CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y exclude each other (one A/B image switches one knob)"
[ "$AB$KNOB1" != 11 ] || die "refused: CONFIG_GLMARK2_GC_TILED_RT_AB=y and CONFIG_GLMARK2_GC_TILED_RT=y exclude each other (the A/B image sets the knob itself)"
[ $# -ge 2 ] || die "usage: x2-glmark2-scenes.sh [--dry-run] [--commit <rev>] [--conf KEY=VAL]... <outdir> <scene>..."
OUT=$1
shift
SCENES=("$@")
for s in "${SCENES[@]}"; do
    [[ $s =~ ^[A-Za-z0-9_:=.-]+$ ]] || die "scene '$s': letters, digits and _:=.- only"
done
[ -n "${ZEPHYR_WS:-}" ] || die "set ZEPHYR_WS to the west workspace"
[ -n "${GLMARK2_SRC:-}" ] || die "set GLMARK2_SRC to the glmark2 checkout"

# ---- the commit: on origin/main, or refused ----------------------------------
SHA=$(git -C "$REPO" rev-parse --verify -q "$COMMIT^{commit}") || die "no commit $COMMIT in $REPO" 3
git -C "$REPO" rev-parse --verify -q "$MAIN_REF^{commit}" > /dev/null ||
    die "no $MAIN_REF in $REPO: cannot show that $COMMIT is on it" 3
git -C "$REPO" merge-base --is-ancestor "$SHA" "$MAIN_REF" ||
    die "refused: $SHA is not an ancestor of $MAIN_REF (only images from a commit on main run on the board)" 3
SHORT=$(git -C "$REPO" rev-parse --short=8 "$SHA")
SRC=$REPO
if [ "$SHA" = "$(git -C "$REPO" rev-parse HEAD)" ]; then
    git -C "$REPO" diff --quiet HEAD -- ||
        die "refused: tracked changes in $REPO; the image would not be the commit $SHORT" 3
fi

mkdir -p "$OUT" || die "cannot create $OUT"
OUT=$(cd "$OUT" && pwd)
if [ "$SHA" != "$(git -C "$REPO" rev-parse HEAD)" ]; then
    SRC=$OUT/tree-$SHORT
    [ -e "$SRC" ] || git -C "$REPO" worktree add --detach -q "$SRC" "$SHA" || die "cannot check out $SHORT"
fi

PAGE4=0
if git -C "$REPO" show "$SHA:driver/samples/zephyr/glmark2/src/gm_perf_page.h" 2> /dev/null |
    grep -Eq '^#define[[:space:]]+GM_PERF_PAGES[[:space:]]+[5-9]'; then PAGE4=1; fi
SELS=("" 0x1000 0x1001 0x1003)
[ "$PAGE4" = 1 ] && SELS+=(0x1004)
# the A/B image: one run a scene; its console holds both arms, a page one
[ "$AB" = 0 ] || SELS=("")

ytools() {
    local bin=${X2SC_YAKOGL_TOOLS:-${YAKOGL_TOOLS:-}}
    if [ -z "$bin" ]; then
        (cd "$REPO" && timeout -k 30 "${X2SC_BUILD_TIMEOUT:-1500}" cargo build -q -p yakogl-tools) >&2 || die "cannot build yakogl-tools"
        bin=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 2> /dev/null |
            sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/debug/yakogl-tools
        [ -x "$bin" ] || die "no yakogl-tools binary at $bin"
        X2SC_YAKOGL_TOOLS=$bin
    fi
    "$bin" "$@"
}

# ---- one image a scene ---------------------------------------------------------
build_image() {
    local scene=$1 b=$OUT/build/$1$DSUF mods
    mods=$("${X2SC_MODULES_SH:-$HERE/zephyr-modules.sh}" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
    mkdir -p "$OUT/build"
    (cd "$ZEPHYR_WS" && timeout -k 30 "${X2SC_BUILD_TIMEOUT:-1500}" "$WEST" build -p always -b "$ZBOARD" -d "$b" "$SRC/driver/samples/zephyr/glmark2" -- \
        "-DZEPHYR_MODULES=$mods" "-DGLMARK2_SRC=$GLMARK2_SRC" \
        "-DCONFIG_GLMARK2_ARGS=\"-b $scene\"" ${CONFS[@]+"${CONFS[@]}"}) > "$b.log" 2>&1 < /dev/null ||
        die "build of $scene failed (see $b.log)" 4
    [ -s "$b/zephyr/zephyr.bin" ] || die "build of $scene left no $b/zephyr/zephyr.bin" 4
    grep -aqF "$MARKER" "$b/zephyr/zephyr.bin" ||
        die "refused: the image of $scene has no watchdog marker '$MARKER'" 3
    IMG=$b/zephyr/zephyr.bin
}

ROWS=() PICS=() ABNOTES=()
STOP=0
row() { ROWS+=("$(printf '%s\t' "$@")"); }

run_one() {
    local scene=$1 sel=$2 name rc line verdict rec words dec ms v1 label
    label=${sel:-none}
    if [ -n "$sel" ]; then name=${scene//[:=]/_}-p$((sel & 0xff)); else name=${scene//[:=]/_}-nosel; fi
    local logdir=$OUT/${scene//[:=]/_}$DSUF
    mkdir -p "$logdir"
    # no NETBOOT_NO_WATCHDOG, no BOARD_UART, whatever the caller exported
    local -a envc=(env -u NETBOOT_NO_WATCHDOG -u BOARD_UART -u SEL)
    [ -n "$sel" ] && envc+=("SEL=$sel")
    local -a dry=()
    [ "$DRY" = 1 ] && dry=(--dry-run)
    # board.sh's own worst case is about 45 min with LOCK_WAIT 300 (1500 s wait for ssh); 3300 s is the cap here,
    # and the record directory exists from board.sh's start, so a cut-off run still has its name
    timeout -k 60 "${X2SC_RUN_TIMEOUT:-3300}" "${envc[@]}" "$BOARD_SH" ${dry[@]+"${dry[@]}"} x2 run "$IMG" "$logdir" "$name" < /dev/null > "$logdir/$name.out"
    rc=$?
    case $rc in 124 | 137) echo "x2-glmark2-scenes: $name: board.sh cut off after ${X2SC_RUN_TIMEOUT:-3300} s (record dir: $(ls -d "$logdir"/*-"$name"-* 2> /dev/null | tail -1))" >&2; rc=5 ;; esac
    line=$(grep -a ' verdict=' "$logdir/$name.out" | tail -1)
    verdict=$(sed -n 's/.* verdict=\([^ ]*\).*/\1/p' <<< "$line")
    rec=$(sed -n 's/.* record=\([^ ]*\).*/\1/p' <<< "$line")
    words=- dec=- ms=-
    if [ -n "$rec" ] && [ "$rec" != absent ]; then
        words=${rec//,/ }
        # shellcheck disable=SC2086  # three hex words
        dec=$(ytools record --words 3 ${words//0x/} 2> /dev/null | tr '\n' ' ' | sed 's/ *$//')
        [ -n "$dec" ] || dec=-
        if [[ $dec =~ page\ ([0-9]+):\ ([0-9]+)\ ([0-9]+)\ ([0-9]+)\ ([0-9]+) ]]; then
            dec="page ${BASH_REMATCH[1]}: v0=${BASH_REMATCH[2]} v1=${BASH_REMATCH[3]} v2=${BASH_REMATCH[4]} v3=${BASH_REMATCH[5]}"
            if [ "${BASH_REMATCH[1]}" = 0 ] && [ -n "$sel" ]; then
                v1=${BASH_REMATCH[3]}
                ms=$(printf '%d.%03d' $((v1 / 1000)) $((v1 % 1000)))
            fi
        fi
    fi
    [ "$DRY" = 1 ] && [ -z "$line" ] && line="(dry-run, rc=$rc)"
    if [ "$AB" = 1 ]; then
        # the arms from the run's console (board.sh's console.txt, newest run of this name)
        local rd con
        rd=$(find "$logdir" -mindepth 1 -maxdepth 1 -type d -name "*-$name-*" 2> /dev/null | LC_ALL=C sort | tail -1)
        con=${rd:+$rd/console.txt}
        if [ -n "$con" ] && [ -f "$con" ] && ab_rows "$con" "$SHORT$TAG" "$label" "${line:-no verdict line, rc=$rc}"; then
            :
        else
            ABNOTES+=("ab: $scene: no arm-tagged glmark2-frame line in ${con:-console.txt (no run directory)}: one row, no arms (set X2_CONSOLE_LOG so board.sh writes console.txt)")
            row "$scene" "$SHORT$TAG+$ABK=ab" "$label" "${line:-no verdict line, rc=$rc}" "$words" "$dec" "$ms"
        fi
    else
        row "$scene" "$SHORT$TAG" "$label" "${line:-no verdict line, rc=$rc}" "$words" "$dec" "$ms"
    fi
    case $rc in
    0 | 4) ;;
    *) STOP=$rc ;;
    esac
}

for scene in "${SCENES[@]}"; do
    build_image "$scene"
    for sel in "${SELS[@]}"; do
        run_one "$scene" "$sel"
        [ "$STOP" = 0 ] || break 2
    done
done

# ---- the table -----------------------------------------------------------------
{
    printf 'scene\tcommit\tselector\tverdict line\trecord words\tdecoded\tms/frame\n'
    printf '%s\n' "${ROWS[@]}" | sed 's/\t$//'
} | tee "$OUT/table.tsv"
if [ "$AB" = 1 ]; then
    printf '%s\n' ${PICS[@]+"${PICS[@]}"} | tee "$OUT/pictures.txt"
    printf '%s\n' ${ABNOTES[@]+"${ABNOTES[@]}"}
fi

case $STOP in
0) exit 0 ;;
3) echo "x2-glmark2-scenes: a run was refused, stopped (nothing was retried)" >&2; exit 3 ;;
5 | 6) echo "x2-glmark2-scenes: the board did not come back (rc $STOP): stopped, no retry; it needs a person" >&2; exit 5 ;;
*) echo "x2-glmark2-scenes: board.sh failed (rc $STOP): stopped, no retry" >&2; exit "$STOP" ;;
esac
