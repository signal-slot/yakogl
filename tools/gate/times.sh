# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The time of each row and of the gate, the record of the compilers a row
# ran, and the watch that names a row that stopped writing. A part of
# tools/check.sh.

# Every row ends with the seconds it took, so a gate log says where the time
# went: measured 2026-10-10, a full gate is about 45 min alone and 90 min
# beside four cargo builds on this 8-core host, and no row carried a time, so
# nothing said which rows to shorten or run in parallel. The time is the
# row's own, from its start to its end, not the time it waited.
#
# The log prints the rows in the script's order, so a row's line comes when
# every earlier row has ended, and the line's own time says nothing of when
# the row ran (issue #25313: 13 rows printed in one second after a long row
# before them). So each row that ran also prints, under its line, when it
# started and ended (seconds since the gate started), how long it waited for
# a place in the pool and for earlier rows (`uses`), and what its compilers
# did: how many, their seconds compiling and waiting for memory, the largest
# one's peak memory (tools/check_rustc_slot.py), and for a test row the
# seconds of its build and of its test binaries, and the CPU seconds of its
# processes (the pool's weights, below). The same, one line per row
# in the order the rows ended, goes to build/check-times/<pid>.tsv as each
# row ends, so a cancelled run keeps it too (the CI's artifact).
gate_t0=$SECONDS
GATE_EPOCH0=${EPOCHREALTIME/,/.}
# YAKOGL_CHECK_TIMES names the file instead (a self-test that reads the table
# of a run it started: with several runs at once, "the newest file of
# build/check-times" is another run's).
TIMES=${YAKOGL_CHECK_TIMES:-build/check-times/$$.tsv}
unset YAKOGL_CHECK_TIMES # this run's file only: a check.sh a row starts has its own
# Every compiler's line (tools/check_rustc_slot.py: its wait, time, peak
# memory, class), after its row's number, so the classes can be measured
# again from any run's artifact.
COMPILERS=${TIMES%.tsv}.compilers.tsv
mkdir -p build/check-times "$(dirname "$TIMES")" && for d in build/check-times/*.tsv; do
  d_pid=${d##*/}
  [ -e "$d" ] && [ "$d" != "$TIMES" ] && [ "$d" != "$COMPILERS" ] && ! kill -0 "${d_pid%%.*}" 2>/dev/null && rm -f "$d"
done
: > "$COMPILERS"
printf 'row\tlabel\treached\tstarted\tended\twaited_pool\twaited_rows\tran\tverdict\tcompilers\tcompiler_s\tcompiler_s_waiting_for_memory\tmax_rss_mb\tbuild_s\ttests_s\ttarget_dirs\tcpu_s\n' > "$TIMES"

# A row with no progress is named while it waits. The log prints the rows in
# the script's order, so one row that never ends stops the log: PR #25319's
# gate printed nothing for 3 h 56 min until the job's limit (a compiler that
# waited for its own slot), and the log did not say which row. So a watcher
# looks at the running rows every few seconds: a row whose files under
# $ROWS (its output, its compilers' lines) have not changed for
# YAKOGL_CHECK_STALL_S seconds (default 900) is printed with how long it has
# run and its processes, and again each time that long passes. It only
# reports; a long test binary that prints nothing is named too.
STALL_S=${YAKOGL_CHECK_STALL_S:-900}
[[ $STALL_S =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: YAKOGL_CHECK_STALL_S '$STALL_S' is not a count of seconds"; exit 2; }
WATCH_PID=
# stop_watch ends the watcher with SIGTERM. Without a trap bash died at
# once, also inside `$(date +%s)`: the substitution's pipe closed under the
# running date, which then wrote "date: write error: Broken pipe" into the
# run's log (SIGPIPE is ignored on the runners; PR #25255's gate, the --jobs
# self-test's one-job log, issue #25616). bash runs a trap only after the
# command it waits for has ended, so the watcher stops between commands.
watch_rows() {
  local main=$1 f n pid now last told label
  trap 'exit 0' TERM
  declare -A told_at=()
  while kill -0 "$main" 2>/dev/null && [ ! -e "$ROWS/watch.stop" ]; do
    sleep 1 < /dev/null > /dev/null 2>&1
    now=$(date +%s)
    for f in "$ROWS"/*.started; do
      [ -e "$f" ] || continue
      n=${f##*/}
      n=${n%.started}
      [ ! -e "$ROWS/$n.done" ] && [ -e "$ROWS/$n.pid" ] || continue
      last=$(stat -c %Y "$ROWS/$n".* 2>/dev/null | sort -n | tail -1)
      told=${told_at[$n]-0}
      [ $((now - last)) -ge "$STALL_S" ] && [ $((now - told)) -ge "$STALL_S" ] || continue
      told_at[$n]=$now
      label=$(cat "$ROWS/$n.label" 2>/dev/null)
      pid=$(cat "$ROWS/$n.pid")
      printf 'check.sh: no progress for %ss: row %s "%s", running %ss; its processes:\n' \
        "$((now - last))" "$n" "$label" "$((now - $(stat -c %Y "$f")))"
      ps -eo pid=,ppid=,etimes=,stat=,args= | awk -v root="$pid" '
        { p[$1] = $2; l[$1] = $0 }
        END { for (q in p) { x = q; while (x in p && x != root && x > 1) x = p[x]; if (x == root) print substr(l[q], 1, 200) } }' |
        sort -n | head -20 | sed 's/^/      /'
    done
  done
}
# The watcher is no job of this shell (disowned): `wait` and the pool's
# count of rows (jobs -rp) never see it. summary stops it.
start_watch() {
  [ -z "$WATCH_PID" ] || return 0
  watch_rows "$$" &
  WATCH_PID=$!
  disown "$WATCH_PID"
}
stop_watch() {
  [ -n "$WATCH_PID" ] || return 0
  : > "$ROWS/watch.stop"
  kill "$WATCH_PID" 2>/dev/null
  WATCH_PID=
}
