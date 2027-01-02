#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The STM32MP257F-DK's dEQP-GLES2 sweep (roadmap P9), shard by shard.
#
#   tools/cts/mp2-deqp-sweep.sh [--dry-run] [--case-list FILE] [--exclude FILE]
#       [--first N] [--last N] [--budget-ms MS] [--times TSV] [--report-only]
#       <zephyr.bin> <outdir>
#
# Steps: (1) the case list (default mp2-deqp-gles2.txt minus
# mp2-deqp-gles2-exclude.txt, read the way mp2-deqp-list-check.sh reads them:
# the mustpass cases of gles2-mustpass.txt that a listed group covers and no
# exclusion covers; a --case-list FILE is taken as one case per line as it
# is, minus --exclude if given) is written to OUT/cases.txt and split by
# mp2-deqp-shards.py into OUT/shards/ (--max-bytes: the image's slot room); (2) for each shard (--first/--last
# pick a range of shard numbers, to resume or split a sweep)
# mp2-deqp-slot.py writes the shard's case list into a copy of <zephyr.bin>,
# OUT/slot-NNNN.bin, and the runner runs it:
# RUNNER run <bin> OUT/run/shard-NNNN shard-NNNN; (3) the shard's log
# OUT/shard-NNNN.log is the runner's own output plus every console.txt it left
# under OUT/run/shard-NNNN; a shard whose log already holds a
# "deqp: <Status> <case>" result line for every case of the shard is skipped (a
# log that stops part way, as a lifetime end leaves one, is run again); (4) mp2-p9-diff.py reads all
# logs, given --cases OUT/cases.txt (only those cases can be missing) and --exclude of the exclude file in use, so a name that file covers
# is "excluded", not "missing" (its exit 1, new failures or missing cases, is
# this script's); (5) mp2-log-redact-check.sh OUT: a hit (or an unreadable
# input) makes the sweep exit 1, the logs must be redacted before commit.
#
# Env: MP2_SWEEP_RUNNER the runner command (default tools/board-stm32mp2.sh),
# MP2_DEQP_EXCLUDE the exclude file when --exclude is not given (default
# mp2-deqp-gles2-exclude.txt with the default case list; none with --case-list),
# PYTHON (python3), RUN_BOUND (the runner's wait for the image's end; left
# unset it becomes the dEQP lifetime, CONFIG_YAKOGL_STM32MP2_LIFETIME_S of
# boards/stm32mp257f_dk_stm32mp257fxx_a35.conf, plus 100 s, and is printed:
# the runner's own default of 120 s would end a 600 s run as not_back),
# MP2_SDLOG (1: blind shards through the card channel, below) and
# MP2_RAMLOG_CONFIG (the image's .config for it).
# The runner's exit 5 (the board did not come back) and 7 (needs a person)
# and SIGINT/SIGTERM stop the sweep at once: the runner's undo lines are
# printed from the shard log and the sweep says the board needs a person. It
# never retries a shard, resets or disarms the board itself, and runs no diff.
# --dry-run prints every command and runs none: the shard files do not exist
# then, so the per-shard commands are printed once with NNNN for the number.
#
# MP2_SDLOG=1 (blind shards, MP2_NO_CONSOLE=1, through the card channel of
# tools/board-stm32mp2.sh, its header's "MP2_SDLOG=1"): passed on to the
# runner (the runner line says "MP2_SDLOG=1"). Before any shard, dry run or
# not, the image's Zephyr .config (MP2_RAMLOG_CONFIG, else .config beside
# <zephyr.bin>, as the runner reads it) must have CONFIG_YAKOGL_RAMLOG=y,
# CONFIG_YAKOGL_STM32MP2_SDLOG=y and a CONFIG_YAKOGL_RAMLOG_SIZE whose ring
# (the size less its 32-byte header) holds a shard's expected console text;
# else "REFUSED:" and exit 2. The expected text: neither mp2-case-times.py
# nor the shard plan (manifest.tsv) measures console bytes, so the estimate
# is the blind-channel-study bound for the largest shard of the P9/P10 plan,
# SDLOG_SHARD_BOUND bytes, and the line says so. A ring that wraps loses the
# start of the console, and the runner then makes the run no row.
# After each run the sweep reads the meta.txt of the run directory the
# runner made in that run (the newest one under OUT/run/shard-NNNN written
# after the run began) and takes only that run's console.txt into the log
# (older runs of the shard are not appended). Per shard it records
# console_source, sdlog, row_eligible and sdlog_lost ("-" when the meta has
# none) in OUT/shard-NNNN.source and on a "mp2-deqp-sweep: shard NNNN ..."
# line at the end of the shard's log; OUT/sources.tsv collects them. A shard
# whose sdlog is not ok or whose run is not row_eligible=yes is not run: its
# log is moved to OUT/notrun/shard-NNNN.log (so a resume runs it again and
# the diff does not read it), its cases are left out of the diff's --cases
# (OUT/cases-counted.txt: they are neither missing nor Fail), and it is
# listed in OUT/retry.txt and on the "retry:" line. A not-run shard makes the
# exit 1; it is not also counted as failed for its runner exit 4 or 8.
# Exit: 0 done, 1 the diff or a step failed or a shard was not run, 2 usage
# or a refusal before any shard, 3 stopped on runner exit 5 or 7 (the board
# needs a person), 130/143 stopped by SIGINT/SIGTERM.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
RUNNER=${MP2_SWEEP_RUNNER:-$HERE/../board-stm32mp2.sh}
PY=${PYTHON:-python3}
DRY=0 FIRST=0 LAST= BUDGET= TIMES= REPORT= LIST= EXCL= EXCL_SET=0
die() { echo "mp2-deqp-sweep: $*" >&2; exit "${2:-1}"; }
usage() { sed -n '5,8p' "$0" >&2; exit 2; }
while [ $# -gt 0 ]; do
    case $1 in
    --dry-run) DRY=1 ;;
    --case-list) [ $# -ge 2 ] || usage; LIST=$2; shift ;;
    --exclude) [ $# -ge 2 ] || usage; EXCL=$2; EXCL_SET=1; shift ;;
    --first) [ $# -ge 2 ] || usage; FIRST=$2; shift ;;
    --last) [ $# -ge 2 ] || usage; LAST=$2; shift ;;
    --budget-ms) [ $# -ge 2 ] || usage; BUDGET=$2; shift ;;
    --times) [ $# -ge 2 ] || usage; TIMES=$2; shift ;;
    --report-only) REPORT=--report-only ;;
    -h|--help) usage ;;
    --) shift; break ;;
    -*) usage ;;
    *) break ;;
    esac
    shift
done
[ $# -eq 2 ] || usage
BIN=$1 OUT=$2
case $FIRST${LAST:-0} in *[!0-9]*) die "--first/--last take numbers" 2 ;; esac
[ "$DRY" = 1 ] || [ -f "$BIN" ] || die "no image $BIN" 2
[ -z "$LIST" ] || [ -f "$LIST" ] || die "no case list $LIST" 2
[ -z "$TIMES" ] || [ -f "$TIMES" ] || die "no time table $TIMES" 2

# ---- MP2_SDLOG=1: passed on; the image's ring must hold a shard's console ----
SDLOG=${MP2_SDLOG:-0}
case $SDLOG in 0|1) ;; *) die "MP2_SDLOG is '$SDLOG', not 0 or 1" 2 ;; esac
# the blind-channel-study bound: the largest shard's console text, in bytes
SDLOG_SHARD_BOUND=226799
SDLOG_HEADER=32   # the ring's header (common/ramlog.c), inside CONFIG_YAKOGL_RAMLOG_SIZE
if [ "$SDLOG" = 1 ]; then
    export MP2_SDLOG=1
    cfg=${MP2_RAMLOG_CONFIG:-$(dirname "$BIN")/.config}
    [ -f "$cfg" ] || die "REFUSED: MP2_SDLOG=1 needs the image's Zephyr .config, and $cfg is not there (MP2_RAMLOG_CONFIG names it)" 2
    { grep -qx 'CONFIG_YAKOGL_RAMLOG=y' "$cfg" && grep -qx 'CONFIG_YAKOGL_STM32MP2_SDLOG=y' "$cfg"; } ||
        die "REFUSED: MP2_SDLOG=1, but $cfg lacks CONFIG_YAKOGL_RAMLOG=y or CONFIG_YAKOGL_STM32MP2_SDLOG=y: the console would not reach the card" 2
    rsz=$(sed -n 's/^CONFIG_YAKOGL_RAMLOG_SIZE=//p' "$cfg" | tail -n 1)
    [[ $rsz =~ ^(0x[0-9a-fA-F]{1,8}|[0-9]{1,10})$ ]] || die "REFUSED: CONFIG_YAKOGL_RAMLOG_SIZE in $cfg is '${rsz:-unset}', not a size" 2
    [[ $rsz == 0x* ]] || rsz=$((10#$rsz))
    room=$(( rsz - SDLOG_HEADER ))
    est="$SDLOG_SHARD_BOUND bytes, the blind-channel-study bound for the largest shard (mp2-case-times.py and the shard plan measure no console bytes)"
    if [ "$room" -lt "$SDLOG_SHARD_BOUND" ]; then
        die "REFUSED: MP2_SDLOG=1: a shard's console text, estimated at $est, does not fit the ring of CONFIG_YAKOGL_RAMLOG_SIZE=$rsz ($room bytes after its $SDLOG_HEADER-byte header, $cfg): the ring would wrap and no shard would be a row" 2
    fi
    echo "mp2-deqp-sweep: MP2_SDLOG=1: ring $room bytes (CONFIG_YAKOGL_RAMLOG_SIZE=$rsz less the $SDLOG_HEADER-byte header) holds a shard's console text, estimated at $est"
fi

# ---- RUN_BOUND: the dEQP lifetime + 100 s unless the caller set it ----
if [ -z "${RUN_BOUND:-}" ]; then
    DKCONF=$HERE/../../driver/samples/zephyr/deqp/boards/stm32mp257f_dk_stm32mp257fxx_a35.conf
    LIFE=$(sed -n 's/^CONFIG_YAKOGL_STM32MP2_LIFETIME_S=\([0-9][0-9]*\)[[:space:]]*$/\1/p' "$DKCONF" 2>/dev/null | tail -n 1)
    [ -n "$LIFE" ] || die "RUN_BOUND is unset and CONFIG_YAKOGL_STM32MP2_LIFETIME_S is not in $DKCONF" 2
    RUN_BOUND=$((LIFE + 100))
    export RUN_BOUND
    echo "mp2-deqp-sweep: RUN_BOUND=$RUN_BOUND (lifetime $LIFE s + 100 s; RUN_BOUND unset)"
else
    echo "mp2-deqp-sweep: RUN_BOUND=$RUN_BOUND (from the caller)"
fi

# ---- the case list ----
MUST=$HERE/gles2-mustpass.txt
if [ -z "$LIST" ]; then
    LIST=$HERE/mp2-deqp-gles2.txt
    [ "$EXCL_SET" = 1 ] || EXCL=${MP2_DEQP_EXCLUDE:-$HERE/mp2-deqp-gles2-exclude.txt}
    EXPAND=1
else
    [ "$EXCL_SET" = 1 ] || EXCL=${MP2_DEQP_EXCLUDE:-}
    EXPAND=0
fi
[ -z "$EXCL" ] || [ -f "$EXCL" ] || die "no exclude file $EXCL" 2
XF=${EXCL:-/dev/null}
expand_cases() {   # the case names to stdout
    if [ "$EXPAND" = 1 ]; then
        awk -v FS='\t' -v must="$MUST" -v list="$LIST" -v excl="$XF" '
        function pre(p) { sub(/\*$/, "", p); return p }
        function under(name, g) {
            if (g == name) return 1
            return substr(g, length(g)) == "*" && index(name, pre(g)) == 1
        }
        function covered(name, arr, n,   i) {
            for (i = 1; i <= n; i++) if (under(name, arr[i])) return 1
            return 0
        }
        BEGIN {
            while ((getline l < list) > 0) if (l !~ /^#/ && l != "") { nl++; ls[nl] = l }
            while ((getline l < excl) > 0) if (l !~ /^#/ && l != "") { split(l, f, "\t"); nx++; xs[nx] = f[1] }
            while ((getline l < must) > 0) {
                if (l ~ /^#/ || l == "") continue
                if (covered(l, ls, nl) && !covered(l, xs, nx)) print l
            }
        }'
    else
        awk -v FS='\t' -v excl="$XF" '
        BEGIN { while ((getline l < excl) > 0) if (l !~ /^#/ && l != "") { split(l, f, "\t"); x[f[1]] = 1 } }
        /^#/ || $0 == "" { next }
        !($1 in x) { print $1 }' "$LIST"
    fi
}

run() {   # run <cmd...>: print it, run it unless --dry-run
    printf '%s\n' "$*"
    [ "$DRY" = 1 ] && return 0
    "$@"
}

SH=$OUT/shards
CASES=$OUT/cases.txt
SARGS=(--out "$SH")
[ -z "$BUDGET" ] || SARGS+=(--budget-ms "$BUDGET")
[ -z "$TIMES" ] || SARGS+=(--times "$TIMES")
# a shard's filter must fit the image's slot: --max-bytes is the slot's room
ROOM=
[ -f "$BIN" ] && ROOM=$("$PY" -I "$HERE/mp2-deqp-slot.py" show "$BIN" 2>/dev/null | sed -n 's/^mp2-deqp-slot: slot at [^,]*, room \([0-9][0-9]*\) bytes.*/\1/p' | head -n 1)
[ -z "$ROOM" ] || SARGS+=(--max-bytes "$ROOM")
if [ "$DRY" = 1 ]; then
    n=$(expand_cases | wc -l)
    echo "mp2-deqp-sweep: dry run: $n cases from $LIST (exclude: $XF)"
    echo "mkdir -p $OUT"
    echo "expand $LIST minus $XF > $CASES"
    echo "$PY -I $HERE/mp2-deqp-shards.py $CASES ${SARGS[*]}"
    echo "per shard NNNN (from $FIRST to ${LAST:-the last}), unless $OUT/shard-NNNN.log already holds a 'deqp: <Status> <case>' result line for every case of the shard:"
    echo "$PY -I $HERE/mp2-deqp-slot.py write $BIN --case-list $SH/shard-NNNN.txt -o $OUT/slot-NNNN.bin"
    if [ "$SDLOG" = 1 ]; then
        echo "MP2_SDLOG=1 $RUNNER run $OUT/slot-NNNN.bin $OUT/run/shard-NNNN shard-NNNN > $OUT/shard-NNNN.log 2>&1"
        echo "cat the console.txt of this run's directory under $OUT/run/shard-NNNN >> $OUT/shard-NNNN.log; its meta.txt's console_source, sdlog, row_eligible > $OUT/shard-NNNN.source"
        echo "unless sdlog=ok and row_eligible=yes: mv $OUT/shard-NNNN.log $OUT/notrun/ (not run, listed in $OUT/retry.txt, its cases left out of the diff's --cases)"
        echo "$PY -I $HERE/mp2-p9-diff.py ${REPORT:-} --cases $CASES (less the not-run shards' cases: $OUT/cases-counted.txt) ${EXCL:+--exclude $EXCL }$OUT/shard-*.log"
    else
        echo "$RUNNER run $OUT/slot-NNNN.bin $OUT/run/shard-NNNN shard-NNNN > $OUT/shard-NNNN.log 2>&1"
        echo "cat the console.txt files under $OUT/run/shard-NNNN >> $OUT/shard-NNNN.log"
        echo "$PY -I $HERE/mp2-p9-diff.py ${REPORT:-} --cases $CASES ${EXCL:+--exclude $EXCL }$OUT/shard-*.log"
    fi
    echo "bash $HERE/mp2-log-redact-check.sh $OUT   (a hit: exit 1)"
    exit 0
fi

mkdir -p "$OUT" || die "cannot make $OUT" 2
expand_cases > "$CASES" || die "cannot read the case list" 2
[ -s "$CASES" ] || die "the case list is empty" 2
run "$PY" -I "$HERE/mp2-deqp-shards.py" "$CASES" "${SARGS[@]}" || die "the shard split failed"
# manifest.tsv: header, then index<TAB>cases<TAB>est_ms<TAB>file
mapfile -t IDX < <(awk -F'\t' 'NR > 1 { print $1 }' "$SH/manifest.tsv")
[ ${#IDX[@]} -gt 0 ] || die "no shards in $SH/manifest.tsv"
fails=0 ran=0 skipped=0 lifetimes=0
RPID= SIG= SIGRC= LOG=
undo_lines() {   # what the runner printed about its undo and the stop's cause
    [ -f "$LOG" ] || return 0
    grep -aiE 'undo|NEEDS A PERSON|left behind|disarm|^ +tools/board-stm32mp2' "$LOG" | tail -n 40 | sed 's/^/  runner: /'
}
stop_person() {   # stop_person <why> <exit>: the board needs a person
    echo "mp2-deqp-sweep: STOPPED: $1" >&2
    undo_lines >&2
    echo "mp2-deqp-sweep: the board needs a person: nothing was retried, reset or disarmed by this sweep; read the shard log $LOG and run the undo lines above by hand. No diff was run." >&2
    exit "$2"
}
on_sig() {   # on_sig <INT|TERM> <exit>: pass it to the runner (its own undo runs), then stop
    SIG=$1; SIGRC=$2
    if [ -z "$RPID" ]; then
        echo "mp2-deqp-sweep: SIG$1: stopped, no runner was running" >&2; exit "$2"
    fi
    kill -s "$1" "$RPID" 2>/dev/null
}
trap 'on_sig INT 130' INT
trap 'on_sig TERM 143' TERM
mval() {   # mval <key> <meta.txt or empty>: the key's last value, "-" when none
    local v=
    [ -z "$2" ] || v=$(sed -n "s/^$1=//p" "$2" 2>/dev/null | tail -n 1)
    printf '%s' "${v:--}"
}
shard_done() {   # shard_done <log> <shard file>: the log has a "deqp: <Status> <case>" line for every case
    [ -f "$1" ] || return 1
    awk 'NR == FNR { if (match($0, /(^|[^A-Za-z])deqp: [A-Za-z]+ [^ \r]+/)) { t = substr($0, RSTART, RLENGTH); n = split(t, f, " "); got[f[n]] = 1 } next }
         $0 != "" { n++; if (!($0 in got)) bad = 1 }
         END { exit (bad || !n) }' "$1" "$2"
}
for i in "${IDX[@]}"; do
    n=$((10#$i))
    [ "$n" -ge "$FIRST" ] || continue
    [ -z "$LAST" ] || [ "$n" -le "$LAST" ] || continue
    nnnn=$(printf '%04d' "$n")
    log=$OUT/shard-$nnnn.log
    if shard_done "$log" "$SH/shard-$nnnn.txt"; then
        echo "mp2-deqp-sweep: shard $nnnn has a result for every case in $log, skipped"
        skipped=$((skipped + 1)); continue
    fi
    bin=$OUT/slot-$nnnn.bin
    if ! run "$PY" -I "$HERE/mp2-deqp-slot.py" write "$BIN" --case-list "$SH/shard-$nnnn.txt" -o "$bin"; then
        echo "mp2-deqp-sweep: shard $nnnn: slot write failed" >&2; fails=$((fails + 1)); continue
    fi
    rd=$OUT/run/shard-$nnnn
    LOG=$log
    mark=$OUT/run/.start-$nnnn
    mkdir -p "$OUT/run" && touch "$mark" || die "cannot write $mark"
    [ "$SDLOG" = 1 ] && printf 'MP2_SDLOG=1 '
    printf '%s run %s %s shard-%s\n' "$RUNNER" "$bin" "$rd" "$nnnn"
    # MP2_SWEEP_RUNNER may carry arguments, so it is split on purpose
    # shellcheck disable=SC2086
    # in the background under job control (own process group, default signals)
    # so that a signal reaches this script's trap while the runner runs
    set -m
    $RUNNER run "$bin" "$rd" "shard-$nnnn" > "$log" 2>&1 &
    RPID=$!
    set +m
    wait "$RPID"; rc=$?
    if [ -n "$SIG" ]; then wait "$RPID"; rc=$?; fi
    RPID=
    # the run directory this run made: the newest meta.txt written since it began
    md=
    if [ -d "$rd" ]; then
        md=$(find "$rd" -name meta.txt -newer "$mark" -print | sort | tail -n 1)
        if [ "$SDLOG" = 1 ]; then
            # only this run's console: an older run's text must not stand for this one
            [ -z "$md" ] || [ ! -f "${md%/meta.txt}/console.txt" ] || cat "${md%/meta.txt}/console.txt" >> "$log"
        else
            find "$rd" -name console.txt -print0 | sort -z | xargs -0 -r cat >> "$log"
        fi
    fi
    rm -f "$mark"
    ran=$((ran + 1))
    if [ -n "$SIG" ]; then
        stop_person "SIG$SIG during shard $nnnn (runner exit $rc)" "$SIGRC"
    fi
    # the console source and the card channel's state of this run (meta.txt)
    src=$(mval console_source "$md"); sdl=$(mval sdlog "$md")
    rel=$(mval row_eligible "$md"); lost=$(mval sdlog_lost "$md")
    NOTRUN=0
    if [ "$SDLOG" = 1 ] && { [ "$sdl" != ok ] || [ "$rel" != yes ]; }; then NOTRUN=1; fi
    case $rc in 0|3|4|6|8) ;; *) NOTRUN=0 ;; esac   # the others stop the sweep below
    state=counted; [ "$NOTRUN" = 0 ] || state=not_run
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$nnnn" "$src" "$sdl" "$rel" "$lost" "$rc" "$state" > "$OUT/shard-$nnnn.source"
    srcline="mp2-deqp-sweep: shard $nnnn console_source=$src sdlog=$sdl row_eligible=$rel sdlog_lost=$lost runner_rc=$rc: $state"
    echo "$srcline" >> "$log"
    echo "$srcline"
    # every code the runner returns (tools/board-stm32mp2.sh, "Exit codes"):
    case $rc in
    0) ;;
    4) echo "mp2-deqp-sweep: shard $nnnn: runner exit 4 (the verdict is not done: failed, no end line or bad record)" >&2
       [ "$NOTRUN" = 1 ] || fails=$((fails + 1)) ;;
    8) if [ "$NOTRUN" = 1 ]; then echo "mp2-deqp-sweep: shard $nnnn: runner exit 8 (verdict=lifetime), but its console is not a row: not run" >&2
       else echo "mp2-deqp-sweep: shard $nnnn: runner exit 8 (verdict=lifetime: the run hit the lifetime; recorded, the diff counts its cases missing)" >&2; lifetimes=$((lifetimes + 1)); fi ;;
    3) echo "mp2-deqp-sweep: shard $nnnn: runner exit 3 (refused before the board was changed)" >&2; fails=$((fails + 1)) ;;
    6) echo "mp2-deqp-sweep: shard $nnnn: runner exit 6 (the one-shot was still set after the cycle; the runner cleared it)" >&2; fails=$((fails + 1)) ;;
    2) stop_person "shard $nnnn: runner exit 2 (usage: the sweep called the runner wrongly)" 2 ;;
    5) stop_person "shard $nnnn: runner exit 5 (the board did not come back)" 3 ;;
    7) stop_person "shard $nnnn: runner exit 7 (needs a person: stock boot files or the environment)" 3 ;;
    129|130|143) stop_person "shard $nnnn: runner exit $rc (ended by a signal; its state file says what is left)" 3 ;;
    *) stop_person "shard $nnnn: runner exit $rc is not a code the runner documents; stopping rather than going on" 3 ;;
    esac
    if [ "$NOTRUN" = 1 ]; then
        mkdir -p "$OUT/notrun" && mv -f "$log" "$OUT/notrun/shard-$nnnn.log" || die "cannot move $log to $OUT/notrun"
        echo "mp2-deqp-sweep: shard $nnnn: not run (sdlog=$sdl row_eligible=$rel): its log is $OUT/notrun/shard-$nnnn.log, listed for a retry, its cases neither missing nor Fail" >&2
    else
        rm -f "$OUT/notrun/shard-$nnnn.log"
    fi
done
shopt -s nullglob
# the shards not run (this sweep's or an earlier one's, not run again since)
RETRY=()
for f in "$OUT"/notrun/shard-*.log; do f=${f##*/shard-}; RETRY+=("${f%.log}"); done
notrun=${#RETRY[@]}
echo "mp2-deqp-sweep: $ran run, $skipped skipped, $fails failed, $lifetimes lifetime, $notrun not run"
# OUT/sources.tsv: every shard's console source and card channel state
SRCS=("$OUT"/shard-*.source)
if [ ${#SRCS[@]} -gt 0 ]; then
    { printf 'shard\tconsole_source\tsdlog\trow_eligible\tsdlog_lost\trunner_rc\tstate\n'; cat "${SRCS[@]}"; } > "$OUT/sources.tsv"
fi
DCASES=$CASES
if [ "$notrun" -gt 0 ]; then
    printf '%s\n' "${RETRY[@]}" > "$OUT/retry.txt"
    echo "mp2-deqp-sweep: retry: shards ${RETRY[*]} (not run; listed in $OUT/retry.txt: rerun the sweep on $OUT, which runs them again)"
    DCASES=$OUT/cases-counted.txt
    awk 'NR == FNR { if ($0 != "") skip[$0] = 1; next } !($0 in skip)' \
        <(for r in "${RETRY[@]}"; do cat "$SH/shard-$r.txt"; done) "$CASES" > "$DCASES" || die "cannot write $DCASES"
else
    rm -f "$OUT/retry.txt" "$OUT/cases-counted.txt"
fi
LOGS=("$OUT"/shard-*.log)
if [ ${#LOGS[@]} -eq 0 ]; then
    [ "$notrun" -gt 0 ] || die "no shard logs under $OUT"
    echo "mp2-deqp-sweep: no shard was run, no diff" >&2
    exit 1
fi
"$PY" -I "$HERE/mp2-p9-diff.py" ${REPORT:+"$REPORT"} --cases "$DCASES" ${EXCL:+--exclude "$EXCL"} "${LOGS[@]}"
drc=$?
bash "$HERE/mp2-log-redact-check.sh" "$OUT"
rrc=$?
if [ "$rrc" -ne 0 ]; then
    echo "mp2-deqp-sweep: the redaction check failed (exit $rrc): the logs under $OUT must be redacted before commit" >&2
    exit 1
fi
[ "$fails" -eq 0 ] || exit 1
[ "$notrun" -eq 0 ] || exit 1
exit "$drc"
