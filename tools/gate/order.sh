# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The runs in another order of a test target the change edits
# (order_runs). A part of tools/check.sh.

# order_runs <exe> <package dir> <log dir> [<filter>...]: the binary's tests
# run again in other orders, for a target the change edits (ORDER_TARGETS).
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
#     passes only after another one fails here every time.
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
order_runs() {
  local exe=$1 dir=$2 out=$3 base k seed t f rc=0 n=0 first peak book over
  local slot=$PWD/tools/check_rustc_slot.py
  shift 3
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
  # each test alone; the names as libtest lists them, the same filter
  (
    cd "$dir" || exit 2
    names=$(CARGO_MANIFEST_DIR=$dir "$exe" --list --format terse "${filter[@]}" 2>"$out/order.alone.log") || exit 2
    st=0 i=0
    while IFS= read -r t; do
      i=$((i + 1))
      CARGO_MANIFEST_DIR=$dir "$slot" --run "$book" "$out/order.alone-$i.peak" "$exe" --exact "$t" >> "$out/order.alone.log" 2>&1 ||
        { st=1; echo "order: alone: $t failed" >> "$out/order.alone.log"; echo "$t" >> "$out/order.alone.failed"; }
    done < <(printf '%s\n' "$names" | sed -n 's/: test$//p')
    exit "$st"
  ) &
  local alone=$!
  wait "$alone"
  echo $? > "$out/order.alone.rc"
  wait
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
  [ "$rc" -eq 0 ] && echo "order: $n runs passed ($ORDER_ONE shuffled in one thread, $ORDER_THREADS shuffled on threads, each test alone)"
  echo "order: the first run on threads peaked at $((${peak:-0} / 1024)) MB alone; every other run booked $book MB of the $YAKOGL_CHECK_MEM_BUDGET_MB MB budget"
  for f in "$out"/order.*.peak; do
    [ -f "$f" ] && [ "$f" != "$out/order.threads-$((base + first)).peak" ] || continue
    over=$(cat "$f")
    [[ $over =~ ^[0-9]+$ ]] && [ $((over / 1024)) -gt "$book" ] &&
      t=${f##*/order.} && echo "order: ${t%.peak} peaked at $((over / 1024)) MB, above the $book MB it booked"
  done
  return "$rc"
}
