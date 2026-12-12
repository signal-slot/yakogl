#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no cargo: tools/mali/known-failures.sh on test logs and lists
# written under $TMPDIR, in both log forms it reads (tools/check.sh's
# cargo_test on stdin, cargo's own through a command). Checked: green when
# the failures are the set's lines; red on a failure the list does not
# have, on a listed test that passed, was ignored or did not run, on a
# binary that failed with no failing test named (both forms, `--lib`,
# `--test <t>` and `-p <package> --lib`), on a log where no test passed, on a list line without its
# issue or with an unknown set; each set reads its own lines and its own
# binaries (lib and lib-es2 the library's, tests and tests-es2 the tests/
# targets'); a wrong call exits 2.
#
#   tools/mali/known-failures-selftest.sh
#
# Gate: the `row: tools` block of src/mali/check.rows.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
KF=$HERE/known-failures.sh
base=${TMPDIR:-$HERE/../../build}
mkdir -p "$base"
tmp=$(mktemp -d "$base/known-failures-selftest-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
failed=0
# each line that calls `judged` must run (tools/selftest_checks.sh): no
# count is pinned
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites judged

# judged <what> <want exit> <want output substring> <list> <set> [<command>...]
#   the log is stdin when no command is given
judged() {
  checks_ran
  local what=$1 want=$2 sub=$3 list=$4 out rc
  shift 4
  out=$(MALI_KNOWN_FAILURES=$list "$KF" "$@" 2>&1)
  rc=$?
  if [ "$rc" -ne "$want" ]; then
    echo "  FAIL  $what: exit $rc, want $want"
    printf '%s\n' "$out" | sed 's/^/        /'
    failed=$((failed + 1))
  elif ! grep -qF -- "$sub" <<<"$out"; then
    echo "  FAIL  $what: output lacks '$sub'"
    printf '%s\n' "$out" | sed 's/^/        /'
    failed=$((failed + 1))
  else
    echo "  ok    $what"
  fi
}

L=$tmp/list.txt
cat > "$L" <<'EOF'
# a comment, then a blank line

lib yakogl a::known #1
lib-es2 yakogl a::known #1
lib-es2 yakogl b::es2_only #2
tests t_one known_in_t #3
tests-es2 t_one known_in_t #3
EOF

# cargo_test's form: the library and one tests/ target
ct_log() { # ct_log <outcome of a::known> <outcome of a::other> [<extra line>...]
  echo "     Running yakogl (lib)"
  echo "running 3 tests"
  echo "test a::known ... $1"
  echo "test a::other ... $2"
  echo "test a::third ... ok"
  shift 2
  printf '%s\n' "$@"
  echo "     Running t_one (test)"
  echo "test known_in_t ... FAILED"
  echo "test fine_in_t ... ok"
}

judged "cargo_test form: the failures are the list's" 0 "2 passed, 1 failed (the 1 listed)" "$L" lib < <(ct_log FAILED ok)
judged "a failure the list does not have" 1 "failed, not in the list: yakogl a::other" "$L" lib < <(ct_log FAILED FAILED)
judged "a listed test that passed" 1 "listed, passed: yakogl a::known" "$L" lib < <(ct_log ok ok)
judged "a listed test that was ignored" 1 "listed, ignored: yakogl a::known" "$L" lib < <(ct_log ignored ok)
judged "a listed test that did not run" 1 "listed, did not run: yakogl a::known" "$L" lib < <(printf '     Running yakogl (lib)\ntest a::other ... ok\n')
judged "a binary that failed with its failing test named" 0 "1 failed" "$L" lib < <(ct_log FAILED ok "  FAILED binary yakogl (lib): exit 101, log x")
judged "a binary that failed with no failing test named" 1 "binary other failed with no failing test named" "$L" lib < <(printf '     Running yakogl (lib)\ntest a::known ... FAILED\n     Running other (lib)\ntest x ... ok\n  FAILED binary other (lib): exit 139, log y\n')
judged "a binary's log from main is read as one that ran" 0 "1 passed" "$L" lib < <(printf '     Running yakogl (lib): not run, its log from main\ntest a::known ... FAILED\ntest a::other ... ok\n')
judged "no test passed (a build failure)" 1 "no test passed" "$L" lib < <(printf 'error: could not compile `yakogl`\n')
judged "no head line: no test is read" 1 "no test passed" "$L" lib < <(printf 'test a::known ... FAILED\ntest a::other ... ok\n')

# each set reads its own lines and its own binaries
judged "tests: the tests/ targets only" 0 "1 passed, 1 failed (the 1 listed)" "$L" tests < <(ct_log FAILED ok)
judged "lib-es2: its own lines" 1 "listed, did not run: yakogl b::es2_only" "$L" lib-es2 < <(ct_log FAILED ok)
judged "tests-es2: a listed test of its target that passed" 1 "listed, passed: t_one known_in_t" "$L" tests-es2 < <(printf '     Running t_one (test)\ntest known_in_t ... ok\n     Running yakogl (lib)\ntest a::known ... FAILED\n')

# cargo's own form, through a command (cat prints the log as cargo would)
CL=$tmp/cargo.log
cat > "$CL" <<'EOF'
   Compiling yakogl v0.1.0 (/src/yakogl)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 1.00s
     Running unittests src/lib.rs (.target/debug/deps/yakogl-0123456789abcdef)

running 3 tests
test a::known ... FAILED
test a::other ... ok
test b::es2_only ... FAILED

failures:

---- a::known stdout ----
thread 'a::known' panicked at src/a.rs:1:1:
no

test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

error: test failed, to rerun pass `--lib`
EOF
judged "cargo form: the failures are the list's" 0 "1 passed, 2 failed (the 2 listed)" "$L" lib-es2 cat "$CL"
judged "cargo form: a failure the list does not have" 1 "failed, not in the list: yakogl b::es2_only" "$L" lib cat "$CL"
CC=$tmp/crash.log
cat > "$CC" <<'EOF'
     Running unittests src/lib.rs (.target/debug/deps/yakogl-0123456789abcdef)
test a::known ... FAILED
test a::other ... ok
     Running tests/t_one.rs (.target/debug/deps/t_one-fedcba9876543210)
test fine_in_t ... ok
error: 2 targets failed:
    `--lib`
    `--test t_one`
EOF
# (an empty list: the crash is the only reason to be red)
E=$tmp/empty.txt
printf '# no known failure\n' > "$E"
judged "cargo form: a tests/ target that failed with no failing test named" 1 "binary t_one failed with no failing test named" "$E" tests cat "$CC"
judged "cargo form: the library's failure is its failing test" 0 "1 failed (the 1 listed)" "$L" lib cat "$CC"
CR=$tmp/crash-lib.log
cat > "$CR" <<'EOF'
     Running unittests src/lib.rs (.target/debug/deps/yakogl-0123456789abcdef)
test a::other ... ok
error: test failed, to rerun pass `--lib`

Caused by:
  process didn't exit successfully: `.target/debug/deps/yakogl-0123456789abcdef` (signal: 11, SIGSEGV: invalid memory reference)
EOF
judged "cargo form: the library crashed" 1 "binary yakogl failed with no failing test named" "$E" lib cat "$CR"

# cargo's own form for several packages (`-p yakogl -p yakogl-shaderc
# --lib`): each library is its package's binary, and a rerun flag names
# the package
L2=$tmp/list2.txt
printf 'lib yakogl a::known #1\nlib yakogl_shaderc c::known #4\n' > "$L2"
P2=$tmp/two.log
cat > "$P2" <<'EOF'
     Running unittests src/lib.rs (.target/debug/deps/yakogl-0123456789abcdef)
test a::known ... FAILED
test a::other ... ok
     Running unittests src/shaderc/lib.rs (.target/debug/deps/yakogl_shaderc-0123456789abcdef)
test c::known ... FAILED
test c::other ... ok
error: 2 targets failed:
    `-p yakogl --lib`
    `-p yakogl-shaderc --lib`
EOF
judged "cargo form, two packages: each library's failures are the list's" 0 "2 passed, 2 failed (the 2 listed), 0 ignored, in 2 binaries" "$L2" lib cat "$P2"
judged "cargo form, two packages: a failure listed under the other binary" 1 "failed, not in the list: yakogl_shaderc c::known" "$L" lib cat "$P2"
P3=$tmp/two-crash.log
cat > "$P3" <<'EOF'
     Running unittests src/lib.rs (.target/debug/deps/yakogl-0123456789abcdef)
test a::other ... ok
     Running unittests src/shaderc/lib.rs (.target/debug/deps/yakogl_shaderc-0123456789abcdef)
test c::other ... ok
error: test failed, to rerun pass `-p yakogl-shaderc --lib`
EOF
judged "cargo form, two packages: a package's library crashed" 1 "binary yakogl_shaderc failed with no failing test named" "$E" lib cat "$P3"

# the list
B1=$tmp/bad-issue.txt
printf 'lib yakogl a::known\n' > "$B1"
judged "a list line without its issue" 1 "not <set> <target> <test> #<issue>" "$B1" lib < <(ct_log FAILED ok)
B2=$tmp/bad-set.txt
printf 'libs yakogl a::known #1\n' > "$B2"
judged "a list line with an unknown set" 1 "no set libs" "$B2" lib < <(ct_log FAILED ok)
judged "a list that cannot be read" 1 "cannot read the list" "$tmp/none.txt" lib </dev/null

# the call
judged "no set" 2 "usage:" "$L" </dev/null
judged "an unknown set" 2 "no set 'nope'" "$L" nope </dev/null

checks_end || failed=$((failed + 1))
if [ "$failed" -ne 0 ]; then
  echo "known-failures-selftest: $failed check(s) FAILED"
  exit 1
fi
echo "known-failures-selftest: every check ok"
