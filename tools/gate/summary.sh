# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The end of the gate: the reads record of a recording run, the compiler
# slots and lock waits, and the summary that sets the exit code. A part of
# tools/check.sh.

# reads_reduce: a recording run's record.json, the rows' records merged
# (each row's was made as it ended, run_row). A record that cannot be made
# is said and fails no row: a pull request without a record runs every
# row. The workflow merges them the same way
# when the run did not get here (gate.yml, "the reads record (main)").
reads_reduce() {
  [ -s "$READS_DIR/reduce.log" ] && sed 's/^/check.sh: reads record: /' "$READS_DIR/reduce.log"
  if env -u LD_PRELOAD -u ROWTRACE_DIR python3 -I tools/check_reads.py merge "$READS_DIR/rows" \
    "$(git rev-parse HEAD)" "$READS_DIR/record.json"; then
    echo "check.sh: the reads record: $READS_DIR/record.json ($(du -h "$READS_DIR/record.json" | cut -f1))"
  else
    echo "check.sh: the reads record was NOT made (tools/check_reads.py merge failed)"
  fi
  env -u LD_PRELOAD rm -rf "$READS_DIR/trace"
}

# lockwait_summary <rows dir> <compiler slots, 0 for an outer run's>: what
# the rows waited for, from their n.sched (run_row) and n.out. Row-minutes
# per wait: `pool` (--jobs rows were running), `lane NAME` (a `uses` lane: an
# earlier row on NAME had not ended), `compiler slot` (the jobserver had no
# token). Then the minutes in which fewer rows ran than there are compiler
# slots while a row waited on the pool or a lane: a slot was free and no row
# could start; slot-minutes weigh them by the free slots (cargo's compilers
# inside a row hold tokens too, so a slot no row holds is an upper bound of a
# free one). And cargo's "Blocking waiting for file lock on <what>" lines per
# <what>: that wait lies inside a row's own time, and cargo prints no length.
# Every line names the compiler slots: the pool self-test compares its jobs-1
# and jobs-4 logs without such lines.
lockwait_summary() {
  local dir=$1 slots=${2:-0} f data p="check.sh: compiler slots and lock waits:"
  data=$(for f in "$dir"/*.sched; do
    [ -e "$f" ] && awk -v r="${f##*/}" '{ gsub(",", "."); print r, $0 }' "$f"
  done)
  if [ -z "$data" ]; then
    echo "$p no row ran"
  else
    printf '%s\n' "$data" | awk -v p="$p" '
      function add(k, v) {
        if (!(k in w)) order[++nk] = k
        w[k] += v
        if (v > 0 && !((k, $1) in seen)) { seen[k, $1] = 1; rows[k]++ }
      }
      $2 == "queued" { q[$1] = $3 }
      $2 == "launch" && ($1 in q) { add("pool", $3 - q[$1]) }
      $2 == "lane" { add("lane " $3, $5 - $4) }
      $2 == "ready" { rd[$1] = $3 }
      $2 == "start" && ($1 in rd) { add("compiler slot", $3 - rd[$1]) }
      END {
        for (i = 1; i <= nk; i++)
          if (w[order[i]] >= 0.05)
            line = line (line == "" ? "" : "; ") sprintf("%s %.1f row-min (%d row(s))", order[i], w[order[i]] / 60, rows[order[i]])
        print p " waited " (line == "" ? "for nothing" : line)
      }'
    # The timeline: +1/-1 rows running and rows waiting on the pool or a lane.
    printf '%s\n' "$data" | awk '
      { if ($3 + 0 > tmax) tmax = $3 + 0; if ($2 == "lane" && $5 + 0 > tmax) tmax = $5 + 0 }
      $2 == "queued" { q[$1] = $3 }
      $2 == "launch" && ($1 in q) { print q[$1], 0, 1; print $3, 0, -1 }
      $2 == "lane" { print $4, 0, 1; print $5, 0, -1 }
      $2 == "start" { st[$1] = $3 }
      $2 == "end" { en[$1] = $3 }
      END { for (r in st) { print st[r], 1, 0; print ((r in en) ? en[r] : tmax), -1, 0 } }' |
      sort -g -k1,1 | awk -v p="$p" -v slots="$slots" '
      NR > 1 && $1 > t {
        if (run > 0 || wait > 0) busy += $1 - t
        if (slots > 0 && run < slots && wait > 0) { idle += $1 - t; free += (slots - run) * ($1 - t) }
      }
      { t = $1; run += $2; wait += $3 }
      END {
        if (slots > 0)
          printf "%s a compiler slot was free and no row could start for %.1f min (%.1f slot-min, %d slot(s)) of %.1f min with rows running or waiting\n", p, idle / 60, free / 60, slots, busy / 60
        else
          printf "%s the compiler slots are an outer run'"'"'s; %.1f min with rows running or waiting\n", p, busy / 60
      }'
  fi
  # cargo's own lock waits, from the output of the rows that ran (a row that
  # passed on main shows main's output).
  for f in "$dir"/*.out; do
    [ -e "$f" ] || continue
    case "$(cat "${f%.out}.verdict" 2>/dev/null)" in cached\ *) continue ;; esac
    grep -o 'Blocking waiting for file lock on .*' "$f" | sed "s|^|${f##*/} |"
  done | awk -v p="$p" '
    { f = $1; sub(/^[^ ]* Blocking waiting for file lock on /, ""); sub(/[ \r]+$/, "")
      if (!($0 in n)) order[++k] = $0
      n[$0]++; if (!(($0, f) in seen)) { seen[$0, f] = 1; r[$0]++ } }
    END {
      for (i = 1; i <= k; i++) line = line (i > 1 ? "; " : "") sprintf("%s %d line(s) in %d row(s)", order[i], n[order[i]], r[order[i]])
      print p " cargo file locks (inside the rows'"'"' time): " (k ? line : "none")
    }'
}

# The summary line and the verdict; the end of every run.
summary() {
  [ -z "${YAKOGL_CHECK_ROW_DEFS-}" ] || { order_step; row_defs_end; }
  [ -z "$CARRY_FILE" ] || carry_replay
  [ "$FIRST_PHASE" -eq 0 ] || first_replay
  # after every row it takes a binary from (order.sh)
  order_step
  drain_entries
  stop_watch
  [ -z "$READS_DIR" ] || reads_reduce
  [ -z "$CARRY_FILE" ] || carry_write
  lockwait_summary "$ROWS" "$([ "$JS_OWN" -eq 1 ] && echo "$SLOTS" || echo 0)"
  echo
  mode="every row"
  [ -n "$CHANGED_BASE" ] && mode="--changed $CHANGED_BASE"
  [ "$LOCAL" -eq 1 ] && mode="--local $CHANGED_BASE"
  # The test binaries the rows ran and the ones they did not run because the
  # same binary passed on main (cargo_test), apart from the rows `--changed`
  # skipped.
  bins_run=0
  bins_cached=0
  runner_name="the binaries concurrently (no cargo-nextest)"
  [ -n "$NEXTEST_VERSION" ] && runner_name="$NEXTEST_VERSION (the rows that read libtest's output run the binaries concurrently)"
  while read -r r c; do
    bins_run=$((bins_run + r))
    bins_cached=$((bins_cached + c))
  done < "$TEST_STATE/counts"
  # The jobserver's tokens are all back: a compiler that waited for memory
  # lent its token and took one again (tools/check_rustc_slot.py). A count
  # short of the start says a token was lost (a cargo or a compiler killed
  # while it held one); it is only reported.
  if [ "$JS_OWN" -eq 1 ]; then
    local back=0 tok
    while read -r -n 1 -t 0.05 -u 9 tok; do back=$((back + 1)); done
    echo "check.sh: jobserver: $back of $((CORES > 1 ? CORES - 1 : 0)) tokens back at the end"
  fi
  local only_n=
  [ -z "$ONLY" ] || only_n=", $only_left_n rows left out by --only '$ONLY'"
  local until_n=
  [ -z "$UNTIL" ] || until_n=", $until_left_n rows not started by --until (not run: not a pass)"
  local carry_n=
  [ -z "$CARRY_FILE" ] || carry_n=", $carried_n carried (passed in an earlier run at a commit the change since does not reach)"
  local stop_n=
  [ "$STOP_AT_FAILURE" -eq 0 ] || stop_n=", $stop_left_n rows not started after a failed row (not run: not a pass)"
  # The failed rows again, by title: their FAIL lines stand anywhere in a
  # long log.
  local failed_row
  for failed_row in ${FAILED_ROWS[@]+"${FAILED_ROWS[@]}"}; do red "check.sh: failed: $failed_row"; done
  # The compilers above their class (step.sh, over_class): named, never a
  # failure.
  if [ -s "$ROWS/over" ]; then
    echo "check.sh: over class: a compiler used more memory than its class books (not a failure; measure the class again, tools/check_rustc_slot.py, CLASSES):"
    sort -u "$ROWS/over"
  fi
  [ "$stop_left_n" -eq 0 ] ||
    red "check.sh: $stop_left_n row(s) were not started after the first failed row (--stop-at-failure); one of them may fail too"
  echo "check.sh: $oks ok, $fails failed, $gaps gap(s) (a gap was not run: it is not a pass), $skips skipped ($mode), $clippy_left_n clippy rows left to the nightly$only_n$until_n$carry_n$stop_n, $rows_cached not run (passed on main) in $((SECONDS - gate_t0))s; test binaries: $bins_run run, $bins_cached skipped (passed on main); runner: $runner_name"
  if [ "$rc" -eq 0 ] && [ "$until_left_n" -gt 0 ]; then
    red "check.sh: not complete: $until_left_n row(s) were not started before --until; they are not a pass"
    rc=3
  elif [ "$rc" -eq 0 ]; then
    green "check.sh: clean"
  else
    red "check.sh: fix the above before pushing"
  fi
  exit "$rc"
}
