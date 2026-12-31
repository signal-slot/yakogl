# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The modes that run one piece of the machinery and exit, for the
# self-tests and for a row's script: --test-keys, --tree-key-scan,
# --lockwait-summary, --tests-as-declared, --live-test-args,
# --order-cargo-test, --keyed-row, --cargo-test and the demos of the pool.
# A part of tools/check.sh, which loads it last, above its rows.

# --cargo-test <cargo test arguments>: one test row through cargo_test and
# the summary, nothing else (tools/check_testcache_selftest.sh).
# --test-keys: print cargo_test's keys and the variable names the
# environment key reads, and exit (the self-test).
if [ "${1-}" = "--test-keys" ]; then
  echo "env $(test_env_key)"
  echo "tree $(test_tree_key)"
  echo "names $(test_env_names | tr '\n' ' ')"
  exit 0
fi
# --tree-key-scan: the tree key row alone, and the summary
# (tools/check_testcache_selftest.sh).
if [ "${1-}" = "--tree-key-scan" ]; then
  step "$TREE_KEY_ROW" tree_key_scan
  summary
fi
# --lockwait-summary <rows dir> <slots>: lockwait_summary on a directory of
# n.sched and n.out files, and exit (tools/check_lockwait_selftest.sh).
if [ "${1-}" = "--lockwait-summary" ]; then
  lockwait_summary "${2:?usage: tools/check.sh --lockwait-summary <rows dir> <slots>}" "${3:?slots}"
  exit $?
fi
if [ "${1-}" = "--nextest-verdict" ]; then
  nextest_verdict "${2:?usage: tools/check.sh --nextest-verdict <nextest.log> <binary id> <tests selected>}" "${3:?binary id}" "${4:?tests selected}"
  exit $?
fi
# --tests-as-declared <libtest log> <source>...: tests_as_declared on a log
# file (tools/check_testcache_selftest.sh).
if [ "${1-}" = "--tests-as-declared" ]; then
  tad_log=${2:?usage: tools/check.sh --tests-as-declared <libtest log> <source>...}
  shift 2
  tests_as_declared "$@" < "$tad_log"
  exit $?
fi
# --live-test-args [--leave "<target>..."] <cargo test arguments>: print the
# arguments cargo_test builds with, one per line, and exit
# (tools/check_live_tests_selftest.py).
if [ "${1-}" = "--live-test-args" ]; then
  shift
  leave_targets=
  if [ "${1-}" = --leave ]; then leave_targets=$2; shift 2; fi
  cargo_args=("$@")
  live_test_targets 3>&2
  printf '%s\n' "${cargo_args[@]}"
  [ -z "$proved_targets" ] || echo "one crate: $proved_targets"
  [ -z "$empty_targets" ] || echo "prove: $empty_targets"
  exit 0
fi
if [ "${1-}" = "--cargo-test" ]; then
  shift
  step "test    $*" cargo_test "$@"
  summary
fi
# --order-cargo-test "<target>..." <cargo test arguments>: as --cargo-test,
# with those targets as the ones the change edits (ORDER_TARGETS: they run
# in other orders too; tools/check_order_selftest.sh). An argument `--and`
# starts the arguments of another row. With YAKOGL_CHECK_ORDER_BASE set, the
# binaries are picked as the nightly does (order_row).
if [ "${1-}" = "--order-cargo-test" ]; then
  ORDER_TARGETS=" ${2?usage: tools/check.sh --order-cargo-test \"<target>...\" <cargo test arguments>} "
  shift 2
  order_args=()
  for a in "$@" --and; do
    if [ "$a" != --and ]; then order_args+=("$a"); continue; fi
    step "test    ${order_args[*]}" cargo_test "${order_args[@]}"
    order_args=()
  done
  summary
fi
# --keyed-row <key function> [args] -- <command...>: one row with that input
# key through the record and the summary (tools/check_testcache_selftest.sh).
if [ "${1-}" = "--keyed-row" ]; then
  shift
  spec=()
  while [ $# -gt 0 ] && [ "$1" != -- ]; do spec+=("$1"); shift; done
  shift
  rowkey "${spec[@]}"
  step "keyed   $*" "$@"
  summary
fi
# --pool-demo <dir> [nolanes]: rows that pass, warn, fail, a gap, and a
# writer and a reader of one path, through the pool and the summary
# (tools/check_pool_selftest.sh). `nolanes` leaves out their `uses` lines,
# the control that shows the reader needs them.
if [ "${1-}" = "--pool-demo" ]; then
  demo=${2:?usage: tools/check.sh --pool-demo <dir> [nolanes]}
  step "demo    passes" true
  step "demo    warns" echo "warning: a demo warning"
  step "demo    fails" sh -c 'echo "demo output"; exit 3'
  gap "demo    was not run"
  # Two compilers (each a row whose command the compiler slots' wrapper runs
  # as cargo would run rustc) and two rows that run no compiler. Each prints
  # how many of its kind ran at once and fails above YAKOGL_DEMO_AT_ONCE
  # (default no limit). With one compiler slot the two compilers cannot
  # overlap; the two other rows can, because a row holds no slot.
  #
  # A hand-shake, not a time window, decides the count (issue #25438: a
  # 1 s window was missed on a loaded host, where the two rows started
  # 3 s apart). Each leaves <kind>.in.<me> when it starts, then waits for
  # one of: its pair's <kind>.done.<pair> (the pair ended first: its count
  # is the count), its pair's <kind>.in.<pair> (both are inside: 2), or a
  # proof that the pair cannot start while this one runs (one row at a
  # time, or, for a compiler, a compiler waiting in the slots' queue for
  # the units this one holds: 1). Then it leaves its count in
  # <kind>.done.<me>. The wait has no time limit that decides: only a pair
  # that neither starts nor ends in 600 s, a broken pool, fails the row.
  rm -f "$demo"/compiler.* "$demo"/row.*
  # shellcheck disable=SC2016 # expanded by the row's sh
  pair='d=$0 k=$1 me=$2 other=$3 jobs=$4 most=$5 i=0
    touch "$d/$k.in.$me"
    while :; do
      if [ -e "$d/$k.done.$other" ]; then n=$(cat "$d/$k.done.$other"); break; fi
      if [ -e "$d/$k.in.$other" ]; then n=2; break; fi
      [ "$jobs" -eq 1 ] && { n=1; break; }
      if [ "$k" = compiler ] && [ -n "${YAKOGL_CHECK_SLOTS_DIR-}" ]; then
        flock -n -E 75 "$YAKOGL_CHECK_SLOTS_DIR/queue" true
        [ $? -eq 75 ] && { n=1; break; }
      fi
      i=$((i + 1))
      [ $i -lt 6000 ] || { echo "$k $me: its pair neither started beside it nor ended in 600 s"; exit 1; }
      sleep 0.1
    done
    echo "$n" > "$d/$k.done.$me.new" && mv "$d/$k.done.$me.new" "$d/$k.done.$me"
    echo "${k}s: $n at once"
    test "$n" -le "$most"'
  for x in a b; do
    y=$([ $x = a ] && echo b || echo a)
    step "demo    compiler $x" "${RUSTC_WRAPPER:-env}" sh -c "$pair" "$demo" compiler $x $y "$JOBS" "${YAKOGL_DEMO_AT_ONCE:-99}" --crate-name "demo_$x" src/lib.rs
  done
  for x in a b; do
    y=$([ $x = a ] && echo b || echo a)
    step "demo    row $x" sh -c "$pair" "$demo" row $x $y "$JOBS" "${YAKOGL_DEMO_AT_ONCE:-99}"
  done
  # The reader leaves lane.read once it has looked. Without the lanes (and
  # more than one job) the writer writes only after that mark, so a pool
  # that lets the reader run beside the writer always shows the read before
  # the write; the 600 s bound decides nothing in a working pool: it ends
  # the wait of a pool that wrongly runs the reader after the writer, whose
  # reader then passes and fails the control.
  rm -f "$demo/lane.read"
  wfirst=
  [ "${3-}" = nolanes ] && [ "$JOBS" -gt 1 ] &&
    wfirst="i=0; until [ -e '$demo/lane.read' ] || [ \$i -ge 6000 ]; do sleep 0.1; i=\$((i + 1)); done; "
  [ "${3-}" = nolanes ] || uses w:demo
  step "demo    writes the lane's file" sh -c "${wfirst}sleep 1 && echo written > '$demo/lane'"
  [ "${3-}" = nolanes ] || uses r:demo
  step "demo    reads the lane's file" sh -c "test -s '$demo/lane'; r=\$?; touch '$demo/lane.read'; exit \$r"
  # YAKOGL_DEMO_ROW: one more row, a command of the caller's
  # (tools/check_pool_selftest.sh runs a probe of the jobserver in it).
  [ -z "${YAKOGL_DEMO_ROW-}" ] || step "demo    ${YAKOGL_DEMO_ROW_NAME:-extra}" sh -c "$YAKOGL_DEMO_ROW"
  # YAKOGL_DEMO_SELFTEST: one more row, a self-test of the caller's run as
  # the self-test rows run theirs (tools/check_pool_selftest.sh: exit 77 is a
  # gap).
  [ -z "${YAKOGL_DEMO_SELFTEST-}" ] || step "demo    selftest" selftest_row "$YAKOGL_DEMO_SELFTEST"
  summary
fi
# --weight-demo <dir>: rows of weight 1 and one of weight 4 through the pool
# (tools/check_pool_weight_selftest.sh): three light rows, the heavy row,
# four light rows. Each row adds its weight to a file of its own in <dir>
# while it runs and writes to <dir>/log, in order, when it started and
# ended and the weights and rows it saw running beside it (its own
# included). The heavy row also spends CPU time (the times table's cpu_s).
# YAKOGL_DEMO_BAD_WEIGHT=1: a weight line of 0 first (refused).
if [ "${1-}" = "--weight-demo" ]; then
  demo=${2:?usage: tools/check.sh --weight-demo <dir>}
  [ -z "${YAKOGL_DEMO_BAD_WEIGHT-}" ] || weight 0
  # weight_row <name> <weight> <work>: the row; <work> is a shell command
  weight_row() {
    weight "$2"
    step "demo    $1 (weight $2)" sh -c '
      d=$1 name=$2 w=$3 work=$4
      # a row that ends meanwhile removes its file: it is then not counted
      seen() {
        s=0 n=0
        for f in "$d"/run.*; do
          v=$(cat "$f" 2> /dev/null) && [ -n "$v" ] || continue
          s=$((s + v)) n=$((n + 1))
        done
      }
      echo "$w" > "$d/run.$name"
      seen
      echo "start $name weight $s rows $n" >> "$d/log"
      i=0
      while [ $i -lt 6 ]; do
        sleep 0.2
        seen
        echo "beside $name weight $s rows $n" >> "$d/log"
        i=$((i + 1))
      done
      eval "$work"
      rm -f "$d/run.$name"
      echo "end $name" >> "$d/log"' - "$demo" "$1" "$2" "$3"
  }
  for x in l1 l2 l3; do weight_row "$x" 1 true; done
  weight_row h 4 'i=0; while [ $i -lt 300000 ]; do i=$((i + 1)); done'
  for x in l4 l5 l6 l7; do weight_row "$x" 1 true; done
  summary
fi
# --cargo-demo <manifest>: three rows that build the crate of <manifest>
# with check.sh's cargo: two with feature `a` (one target directory: the
# second waits for cargo's lock on it), one with feature `c` (a directory of
# its own), then `cargo test --no-run` of the crate (its test crates), each
# feature set in its own row. tools/check_pool_selftest.sh reads when each
# compiler ran.
if [ "${1-}" = "--cargo-demo" ]; then
  manifest=${2:?usage: tools/check.sh --cargo-demo <manifest>}
  step "demo    cargo a" cargo build -q --manifest-path "$manifest" --features a
  step "demo    cargo a again" cargo build -q --manifest-path "$manifest" --features a
  step "demo    cargo c" cargo build -q --manifest-path "$manifest" --features c
  [ -z "${YAKOGL_DEMO_TESTS-}" ] || step "demo    cargo test b" cargo test -q --no-run --manifest-path "$manifest" --features b
  summary
fi
