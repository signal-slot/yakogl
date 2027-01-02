#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# cargo_test's cache: a recorded binary is skipped, a new key runs it again,
# a failing binary is named and never recorded. It writes its probe files
# into a tree of its own (below), so it runs beside other rows.
# gate-row: row: tools   check.sh test cache: record, skip, run again on a new key
# gate-row: run: tools/check_testcache_selftest.sh
#
# Pins tools/check.sh's test cache (cargo_test). A binary that passed in a
# run with YAKOGL_CHECK_RECORD is skipped by the next run with the same key;
# a new environment key or a changed run-time input runs it again; a
# failing binary turns the row red, is named, and is never recorded. A
# wrong skip hides a failure, so the cache is pinned here and run in the
# gate.
#
# And the input keys of the other rows (rowkey): a keyed row records, is
# not run again with the same key, runs again when an input changes, and a
# red keyed row is never recorded. The gate's own rows are then held to the
# positive alone: a change to an input they name moves their key. What leaves
# a key where it is depends on what a row declares, so it is checked on rows
# this self-test declares in its tree, one for each key function, and on
# fixture rows: there a change to an input a key function names moves the
# key, and any other change (a document, or the inputs of the other
# fixtures) leaves it.
#
# All of it runs in $work/tree, a git worktree of HEAD with the checkout's
# uncommitted changes on top, so the keys hold what the checkout's hold (blob
# ids and paths from the top of the tree) and nothing in the checkout
# changes. The cache and the cargo target directory are $work's too: cargo
# names a workspace's units by their path in the workspace, so in a shared
# target directory this tree's builds would replace the checkout's.
set -u
cd -P "$(dirname "$0")/.." || exit 2
checkout=$PWD
fails=0
checks=0
mkdir -p build/check || exit 2
# drop_work <dir>: a run's directory, and its tree with git's note of it
# (--force twice: a tree whose making was cut is locked).
drop_work() {
  git worktree remove --force --force "$1/tree" 2>/dev/null
  rm -rf "$1"
}
# What a killed run left goes first (the pid in the name has ended).
for d in build/check/testcache-selftest.*; do
  p=${d#build/check/testcache-selftest.}
  p=${p%%.*}
  [ -d "$d" ] && [[ $p =~ ^[0-9]+$ ]] && ! kill -0 "$p" 2>/dev/null && drop_work "$d"
done
work=$(mktemp -d "$checkout/build/check/testcache-selftest.$$.XXXXXX") || exit 2
cleanup() {
  cd "$checkout" && drop_work "$work"
}
trap cleanup EXIT
trap 'exit 2' INT TERM
tree=$work/tree
cache=$work/cache
export CARGO_TARGET_DIR=$work/target
mkdir "$cache" || exit 2
# own_tree: makes $tree. A path that differs from HEAD, or is untracked and
# not ignored, is copied as it is in the checkout; a deleted one goes.
own_tree() {
  local p
  git -c checkout.workers=4 worktree add --detach --quiet "$tree" HEAD &&
    git --no-optional-locks diff --name-only --no-renames -z HEAD > "$work/changed" &&
    git ls-files -o --exclude-standard -z >> "$work/changed" || return 1
  while IFS= read -r -d '' p; do
    rm -rf "${tree:?}/$p" || return 1
    [ -f "$p" ] || [ -L "$p" ] || continue
    mkdir -p "$(dirname "$tree/$p")" && cp -a "$p" "$tree/$p" || return 1
  done < "$work/changed"
}
own_tree || { echo "check_testcache_selftest: cannot make its tree $tree"; exit 2; }
cd "$tree" || exit 2
expect() {
  local label=$1 pattern=$2 out=$3
  checks=$((checks + 1))
  grep -qE "$pattern" <<<"$out" || {
    echo "FAIL $label: no line matches '$pattern'"
    printf '%s\n' "$out" | sed 's/^/    /' | tail -15
    fails=$((fails + 1))
  }
}
same() {
  local label=$1 a=$2 b=$3 want=$4
  checks=$((checks + 1))
  if { [ "$want" = same ] && [ "$a" != "$b" ]; } || { [ "$want" = differ ] && [ "$a" = "$b" ]; }; then
    echo "FAIL $label: expected the keys to $want ($a / $b)"
    fails=$((fails + 1))
  fi
}
# The binaries-concurrently arm first (YAKOGL_CHECK_NEXTEST=0); the nextest
# arm below when the host has cargo-nextest.
row() {
  env -u YAKOGL_CHECK_RECORD -u YAKOGL_TEST_ENV_EXTRA YAKOGL_TEST_OK="$cache" YAKOGL_CHECK_NEXTEST=0 "$@" 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g'
}
nextest_row() {
  env -u YAKOGL_CHECK_RECORD -u YAKOGL_TEST_ENV_EXTRA -u YAKOGL_CHECK_NEXTEST YAKOGL_TEST_OK="$cache" "$@" 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g'
}
key() { row tools/check.sh --test-keys | sed -n "s/^$1 //p"; }
# The package whose test row is run: one test binary and no dependency, so
# the empty target directory costs a build of about two seconds.
pkg=yakogl-triangle-check
bin=triangle_check

# The row records, then skips every binary it recorded.
out=$(row YAKOGL_CHECK_RECORD=deadbeef tools/check.sh --cargo-test -p "$pkg")
expect "record: the row is green" '^check.sh: 1 ok, 0 failed' "$out"
n=$(printf '%s\n' "$out" | sed -nE 's/.*test binaries: ([0-9]+) run, 0 skipped.*/\1/p')
checks=$((checks + 1))
entries=$(find "$cache" -maxdepth 1 -type f ! -name '*.log' | wc -l)
if [ -z "$n" ] || [ "$n" -lt 1 ] || [ "$entries" -ne "$n" ]; then
  echo "FAIL record: ${n:-no} binaries run, $entries entries written"
  fails=$((fails + 1))
fi
for e in $(find "$cache" -maxdepth 1 -type f ! -name '*.log'); do
  checks=$((checks + 1))
  [ "$(cat "$e")" = deadbeef ] && [ -s "$e.log" ] ||
    { echo "FAIL record: $e does not hold the commit deadbeef, or has no log"; fails=$((fails + 1)); }
done
out=$(row tools/check.sh --cargo-test -p "$pkg")
expect "cached: the row is green" '^check.sh: 1 ok, 0 failed' "$out"
expect "cached: nothing ran" "test binaries: 0 run, ${n:-x} skipped" "$out"
checks=$((checks + 1))
k=$(printf '%s\n' "$out" | grep -cE "^skip   $bin \(.*\) \(passed on main deadbeef\)\$")
[ "$k" = "${n:-x}" ] || { echo "FAIL cached: $k 'passed on main deadbeef' lines for ${n:-?} binaries"; fails=$((fails + 1)); }
# A run without YAKOGL_CHECK_RECORD writes nothing.
before=$(find "$cache" -type f | wc -l)
out=$(row YAKOGL_TEST_ENV_EXTRA=x tools/check.sh --cargo-test -p "$pkg")
expect "a new environment key: every binary runs" "test binaries: ${n:-x} run, 0 skipped" "$out"
checks=$((checks + 1))
[ "$(find "$cache" -type f | wc -l)" -eq "$before" ] || { echo "FAIL a run without YAKOGL_CHECK_RECORD wrote an entry"; fails=$((fails + 1)); }
# A failing binary: red, named, its log kept, not recorded.
out=$(row YAKOGL_CHECK_RECORD=deadbeef YAKOGL_TEST_ENV_EXTRA=y tools/check.sh --cargo-test -p "$pkg" -- --no-such-harness-flag)
expect "failure: the row is red" '^check.sh: 0 ok, 1 failed' "$out"
expect "failure: the binary is named" "^  FAILED binary $bin \(.*\): exit [0-9]+, log build/check/tests-[0-9]+/logs/1/1\.log\$" "$out"
checks=$((checks + 1))
[ "$(find "$cache" -type f | wc -l)" -eq "$before" ] || { echo "FAIL a failing binary was recorded"; fails=$((fails + 1)); }

# nextest_verdict: the verdict per binary from a nextest.log fragment. The
# shapes are nextest's own (LEAK captured from `cargo nextest run` 0.9.148 on
# a test that left a child holding its output: "2 passed (1 leaky)").
nlog=$cache/nextest.log
cat > "$nlog" <<'EOF2'
   Compiling yakogl v0.1.0 (/work/yakogl)
   Compiling yakogl-tools v0.1.0 (/work/tools)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 1.00s
────────────
 Nextest run ID 00000000-0000-0000-0000-000000000000 with nextest profile: default
        PASS [   0.012s] (   1/8) yakogl gl::ok
        LEAK [   0.214s] (   2/8) yakogl gl::leaky
        SLOW [> 60.000s] (   3/8) yakogl gl::slow
        PASS [  61.000s] (   3/8) yakogl gl::slow
        SKIP [   0.000s] (   4/8) yakogl gl::skipped
        PASS [   0.010s] (   5/8) yakogl-tools t::ok
        FAIL [   0.010s] (   6/8) yakogl-tools t::bad
        PASS [   0.010s] (   7/8) yakogl_extra x::ok
────────────
     Summary [   1.000s] 8 tests run: 6 passed (1 leaky), 1 failed, 0 skipped
EOF2
# check.sh prints its banner first; the verdict's lines are the ones read.
verdict() {
  out=$(tools/check.sh --nextest-verdict "$nlog" "$1" "${2:-1}" 2>&1)
  vrc=$?
  out=$(printf '%s\n' "$out" | grep -E '^ *[A-Z]+ +\[|^no (result line|tests selected)')
}
verdict yakogl
checks=$((checks + 1)); [ "$vrc" = 0 ] || { echo "FAIL verdict: PASS/LEAK/SLOW/SKIP binary is rc $vrc, expected 0"; fails=$((fails + 1)); }
expect "verdict: the binary's own lines, LEAK included" '^ *LEAK .* yakogl gl::leaky$' "$out"
checks=$((checks + 1)); [ "$(printf '%s\n' "$out" | wc -l)" = 5 ] || { echo "FAIL verdict: yakogl has 5 result lines, got: $out"; fails=$((fails + 1)); }
verdict yakogl-tools
checks=$((checks + 1)); [ "$vrc" = 1 ] || { echo "FAIL verdict: a FAIL line is rc $vrc, expected 1"; fails=$((fails + 1)); }
verdict yakogl_extra
checks=$((checks + 1)); [ "$vrc" = 0 ] || { echo "FAIL verdict: a binary whose id is not a prefix of another is rc $vrc, expected 0"; fails=$((fails + 1)); }
# "Compiling yakogl" and the summary name no binary: no result line.
verdict missing
checks=$((checks + 1)); [ "$vrc" = 3 ] || { echo "FAIL verdict: a binary with no line is rc $vrc, expected 3"; fails=$((fails + 1)); }
expect "verdict: the empty log names its cause" '^no result line for missing in nextest.log \(1 tests selected; ' "$out"
# A binary with no test selected (a feature set leaves its file empty) has no
# line and is not a failure; the log says it selected none.
verdict missing 0
checks=$((checks + 1)); [ "$vrc" = 0 ] || { echo "FAIL verdict: a binary with 0 tests selected is rc $vrc, expected 0"; fails=$((fails + 1)); }
expect "verdict: nothing selected is said" '^no tests selected in missing$' "$out"
: > "$nlog"
verdict yakogl
checks=$((checks + 1)); [ "$vrc" = 3 ] || { echo "FAIL verdict: an empty nextest.log is rc $vrc, expected 3"; fails=$((fails + 1)); }
# tests_as_declared: a test row passes when the tests that ran are the tests
# its sources declare, so no row pins a count that every change which adds a
# test must edit. The sources below are made here; the logs are libtest's own
# shape (`test <path> ... ok`, `test <path> - should panic ... ok`).
td=$cache/declared
mkdir -p "$td/src/sub" "$td/bad"
cat > "$td/src/a.rs" <<'EOF2'
//! A fixture: two tests in the usual `mod tests`.
fn helper() {}
#[cfg(test)]
mod tests {
    #[test]
    fn one() {}
    // #[test]
    // fn commented_out() {}
    #[test]
    #[should_panic]
    fn two() {
        panic!("as declared");
    }
}
EOF2
cat > "$td/src/sub/b.rs" <<'EOF2'
#[test]
fn one() {}
#[cfg(feature = "inner")]
mod inner {
    #[test]
    fn three() {}
    mod deeper {
        #[test]
        fn four() {}
    }
}
#[test]
fn five() {}
EOF2
# A directory with a Cargo.toml is another package: its tests are in its
# own binary, and a source above it does not declare them.
mkdir -p "$td/src/pkg/inner"
printf '[package]\nname = "pkg"\n' > "$td/src/pkg/Cargo.toml"
printf '#[test]\nfn own() {}\n' > "$td/src/pkg/mod.rs"
printf '#[test]\nfn own_inner() {}\n' > "$td/src/pkg/inner/c.rs"
echo "fn no_test_here() {}" > "$td/bad/empty.rs"
printf '#[test]\n#[allow(dead_code)]\n' > "$td/bad/cut.rs"
dlog=$cache/declared.log
# declared <result line> <test path>... -- <source>...: the hook's lines.
declared() {
  local result=$1
  shift
  : > "$dlog"
  while [ "$1" != -- ]; do echo "test $1 ... ok" >> "$dlog"; shift; done
  shift
  echo "$result" | sed 's/^/test result: /' >> "$dlog"
  out=$(tools/check.sh --tests-as-declared "$dlog" "$@" 2>&1)
  drc=$?
}
drc_is() {
  checks=$((checks + 1))
  [ "$drc" = "$2" ] || { echo "FAIL declared: $1 is rc $drc, expected $2"; printf '%s\n' "$out" | sed 's/^/    /' | tail -5; fails=$((fails + 1)); }
}
all6=(tests::one "tests::two - should panic" sub::b::one sub::b::inner::three sub::b::inner::deeper::four sub::b::five)
ok() { echo "ok. $1 passed; 0 failed; 0 ignored; 0 measured; 2616 filtered out; finished in 0.01s"; }
declared "$(ok 6)" "${all6[@]}" -- "$td/src"
drc_is "every declared test ran" 0
expect "declared: the count is said" '^6 passed: every #\[test\] of ' "$out"
# A test that is no longer compiled, or that the row's filter no longer selects.
declared "$(ok 5)" "${all6[@]:0:5}" -- "$td/src"
drc_is "a declared test that did not run" 1
expect "declared: the test that did not run is named" '^declared, did not run .*: five$' "$out"
# The same name in two modules is two tests.
declared "$(ok 5)" "${all6[@]:1}" -- "$td/src"
drc_is "one of two tests of the same name did not run" 1
expect "declared: the name that ran once of twice" '^declared, did not run .*: one$' "$out"
# A test the filter selects from a place the row does not list.
declared "$(ok 7)" "${all6[@]}" other::place::six -- "$td/src"
drc_is "a test no source declares" 1
expect "declared: the unlisted test is named by its path" '^ran, no listed source declares it: other::place::six$' "$out"
# One file; one inline module of a file (its nested modules too); one test.
declared "$(ok 2)" tests::one "tests::two - should panic" -- "$td/src/a.rs"
drc_is "a file" 0
declared "$(ok 2)" sub::b::inner::three sub::b::inner::deeper::four -- "$td/src/sub/b.rs#inner"
drc_is "a module of a file" 0
expect "declared: the module's tests only" '^2 passed: ' "$out"
declared "$(ok 1)" sub::b::five -- "$td/src/sub/b.rs#five"
drc_is "one test of a file" 0
declared "$(ok 3)" tests::one "tests::two - should panic" sub::b::five -- "$td/src/a.rs" "$td/src/sub/b.rs#five"
drc_is "two sources" 0
# A source that names nothing is a mistake in the list, never zero tests.
declared "$(ok 1)" sub::b::five -- "$td/src/sub/b.rs#absent"
drc_is "an item the file does not have" 1
expect "declared: the absent item is named" 'b\.rs#absent: ' "$out"
declared "$(ok 1)" sub::b::five -- "$td/src/sub#five"
drc_is "an item of a directory" 1
declared "$(ok 1)" sub::b::five -- "$td/bad/empty.rs" "$td/src/sub/b.rs#five"
drc_is "a source with no test" 1
expect "declared: the source with no test is named" 'empty\.rs: no #\[test\]' "$out"
declared "$(ok 1)" sub::b::five -- "$td/src/gone.rs" "$td/src/sub/b.rs#five"
drc_is "a source that does not exist" 1
expect "declared: the missing source is named" 'gone\.rs: no such file or directory' "$out"
# The package's tests are its own source's: its directory, named, has them
# all (an inner directory without a Cargo.toml is still the package's).
declared "$(ok 2)" own inner::c::own_inner -- "$td/src/pkg"
drc_is "a package's directory" 0
declared "$(ok 7)" "${all6[@]}" own -- "$td/src"
drc_is "a test of the package below the source" 1
expect "declared: the package's test is not the source's" '^ran, no listed source declares it: own$' "$out"
declared "$(ok 1)" sub::b::five -- "$td/bad/cut.rs" "$td/src/sub/b.rs#five"
drc_is "a #[test] with no function" 1
expect "declared: the #[test] without a function is named" 'cut\.rs:1: ' "$out"
declared "$(ok 1)" sub::b::five --
drc_is "no source" 1
# The result line: all passed, none failed, none ignored, and as many as the
# log names.
declared "FAILED. 5 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s" "${all6[@]}" -- "$td/src"
drc_is "a failed test" 1
declared "ok. 5 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s" "${all6[@]:0:5}" -- "$td/src"
drc_is "an ignored test" 1
declared "$(ok 6)" "${all6[@]:0:5}" -- "$td/src"
drc_is "a result line that counts more than the log names" 1
: > "$dlog"
out=$(tools/check.sh --tests-as-declared "$dlog" "$td/src" 2>&1)
drc=$?
drc_is "an empty log" 1
# The nextest arm: a pass recorded by the other runner is not one for
# nextest (the runner is in the key); nextest records, then skips.
if nv=$(cargo nextest --version 2>/dev/null | head -1) && [ -n "$nv" ]; then
  out=$(nextest_row tools/check.sh --cargo-test -p "$pkg")
  expect "nextest: the runner is named" "runner: cargo-nextest " "$out"
  expect "nextest: the other runner's pass is not reused" "test binaries: ${n:-x} run, 0 skipped" "$out"
  out=$(nextest_row YAKOGL_CHECK_RECORD=cafe tools/check.sh --cargo-test -p "$pkg")
  expect "nextest: record, green" '^check.sh: 1 ok, 0 failed' "$out"
  out=$(nextest_row tools/check.sh --cargo-test -p "$pkg")
  expect "nextest: cached, nothing ran" "test binaries: 0 run, ${n:-x} skipped" "$out"
  expect "nextest: the skip line" "^skip   $bin \(.*\) \(passed on main cafe\)\$" "$out"
  # A target whose only test is #[ignore]d (it needs a corpus): green, as
  # under libtest, though nextest has nothing to run; nextest reports no pass for it.
  # A name filter that selects nothing is still red.
  mkdir -p examples/triangle/check/tests
  printf '#[test]\n#[ignore = "needs a corpus"]\nfn needs_a_corpus() {\n    panic!("no corpus");\n}\n' \
    > examples/triangle/check/tests/ignored_only.rs
  out=$(nextest_row tools/check.sh --cargo-test -p "$pkg" --test ignored_only)
  expect "nextest: only an ignored test: the row is green" '^check.sh: 1 ok, 0 failed' "$out"
  expect "nextest: only an ignored test: the binary was run" 'test binaries: 1 run, 0 skipped' "$out"
  out=$(nextest_row tools/check.sh --cargo-test -p "$pkg" --test ignored_only no_such_test)
  expect "nextest: a filter that selects nothing: the row is red" '^check.sh: 0 ok, 1 failed' "$out"
  rm -r examples/triangle/check/tests
else
  echo "check_testcache_selftest: no cargo-nextest on this host; its arm was not checked"
fi

# The run-time inputs. The tree key is the whole tree (git's listing of the
# index and every file changed or added in the working tree, by content): no
# list says which files a test reads, so a test that reads a new path needs
# no edit anywhere, and any change of the checkout moves the key. The
# environment key does not read the tree. The probes are untracked files.
keys0=$(row tools/check.sh --test-keys)
env0=$(sed -n 's/^env //p' <<<"$keys0")
tree0=$(sed -n 's/^tree //p' <<<"$keys0")
names=$(sed -n 's/^names //p' <<<"$keys0")
for k in "$env0" "$tree0"; do
  checks=$((checks + 1))
  [[ $k =~ ^[0-9a-f]{64}$ ]] || { echo "FAIL --test-keys printed '$k', not a sha256"; fails=$((fails + 1)); }
done
for v in GLMARK2_CORPUS DEQP_PROGRAMS V3D_QPU_REF; do
  expect "the environment key reads $v" "(^| )$v( |$)" "$names"
done
same "the tree key is the same twice" "$tree0" "$(key tree)" same
# tprobe <path> <what>: a file added there moves the tree key, and the key
# is the first one again when the file is gone
tprobe() {
  mkdir -p "$(dirname "$1")"
  echo probe > "$1"
  same "$2, added: the tree key" "$tree0" "$(key tree)" differ
  rm -f "$1"
  same "$2, gone again: the tree key" "$tree0" "$(key tree)" same
}
tprobe docs/.testcache-selftest-probe "a document"
tprobe tests/testcache_selftest_probe.rs "an integration test source"
tprobe tools/shaders/.testcache-selftest-probe "a file in a directory the tests list"
tprobe driver/zephyr/.testcache-selftest-probe "a driver file"
tprobe src/gl/.testcache-selftest-probe "a library source"
tprobe tests/fixtures/.testcache-selftest-probe "a fixture"
tprobe build/glmark2-host/shaders/.testcache-selftest-probe "the generated glmark2 corpus (outside git)"
echo probe > tools/shaders/.testcache-selftest-probe
same "the environment key does not read the tree" "$env0" "$(key env)" same
rm -f tools/shaders/.testcache-selftest-probe
# a tracked file edited in place, and deleted
tfile=docs/ci.md
cp "$tfile" "$work/tfile" || exit 2
echo probe >> "$tfile"
same "a tracked file edited: the tree key" "$tree0" "$(key tree)" differ
rm -f "$tfile"
same "a tracked file deleted: the tree key" "$tree0" "$(key tree)" differ
cp "$work/tfile" "$tfile"
same "the file as it was: the tree key" "$tree0" "$(key tree)" same
# a path .gitignore ignores (build output, a row's scratch) is no input
mkdir -p build/check && echo probe > build/check/.testcache-selftest-probe
same "an ignored file: the tree key" "$tree0" "$(key tree)" same
rm -f build/check/.testcache-selftest-probe

# The cache end to end on a fixture package made here: a test that reads one
# file and lists one directory at run time. A recorded binary is skipped
# only in the tree that recorded it: it runs again when the file it reads
# changes, when a file appears in the directory it lists, when its own
# source changes, and when a file it never read changes (no record says
# what a binary reads, so nothing is taken as unread); back in the recorded
# tree it is skipped again. With no entry at all (another cache) it runs.
fpkg=examples/triangle/check
mkdir -p "$fpkg/tests" "$fpkg/testcache-fixture/listed" || exit 2
echo one > "$fpkg/testcache-fixture/read.txt"
echo a > "$fpkg/testcache-fixture/listed/a.txt"
cat > "$fpkg/tests/testcache_fixture.rs" <<'RS'
use std::fs;
#[test]
fn reads_and_lists() {
    let d = concat!(env!("CARGO_MANIFEST_DIR"), "/testcache-fixture");
    assert!(!fs::read_to_string(format!("{d}/read.txt")).unwrap().is_empty());
    assert!(fs::read_dir(format!("{d}/listed")).unwrap().count() >= 1);
}
RS
frow() { row "$@" tools/check.sh --cargo-test -p "$pkg" --test testcache_fixture; }
ran() { expect "$1" "test binaries: $2 run, $3 skipped" "$4"; }
out=$(frow)
ran "fixture: no entry for the binary: it runs" 1 0 "$out"
out=$(frow YAKOGL_CHECK_RECORD=f1x)
expect "fixture: recorded, green" '^check.sh: 1 ok, 0 failed' "$out"
ran "fixture: the recording run runs it" 1 0 "$out"
out=$(frow)
ran "fixture: the same tree: skipped" 0 1 "$out"
expect "fixture: the skip names the commit that recorded it" '^skip   testcache_fixture \(.*\) \(passed on main f1x\)$' "$out"
out=$(frow YAKOGL_TEST_OK="$work/cache-none")
ran "fixture: a cache with no entry for it: it runs" 1 0 "$out"
echo two > "$fpkg/testcache-fixture/read.txt"
ran "fixture: the file it reads changed: it runs" 1 0 "$(frow)"
echo one > "$fpkg/testcache-fixture/read.txt"
ran "fixture: the file as recorded: skipped" 0 1 "$(frow)"
echo b > "$fpkg/testcache-fixture/listed/b.txt"
ran "fixture: a file appeared in the directory it lists: it runs" 1 0 "$(frow)"
rm -f "$fpkg/testcache-fixture/listed/b.txt"
ran "fixture: the directory as recorded: skipped" 0 1 "$(frow)"
echo '// an edit of the test' >> "$fpkg/tests/testcache_fixture.rs"
ran "fixture: its own source changed: it runs" 1 0 "$(frow)"
sed -i '$d' "$fpkg/tests/testcache_fixture.rs"
ran "fixture: the source as recorded: skipped" 0 1 "$(frow)"
echo probe > docs/.testcache-selftest-probe
ran "fixture: a file it never read changed: it runs (nothing says it is unread)" 1 0 "$(frow)"
rm -f docs/.testcache-selftest-probe
ran "fixture: the tree as recorded: skipped" 0 1 "$(frow)"
# a failing run in a changed tree records nothing, and the pass of the
# recorded tree is still the only entry
echo two > "$fpkg/testcache-fixture/read.txt"
rm -rf "$fpkg/testcache-fixture/listed"
out=$(frow YAKOGL_CHECK_RECORD=f2x)
expect "fixture: the directory it lists gone: red" '^check.sh: 0 ok, 1 failed' "$out"
checks=$((checks + 1))
! grep -rqx f2x "$cache" 2>/dev/null || { echo "FAIL fixture: a failing binary was recorded"; fails=$((fails + 1)); }
rm -rf "$fpkg/tests" "$fpkg/testcache-fixture"

# A keyed row end to end, on a real key function over a directory: record,
# not run again, run again when a file under the directory is added; a run
# without YAKOGL_CHECK_RECORD and a red row write no entry.
keyed() {
  row "$@" tools/check.sh --keyed-row key_python_row tools/cts -- python3 tools/cts/deqp-uart-tally.py --self-test
}
rows() { find "$cache/rows" -maxdepth 1 -type f ! -name '*.log' 2>/dev/null | wc -l; }
out=$(keyed YAKOGL_CHECK_RECORD=deadbeef)
expect "keyed: recorded, green" '^check.sh: 1 ok, 0 failed, .* 0 not run \(passed on main\)' "$out"
checks=$((checks + 1))
[ "$(rows)" -eq 1 ] || { echo "FAIL keyed: $(rows) row entries after one recorded row"; fails=$((fails + 1)); }
out=$(keyed)
expect "keyed: not run again" '^check.sh: 0 ok, 0 failed, .* 1 not run \(passed on main\)' "$out"
expect "keyed: the skip line" '^skip  keyed   python3 tools/cts/deqp-uart-tally.py --self-test \(passed on main deadbeef\)$' "$out"
echo probe > tools/cts/.testcache-selftest-probe
out=$(keyed)
expect "keyed: an input added, it runs" '^check.sh: 1 ok, 0 failed, .* 0 not run \(passed on main\)' "$out"
checks=$((checks + 1))
[ "$(rows)" -eq 1 ] || { echo "FAIL keyed: a run without YAKOGL_CHECK_RECORD wrote an entry"; fails=$((fails + 1)); }
out=$(row YAKOGL_CHECK_RECORD=deadbeef tools/check.sh --keyed-row key_python_row tools/cts -- false)
expect "keyed: a red row is red" '^check.sh: 0 ok, 1 failed' "$out"
checks=$((checks + 1))
[ "$(rows)" -eq 1 ] || { echo "FAIL keyed: a red row was recorded"; fails=$((fails + 1)); }
rm -f tools/cts/.testcache-selftest-probe

# The key functions of tools/gate/keys.sh, and the release archives' in
# artefact.sh, on fixture rows: each has its own inputs, and every probe
# below names all the fixtures whose key it moves, so a key that ignores a
# declared input fails, and so does one that holds an undeclared one. The
# fixtures' probes name no live row.
#
# The files under git are in $fix; $prog, beside the tree, has the programs
# and the tables. A function whose inputs are fixed paths (key_prove) has
# its probes in those paths of this tree.
fix=testcache_fixture
prog=../prog
mkdir -p $fix/{tree,python,cc,cc_python,perf} $prog || exit 2
for f in $fix/{tree,python,cc,cc_python,perf}/in.txt $fix/tree.txt $prog/{file,exe,tool,rlib,pco_shc,glslang,yakogl-tools,capture}; do
  echo "a fixture" > "$f"
done
chmod +x $prog/{exe,tool,pco_shc,glslang,yakogl-tools,capture}
echo "// made by yakogl-precompile commit=0123abc" > $prog/table.rs
mkdir -p build/precompiled
cp $prog/table.rs build/precompiled/check-powervr.rs
cp $prog/table.rs build/precompiled/check-gc7000.rs
# A program and the shared library it loads (key_program).
library() { echo "int fixture(void) { return $1; }" | cc -shared -fPIC -x c - -o $prog/libfixture.so; }
library 0 && echo 'int fixture(void); int main(void) { return fixture(); }' |
  cc -x c - -o $prog/linked -L$prog -lfixture "-Wl,-rpath,\$ORIGIN" ||
  { echo "check_testcache_selftest: cannot build the fixture program"; exit 2; }
# <fixture> <key function> <inputs>
cat > "$work/fixtures" <<EOF2
tree key_tree $fix/tree $fix/tree.txt
file key_file $prog/file
table key_table $prog/table.rs
exe key_exe tool $prog/exe
program key_program tool $prog/linked
toolchain key_toolchain
python key_python
python_row key_python_row $fix/python
cc_row key_host_cc_row $fix/cc
cc_python_row key_host_cc_python_row $fix/cc_python
perf_row key_perf_page_row $fix/perf
prove key_prove gpu-powervr
mesa key_mesa_table
spm key_spm_load
release key_release_archives
EOF2
# fixture_keys [VAR=value...]: "<fixture> <key>" for each, sorted, as
# check.sh makes a row's key (row_key, for the command `true`; its standard
# output alone, as in row_cached: a tool's complaint about a probe is no key).
cat > "$work/fixture_keys.sh" <<'EOF2'
set -u
QUICK=0
for part in step keys artefact; do . "tools/gate/$part.sh" || exit 2; done
out=$(mktemp -d "$1/keys.XXXXXX") && mkdir "$out/err" "$out/key" || exit 2
while read -r name spec; do
  {
    if text=$(row_key "$spec" true 2> "$out/err/$name"); then
      echo "$name $(printf '%s\n' "$text" | sha256sum | cut -c1-64)"
    else
      echo "$name not made: $(tail -1 "$out/err/$name")"
    fi > "$out/key/$name"
  } &
done < "$1/fixtures"
wait
cat "$out"/key/* | sort
rm -r "$out"
EOF2
# The variables a key reads, as the caller may have them, are not the
# fixtures' (in every run alike).
no_env=(-u CC -u PYTHONPATH -u PCO_DEBUG -u RUSTFLAGS -u RUSTC_WRAPPER -u YAKOGL_CHECK_INNER_WRAPPER)
fixture_keys() {
  env -u YAKOGL_CHECK_INPUT_KEYS "${no_env[@]}" PCO_SHC=$prog/pco_shc PCO_SPM_LOAD_CAPTURE=$prog/capture \
    GLSLANG=$prog/glslang YAKOGL_TOOLS=$prog/yakogl-tools "$@" bash "$work/fixture_keys.sh" "$work"
}

# Every row key of the gate, over its declared inputs (YAKOGL_CHECK_INPUT_KEYS:
# the keys printed, nothing run, the artefacts a key also holds not built).
row_keys() {
  env "${no_env[@]}" "$@" YAKOGL_CHECK_INPUT_KEYS=1 YAKOGL_CHECK_PATHS=src/gl/draw.rs tools/check.sh --changed HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g' | sed -n 's/^key   //p' | sort
}
# The own rows: one for each key function, declared here in the tree, in the
# header of a script that is never run. The gate's rows may name any input,
# a whole vendored tree too: that runs them more often and hides nothing. So
# only for these rows is it known which changes must leave the key. The two
# functions that need PCO_SHC have a row where the gate's row has one.
own=tools/testcache_own
own_label="tools   own row: "
# own_row <key function> <arguments> [<script whose --probe says it can run>]
own_row() {
  printf '#\n'
  printf '# gate-row: %s\n' "row: $own_label$1" "run: $own/rows.sh" "rowkey: $1 $2" ${3:+"gap-unless: $3 --probe"}
}
mkdir "$own" && echo input > "$own/input" || exit 2
{
  printf '#!/bin/sh\n'
  own_row key_python_row "$own/input"
  own_row key_host_cc_row "$own/input"
  own_row key_host_cc_python_row "$own/input"
  own_row key_perf_page_row "$own/input"
  own_row key_prove gpu-powervr
  own_row key_release_archives ""
  own_row key_mesa_table "" tools/gate/rows/pvr-mesa-table.sh
  own_row key_spm_load "" tools/gate/rows/pvr-spm-load.sh
} > "$own/rows.sh"
chmod +x "$own/rows.sh" && git add "$own" || exit 2
# A fixture row declared in a check.rows file has the key fixture_keys makes,
# so what the probes show of the fixtures holds for a declared row.
declared_fixtures="tree python_row cc_row cc_python_row"
for f in $declared_fixtures; do
  printf 'row: host    testcache fixture %s\nrun: true\nrowkey: %s\n\n' "$f" "$(sed -n "s/^$f //p" "$work/fixtures")"
done > $fix/check.rows
git add $fix || exit 2
k0=$(row_keys)
want_rows="${own_label}key_python_row
${own_label}key_host_cc_row
${own_label}key_host_cc_python_row
${own_label}key_perf_page_row
${own_label}key_prove
${own_label}key_release_archives
tools   am62p netboot TFTP server
tools   am62p netboot UART phases
tools   am62p-gles3-tree: generator self-test and table check
no table in the artefact
no Mesa reference in the artefact
no test knob in the artefact
gen     precompiled table gpu-powervr:
gen     precompiled table gpu-vivante:
gen     precompiled table gpu-powervr,report-es2:
gen     precompiled table gpu-vivante,report-es2:"
[ -n "${PCO_SHC-}" ] && want_rows="$want_rows
gen     tests/reference/blobs.rs"
while IFS= read -r r; do
  checks=$((checks + 1))
  grep -qF "$r" <<<"$k0" || { echo "FAIL row keys: no key for '$r'"; fails=$((fails + 1)); }
done <<< "$want_rows"
# Every row that declares a key gets one, whatever rows there are (a row with
# a `needs:` file is left out: without the file it is a gap, and its key is
# not asked for).
checks=$((checks + 1))
unmade=$(awk -F $'\x1f' 'NR == FNR { if ($6 != "") needs[$3 " (not made: "]; next }
  / \(not made: / { for (l in needs) if (index($0, l) == 1) next; print }' \
  <(python3 -I tools/check_rows.py --blocks) <(printf '%s\n' "$k0"))
if [ -n "$unmade" ]; then
  echo "FAIL row keys: a key was not made:"
  printf '%s\n' "$unmade" | sed 's/^/    /'
  fails=$((fails + 1))
fi
[ -n "${PCO_SHC-}" ] || echo "check_testcache_selftest: no PCO_SHC; the Mesa table's key was not checked"
# moved <label> <key functions> <regex of the gate's rows> <keys after>: the
# own rows of those functions have a new key and every other own row has the
# one it had; each of the gate's rows the regex names has a new key, and it
# names at least one. The gate's other rows are not looked at.
moved() {
  local label=$1 fns=$2 rows=$3 line name key want named=0
  local -A after=()
  while IFS= read -r line; do
    [ -z "$line" ] || after["${line% *}"]=${line##* }
  done <<< "$4"
  while IFS= read -r line; do
    name=${line% *}
    if [[ $name == "$own_label"* ]]; then
      want=same
      [[ ${name#"$own_label"} =~ ^($fns)$ ]] && want=differ
    else
      [ -n "$rows" ] && [[ $name =~ $rows ]] || continue
      want=differ
      named=1
    fi
    key=${after["$name"]-}
    checks=$((checks + 1))
    if ! [[ $key =~ ^[0-9a-f]{64}$ ]]; then
      echo "FAIL $label: no key for '$name'"
    elif [ "$want" = differ ] && [ "$key" = "${line##* }" ]; then
      echo "FAIL $label: the key of '$name' did not move"
    elif [ "$want" = same ] && [ "$key" != "${line##* }" ]; then
      echo "FAIL $label: the key of '$name' moved"
    else
      continue
    fi
    fails=$((fails + 1))
  done <<< "$k0"
  [ -z "$rows" ] || [ "$named" -eq 1 ] || { echo "FAIL $label: no row of the gate matches '$rows'"; fails=$((fails + 1)); }
}
# A key that is not the same twice is never found again: for every row.
checks=$((checks + 1))
diff <(printf '%s\n' "$k0") <(row_keys) > "$work/twice" ||
  { echo "FAIL nothing changed: keys moved"; sed 's/^/    /' "$work/twice"; fails=$((fails + 1)); }
# Nor does a notice a tool writes to its standard error move one: rustc, here,
# with a warning before its usual output.
mkdir -p "$work/notice" &&
  printf '#!/bin/sh\necho "warning: testcache probe" >&2\nexec "%s" "$@"\n' "$(command -v rustc)" > "$work/notice/rustc" &&
  chmod +x "$work/notice/rustc" || exit 2
checks=$((checks + 1))
diff <(printf '%s\n' "$k0") <(row_keys PATH="$work/notice:$PATH") > "$work/notice/diff" ||
  { echo "FAIL a notice on standard error: keys moved"; sed 's/^/    /' "$work/notice/diff"; fails=$((fails + 1)); }
probe() {
  echo probe > "$1"
  moved "$2" "$3" "$4" "$(row_keys)"
  rm -f "$1"
}
probe docs/.testcache-selftest-probe "a document" '' ''
probe tools/shaders/.testcache-selftest-probe "a shader source" 'key_prove|key_release_archives|key_mesa_table' '^(gen     precompiled table|gen     tests/reference|no .* in the artefact$)'
probe tests/fixtures/precompile_testcache_probe.txt "a precompile fixture" key_prove '^gen     precompiled table'
probe src/.testcache-selftest-probe "a library source" key_release_archives '^no .* in the artefact$'
probe third_party/mesa-26.2.1/.testcache-selftest-probe "a C source build.rs compiles" key_release_archives '^no .* in the artefact$'
probe tools/testdata/am62p-netboot-testcache-probe.uart.ts "a UART capture" '' '^tools   am62p netboot UART phases$'
# A tracked file each Python row names, changed in place and restored.
change() {
  cp "$1" "$work/restore"
  echo "# probe" >> "$1"
  moved "$2" "$3" "$4" "$(row_keys)"
  cp "$work/restore" "$1"
}
change "$own/input" "the input the own rows name" 'key_python_row|key_host_cc_row|key_host_cc_python_row|key_perf_page_row' ''
change tools/tftp_oneshot.py "the TFTP server" '' '^tools   am62p netboot TFTP server$'
change tools/cts/am62p-gles3-tree.txt "the GLES3 tree table" '' '^tools   am62p-gles3-tree: '
change tools/cts/pi4-gles3-tree.txt "the Pi 4 GLES3 tree table" '' '^tools   pi4-gles3-tree\.txt '
change tools/cts/imx8mp-gles3-tree.txt "the i.MX8MP GLES3 tree table" '' '^tools   imx8mp-gles3-tree\.txt '
change tools/cts/mali-gles2-tree.txt "the T6 GLES2 tree table" '' '^tools   mali-gles2-tree\.txt '
change tests/reference/blobs.rs "the committed Mesa table" 'key_release_archives|key_mesa_table' '^(gen     tests/reference|no .* in the artefact$)'
# The environment: the toolchain's variables, the interpreter's. Rows whose
# key holds the toolchain (key_toolchain) move with RUSTFLAGS: the precompile
# table rows, the rows that read their artefacts, and the glmark2 PERF page
# row, whose run.sh builds the decoder binary with cargo.
moved "RUSTFLAGS" 'key_perf_page_row|key_prove|key_release_archives' \
  '^(gen     precompiled table|no .* in the artefact$|host    glmark2 PERF page)' "$(row_keys RUSTFLAGS=--cfg=testcache_probe)"
# The interpreter's moves every keyed row whose command runs python3 (a key
# function without the interpreter would be a missing input), and the two
# rows whose command is a script that runs it: the frame dump row and the
# i.MX95 verdict record's. Each pattern has to name a row.
py_rows=$(tools/check_rows.py --blocks | awk -F$'\x1f' '$1 == "row" && $5 != "" {
    for (i = 13; i <= NF; i++) if ($i ~ /(^|[ ;&])python3( |$)/) { print $3; next }
  }' | sed 's/[][\\.*^$+?(){}|]/\\&/g' | paste -sd'|')
py_keys=$(row_keys PYTHONPATH=/nonexistent)
for rows in "^($py_rows)\$" '^host    glmark2 frame dump rows: ' '^tools   verdin_imx95 probe verdict record: '; do
  moved "PYTHONPATH" 'key_python_row|key_host_cc_python_row' "$rows" "$py_keys"
done
mesa_row=
grep -q '^gen     tests/reference' <<<"$k0" && mesa_row='^gen     tests/reference'
moved "PCO_DEBUG" key_mesa_table "$mesa_row" "$(row_keys PCO_DEBUG=probe)"

# The fixtures.
made=$(fixture_keys)
for f in $declared_fixtures; do
  expect "a declared row's key is the fixture's" "^host    testcache fixture $(grep "^$f " <<<"$made")\$" "$k0"
done

# key_prove asks prove.sh for the tool and the rlib it builds: here a stub
# that names the fixtures.
echo "echo $prog/tool $prog/rlib" > tools/precompile/prove.sh
f0=$(fixture_keys)
checks=$((checks + 1))
[ "$(grep -cE '^[a-z_]+ [0-9a-f]{64}$' <<<"$f0")" -eq "$(wc -l < "$work/fixtures")" ] ||
  { echo "FAIL fixture keys: not one key for each fixture:"; printf '%s\n' "$f0" | sed 's/^/    /'; fails=$((fails + 1)); }
# moves <label> "<fixture>..." [VAR=value...]: the keys that are not as in
# f0 are those of exactly these fixtures.
moves() {
  local label=$1 want got
  want=$(tr ' ' '\n' <<<"$2" | sort | xargs)
  shift 2
  got=$(comm -13 <(printf '%s\n' "$f0") <(fixture_keys "$@") | cut -d' ' -f1 | sort | xargs)
  checks=$((checks + 1))
  [ "$got" = "$want" ] ||
    { echo "FAIL $label: moved the keys of '$got', expected '$want'"; fails=$((fails + 1)); }
}
# added, edited, deleted <path> <label> "<fixture>...": the file so, then
# as it was.
added() {
  mkdir -p "$(dirname "$1")"
  echo probe > "$1"
  moves "$2" "$3"
  rm -f "$1"
}
edited() {
  cp -p "$1" "$work/restore"
  echo "# probe" >> "$1"
  moves "$2" "$3"
  cp -p "$work/restore" "$1"
}
deleted() {
  mv "$1" "$work/restore"
  moves "$2" "$3"
  mv "$work/restore" "$1"
}
probe=.testcache-selftest-probe
moves "nothing changed" ""
added docs/$probe "a document" ""
added $fix/$probe "a file beside the declared inputs" ""
# The files a row names: added to a directory, edited, deleted.
added $fix/tree/$probe "key_tree: a file added" "tree"
edited $fix/tree.txt "key_tree: a file edited" "tree"
deleted $fix/tree/in.txt "key_tree: a file deleted" "tree"
edited $fix/python/in.txt "key_python_row: its file" "python_row"
edited $fix/cc/in.txt "key_host_cc_row: its file" "cc_row"
edited $fix/cc_python/in.txt "key_host_cc_python_row: its file" "cc_python_row"
edited $fix/perf/in.txt "key_perf_page_row: its file" "perf_row"
# Files, tables and programs outside git, by content.
edited $prog/file "key_file: the file" "file"
deleted $prog/file "key_file: no file" "file"
edited $prog/table.rs "key_table: the table" "table"
sed -i 's/commit=0123abc/commit=4567def+dirty/' $prog/table.rs
moves "key_table: the commit in the table's mark" ""
edited $prog/exe "key_exe: the program" "exe"
edited $prog/linked "key_program: the program" "program"
library 1
moves "key_program: a library the program loads" "program"
library 0
# The paths the functions themselves name.
added tools/yakogl-tools/$probe "the yakogl-tools crate" "perf_row"
edited Cargo.toml "Cargo.toml" "perf_row release"
edited Cargo.lock "Cargo.lock" "perf_row release"
added tools/shaders/$probe "a shader source" "prove mesa release"
added tests/fixtures/precompile_testcache_probe.txt "a precompile fixture" "prove"
added tests/fixtures/precompile_counts/$probe "a pinned count" "prove"
edited tools/precompile/prove.sh "prove.sh" "prove release"
edited $prog/tool "key_prove: the tool" "prove"
edited $prog/rlib "key_prove: the rlib" "prove"
edited tools/glsl2usc.sh "glsl2usc.sh" "mesa"
edited tests/reference/blobs.rs "the committed Mesa table" "mesa release"
edited $prog/yakogl-tools "key_mesa_table: yakogl-tools" "mesa"
edited $prog/pco_shc "key_mesa_table: pco_shc" "mesa"
edited $prog/glslang "key_mesa_table: glslang" "mesa"
edited tools/pco_shc/gen_spm_load.py "the load shader's generator" "spm"
added tools/pco_shc/spm_load/$probe "the committed load shader" "spm"
edited $prog/capture "key_spm_load: capture_spm_load" "spm"
added src/$probe "a library source" "release"
added third_party/mesa-26.2.1/$probe "a C source build.rs compiles" "release"
edited build/precompiled/check-powervr.rs "the PowerVR table" "release"
edited build/precompiled/check-gc7000.rs "the GC7000 table" "release"
# The environment: the toolchain's variables, files and programs, the
# interpreter's, the Mesa table's.
toolchain="toolchain perf_row prove release"
moves "RUSTFLAGS" "$toolchain" RUSTFLAGS=--cfg=testcache_probe
moves "RUSTC_WRAPPER" "$toolchain" RUSTC_WRAPPER=testcache-probe
moves "the compiler slots' wrapper" "" RUSTC_WRAPPER="$PWD/tools/check_rustc_slot.py"
added .cargo/config "a cargo configuration file" "$toolchain"
moves "CC" "$toolchain cc_row cc_python_row" CC=testcache-probe
moves "PYTHONPATH" "python python_row cc_python_row" PYTHONPATH=/nonexistent
moves "PCO_DEBUG" "mesa" PCO_DEBUG=probe
moves "a variable no key names" "" TESTCACHE_PROBE=1
# another_version <program> "<fixture>...": a program of that name, first in
# PATH, that gives another version.
another_version() {
  mkdir -p "$work/version/$1"
  printf '#!/bin/sh\necho "testcache probe"\n' > "$work/version/$1/$1"
  chmod +x "$work/version/$1/$1"
  moves "another $1" "$2" PATH="$work/version/$1:$PATH"
}
another_version rustc "$toolchain"
another_version cargo "$toolchain"
another_version clang "$toolchain"
another_version nm "$toolchain"
another_version cc "$toolchain cc_row cc_python_row"
another_version python3 "python python_row cc_python_row"
another_version rustup "release"
# A program that is not there is a key not made, never a key without it.
not_made() {
  local f=$1
  shift
  expect "$f: a program that is not there" "^$f not made: " "$(fixture_keys "$@")"
}
not_made mesa PCO_SHC=/nonexistent
not_made spm PCO_SHC=/nonexistent
mv $prog/exe "$work/restore"
not_made exe
mv "$work/restore" $prog/exe
echo "check_testcache_selftest: $checks checks run (planned $checks), $fails failed"
[ "$fails" -eq 0 ]
