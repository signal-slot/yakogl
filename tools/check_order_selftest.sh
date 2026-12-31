#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/check.sh's order runs (tools/gate/order.sh; issue
# #25448): a target of tests/ that a change edits runs again in shuffled
# orders, in one thread and on threads, and with each test alone. They are a
# row of their own after the test rows, so a run here is two rows.
#
# A probe crate with four test files, each run as a row that passes in its
# own order (one thread, names sorted):
#   after_another  a test that reads a static before the others change it:
#                  it fails when any of them runs first, so the shuffled
#                  one-thread runs must fail, and the printed command must
#                  fail again (an order is its seed);
#   needs_another  a test that reads what an earlier test wrote: alone in a
#                  process it fails, every time;
#   independent    tests that share a static under a lock and reset it: every
#                  run passes. It also shows the shuffle option works with
#                  this toolchain.
#   holds_memory   a test that holds ORDER_PROBE_MB of memory a while and
#                  writes when it started and ended to ORDER_PROBE_SPANS. The
#                  order runs book their memory from check.sh's budget
#                  (YAKOGL_CHECK_MEM_BUDGET_MB): with a budget that holds one
#                  run they run one at a time, and every one still runs and
#                  is reported; with a budget that holds them all they
#                  overlap (the control). after_another under the small
#                  budget: a failed order is still named with its seed.
# Then targets of several modules (tests/merged/, tests/merged_needs/): each
# test alone covers the tests of the changed module only when no other module
# uses it; an edited helper, main.rs, or a module another one uses runs every
# test alone. Each test writes its name to ORDER_PROBE_RAN, so the checks
# count what ran, not what the log says.
# Then which binary the runs take (two_sets, in two feature sets): one of the
# two in a --changed run, whatever the rows' order, the other in the nightly;
# not one that passed on main; the pass of tests alone under libtest, not
# after nextest.
# Then the targets a change edits, from check.sh --changed's plan, and those
# edited since the last nightly, with a base that is known and one that is not.
#
# gate-row: row: tools   check.sh order runs: shuffled, on threads, each test alone
# gate-row: run: tools/check_order_selftest.sh
# gate-row: scope: local
set -u
cd "$(dirname "$0")/.." || exit 2
top=$PWD
# shellcheck source=tools/selftest_checks.sh
. tools/selftest_checks.sh
checks_sites check has hasnt
fails=0
# check <status> <what>: the status of the command written just before it;
# anything but 0 fails.
check() {
  local status=$1
  shift
  checks_ran
  if [ "$status" -eq 0 ]; then echo "ok: $*"; else echo "FAIL: $*"; fails=$((fails + 1)); fi
}
# has <what> <ERE> <text> / hasnt <what> <ERE> <text>: a line of the text matches (not)
has() {
  checks_ran
  local rc
  grep -qE -- "$2" <<<"$3"
  rc=$?
  (exit "$rc")
  check $? "$1"
  # The whole text: the line a check looks for can be anywhere in it (the
  # alone run's order line comes first), and the probe's logs go with $tmp.
  [ "$rc" -eq 0 ] || printf '%s\n' "$3" | sed 's/^/    /'
}
hasnt() {
  checks_ran
  ! grep -qE -- "$2" <<<"$3"
  check $? "$1"
}
mkdir -p build/check || exit 2
tmp=$(mktemp -d build/check/order-selftest.XXXXXX) || exit 2
tmp=$(cd "$tmp" && pwd -P)
trap 'wait; rm -rf "$tmp"' EXIT
trap 'exit 2' INT TERM

probe=$tmp/probe
mkdir -p "$probe/src" "$probe/tests" || exit 2
cat > "$probe/Cargo.toml" << 'EOF'
[package]
name = "order_probe"
version = "0.0.0"
edition = "2021"
publish = false

[features]
a = []
b = []

# its own workspace: not part of the YakoGL crate
[workspace]
EOF
: > "$probe/src/lib.rs"
{
  echo 'use std::sync::atomic::{AtomicU32, Ordering};'
  echo 'static COUNT: AtomicU32 = AtomicU32::new(0);'
  echo '#[test]'
  echo 'fn a_starts_from_zero() {'
  echo '    assert_eq!(COUNT.load(Ordering::SeqCst), 0);'
  echo '}'
  for k in $(seq 1 15); do
    printf '#[test]\nfn b%02d_counts() {\n    COUNT.fetch_add(1, Ordering::SeqCst);\n}\n' "$k"
  done
} > "$probe/tests/after_another.rs"
cat > "$probe/tests/needs_another.rs" << 'EOF'
use std::sync::atomic::{AtomicBool, Ordering};
static WRITTEN: AtomicBool = AtomicBool::new(false);
#[test]
fn a_writes() {
    WRITTEN.store(true, Ordering::SeqCst);
}
#[test]
fn b_reads_what_a_wrote() {
    assert!(WRITTEN.load(Ordering::SeqCst));
}
EOF
{
  echo 'use std::sync::Mutex;'
  echo 'static SHARED: Mutex<u32> = Mutex::new(0);'
  for k in $(seq 1 16); do
    printf '#[test]\nfn t%02d() {\n    let mut g = SHARED.lock().unwrap();\n    *g = 0;\n    *g += %d;\n    assert_eq!(*g, %d);\n}\n' "$k" "$k" "$k"
  done
} > "$probe/tests/independent.rs"

# two tests, and one more in the feature set a
cat > "$probe/tests/two_sets.rs" << 'EOF'
#[test]
fn one() {
    assert!(cfg!(any(feature = "a", feature = "b")));
}
#[test]
fn two() {}
#[cfg(feature = "a")]
#[test]
fn three() {}
EOF

cat > "$probe/tests/holds_memory.rs" << 'EOF'
use std::io::Write;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
fn now() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
}
// ORDER_PROBE_MEET (the control only): a directory where each run marks
// itself live while it holds its memory, and waits until another run is
// live too, at most MEET_WAIT. Two runs that the pool started together
// then overlap for certain, however late a loaded runner starts the second
// process; runs that the pool starts one after another never meet, so their
// spans stay apart and the control still fails (issue #29272). A run that
// is alone by design (the row's own run, the first run on threads) waits
// the whole MEET_WAIT and goes on.
const MEET_WAIT: Duration = Duration::from_secs(10);
fn meet(dir: &str) -> std::path::PathBuf {
    let me = std::path::Path::new(dir).join(format!("{}-{}", std::process::id(), now()));
    std::fs::write(&me, b"").unwrap();
    let start = std::time::Instant::now();
    while start.elapsed() < MEET_WAIT {
        let live = std::fs::read_dir(dir).unwrap().filter(|e| e.is_ok()).count();
        if live >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    me
}
#[test]
fn holds_memory() {
    let mb: usize = std::env::var("ORDER_PROBE_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let t0 = now();
    let held = std::hint::black_box(vec![1u8; mb << 20]);
    let live = std::env::var("ORDER_PROBE_MEET").ok().map(|d| meet(&d));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(held[held.len() - 1], 1);
    let t1 = now();
    if let Ok(p) = std::env::var("ORDER_PROBE_SPANS") {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap();
        // One write() for the line: writeln! on a File writes each piece
        // alone, and the pieces of overlapping runs mixed (issue #29097).
        f.write_all(format!("{t0} {t1}\n").as_bytes()).unwrap();
    }
    if let Some(me) = live {
        std::fs::remove_file(me).unwrap();
    }
}
EOF

# The targets of several modules. ran!() notes the test in ORDER_PROBE_RAN.
mkdir -p "$probe/tests/merged/deep" "$probe/tests/merged_needs" || exit 2
cat > "$tmp/ran.rs" << 'EOF'
fn ran(name: &str) {
    use std::io::Write;
    if let Ok(p) = std::env::var("ORDER_PROBE_RAN") {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap();
        f.write_all(format!("{name}\n").as_bytes()).unwrap();
    }
}
EOF
# module <file> <module> [<first lines>]: a module of two tests
module() {
  { printf '%s' "${3-}"; cat "$tmp/ran.rs"
    printf '#[test]\nfn one() {\n    ran("%s::one");\n}\n#[test]\nfn two() {\n    ran("%s::two");\n}\n' "$2" "$2"; } > "$probe/tests/$1"
}
cat > "$probe/tests/merged/main.rs" << 'EOF'
//! alpha::one and helper.rs are named here in a comment only.
mod alpha;
mod beta;
mod deep;
#[allow(dead_code)]
mod attribute;
mod foreign_impl;
mod helper;
mod own_impl;
mod used;
mod user;
EOF
module merged/alpha.rs alpha
module merged/beta.rs beta $'use super::helper;\n#[test]\nfn helped() {\n    assert_eq!(helper::seven(), 7);\n}\n'
module merged/deep/mod.rs deep $'mod part;\n#[test]\nfn parts() {\n    part::nothing();\n}\n'
echo 'pub fn nothing() {}' > "$probe/tests/merged/deep/part.rs"
module merged/attribute.rs attribute
module merged/foreign_impl.rs foreign_impl $'impl crate::helper::Shared {\n    pub fn eight(&self) -> u32 {\n        8\n    }\n}\n'
printf 'pub struct Shared;\npub fn seven() -> u32 {\n    7\n}\n' > "$probe/tests/merged/helper.rs"
module merged/own_impl.rs own_impl $'struct Own;\nimpl Default for Own {\n    fn default() -> Self {\n        Own\n    }\n}\n#[test]\nfn makes() {\n    let _own = Own::default();\n}\n'
module merged/used.rs used $'pub fn nine() -> u32 {\n    9\n}\n'
module merged/user.rs user $'use super::{\n    helper::{self, Shared},\n    used,\n};\n#[test]\nfn uses() {\n    assert_eq!(used::nine() + helper::seven() + Shared.eight(), 24);\n}\n'
printf 'mod needs;\nmod quiet;\n' > "$probe/tests/merged_needs/main.rs"
module merged_needs/quiet.rs quiet
cp "$probe/tests/needs_another.rs" "$probe/tests/merged_needs/needs.rs" || exit 2

# Rows of check.sh through cargo_test, with no test cache of the gate's.
# ROW_RECORD: the commit a run on main records its passes for; ROW_NEXTEST=1:
# with nextest when the host has it.
row() {
  local -a rec=(-u YAKOGL_CHECK_RECORD)
  [ -z "${ROW_RECORD-}" ] || rec=("YAKOGL_CHECK_RECORD=$ROW_RECORD")
  env "${rec[@]}" YAKOGL_TEST_OK="$tmp/test-ok" CARGO_TARGET_DIR="$tmp/target" YAKOGL_CHECK_NEXTEST="${ROW_NEXTEST-0}" \
    tools/check.sh "$@" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
probe_row() {
  local t=$1
  shift
  row "$@" --manifest-path "$probe/Cargo.toml" --test "$t" -- --test-threads 1
}

# The plans the last checks read (YAKOGL_CHECK_PLAN: nothing is built or run),
# each half a minute of one core: made now, beside the rows below.
plan() {
  local name=$1
  shift
  env "$@" tools/check.sh --no-clippy "${plan_args[@]}" 2>&1 | sed 's/\x1b\[[0-9;]*m//g' > "$tmp/plan.$name" &
  plans+=($!)
}
planned() { cat "$tmp/plan.$1"; }
plans=()
part=$(git ls-files 'tests/mali_snir/*.rs' | grep -v '/main\.rs$' | head -1)
plan_args=(--changed HEAD)
plan layout YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS=tests/gc_layout.rs
plan scenes YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS=tests/common/gc_scenes.rs
plan part YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="$part"
plan doc YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS=docs/README.md
# <commit> <file>: the last edit of a root file of tests/ on main that is still there
read -r last file < <(git log -40 --no-merges --diff-filter=M --format='@%H' --name-only -- 'tests/*.rs' |
  awk '/^@/ { c = substr($0, 2); next } /^tests\/[^\/]+\.rs$/ { print c, $0 }' |
  while read -r c f; do [ -f "$f" ] && git rev-parse -q --verify "$c^" > /dev/null && echo "$c $f"; done | head -1)
plan_args=()
plan nightly YAKOGL_CHECK_PLAN=command YAKOGL_CHECK_ORDER_BASE="${last:-HEAD}^"

# The controls: in the row's own order each file passes.
for t in after_another needs_another independent; do
  out=$(probe_row "$t" --cargo-test)
  has "$t: the row's own order passes" '^check.sh: 1 ok, 0 failed' "$out"
  hasnt "$t: no order run for a row of a target the change does not edit" '^order ' "$out"
done
# A target the change does not edit runs no order run.
out=$(probe_row after_another --order-cargo-test "needs_another")
has "after_another, another target edited: the rows pass" '^check.sh: 2 ok, 0 failed' "$out"
hasnt "after_another, another target edited: no order run" '^order .*(runs passed|FAILED)' "$out"
has "after_another, another target edited: the log says no row ran that target" \
  '^order  no order run, no row of this run ran a test of them that passed: needs_another$' "$out"

out=$(probe_row independent --order-cargo-test "independent")
has "independent: the row passes in every order" '^check.sh: 2 ok, 0 failed' "$out"
has "independent: every order run passed" '^order  independent \(test\): 13 runs passed' "$out"
has "independent: the time of the order runs is printed" '^order  1 binaries in other orders: [0-9.]+s$' "$out"

# The most spans of a file of `<start> <end>` lines that overlap at once.
overlap() {
  awk '{ print $1, 1; print $2, -1 }' "$1" | sort -k1,1n -k2,2n |
    awk '{ n += $2; if (n > m) m = n } END { print m + 0 }'
}
# The order runs book their memory: a budget of one unit (128 MB,
# tools/check_rustc_slot.py UNIT_MB) holds one run of a 64 MB test, so they
# run one at a time; a budget of 4096 MB holds them all.
# Only the control meets (ORDER_PROBE_MEET, in the test above): under the
# small budget a run that waited for a second one would only make the row
# slower, and the check there is that no two runs overlap.
for budget in 128 4096; do
  : > "$tmp/spans.$budget"
  meet=
  if [ "$budget" = 4096 ]; then
    meet="$tmp/meet"
    mkdir -p "$meet" || exit 2
  fi
  out=$(if [ -n "$meet" ]; then export ORDER_PROBE_MEET="$meet"; fi
    YAKOGL_CHECK_MEM_BUDGET_MB=$budget ORDER_PROBE_MB=64 ORDER_PROBE_SPANS="$tmp/spans.$budget" \
      probe_row holds_memory --order-cargo-test "holds_memory")
  has "holds_memory, budget $budget MB: every order run passed" '^order  holds_memory \(test\): [0-9]+ runs passed' "$out"
  has "holds_memory, budget $budget MB: the runs booked from the budget" \
    "^order  holds_memory \\(test\\): the first run on threads peaked at [0-9]+ MB alone; every other run booked [0-9]+ MB of the $budget MB budget" "$out"
  runs=$(printf '%s\n' "$out" | sed -nE 's/^order  holds_memory \(test\): ([0-9]+) runs passed.*/\1/p')
  spans=$(grep -c . "$tmp/spans.$budget")
  # the row's own run, then each order run once
  ((${runs:-0} > 0 && spans == ${runs:-0} + 1))
  check $? "holds_memory, budget $budget MB: every run ran ($spans spans for ${runs:-no} order runs)"
  most=$(overlap "$tmp/spans.$budget")
  if [ "$budget" = 128 ]; then
    ((most == 1))
    check $? "holds_memory, budget 128 MB: one run at a time ($most at most)"
  else
    ((most >= 2))
    check $? "holds_memory, budget 4096 MB (control): runs overlap ($most at most)"
  fi
done
out=$(YAKOGL_CHECK_MEM_BUDGET_MB=128 probe_row after_another --order-cargo-test "after_another")
has "after_another, budget 128 MB: the order row is red" '^check.sh: 1 ok, 1 failed' "$out"
has "after_another, budget 128 MB: a failed shuffled run is still named by its seed" \
  '^order  after_another \(test\): FAILED in one thread, shuffle seed [0-9]+: \(cd ' "$out"

out=$(probe_row after_another --order-cargo-test "after_another")
has "after_another: the order row is red" '^check.sh: 1 ok, 1 failed' "$out"
has "after_another: a shuffled one-thread run failed, named by its seed" \
  '^order  after_another \(test\): FAILED in one thread, shuffle seed [0-9]+' "$out"
has "after_another: the failed test is named" 'test a_starts_from_zero \.\.\. FAILED' "$out"
has "after_another: the row says it passed in its own order" 'after_another \(test\): passed in the row.s order, failed in another' "$out"
hasnt "after_another: alone in a process every test passes" 'FAILED alone in a process' "$out"
# The printed command is the reproduction: the same order fails again.
repro=$(printf '%s\n' "$out" | sed -nE 's/^order  after_another \(test\): FAILED in one thread, shuffle seed [0-9]+: \((.*)\), log .*/\1/p' | head -1)
[ -n "$repro" ] && (eval "$repro") > "$tmp/repro.log" 2>&1
repro_rc=$?
((repro_rc != 0))
check $? "after_another: the printed one-thread command fails again"
has "after_another: the same test fails in the reproduction" 'test a_starts_from_zero \.\.\. FAILED' "$(cat "$tmp/repro.log")"

out=$(probe_row needs_another --order-cargo-test "needs_another")
has "needs_another: the order row is red" '^check.sh: 1 ok, 1 failed' "$out"
has "needs_another: the test that needs another fails alone" \
  '^order  needs_another \(test\): FAILED alone in a process: b_reads_what_a_wrote ' "$out"
hasnt "needs_another: the test that writes passes alone" 'FAILED alone in a process: .*a_writes' "$out"

# An order that failed is no pass on main: the entry the test row wrote goes.
out=$(ROW_RECORD=selftest probe_row after_another --order-cargo-test "after_another")
has "after_another on main: the order row is red" '^check.sh: 1 ok, 1 failed' "$out"
out=$(probe_row after_another --cargo-test)
hasnt "after_another on main: its pass is not recorded" '^skip   after_another' "$out"

# two_sets in the rows of two feature sets.
# (two rows at once in the second turn: the order row still comes after both)
# sets_row <first set> <second set> [<harness arguments>...]: the two rows, then the order row
sets_row() {
  local x=$1 y=$2 m="$probe/Cargo.toml"
  shift 2
  row --order-cargo-test two_sets --manifest-path "$m" --test two_sets --features "$x" "$@" \
    --and --manifest-path "$m" --test two_sets --features "$y" "$@"
}
lone=(-- --test-threads 1)
in_a='test    [^|]*--features a [^|]*'
in_b='test    [^|]*--features b [^|]*'
jobs=1
for sets in "a b" "b a"; do
  # shellcheck disable=SC2086  # the two sets are words
  out=$(YAKOGL_CHECK_JOBS=$jobs sets_row $sets "${lone[@]}")
  jobs=2
  has "two_sets, rows $sets: the three rows pass" '^check.sh: 3 ok, 0 failed' "$out"
  has "two_sets, rows $sets: ordered in the set with the most tests, the other left to the nightly" \
    "^order  two_sets: in other orders: $in_a\\(3 tests\\) \\| left to the nightly: $in_b\\(2 tests\\)\$" "$out"
  [ "$(grep -cE '^order  two_sets \(test\): 13 runs passed' <<<"$out")" = 1 ]
  check $? "two_sets, rows $sets: one binary is ordered"
done
has "two_sets under libtest: each test runs alone" '^order  two_sets \(test\): each test alone: every test .*: 3 of 3$' "$out"
# The nightly: the other one.
night=$(git rev-parse HEAD)
out=$(YAKOGL_CHECK_ORDER_BASE=$night sets_row a b "${lone[@]}")
has "two_sets, the nightly: the rows pass" '^check.sh: 3 ok, 0 failed' "$out"
has "two_sets, the nightly: ordered in the other set" \
  "^order  two_sets: in other orders: $in_b\\(2 tests\\) \\| left to the push run that covers the edit: $in_a\\(3 tests\\)\$" "$out"
[ "$(grep -cE '^order  two_sets \(test\): 13 runs passed' <<<"$out")" = 1 ]
check $? "two_sets, the nightly: one binary is ordered"
# A binary that passed on main is not picked: the next one is.
out=$(ROW_RECORD=selftest row --cargo-test --manifest-path "$probe/Cargo.toml" --test two_sets --features a "${lone[@]}")
has "two_sets, set a recorded on main" '^check.sh: 1 ok, 0 failed' "$out"
out=$(sets_row a b "${lone[@]}")
has "two_sets, set a passed on main: not run" '^skip   two_sets \(test\) \(passed on main selftest\)' "$out"
has "two_sets, set a passed on main: ordered in the other set" "^order  two_sets: in other orders: $in_b\\(2 tests\\)\$" "$out"
# After nextest no pass of tests alone; order_runs itself, on a host without it too.
two=$(find "$tmp/target" -maxdepth 5 -type f -name 'two_sets-*' -perm -u+x | head -1)
[ -n "$two" ]
check $? "two_sets: its binary is found"
# (a bash of its own: `wait` in a $(...) of this one would meet the plans)
# shellcheck disable=SC2016  # expanded by that bash
out=$(bash -c '. tools/gate/order.sh; TEST_RUN=$1; order_runs "$2" "$3" "$4" nextest; echo "status $?"' \
  _ "${tmp#"$PWD"/}/direct" "$two" "$probe" "$tmp/direct/logs" 2>&1)
has "order_runs after nextest: the 12 shuffled runs, none alone" '^order: 12 runs passed .*the tests alone by nextest' "$out"
has "order_runs after nextest: it says why no test ran alone" '^order: each test alone: not run again, ' "$out"
hasnt "order_runs after nextest: no pass of tests alone" '^order: each test alone: (every test|the tests)' "$out"
has "order_runs after nextest: it passed" '^status 0$' "$out"
if cargo nextest --version > /dev/null 2>&1; then
  out=$(ROW_NEXTEST=1 row --order-cargo-test needs_another --manifest-path "$probe/Cargo.toml" --test independent --test two_sets --features b \
    --and --manifest-path "$probe/Cargo.toml" --test two_sets --features b)
  hasnt "a nextest row of other targets: nothing is ordered" '^order .*runs passed' "$out"
  out=$(ROW_NEXTEST=1 sets_row b a)
  has "two_sets after a nextest row: the 12 shuffled runs only" '^order  two_sets \(test\): 12 runs passed .*the tests alone by nextest' "$out"
fi

# Targets of several modules. rel <file of tests/>...: their paths in this tree
rel() { local f; for f in "$@"; do printf '%s/tests/%s ' "${probe#"$(pwd -P)"/}" "$f"; done; }
# merged_row <target> <changed file>...: the order runs of the target for a
# change of those files; every run's tests to $tmp/ran
merged_row() {
  local t=$1
  shift
  : > "$tmp/ran"
  YAKOGL_CHECK_PATHS=$(rel "$@") ORDER_PROBE_RAN="$tmp/ran" probe_row "$t" --order-cargo-test "$t"
}
# times <test>: how often it ran: once in the row's own run, 12 times
# shuffled, and once more when it ran alone
times() { grep -cxF -- "$1" "$tmp/ran"; }

out=$(merged_row merged merged/alpha.rs)
has "merged, module alpha edited: the row passes" '^check.sh: 2 ok, 0 failed' "$out"
has "merged, module alpha edited: the log names the module the alone pass covers" \
  '^order  merged \(test\): each test alone: the tests of the changed module\(s\) alpha: 2 of [0-9]+$' "$out"
[ "$(times alpha::one) $(times alpha::two)" = "14 14" ]
check $? "merged, module alpha edited: its tests ran alone too ($(times alpha::one), $(times alpha::two) runs)"
[ "$(times beta::one) $(times used::two)" = "13 13" ]
check $? "merged, module alpha edited: the others ran in the shuffled runs only ($(times beta::one), $(times used::two) runs)"
# all_alone <what> <why, an ERE>: $out is a passed row whose alone pass ran every test
all_alone() {
  has "$1: the row passes" '^check.sh: 2 ok, 0 failed' "$out"
  has "$1: every test alone, and why" "^order  merged \\(test\\): each test alone: every test \\($2\\): ([0-9]+) of \\1\$" "$out"
  [ "$(times alpha::one) $(times beta::one) $(times used::two)" = "14 14 14" ]
  check $? "$1: every module's tests ran alone ($(times alpha::one), $(times beta::one), $(times used::two) runs)"
}
out=$(merged_row merged merged/helper.rs)
all_alone "merged, a shared helper edited" 'tests/merged/[a-z_]+\.rs may use the changed module helper'
out=$(merged_row merged merged/main.rs)
all_alone "merged, main.rs edited" '[^ ]*/tests/merged/main\.rs changed'
out=$(merged_row merged merged/alpha.rs merged/used.rs)
all_alone "merged, a module another one uses edited" 'tests/merged/user\.rs may use the changed module used'
out=$(merged_row merged_needs merged_needs/needs.rs)
has "merged_needs, module needs edited: the order row is red" '^check.sh: 1 ok, 1 failed' "$out"
has "merged_needs, module needs edited: only its tests run alone" \
  '^order  merged_needs \(test\): each test alone: the tests of the changed module\(s\) needs: 2 of 4$' "$out"
has "merged_needs, module needs edited: its test that passes only after another fails alone" \
  '^order  merged_needs \(test\): FAILED alone in a process: needs::b_reads_what_a_wrote ' "$out"

# The decision alone (order_alone_modules), on the binary the rows built.
merged_exe=$(find "$tmp/target/debug/deps" -maxdepth 1 -type f -name 'merged-*' -perm -u+x | head -1)
[ -n "$merged_exe" ]
check $? "merged: its binary is found"
# decide <changed path>...: what it prints and its status
decide() {
  (
    # shellcheck source=tools/gate/order.sh
    . tools/gate/order.sh
    unset changed_paths
    YAKOGL_CHECK_PATHS="$*" order_alone_modules "$merged_exe" "$probe"
    echo "status $?"
  ) | tr '\n' ' '
}
has "decision: two modules" '^alpha beta status 0 $' "$(decide $(rel merged/beta.rs merged/alpha.rs) | sed 's/^beta alpha/alpha beta/')"
has "decision: a file of a directory module" '^deep status 0 $' "$(decide $(rel merged/deep/part.rs))"
has "decision: a module with an impl for its own type" '^own_impl status 0 $' "$(decide $(rel merged/own_impl.rs))"
has "decision: an impl for another module's type is every test" 'impl for a type .* status 1 $' "$(decide $(rel merged/foreign_impl.rs))"
has "decision: a module declared with an attribute is every test" 'does not declare .* status 1 $' "$(decide $(rel merged/attribute.rs))"
has "decision: a change outside tests/ is every test" 'src/lib\.rs changed status 1 $' "$(decide $(rel merged/alpha.rs ../src/lib.rs))"
has "decision: a file the compiler did not read is every test" 'gone\.rs changed status 1 $' "$(decide $(rel merged/alpha.rs merged/gone.rs))"
has "decision: no changed path known is every test" 'not known status 1 $' "$(decide)"

# The targets of a change: the files of tests/ it edits and the targets that
# pull them in (tools/check_tests_reach.py); none for a change outside tests/.
wait "${plans[@]}"
out=$(planned layout)
has "a change of tests/gc_layout.rs: its target runs in other orders" '^check.sh: order runs .*: (.* )?gc_layout( |$)' "$out"
out=$(planned scenes)
has "a change of a harness file: the targets that pull it in run in other orders" \
  '^check.sh: order runs .*: (.* )?gc_scene_kicks( |$)' "$out"
out=$(planned part)
has "a change of a module of a target of several modules ($part): that target runs in other orders" \
  '^check.sh: order runs .*: (.* )?mali_snir( |$)' "$out"
out=$(planned doc)
hasnt "a change of a document: no order run" '^check.sh: order runs' "$out"

# The run of every row on main: the targets edited since the last finished one.
[ -n "${last-}" ]
check $? "an edit of a root file of tests/ is in the history"
target=${file#tests/}
out=$(planned nightly)
has "the nightly: $file, edited since the last finished one, is a target" \
  "^check.sh: order runs .* edited since [0-9a-f]{10}: (.* )?${target%.rs}( |\$)" "$out"
has "the nightly plans the order row, for the binaries the push runs left" \
  '^plan  test    order runs: .*order_row others$' "$out"
hasnt "the nightly, base known: no line about a missing one" 'is not known' "$out"
# No base, and one that is not here: the last days' edits, and the log says so.
for missing in "" 1111111111111111111111111111111111111111; do
  out=$(YAKOGL_CHECK_ORDER_BASE=$missing YAKOGL_CHECK_PATHS=tests/gc_layout.rs sets_row a b "${lone[@]}")
  has "the nightly, base '$missing': the log says that it is not known and what is taken" \
    "^check.sh: order runs: the last finished run of every row on main is not known \\('$missing'\\): the targets edited in the last [0-9]+ days \\(since [0-9a-f]{10}\\) are taken" "$out"
  has "the nightly, base '$missing': the edited targets are named" \
    '^check.sh: order runs .* edited since [0-9a-f]{10}: (.* )?gc_layout( |$)' "$out"
done

cd "$top" || exit 2
checks_end || fails=$((fails + 1))
echo "check_order_selftest: $fails failed"
[ "$fails" -eq 0 ]
