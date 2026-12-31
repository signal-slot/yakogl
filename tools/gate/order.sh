# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The runs in another order of the test targets a change edits: which binary
# of which row they take (order_row), and the runs (order_runs). A part of
# tools/check.sh.

# The order runs are a row of their own, the last of the run (order_step,
# called by summary), for the targets of ORDER_TARGETS (change.sh). A target
# is in the rows of several feature sets, and each of them used to run its
# own binary 13 times over, which made the Mali's report-es2 row several
# times longer for tests/mali_snir (issue #36049). Now a test row only notes
# the binaries of those targets it ran (order_register), and this row,
# started when every other row has ended, picks from the notes:
#
#   once    a --changed run: one binary per target;
#   others  the run of every row on main (the nightly), for the targets edited
#           since the last finished one: every binary of the target but the
#           one `once` picks, which the push run that covers the edit ran.
#
# The pick is the first of the target's binaries in this order, which no
# row's speed changes: the most tests (as libtest lists them, with the row's
# filter), then one the row ran with nextest (it needs no pass of tests
# alone, below), then the row first in the script's order. Only a binary its
# row ran in this run and that passed is there: not one taken from the
# passes on main (its bytes passed there, so the edit did not change them),
# not one that failed (its row is red), not one with no test. Rows that ran
# the same bytes with the same filter are one binary.
#
# The row prints for each target which row's binary ran in other orders and
# which rows' are left, and to whom. A failure is this row's; the binary's
# pass on main, if this run recorded one, is taken back.
ORDER_ROW="test    order runs: the test targets the change edits, in other orders"
# order_step: plan the row. LANE_PULL: whatever the reads record says of the
# row (its record would answer for other targets), and with --only too. The
# weight is every core: the pool starts it when no other row runs.
# A listing of the rows' definitions has it always, so that a change of these
# functions is a change of this row.
order_step() {
  [ -n "$ORDER_TARGETS" ] || [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ] || return 0
  scope local
  weight "$POOL_CORES"
  LANE_PULL=1
  ONLY_PULLER_LEFT=0
  step "$ORDER_ROW" order_row "$ORDER_MODE"
}
# order_register: cargo_test's notes for order_row, from its locals: for each
# binary of an edited target, $TEST_RUN/orders/<row>.<i>.reg, a line of the
# target, its tests, the runner, <row>, <i>, run|cached|failed, the binary's
# sha256, its key in the record of passes, its path, its package directory
# and the row's label; .filter, the name filter; .env, the environment the
# binary ran in. With YAKOGL_CHECK_PRUNE=1 the build directory can go before
# the order row starts: the binary and its dep-info are kept beside them.
order_register() {
  local j name state tests exe f d=$PWD/$TEST_RUN/orders
  for ((j = 1; j <= ${#exes[@]}; j++)); do
    [[ ${labels[j - 1]} == *" (test)" ]] || continue
    name=${labels[j - 1]% (test)}
    case " $ORDER_TARGETS " in *" $name "*) ;; *) continue ;; esac
    mkdir -p "$d" || return 1
    exe=${exes[j - 1]} f=$d/$row.$j tests=0
    state=${states[j - 1]}
    [ "$state" != run ] || [ "$(cat "$logs/$j.rc" 2>/dev/null)" = 0 ] || state=failed
    if [ "$state" = run ]; then
      tests=$(cd "${dirs[j - 1]}" && CARGO_MANIFEST_DIR=${dirs[j - 1]} "$exe" --list --format terse "${filter[@]}" 2>/dev/null | grep -c ': test$')
      if [ "$PRUNE" -eq 1 ]; then
        mkdir -p "$f.bin" && { cp -l "$exe" "$f.bin/" 2>/dev/null || cp "$exe" "$f.bin/"; } || return 1
        [ ! -e "$exe.d" ] || cp "$exe.d" "$f.bin/"
        exe=$f.bin/${exe##*/}
      fi
    fi
    declare -p filter > "$f.filter"
    export -p > "$f.env"
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$tests" "$runner" "$row" "$j" "$state" \
      "$(sha256sum < "${exes[j - 1]}" | cut -c1-64)" "${hashes[j - 1]}" "$exe" "${dirs[j - 1]}" \
      "$(cat "$ROWS_ABS/${ROW_SEQ:-0}.label" 2>/dev/null || echo "?")" > "$f.reg"
  done
}
# order_binary <the notes' path without its suffix> <exe> <package dir> <log
# dir> <runner>: order_runs in the environment the row ran the binary in, but
# for what belongs to the row itself.
order_binary() {
  local f=$1 seq=${ROW_SEQ-} rlog=${YAKOGL_CHECK_RUSTC_LOG-} trace=${ROWTRACE_DIR-}
  local -a filter=()
  shift
  eval "$(sed 's/^declare -x /declare -gx /' "$f.env")"
  export ROW_SEQ=$seq YAKOGL_CHECK_RUSTC_LOG=$rlog
  [ -z "${ROWTRACE_DIR+x}" ] || export ROWTRACE_DIR=$trace
  eval "$(cat "$f.filter")"
  order_runs "$@" "${filter[@]}"
}
# order_row <once|others>: the row (above).
order_row() {
  local mode=$1 d=$PWD/$TEST_RUN/orders all t key n slots t0=${EPOCHREALTIME/,/.} f text bad=0
  local tests runner row j state sha hash exe dir label
  local picked same left cached none=
  local -a ids=() names=() rows=() shas=()
  local -A seen=()
  # One binary's order runs are up to ORDER_ONE + ORDER_THREADS + 1 processes
  # at once, so as many binaries run at once as keep that near
  # YAKOGL_CHECK_TEST_JOBS processes (one at least): the cores. Their memory
  # is booked from the budget by each run (order_runs).
  slots=$((TEST_JOBS / (ORDER_ONE + ORDER_THREADS + 1)))
  [ "$slots" -ge 1 ] || slots=1
  mkdir -p "$d" || return 1
  all=$(cat "$d"/*.reg 2>/dev/null | LC_ALL=C sort -t $'\t' -k1,1 -k2,2nr -k3,3r -k4,4V -k5,5n)
  for t in $ORDER_TARGETS; do
    seen=() picked= same= left= cached= n=0
    while IFS=$'\t' read -r _ tests runner row j state sha hash exe dir label; do
      [ "$state" != cached ] || cached+="; $label"
      [ "$state" = run ] && [ "$tests" -gt 0 ] || continue
      f=$d/$row.$j
      key="$sha $(cat "$f.filter")"
      if [ -n "${seen[$key]+x}" ]; then same+="; $label"; continue; fi
      seen[$key]=1
      n=$((n + 1))
      if { [ "$mode" = once ] && [ "$n" -eq 1 ]; } || { [ "$mode" = others ] && [ "$n" -gt 1 ]; }; then
        picked+="; $label ($tests tests)"
        ids+=("$f"$'\t'"$exe"$'\t'"$dir"$'\t'"$runner")
        names+=("$t") rows+=("$label") shas+=("$sha")
      else
        left+="; $label ($tests tests)"
      fi
    done < <(awk -F'\t' -v t="$t" '$1 == t' <<<"$all")
    picked=${picked#; } left=${left#; } same=${same#; } cached=${cached#; }
    if [ "$n" -gt 0 ]; then
      text="order  $t: in other orders: ${picked:-no other binary}"
      [ -z "$left" ] || text+=" | left to $([ "$mode" = once ] && echo "the nightly" || echo "the push run that covers the edit"): $left"
      [ -z "$same" ] || text+=" | the same binary as one of these: $same"
    elif [ -n "$cached" ]; then
      text="order  $t: no order run: its binary passed on main and was not run: $cached"
    else
      none+=" $t"
      continue
    fi
    echo "$text" >&3
  done
  [ -z "$none" ] || echo "order  no order run, no row of this run ran a test of them that passed:$none" >&3
  for ((n = 0; n < ${#ids[@]}; n++)); do
    IFS=$'\t' read -r f exe dir runner <<<"${ids[n]}"
    while [ "$(jobs -rp | wc -l)" -ge "$slots" ]; do wait -n; done
    (
      order_binary "$f" "$exe" "$dir" "$f.order" "$runner" > "$f.txt" 2>&1
      echo $? > "$f.rc"
    ) &
  done
  wait
  for ((n = 0; n < ${#ids[@]}; n++)); do
    f=${ids[n]%%$'\t'*}
    # a passed binary's lines go to the log beside the row, as a skip does; a
    # failed one's are the row's output
    if [ "$(cat "$f.rc" 2>/dev/null)" = 0 ]; then
      sed "s/^order:/order  ${names[n]} (test):/" "$f.txt" >&3
      continue
    fi
    bad=$((bad + 1))
    sed "s/^order:/order  ${names[n]} (test):/" "$f.txt"
    echo "  FAILED binary ${names[n]} (test): passed in the row's order, failed in another (the order lines above); the row: ${rows[n]}"
    # not a pass on main: the entries this run wrote for these bytes
    [ -n "${YAKOGL_CHECK_RECORD-}" ] || continue
    for hash in $(awk -F'\t' -v t="${names[n]}" -v s="${shas[n]}" '$1 == t && $7 == s { print $8 }' <<<"$all"); do
      [ "$(cat "$TEST_OK_DIR/$hash" 2>/dev/null)" = "$YAKOGL_CHECK_RECORD" ] || continue
      rm -f "${TEST_OK_DIR:?}/${hash:?}" "${TEST_OK_DIR:?}/${hash:?}.log"
    done
  done
  [ "${#ids[@]}" -eq 0 ] ||
    awk -v a="$t0" -v b="${EPOCHREALTIME/,/.}" -v n="${#ids[@]}" 'BEGIN { printf "order  %d binaries in other orders: %.1fs\n", n, b - a }' >&3
  row_phase tests "$t0"
  [ "$bad" -eq 0 ]
}

# order_runs <exe> <package dir> <log dir> <runner> [<filter>...]: the binary's
# tests run again in other orders, for a target the change edits.
# The row's own run is one order: libtest's (names sorted, then as threads
# free up) or nextest's (each test alone in its process). A test can pass
# there and fail in another order, for two reasons:
#
#   - it reads state an earlier test of the process left (a static, a mock,
#     a GL context slot): it passes alone only if nothing ran before it, or
#     only if a certain test ran before it;
#   - the product leaks state from one GL context to the next one, which a
#     test sees only when the contexts come in some order (issue #25433).
#
# So the binary runs, each run a process of its own:
#   ORDER_ONE runs in one thread, in a shuffled order (libtest
#     --shuffle-seed): an order is a seed, and the same seed is the same
#     order again, so a failure here is reproduced by its command line;
#   ORDER_THREADS runs on libtest's default threads, shuffled: tests that
#     overlap in time, as GL contexts do in a product;
#   one pass with each test alone in a fresh process (`--exact`): a test that
#     passes only after another one fails here every time. In a target of
#     several modules, a change confined to modules no other one uses runs
#     the tests of those modules only (order_alone_modules); a line says
#     which. Not when the row's own run was nextest (<runner>), which was
#     that pass: every test in a process of its own.
# The seeds come from the binary's bytes: a rerun of the same tree uses the
# same seeds, a new build other ones. The shuffle is a libtest option that
# a stable toolchain accepts only with RUSTC_BOOTSTRAP=1, set here for the
# test process alone (the compiler never sees it). A toolchain that drops the
# option makes libtest exit with an error: every run fails, none passes
# (tools/check_order_selftest.sh runs an order-independent probe through it).
#
# The runs' memory comes from the compilers' budget (tools/check_rustc_slot.py
# --run): a test binary can be as large as a compiler, and its runs at once
# as large as several. The first run on threads runs first and alone, booking
# nothing, as the row's own run of the binary does; the peak of its process
# tree, with a quarter on top as a compiler's class has, is what every other
# run books (each test alone too, each process in turn). So the runs start as
# the budget has room for them, beside the compilers of the other rows, and
# never book more than the budget together; a run whose peak is above what it
# booked is named, as the margin's measure. A check.sh without slots of its
# own or of an outer run (under a make jobserver) makes them for its order
# runs, the budget as check.sh's: MemAvailable less MEM_KEEP_MB.
#
# Prints one line per failed run with the command that reproduces it, and
# returns 1 when a run failed. The logs are <log dir>/order.*.log.
ORDER_ONE=4
ORDER_THREADS=8
# order_run <k> <MB>: order_runs' k-th shuffled run with <MB> of the budget
# booked, from order_runs' variables (exe, dir, out, base, slot, filter); its
# files are <log dir>/order.<one|threads>-<seed>.{log,rc,peak}.
order_run() {
  local seed=$((base + $1)) kind=threads
  local -a one=()
  [ "$1" -le "$ORDER_ONE" ] && kind=one && one=(--test-threads 1)
  (cd "$dir" && RUSTC_BOOTSTRAP=1 CARGO_MANIFEST_DIR=$dir "$slot" --run "$2" "$out/order.$kind-$seed.peak" \
    "$exe" -Z unstable-options --shuffle-seed "$seed" "${one[@]}" "${filter[@]}" > "$out/order.$kind-$seed.log" 2>&1
  echo $? > "$out/order.$kind-$seed.rc")
}
# order_alone_modules <exe> <package dir>: the modules whose tests the alone
# pass runs, on one line, for a target tests/<name>/main.rs of several
# modules; or, with status 1, why it runs every test. A test alone in a fresh
# process depends on its own code and on what that uses, so a change of one
# module's files cannot change it for the tests of a module that does not use
# that one. The shuffled runs are the ones that find state that leaks between
# modules, and they stay over the whole binary.
#
# The changed paths are the gate's (tools/gate/change.sh), or
# YAKOGL_CHECK_PATHS under --order-cargo-test. The files of the target are
# those the compiler read (its dep-info beside the binary). Each changed path
# must be a file of a module <m> that main.rs declares with a plain
# `mod <m>;` (<m>.rs, or a file under <m>/), or one of tests/ that does not
# reach the target (tools/check_tests_reach.py). No other file of the target
# may use <m>: name it in a path (`<m>::`, `::<m>`, a `use` list) or name its
# file (`<m>.rs`, `<m>/`: #[path], include!, a test that reads the source),
# or read the target's directory. <m> may not reach other modules without
# being named: an exported macro or symbol, or an `impl` for a type it does
# not define. The reading is of the text, whole-line comments left out; what
# it cannot tell is a use.
order_alone_modules() {
  local exe=$1 dir name own p m f t from line re text known others mods=" " rest=()
  local -a paths=() files=() mine=()
  dir=$(realpath -- "$2") || { echo "no package directory"; return 1; }
  read -r -d '' -a paths <<<"${changed_paths-${YAKOGL_CHECK_PATHS-}}"
  [ "${#paths[@]}" -gt 0 ] || { echo "the changed paths are not known"; return 1; }
  name=${exe##*/}
  own=tests/${name%-*}
  [ -f "$dir/$own/main.rs" ] || { echo "not a target of several modules"; return 1; }
  [ -s "$exe.d" ] || { echo "no dep-info beside the binary"; return 1; }
  # `<file>:` alone on a line, one per file the compiler read
  mapfile -t files < <(cd "$dir" && sed -nE 's/^([^#].*):$/\1/p' "$exe.d" | sed 's/\\ / /g' |
    tr '\n' '\0' | xargs -0 -r realpath -m --relative-base="$dir" -- | sort -u)
  known=$(printf '%s\n' "${files[@]}")
  grep -qxF -- "$own/main.rs" <<<"$known" || { echo "the dep-info does not name $own/main.rs"; return 1; }
  for p in "${paths[@]}"; do
    f=$(realpath -m --relative-base="$dir" -- "$PWD/$p")
    if ! grep -qxF -- "$f" <<<"$known"; then
      # not compiled into the target: a fixture, another target, a source
      # of the library, a document
      [ "$dir" = "$(realpath -- "$PWD")" ] && [[ $f == tests/* && $f != "$own"/* ]] || { echo "$p changed"; return 1; }
      rest+=("$f")
      continue
    fi
    [[ $f == "$own"/*.rs && $f != "$own/main.rs" ]] || { echo "$p changed"; return 1; }
    m=${f#"$own"/}
    m=${m%%/*}
    m=${m%.rs}
    [[ $m =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || { echo "$p changed"; return 1; }
    # declared once, with no attribute before it (#[path], #[macro_use], #[cfg])
    awk -v m="$m" '
      /^[[:space:]]*(\/\/.*)?$/ { next }
      $0 ~ "(^|[^A-Za-z0-9_])mod[[:space:]]+" m "[[:space:]]*[;{]" { n++; plain = ($0 ~ "^(pub(\\([a-z]+\\))? )?mod " m ";$" && prev !~ /^[[:space:]]*#\[|\][[:space:]]*$/) }
      { prev = $0 }
      END { exit !(n == 1 && plain) }' "$dir/$own/main.rs" ||
      { echo "$p changed, and main.rs does not declare \`mod $m;\` alone"; return 1; }
    case "$mods" in *" $m "*) ;; *) mods+="$m " ;; esac
  done
  [ "$mods" != " " ] || { echo "no module of the target changed"; return 1; }
  # every file as one line, `<file><TAB><text>`, its whole-line comments left
  # out: a `use` list of several lines is then one line
  text=$(cd "$dir" && for f in "${files[@]}"; do [ -f "$f" ] && [ -r "$f" ] || exit 1; done &&
    LC_ALL=C awk '
      FNR == 1 { printf "%s%s\t", (NR > 1 ? "\n" : ""), FILENAME }
      !/^[[:space:]]*\/\// { gsub(/\t/, " "); printf "%s ", $0 }
      END { print "" }' "${files[@]/#/./}" | tr -d '\0') || { echo "a file of the target cannot be read"; return 1; }
  # a string that is the target's directory or tests/: a test that walks it
  f=$(grep -m1 -E -- "\"([^\" ]*/)?(tests|${own#tests/})/?([{*][^\"]*)?\"" <<<"$text") &&
    { echo "${f%%$'\t'*} names the directory of the tests"; return 1; }
  for m in $mods; do
    mine=()
    for f in "${files[@]}"; do
      case "$f" in "$own/$m.rs" | "$own/$m"/*) mine+=("$f") ;; esac
    done
    re="(^|[^A-Za-z0-9_])$m( *::|\\.rs|/)|:: *(r#)?$m([^A-Za-z0-9_]|\$)"
    re+="|(^|[^A-Za-z0-9_])use +([{]|(:: *)?[A-Za-z0-9_]+ *::)([^;]*[^A-Za-z0-9_;])?$m([^A-Za-z0-9_]|\$)|(^|[^A-Za-z0-9_])use +$m([^A-Za-z0-9_]|\$)"
    # the text after the tab: a file's own name is no use
    others=$(grep -vE "^\./$own/$m(\.rs|/[^"$'\t'"]*)"$'\t' <<<"$text" | sed 's/\t/\t /' |
      LC_ALL=C grep -E -- $'\t'".*($re)")
    [ -z "$others" ] || { others=${others%%$'\t'*}; echo "${others#./} may use the changed module $m"; return 1; }
    t=$(cd "$dir" && sed -E '/^[[:space:]]*\/\//d' -- "${mine[@]}") || { echo "module $m cannot be read"; return 1; }
    ! grep -qE 'macro_export|no_mangle|export_name|global_allocator|link_section|panic_handler' <<<"$t" ||
      { echo "module $m exports a macro or a symbol"; return 1; }
    while IFS= read -r line; do
      # the type the impl is for: a plain name this module defines
      from=$(sed -nE '/ for /{s/^.* for ([A-Za-z_][A-Za-z0-9_]*)([ <{].*)?$/\1/p;q}; s/^[[:space:]]*(unsafe )?impl(<.*>)? +([A-Za-z_][A-Za-z0-9_]*)([ <{].*)?$/\3/p' <<<"$line")
      [ -n "$from" ] && grep -qE "(^|[[:space:]])(struct|enum|union) $from([^A-Za-z0-9_]|\$)" <<<"$t" ||
        { echo "module $m has an impl for a type it does not define"; return 1; }
    done < <(grep -E '(^|[^A-Za-z0-9_])(unsafe +)?impl(<.*)?( |$)' <<<"$t" | grep -E '^[[:space:]]*(unsafe +)?impl')
  done
  if [ "${#rest[@]}" -gt 0 ]; then
    t=$(python3 -I tools/check_tests_reach.py "${rest[@]}" 2>/dev/null) || t=ALL
    case " $t " in "  " | " ALL " | " WIDEN " | *" ${own#tests/} "*) echo "a changed path of tests/ outside its modules may reach it"; return 1 ;; esac
  fi
  mods=${mods# }
  echo "${mods% }"
}
order_runs() {
  local exe=$1 dir=$2 out=$3 runner=$4 base k seed t f rc=0 n=0 first peak book over alone=
  local slot=$PWD/tools/check_rustc_slot.py
  shift 4
  local -a filter=("$@")
  mkdir -p "$out" || return 1
  if [ -z "${YAKOGL_CHECK_SLOTS_DIR-}" ]; then
    local avail
    avail=$(awk '/^MemAvailable:/ { print int($2 / 1024) }' /proc/meminfo)
    mkdir -p "$PWD/$TEST_RUN/order-slots" || return 1
    export YAKOGL_CHECK_SLOTS_DIR=$PWD/$TEST_RUN/order-slots \
      YAKOGL_CHECK_MEM_BUDGET_MB=${YAKOGL_CHECK_MEM_BUDGET_MB:-$((avail > 2048 + 128 ? avail - 2048 : 128))}
  fi
  base=$((16#$(sha256sum < "$exe" | cut -c1-7)))
  first=$((ORDER_ONE + 1))
  order_run "$first" 0
  peak=$(cat "$out/order.threads-$((base + first)).peak" 2>/dev/null)
  # no peak (the wrapper could not run): the whole budget, one run at a time
  [[ $peak =~ ^[0-9]+$ ]] && book=$(((peak * 5 / 4 + 1023) / 1024)) || book=$YAKOGL_CHECK_MEM_BUDGET_MB
  [ "$book" -ge 1 ] || book=1
  for ((k = 1; k <= ORDER_ONE + ORDER_THREADS; k++)); do
    [ "$k" -eq "$first" ] || order_run "$k" "$book" &
  done
  if [ "$runner" = nextest ]; then
    echo "order: each test alone: not run again, the row's own run by nextest ran each in a process of its own"
  else
    # each test alone; the names as libtest lists them, the same filter
    local mods covers
    if mods=$(order_alone_modules "$exe" "$dir"); then
      covers="the tests of the changed module(s) $mods"
    else
      covers="every test ($mods)" mods=
    fi
    (
      cd "$dir" || exit 2
      local names total m st i
      names=$(CARGO_MANIFEST_DIR=$dir "$exe" --list --format terse "${filter[@]}" 2>"$out/order.alone.log") || exit 2
      names=$(printf '%s\n' "$names" | sed -n 's/: test$//p')
      total=$(grep -c . <<<"$names")
      for m in $mods; do
        # a changed module with no test here helps others in a way not seen
        grep -q "^$m::" <<<"$names" || { covers="every test (the changed module $m has none here)" mods=; break; }
      done
      [ -z "$mods" ] || names=$(grep -E "^(${mods// /|})::" <<<"$names")
      echo "order: each test alone: $covers: $(grep -c . <<<"$names") of $total" > "$out/order.alone.covers"
      st=0 i=0
      while IFS= read -r t; do
        i=$((i + 1))
        CARGO_MANIFEST_DIR=$dir "$slot" --run "$book" "$out/order.alone-$i.peak" "$exe" --exact "$t" >> "$out/order.alone.log" 2>&1 ||
          { st=1; echo "order: alone: $t failed" >> "$out/order.alone.log"; echo "$t" >> "$out/order.alone.failed"; }
      done < <(grep . <<<"$names")
      exit "$st"
    ) &
    alone=$!
    wait "$alone"
    echo $? > "$out/order.alone.rc"
  fi
  wait
  cat "$out/order.alone.covers" 2>/dev/null
  for f in "$out"/order.*.rc; do
    n=$((n + 1))
    [ "$(cat "$f")" = 0 ] && continue
    rc=1
    t=${f%.rc}
    case "$t" in
    *.one-*) seed=${t##*.one-}; echo "order: FAILED in one thread, shuffle seed $seed: (cd $dir && RUSTC_BOOTSTRAP=1 $exe -Z unstable-options --shuffle-seed $seed --test-threads 1 ${filter[*]}), log $t.log" ;;
    *.threads-*) seed=${t##*.threads-}; echo "order: FAILED on threads, shuffle seed $seed (the threads' timing is not reproduced by the seed): (cd $dir && RUSTC_BOOTSTRAP=1 $exe -Z unstable-options --shuffle-seed $seed ${filter[*]}), log $t.log" ;;
    *.alone) echo "order: FAILED alone in a process: $(tr '\n' ' ' < "$t.failed" 2>/dev/null)(cd $dir && $exe --exact <test>), log $t.log" ;;
    esac
    grep -hE '^test .* FAILED$|panicked at' "$t.log" | sort -u | head -5 | sed 's/^/         /'
  done
  [ "$rc" -eq 0 ] && echo "order: $n runs passed ($ORDER_ONE shuffled in one thread, $ORDER_THREADS shuffled on threads, $([ -n "$alone" ] && echo "one pass of tests alone" || echo "the tests alone by nextest"))"
  echo "order: the first run on threads peaked at $((${peak:-0} / 1024)) MB alone; every other run booked $book MB of the $YAKOGL_CHECK_MEM_BUDGET_MB MB budget"
  for f in "$out"/order.*.peak; do
    [ -f "$f" ] && [ "$f" != "$out/order.threads-$((base + first)).peak" ] || continue
    over=$(cat "$f")
    [[ $over =~ ^[0-9]+$ ]] && [ $((over / 1024)) -gt "$book" ] &&
      t=${f##*/order.} && echo "order: ${t%.peak} peaked at $((over / 1024)) MB, above the $book MB it booked"
  done
  return "$rc"
}
