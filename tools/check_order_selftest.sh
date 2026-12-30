#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/check.sh's order runs (cargo_test, order_runs; issue
# #25448): a target of tests/ that a change edits runs again in shuffled
# orders, in one thread and on threads, and with each test alone.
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
# Then the targets a change edits, from check.sh --changed's plan.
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
trap 'rm -rf "$tmp"' EXIT
trap 'exit 2' INT TERM

probe=$tmp/probe
mkdir -p "$probe/src" "$probe/tests" || exit 2
cat > "$probe/Cargo.toml" << 'EOF'
[package]
name = "order_probe"
version = "0.0.0"
edition = "2021"
publish = false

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

# One row of check.sh through cargo_test, with no test cache of the gate's.
row() {
  env -u YAKOGL_CHECK_RECORD YAKOGL_TEST_OK="$tmp/test-ok" CARGO_TARGET_DIR="$tmp/target" YAKOGL_CHECK_NEXTEST=0 \
    tools/check.sh "$@" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
probe_row() {
  local t=$1
  shift
  row "$@" --manifest-path "$probe/Cargo.toml" --test "$t" -- --test-threads 1
}

# The controls: in the row's own order each file passes.
for t in after_another needs_another independent; do
  out=$(probe_row "$t" --cargo-test)
  has "$t: the row's own order passes" '^check.sh: 1 ok, 0 failed' "$out"
  hasnt "$t: no order run for a row of a target the change does not edit" '^order ' "$out"
done
# A target the change does not edit runs no order run.
out=$(probe_row after_another --order-cargo-test "needs_another")
has "after_another, another target edited: the row passes" '^check.sh: 1 ok, 0 failed' "$out"
hasnt "after_another, another target edited: no order run" '^order ' "$out"

out=$(probe_row independent --order-cargo-test "independent")
has "independent: the row passes in every order" '^check.sh: 1 ok, 0 failed' "$out"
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
has "after_another, budget 128 MB: the row is red" '^check.sh: 0 ok, 1 failed' "$out"
has "after_another, budget 128 MB: a failed shuffled run is still named by its seed" \
  '^order  after_another \(test\): FAILED in one thread, shuffle seed [0-9]+: \(cd ' "$out"

out=$(probe_row after_another --order-cargo-test "after_another")
has "after_another: the row is red" '^check.sh: 0 ok, 1 failed' "$out"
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
has "needs_another: the row is red" '^check.sh: 0 ok, 1 failed' "$out"
has "needs_another: the test that needs another fails alone" \
  '^order  needs_another \(test\): FAILED alone in a process: b_reads_what_a_wrote ' "$out"
hasnt "needs_another: the test that writes passes alone" 'FAILED alone in a process: .*a_writes' "$out"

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
has "merged, module alpha edited: the row passes" '^check.sh: 1 ok, 0 failed' "$out"
has "merged, module alpha edited: the log names the module the alone pass covers" \
  '^order  merged \(test\): each test alone: the tests of the changed module\(s\) alpha: 2 of [0-9]+$' "$out"
[ "$(times alpha::one) $(times alpha::two)" = "14 14" ]
check $? "merged, module alpha edited: its tests ran alone too ($(times alpha::one), $(times alpha::two) runs)"
[ "$(times beta::one) $(times used::two)" = "13 13" ]
check $? "merged, module alpha edited: the others ran in the shuffled runs only ($(times beta::one), $(times used::two) runs)"
# all_alone <what> <why, an ERE>: $out is a passed row whose alone pass ran every test
all_alone() {
  has "$1: the row passes" '^check.sh: 1 ok, 0 failed' "$out"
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
has "merged_needs, module needs edited: the row is red" '^check.sh: 0 ok, 1 failed' "$out"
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
# The plan only (YAKOGL_CHECK_PLAN=1): nothing is built or run.
plan() { YAKOGL_CHECK_PATHS="$1" YAKOGL_CHECK_PLAN=1 tools/check.sh --no-clippy --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g'; }
out=$(plan tests/gc_layout.rs)
has "a change of tests/gc_layout.rs: its target runs in other orders" '^check.sh: order runs .*: (.* )?gc_layout( |$)' "$out"
out=$(plan tests/common/gc_scenes.rs)
has "a change of a harness file: the targets that pull it in run in other orders" \
  '^check.sh: order runs .*: (.* )?gc_scene_kicks_depth_tpu( |$)' "$out"
part=$(git ls-files 'tests/mali_snir/*.rs' | grep -v '/main\.rs$' | head -1)
out=$(plan "$part")
has "a change of a module of a target of several modules ($part): that target runs in other orders" \
  '^check.sh: order runs .*: (.* )?mali_snir( |$)' "$out"
out=$(plan docs/README.md)
hasnt "a change of a document: no order run" '^check.sh: order runs' "$out"

cd "$top" || exit 2
checks_end || fails=$((fails + 1))
echo "check_order_selftest: $fails failed"
[ "$fails" -eq 0 ]
