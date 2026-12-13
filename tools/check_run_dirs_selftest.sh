#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Two runs at once in one checkout: each keeps its own TMPDIR and jobserver
# FIFO, and the FIFO is never inside the checkout.
# gate-row: row: tools   check.sh runs: scratch directories and the jobserver FIFO are the run's own
# gate-row: run: tools/check_run_dirs_selftest.sh
# gate-row: scope: tools local
# gate-row: reads: tools/check.sh tools/selftest_checks.sh
#
# Two tools/check.sh runs in one checkout at once keep out of each other's
# directories (issue #25435). Each run here is a --pool-demo whose extra
# self-test row (YAKOGL_DEMO_SELFTEST, run by selftest_row as the gate runs
# a self-test) leaves a file in its TMPDIR, says it is inside, and waits
# until the other run's row is inside too: by then the other run has made
# its own self-test directory. Then each checks that its file is still
# there, that its TMPDIR is not the other's, and that its jobserver FIFO
# exists and is not under the checkout. Each waits for the other's check
# before it ends, so neither removes anything while the other looks.
#
# Fails on the code before the fix: selftest_row's directory was
# build/selftest/<name>, the same for both runs, emptied by `rm -rf` when a
# row started, so the second run removed the first one's file. And with a
# TMPDIR inside the checkout (selftest_row's own, when the gate runs this),
# the FIFO was inside the checkout too.
#
#   tools/check_run_dirs_selftest.sh    prints "check_run_dirs_selftest: N checks, 0 failed"
set -u
# shellcheck source=tools/selftest_checks.sh
. "$(dirname "$0")/selftest_checks.sh"
export LC_ALL=C LANG=C LANGUAGE=C
cd "$(dirname "$0")/.." || exit 2
root=$(realpath .)
mkdir -p build/check
dir=$(mktemp -d build/check/run-dirs-selftest.XXXXXX) || exit 2
trap 'rm -rf "$dir"' EXIT
fails=0 checks=0
abs=$root/$dir
# The row's self-test: <share> is this self-test's directory, <me> and
# <other> name the two runs. A wait is bounded only so that a broken run
# fails instead of hanging.
cat > "$dir/row.sh" <<'ROW'
share=$DIRS_SHARE me=$DIRS_ME other=$DIRS_OTHER
wait_for() {
  i=0
  while [ ! -e "$1" ]; do
    i=$((i + 1))
    [ $i -lt 6000 ] || { echo "row $me: $1 did not come in 600 s"; return 1; }
    sleep 0.1
  done
}
echo "$me" > "$TMPDIR/mine"
fifo=$(printf '%s\n' "$CARGO_MAKEFLAGS" | sed -n 's/.*--jobserver-auth=fifo:\([^ ]*\).*/\1/p')
printf '%s\n%s\n' "$TMPDIR" "$fifo" > "$share/where.$me"
touch "$share/in.$me"
wait_for "$share/in.$other" || exit 1
{
  [ "$(cat "$TMPDIR/mine" 2> /dev/null)" = "$me" ] && echo "file kept" || echo "file gone"
  [ -p "$fifo" ] && echo "fifo there" || echo "fifo gone: '$fifo'"
} > "$share/seen.$me.new"
mv "$share/seen.$me.new" "$share/seen.$me"
wait_for "$share/seen.$other" || exit 1
ROW
run() { # <me> <other>
  mkdir -p "$dir/demo.$1"
  DIRS_SHARE=$abs DIRS_ME=$1 DIRS_OTHER=$2 YAKOGL_DEMO_SELFTEST="$dir/row.sh" YAKOGL_CHECK_MEM_PER_COMPILER_MB=1 \
    env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS tools/check.sh --jobs 1 --pool-demo "$dir/demo.$1" 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g' > "$dir/log.$1"
}
run a b &
pa=$!
run b a &
pb=$!
wait "$pa" "$pb"
check() { # <label> <command...>
  checks_ran
  checks=$((checks + 1))
  "${@:2}" || { echo "FAIL $1"; fails=$((fails + 1)); }
}
for r in a b; do
  check "run $r: its self-test row passed" grep -q '^ok    demo    selftest' "$dir/log.$r"
  check "run $r: its file in its TMPDIR was kept while the other run ran" grep -qx 'file kept' "$dir/seen.$r"
  check "run $r: its jobserver FIFO was there" grep -qx 'fifo there' "$dir/seen.$r"
  fifo=$(sed -n 2p "$dir/where.$r")
  check "run $r: its jobserver FIFO is not under the checkout" test -n "$fifo" -a "${fifo#"$root"/}" = "$fifo"
done
check "the two runs had TMPDIRs of their own" test "$(sed -n 1p "$dir/where.a")" != "$(sed -n 1p "$dir/where.b")"
check "the two runs had FIFOs of their own" test "$(sed -n 2p "$dir/where.a")" != "$(sed -n 2p "$dir/where.b")"
for r in a b; do
  check "run $r: its self-test directory is gone after the run" test ! -e "$(sed -n 1p "$dir/where.$r")"
done
if [ "$fails" -ne 0 ]; then
  for r in a b; do echo "--- run $r"; tail -15 "$dir/log.$r"; done
fi
# checks_end names each check line that did not run
checks_end || fails=$((fails + 1))
echo "check_run_dirs_selftest: $checks checks, $fails failed"
[ "$fails" -eq 0 ]
