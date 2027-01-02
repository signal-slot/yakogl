# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# step, the row itself: planned, skipped, started in the pool or run in
# place, and its end (verdict, time, record, pruning) reported in the
# script's order. A part of tools/check.sh.

# step <label> <command...>
# STEP_TAKEN is 1 after a step that started its row (or queued it), 0 after
# one that skipped it, left it out, made it a gap or only printed a plan
# line (the CONFIGS loop reads it).
STEP_TAKEN=0
step() {
  STEP_TAKEN=0
  local label="$1" n row_uses=$ROW_USES row_key=$ROW_KEY row_needs=$ROW_NEEDS row_needs_how=$ROW_NEEDS_HOW h pull=$LANE_PULL
  local row_w=$ROW_WEIGHT
  shift
  LANE_PULL=0
  ROW_USES=
  ROW_KEY=
  ROW_NEEDS=
  ROW_NEEDS_HOW=
  ROW_WEIGHT=
  local ta pt=
  for ta in "$@"; do
    [ "$pt" = --test ] && ROW_TESTS="$ROW_TESTS $ta"
    pt=$ta
  done
  if [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ]; then
    local -a kw=()
    read -r -a kw <<< "$row_key"
    if [ -n "${ROW_FNS_RAN[$label]+x}" ]; then
      row_def_ran "$label" ${kw[@]+"${kw[@]}"}
    else
      row_def_closure "$@" ${kw[@]+"${kw[@]}"}
    fi
    row_def "$label" "$row_uses" "$row_key" "$row_needs" "$@"
    ROW_TESTS=
    return 0
  fi
  if [ "$pull" -eq 0 ] && ! wanted && ! script_row_wanted "$label" "$@"; then
    ROW_TESTS=
    if [ "$FIRST_PHASE" -eq 1 ]; then
      first_event skip "$row_uses" "$row_key" "$row_needs" "$row_needs_how" "$row_w" "$label" "$@"
    else
      lane_skipped "$row_uses" "$label" "$row_key" "$row_needs" "$row_needs_how" "$@"
    fi
    skip "$label"
    return 0
  fi
  ROW_TESTS=
  if is_clippy_row "$label"; then clippy_left "$label"; return 0; fi
  # --carry: a row whose earlier pass holds is not run, one whose pass does
  # not hold runs after the others (carry.sh); a pulled writer runs here
  if [ -n "$CARRY_FILE" ] && [ "$CARRY_REPLAY" -eq 0 ] && [ "$pull" -eq 0 ] &&
    carry_step "$label" "$row_uses" "$row_key" "$row_needs" "$row_needs_how" "$row_w" "$@"; then
    return 0
  fi
  # YAKOGL_CHECK_FIRST: a row the file does not name runs after those it
  # names (first.sh). It is a row of this run all the same (STEP_TAKEN).
  if [ "$FIRST_PHASE" -eq 1 ] && [ "$pull" -eq 0 ] &&
    first_step "$row_uses" "$row_key" "$row_needs" "$row_needs_how" "$row_w" "$label" "$@"; then
    [ -n "${YAKOGL_CHECK_PLAN-}${YAKOGL_CHECK_INPUT_KEYS-}" ] || { [ -n "$ONLY" ] && ! [[ "$label" =~ $ONLY ]]; } || STEP_TAKEN=1
    return 0
  fi
  # --only: a row whose title does not match is left out, unless a matching
  # row pulled it in as the writer of a lane it reads. A left-out row still
  # pulls the writers it reads (left out too unless they match), and its own
  # writes stay pullable by a later matching row, as a skipped writer's are.
  local only_out=0
  if [ -n "$ONLY" ] && ! [[ "$label" =~ $ONLY ]]; then only_out=1; fi
  if [ "$pull" -eq 1 ] && [ "$ONLY_PULLER_LEFT" -eq 0 ]; then only_out=0; fi
  ONLY_PULLER_LEFT=$only_out lane_writers "$label" "$row_uses"
  if [ "$only_out" -eq 1 ]; then
    lane_skipped "$row_uses" "$label" "$row_key" "$row_needs" "$row_needs_how" "$@"
    for h in $row_uses; do
      case "$h" in w:tree) ;; w:?*) LANE_SKIPPED_ONLY[${h#w:}]=1 ;; esac
    done
    only_mark "$label"
    return 0
  fi
  # YAKOGL_CHECK_PLAN=weight: each plan line also gives the row's weight in
  # the pool and its lanes (tools/check_pool_selftest.sh).
  if [ "${YAKOGL_CHECK_PLAN-}" = weight ]; then
    queue_line "$(printf 'plan  %s\tweight %s; uses %s' "$label" "$(row_weight "$row_w" "$@")" "$row_uses")"
    oks=$((oks + 1))
    return 0
  fi
  # YAKOGL_CHECK_PLAN=command: each plan line also gives the row's command,
  # its words quoted for the shell (tools/gate/change_selftest.sh).
  if [ "${YAKOGL_CHECK_PLAN-}" = command ]; then
    queue_line "$(printf 'plan  %s\t' "$label"; printf ' %q' "$@")"
    oks=$((oks + 1))
    return 0
  fi
  if [ -n "${YAKOGL_CHECK_PLAN-}" ]; then queue_line "plan  $label"; oks=$((oks + 1)); return 0; fi
  # YAKOGL_CHECK_INPUT_KEYS=1: print each keyed row's key and run nothing
  # (tools/check_testcache_selftest.sh). The key is the standard output
  # alone, as in row_cached: a tool's passing notice is no input.
  if [ -n "${YAKOGL_CHECK_INPUT_KEYS-}" ]; then
    [ -n "$row_key" ] || return 0
    if h=$(row_key "$row_key" "$@" 2> "$ROWS/listed-key.err"); then
      queue_line "key   $label $(printf '%s\n' "$h" | sha256sum | cut -c1-64)"
    else
      queue_line "key   $label (not made: $(tail -1 "$ROWS/listed-key.err"))"
    fi
    return 0
  fi
  # The needed files (needs_missing); `$ZEPHYR_WS` and the other names of
  # ROW_PATHS are the gate's paths (the workspace's is empty when unset, so
  # the file is missing: a gap).
  if [ -n "$row_needs" ] && needs_missing "$row_needs" "$row_needs_how"; then
    gap "$label: $NEEDS_MISSING: not built"
    return 0
  fi
  if not_started "$label"; then return 0; fi
  local reached=$EPOCHREALTIME w=
  if [ "$JOBS" -gt 1 ]; then
    # In the script's order: this row waits until it fits, and no later row
    # starts before it (the pool, above). It has no entry yet: a row that
    # failed while this one waited leaves it out (--stop-at-failure), and
    # so does the time (--until).
    w=$(row_weight "$row_w" "$@")
    while { [ "$(jobs -rp | wc -l)" -ge "$JOBS" ] || [ $(($(pool_weight) + w)) -gt "$POOL_CORES" ]; } &&
      ! failure_seen; do
      wait -n
      flush_entries
    done
    if not_started "$label"; then return 0; fi
  fi
  STEP_TAKEN=1
  entries=$((entries + 1))
  n=$entries
  printf '%s\n' "$label" > "$ROWS/$n.label"
  echo "${reached/,/.}" > "$ROWS/$n.reached"
  lane_deps "$n" "$row_uses"
  [ "$PRUNE" -eq 0 ] || printf '%s\n' "$row_uses" > "$ROWS/$n.uses"
  start_watch
  if [ "$JOBS" -eq 1 ]; then
    [ "$PRUNE" -eq 0 ] || prune_sets "$n"
    run_row "$n" "$ROW_DEPS" "$row_key" "$@"
  else
    echo "queued $reached" > "$ROWS/$n.sched"
    [ "$PRUNE" -eq 0 ] || prune_sets "$n"
    run_row "$n" "$ROW_DEPS" "$row_key" "$@" &
    POOL_W[$!]=$w
  fi
  flush_entries
}

# run_row <n> <done-files> <key> <command...>: one row, in a process of its
# own. It waits for the rows it depends on, runs the command with its output
# in n.out and what it writes to fd 3 in n.notes (cargo_test's lines about
# the binaries it did not run), and leaves its verdict in n.verdict and its
# seconds in n.time. n.done comes last: the entry is complete. A row with an
# input key (<key> not empty) that passed on main is not run: its recorded
# log stands in for its output (row_cached).
#
# A row holds no compiler slot and no jobserver token: its compilers take
# them (tools/check_rustc_slot.py), so a row that waits for earlier rows,
# for cargo's build lock or for its test binaries keeps nothing from the
# rows that compile (issue #25313).
run_row() (
  n=$1
  deps=$2
  key=$3
  shift 3
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.forked"
  echo "$BASHPID" > "$ROWS/$n.pid"
  # n.sched: when the row was launched, each lane wait, when it started, and
  # when it ended (lockwait_summary).
  echo "launch $EPOCHREALTIME" >> "$ROWS/$n.sched"
  trap 'echo "end $EPOCHREALTIME" >> "$ROWS/$n.sched"' EXIT
  for d in $deps; do
    [ -e "${d#*=}" ] && continue
    w0=$EPOCHREALTIME
    while [ ! -e "${d#*=}" ]; do sleep 0.2; done
    echo "lane ${d%%=*} $w0 $EPOCHREALTIME" >> "$ROWS/$n.sched"
  done
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.started"
  # A row holds no compiler slot (its compilers take them), so it starts
  # when it is ready: the summary's compiler-slot wait of a row is nil.
  echo "ready $EPOCHREALTIME" >> "$ROWS/$n.sched"
  echo "start $EPOCHREALTIME" >> "$ROWS/$n.sched"
  t0=$SECONDS
  # GATE_BUILD_ENV0: the build environment check.sh started with, for a row
  # script's cargo (cargo_state row, tools/gate/cargo.sh)
  export ROW_SEQ=$n ROWS_ABS YAKOGL_CHECK_RUSTC_LOG="$ROWS_ABS/$n.rustc" GATE_BUILD_ENV0="$BUILD_ENV0"
  # `env NAME=value... <function>`: env cannot run a shell function, so the
  # assignments are exported in the row's own process first, as cargo_test
  # does with its own (the tier rows' table, which the build of the row's
  # `cargo` reads; tools/gate/cargo.sh).
  local i=2
  if [ "${1-}" = env ]; then
    while [[ ${!i-} == [A-Za-z_]*=* ]]; do i=$((i + 1)); done
    if [ "$i" -gt 2 ] && [ "$(type -t -- "${!i-}")" = function ]; then
      export "${@:2:i-2}"
      shift $((i - 1))
    fi
  fi
  if [ -n "$key" ] && row_cached "$n" "$key" "$@"; then
    echo $((SECONDS - t0)) > "$ROWS/$n.time"
    : > "$ROWS/$n.done"
    exit 0
  fi
  # a recording run: the row's processes, this shell from here on included,
  # write their trace into a directory of the row's own (the shim starts a
  # file there when ROWTRACE_DIR changes), reduced when the row ends. It
  # starts after the input key: the key's git reads are the gate's, not the
  # command's.
  if [ -n "$READS_DIR" ]; then
    mkdir -p "$READS_DIR/trace/$n" && export ROWTRACE_DIR="$READS_DIR/trace/$n"
    row_fns_start "$READS_DIR/fns/$n"
  fi
  if [ -e "$ROWS/$n.verdict" ]; then
    : # row_cached could not make the key: the verdict is written
  elif "$@" > "$ROWS/$n.out" 2>&1 3> "$ROWS/$n.notes"; then
    # clippy exits 0 even with warnings, so the warning count is what decides.
    #
    # Count EVERY `warning:` line and drop only cargo's per-crate summaries
    # ("warning: `yakogl` (lib) generated 3 warnings"). The previous pattern was
    # `^warning: [a-z]`, which silently missed every lint whose message begins
    # with anything else -- and clippy opens most of its messages with the
    # offending expression in backticks. `unnecessary_min_or_max` on
    # select.rs:428 sat on main reporting "ok" because its text starts with a
    # backtick: 2026-09-22, found while chasing something else.
    #
    # A gate that cannot see a whole class of its own tool's output is worse
    # than no gate, because it is believed. Anything but a summary counts.
    warns=$(grep -E '^warning: ' "$ROWS/$n.out" | grep -cvE 'generated [0-9]+ warning')
    if [ "$warns" -gt 0 ]; then echo "warn $warns"; else echo ok; fi > "$ROWS/$n.verdict"
  elif [ -e "$ROWS/$n.gap" ]; then
    echo gap > "$ROWS/$n.verdict"
  else
    echo fail > "$ROWS/$n.verdict"
  fi
  # the end of row_fns_start's record: what follows is the gate's own
  [ -z "$READS_DIR" ] || { trap - DEBUG; set +T; }
  # The row's CPU time: this process's and that of the processes it waited
  # for (row_times; the pool's weights, above).
  times > "$ROWS/$n.cpu"
  # a recording run: the row's label, verdict, process and program
  # (tools/check_reads.py reduce)
  if [ -n "$READS_DIR" ]; then
    local st=()
    read -r -a st < "/proc/$BASHPID/stat"
    { printf '%s\t%s\t%s.%s\t%s' "$(cat "$ROWS/$n.label")" "$(cat "$ROWS/$n.verdict")" "$BASHPID" "${st[21]}" \
        "$READS_DIR/deps/$n"
      printf '\t%s' "$@"; echo; } > "$READS_DIR/rows/$n"
    # its record now, and its trace removed: the trace on disk is the
    # running rows', and a run cut short keeps the records of the rows that
    # ended (reads_reduce, tools/check_reads.py reduce-row). A record that
    # cannot be made fails no row: the row then has none.
    env -u LD_PRELOAD -u ROWTRACE_DIR python3 -I tools/check_reads.py reduce-row "$READS_DIR/trace/$n" \
      "$READS_DIR/rows/$n" "$READS_DIR/rows/$n.json" "$READS_DIR/fns/$n" 2>> "$READS_DIR/reduce.log" ||
      echo "$(cat "$ROWS/$n.label"): reduce-row failed" >> "$READS_DIR/reduce.log"
    env -u LD_PRELOAD -u ROWTRACE_DIR rm -rf "$READS_DIR/trace/$n" "$READS_DIR/fns/$n"
  fi
  over_class "$n"
  # --stop-at-failure reads this (failure_seen): written before the row's
  # process ends, so the pool sees it when it sees the row's place free.
  case "$(cat "$ROWS/$n.verdict")" in fail | warn\ *) : > "$ROWS/failed" ;; esac
  [ -n "$key" ] && [ "$(cat "$ROWS/$n.verdict")" = ok ] && row_record "$n"
  [ "$PRUNE" -eq 1 ] && [ "$(cat "$ROWS/$n.verdict")" = ok ] && row_prune "$n"
  [ "$PRUNE" -eq 1 ] && [ "$JOBS" -eq 1 ] && prune_target "$n"
  [ "$PRUNE" -eq 1 ] && lane_writer_sets "$n"
  [ ! -s "$ROWS/$n.evict" ] || cat "$ROWS/$n.evict" >> "$ROWS/$n.out"
  echo $((SECONDS - t0)) > "$ROWS/$n.time"
  echo "${EPOCHREALTIME/,/.}" > "$ROWS/$n.ended"
  row_times "$n" | tee "$ROWS/$n.times" | sed -n 2p >> "$TIMES"
  [ ! -e "$ROWS/$n.rustc" ] || flock "$COMPILERS" awk -v n="$n" '{ print n "\t" $0 }' "$ROWS/$n.rustc" >> "$COMPILERS"
  : > "$ROWS/$n.done"
)

# row_fns_start <file>: a recording run writes to <file> each function of
# the gate that the row's shells run from now until run_row removes the
# trap after the command, once, one name a line (issue #30781). The
# listing of the rows' definitions takes these as the row's functions when
# it compares the record's script with a pull request's
# (YAKOGL_CHECK_ROW_FNS, tools/gate/defs.sh): the words of the bodies name
# more than a row runs (cargo_test's text "skip ..." named skip, and
# through it report_row, which only the gate's own shell runs).
#
# `set -T` gives the DEBUG trap to the functions, command substitutions and
# subshells of this shell, so a function in $(...), in a pipeline or one
# that ends with exit is seen. The trap keeps $?, PIPESTATUS and $_. The
# functions at the depth of run_row (run_row's own lines) are not written.
# The trap costs about 12 us a shell command, in a recording run only.
declare -A ROW_FNS_SEEN=()
ROW_FNS_FILE=
ROW_FNS_DEPTH=0
ROW_FNS_LAST=
row_fns_start() {
  mkdir -p "${1%/*}" && : > "$1" || return 0
  ROW_FNS_FILE=$1
  # the trap's function adds itself to FUNCNAME, and so does this one
  ROW_FNS_DEPTH=${#FUNCNAME[@]}
  ROW_FNS_SEEN=()
  ROW_FNS_LAST=
  set -T
  trap '[[ ${FUNCNAME-} == "$ROW_FNS_LAST" ]] || row_fn_ran' DEBUG
}
row_fn_ran() {
  ROW_FNS_LAST=${FUNCNAME[1]-}
  [ "${#FUNCNAME[@]}" -gt "$ROW_FNS_DEPTH" ] && [ -z "${ROW_FNS_SEEN[$ROW_FNS_LAST]+x}" ] || return 0
  ROW_FNS_SEEN[$ROW_FNS_LAST]=1
  printf '%s\n' "$ROW_FNS_LAST" >> "$ROW_FNS_FILE"
}

# over_class <n>: row <n> is named when one of its compilers used more memory
# than its class books (tools/check_rustc_slot.py, CLASSES: the 10th field
# of its line, in MB). Nothing broke, the part of MemAvailable the budget
# keeps back held it, but the bound on the compilers at once rests on the
# classes, so a class that no longer holds its compiler is measured again
# before it can rot (issue #25313). The row's output names each compiler,
# and the summary names them all (summary.sh; the CI makes a notice of it,
# gate-over-class). It does not fail the row: the compile is right, and
# the change under test is seldom the one that made the crate grow. Until
# 2026-12-26 it did, and a pull request that touched one workflow file was
# red for a crate that peaked 5 MB above its 640.
over_class() {
  local n=$1 over
  [ -e "$ROWS/$n.rustc" ] || return 0
  over=$(awk -F'\t' 'NF >= 10 && $4 > $10 * 1024 {
      printf "  %s (%s, class %s) peaked at %d MB, above the %d MB its class books\n", $6, $7, $9, $4 / 1024, $10 }' \
    "$ROWS/$n.rustc")
  [ -n "$over" ] || return 0
  { echo "check.sh: a compiler used more memory than its class books; measure the class again (tools/check_rustc_slot.py, CLASSES):"
    printf '%s\n' "$over"; } >> "$ROWS/$n.out"
  printf '%s\n' "$over" >> "$ROWS/over"
}

# row_times <n>: row <n>'s times, two lines: the one report_row prints under
# the row's line, and the row's line of $TIMES.
row_times() {
  local n=$1 f="$ROWS/$1"
  awk -F'\t' -v t0="$GATE_EPOCH0" -v label="$(cat "$f.label")" -v n="$n" \
    -v reached="$(cat "$f.reached")" -v forked="$(cat "$f.forked")" -v started="$(cat "$f.started")" \
    -v ended="$(cat "$f.ended")" -v verdict="$(cat "$f.verdict" 2>/dev/null || echo none)" \
    -v dirs="$(sort -u "$f.sets" 2>/dev/null | paste -sd' ')" '
    # `times`: user and system time, as 1m2.345s, of the row and its children;
    # the two times of a line are separated by a space, not the tab of -F
    function secs(t) { split(t, p, "m"); return p[1] * 60 + p[2] }
    FILENAME ~ /\.cpu$/ { split($0, t, " "); cpu += secs(t[1]) + secs(t[2]); next }
    FILENAME ~ /\.rustc$/ { c++; wait += $2; run += $3; if ($4 > rss) rss = $4; next }
    $1 == "build" { build += $2; next }
    $1 == "tests" { tests += $2; next }
    END {
      line = sprintf("      time  +%.1fs..+%.1fs: waited %.1fs for a place in the pool, %.1fs for earlier rows", \
        started - t0, ended - t0, forked - reached, started - forked)
      if (c) line = line sprintf("; %d compiler(s): %.1f compiler-s compiling, %.1f compiler-s waiting for memory, largest %d MB", \
        c, run, wait, rss / 1024)
      if (build != "" || tests != "") line = line sprintf("; build %.1fs, tests %.1fs", build, tests)
      line = line sprintf("; %.1f CPU s", cpu)
      print line
      printf "%s\t%s\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\t%s\t%d\t%.1f\t%.1f\t%d\t%.1f\t%.1f\t%s\t%.1f\n", \
        n, label, reached - t0, started - t0, ended - t0, forked - reached, started - forked, ended - started, \
        verdict, c, run, wait, rss / 1024, build, tests, dirs, cpu
    }' $([ ! -e "$f.rustc" ] || echo "$f.rustc") $([ ! -e "$f.phases" ] || echo "$f.phases") \
      $([ ! -e "$f.cpu" ] || echo "$f.cpu") /dev/null
}

# report_row <n>: print row <n>'s notes and verdict, and count it. The
# failed rows' titles are kept for the summary's list (FAILED_ROWS).
FAILED_ROWS=()
report_row() {
  local n=$1 label verdict t out="$ROWS/$1.out"
  label=$(cat "$ROWS/$n.label")
  verdict=$(cat "$ROWS/$n.verdict" 2>/dev/null || echo "none")
  t="[$(cat "$ROWS/$n.time" 2>/dev/null || echo '?')s]"
  cat "$ROWS/$n.notes" 2>/dev/null
  case "$verdict" in
  ok)
    green "ok    $label $t"
    head -1 "$ROWS/$n.times" 2>/dev/null
    oks=$((oks + 1))
    ;;
  gap)
    printf '\033[33mgap   %s: an input is missing (a gap is not a pass) %s\033[0m\n' "$label" "$t"
    head -1 "$ROWS/$n.times" 2>/dev/null
    tail -5 "$out"
    gaps=$((gaps + 1))
    rc=1
    ;;
  cached\ *)
    printf '\033[2mskip  %s (passed on main %s)\033[0m\n' "$label" "${verdict#cached }"
    [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] && echo "      key $(cat "$ROWS/$n.keyhash") ($ROWS/$n.key)"
    sed 's/^/      /' "$out"
    rows_cached=$((rows_cached + 1))
    ;;
  warn\ *)
    red "FAIL  $label: ${verdict#warn } warning(s) $t"
    head -1 "$ROWS/$n.times" 2>/dev/null
    grep -E '^warning: |^ +--> ' "$out" | grep -vE 'generated [0-9]+ warning' | head -40
    rc=1
    fails=$((fails + 1))
    FAILED_ROWS+=("$label")
    ;;
  *)
    red "FAIL  $label $t"
    head -1 "$ROWS/$n.times" 2>/dev/null
    [ "$verdict" = fail ] || echo "(the row's process ended without a verdict: '$verdict')"
    # The whole output is kept: the last 40 lines alone cannot name a failed
    # test when a later binary ran after it (`--no-fail-fast` runs them all,
    # and the integration binaries' passes push the `--lib` failure out of the
    # tail). On 2026-10-11 a red precompiled-shaders row left the log with
    # "1 target failed: --lib" and no test name, and the rerun passed.
    # One directory per run ($$ is this run's pid): a check.sh started from a
    # row (a self-test) numbers its logs from 1 too and must not overwrite
    # this run's.
    fail_log="build/check-fail/$$/$((fails + 1)).log"
    mkdir -p "build/check-fail/$$"
    cp "$out" "$fail_log" 2>/dev/null || : > "$fail_log"
    # A self-test's failed check is a line with the word FAIL, wherever it
    # stands in the output: the tail alone shows the checks after it.
    grep -E '^test .* FAILED$|panicked at|^error(\[E[0-9]+\])?: |(^|[^[:alnum:]_])FAIL([^[:alnum:]_]|$)' "$out" | head -40
    tail -40 "$out"
    echo "(whole output: $fail_log)"
    rc=1
    fails=$((fails + 1))
    FAILED_ROWS+=("$label")
    ;;
  esac
}

# Print the complete entries in order, up to the first that is not.
flush_entries() {
  local line_text
  while [ "$shown" -lt "$entries" ] && [ -e "$ROWS/$((shown + 1)).done" ]; do
    shown=$((shown + 1))
    # read, not cat: no process for each of the thousand lines of a plan
    if [ -e "$ROWS/$shown.line" ]; then
      IFS= read -r -d '' line_text < "$ROWS/$shown.line"
      printf '%s' "$line_text"
    else
      report_row "$shown"
    fi
  done
}

# Wait for every row and print the rest. A row whose process ended without
# n.done (killed) is completed here with no verdict, which reports it red.
drain_entries() {
  local i
  wait
  for ((i = shown + 1; i <= entries; i++)); do
    [ -e "$ROWS/$i.done" ] || : > "$ROWS/$i.done"
  done
  flush_entries
}

# Input keys for the rows cargo_test does not cover (docs/ci.md, 3.2).
#
# A row whose every input can be named gets `rowkey <function> [args]` before
# its step. The function prints the row's inputs as text: the files it reads
# (key_tree: their git blob ids, and the content of any changed or added in
# the working tree), the bytes of the programs it runs and of what it builds
# and then reads (a binary, a library), the tool versions and the
# environment. The key is the sha256 of that text, the row's command line
# and the text of every shell function the command names. When an entry for
# the key exists in $TEST_OK_DIR/rows/ (cargo_test's directory, YAKOGL_TEST_OK),
# the row is not run: the log prints `skip  <row> (passed on main <commit>)`
# and the output the row printed on main. Entries are written only when
# YAKOGL_CHECK_RECORD=<commit> is set (the gate's run on main), and only for
# a row that passed. A key that cannot be made is a red row. A row whose
# inputs cannot all be named has no rowkey line and runs every time; its
# comment says why. YAKOGL_CHECK_VERBOSE=1 prints each key, and n.key under
# build/check/tests-<pid>/rows/ holds its text.

# row_key <key spec> <command...>: the key text of a row.
row_key() {
  local spec=$1 w
  shift
  local -a fn
  read -r -a fn <<< "$spec"
  echo "command $*"
  for w in "$@"; do
    [ "$(type -t -- "$w")" = function ] && declare -f -- "$w"
  done
  echo "inputs ${fn[*]}"
  "${fn[@]}"
}
