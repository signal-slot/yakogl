#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   check_reader_inventory.py self-test (every reader of a live path, on fixtures)
# gate-row: run: tools/check_reader_inventory_selftest.sh
#
# Self-test of tools/check_reader_inventory.py (plan #374, criterion c3): a
# stand-in tree made from tools/testdata/reader_inventory/ in a scratch git
# repository, never the live tree. The tree-key source: a literal under
# TEST_TREE_PATHS is reached, one under tools/testdata or tests/fixtures a
# fixture, one outside the key (a test reading a document as it is today,
# the c35b3702 shape) or above a keyed path unresolved and the exit 1. The
# record source: a self-test row whose read of a document the selection
# record does not reach (c35b3702: the self-test read
# docs/es3-cts-failures.md and a change of the document did not select it)
# is unresolved; the same read reached, a row the selection has no record
# of, a fixture read and a row that is no self-test or test are not.
set -u
# As a row of a recording run (tools/check.sh) this script inherits the run's
# YAKOGL_CHECK_READS_PRELOADED, and the checker would read the live run's rows
# in place of the fixtures' (no record, then a record given by --record or
# by the one case below that sets the variable itself).
unset YAKOGL_CHECK_READS_PRELOADED YAKOGL_CHECK_READS_OWNER
cd "$(dirname "$0")/.." || exit 2
top=$PWD
# shellcheck source=tools/selftest_checks.sh
. tools/selftest_checks.sh
checks_sites check has hasnt
fails=0
check() {
  checks_ran
  if [ "$2" -eq 0 ]; then echo "ok: $1"; else echo "FAIL: $1"; fails=$((fails + 1)); fi
}
# has <what> <line> <text> / hasnt <what> <line> <text>: the text has (not) the line
has() {
  checks_ran
  grep -qxF -- "$2" <<<"$3"
  check "$1" $?
}
hasnt() {
  checks_ran
  ! grep -qxF -- "$2" <<<"$3"
  check "$1" $?
}

tmp=$(mktemp -d "${TMPDIR:-$top/build}/reader-inventory.XXXXXX") || exit 2
trap 'rm -rf "$tmp"' EXIT
fx=$top/tools/testdata/reader_inventory
t=$tmp/tree
mkdir -p "$t/tools/gate" "$t/tests/fixtures" "$t/tools/testdata" "$t/tools/shaders" "$t/docs" "$t/src/a/check"
cp "$fx/tests.sh.in" "$t/tools/gate/tests.sh"
cp "$fx/reads.rs.in" "$t/tests/reads.rs"
cp "$fx/unkeyed.rs.in" "$t/tests/unkeyed.rs"
cp "$fx/parent.rs.in" "$t/src/a/check/parent.rs"
echo "a table" > "$t/docs/live.md"
echo "keyed" > "$t/docs/keyed.md"
echo "void main() {}" > "$t/tools/shaders/a.glsl"
echo pin > "$t/tests/fixtures/pin.txt"
echo pin > "$t/tools/testdata/pin.txt"
printf '#!/bin/sh\ngrep -q table docs/live.md\n' > "$t/tools/doc_selftest.sh"
git -C "$t" init -q
git -C "$t" add -A
git -C "$t" -c user.name=t -c user.email=t@t commit -qm tree
commit=$(git -C "$t" rev-parse HEAD)
inv() { python3 -I "$top/tools/check_reader_inventory.py" --root "$t" "$@" 2>&1; }
tab=$'\t'

# the tree-key source, with the lists of the stand-in tests.sh
out=$(inv); st=$?
check "a literal outside the key: exit 1 (got $st)" $((st != 1))
has "no record: said" "check_reader_inventory.py: no reads record (--record, or a recording run's rows): the record lists no reader" "$out"
has "a test reading a document as it is today is unresolved" "unresolved${tab}tree-key${tab}tests/unkeyed.rs:6${tab}docs/live.md${tab}docs/live.md" "$out"
has "a directory above a keyed path is unresolved (in a scan dir with a *)" "unresolved${tab}tree-key${tab}src/a/check/parent.rs:6${tab}tools${tab}tools/" "$out"
has "a literal under a keyed directory is reached" "reached${tab}tree-key${tab}tests/reads.rs:7${tab}tools/shaders/a.glsl${tab}tools/shaders/a.glsl" "$out"
has "a ../ literal of a keyed file is reached" "reached${tab}tree-key${tab}tests/reads.rs:8${tab}docs/keyed.md${tab}../../docs/keyed.md" "$out"
has "tests/fixtures is a fixture" "fixture${tab}tree-key${tab}tests/reads.rs:9${tab}tests/fixtures/pin.txt${tab}tests/fixtures/pin.txt" "$out"
has "tools/testdata is a fixture" "fixture${tab}tree-key${tab}tests/reads.rs:10${tab}tools/testdata/pin.txt${tab}tools/testdata/pin.txt" "$out"
hasnt "include_str! is the compiler's read" "unresolved${tab}tree-key${tab}tests/reads.rs:4${tab}docs/live.md${tab}docs/live.md" "$out"
hasnt "a comment is no read" "unresolved${tab}tree-key${tab}tests/reads.rs:5${tab}docs/live.md${tab}docs/live.md" "$out"
has "the summary" "check_reader_inventory.py: 6 entries: 2 reached, 2 fixture, 2 unresolved" "$out"

out=$(inv --unresolved); st=$?
check "--unresolved: exit 1 (got $st)" $((st != 1))
hasnt "--unresolved: no reached line" "reached${tab}tree-key${tab}tests/reads.rs:7${tab}tools/shaders/a.glsl${tab}tools/shaders/a.glsl" "$out"
has "--unresolved: the unresolved line" "unresolved${tab}tree-key${tab}tests/unkeyed.rs:6${tab}docs/live.md${tab}docs/live.md" "$out"

# the document keyed by --keyed (in place of tests.sh's list): none unresolved
out=$(inv --keyed tools/shaders docs/keyed.md docs/live.md tools --scan tests 'src/*/check'); st=$?
check "--keyed with the document: exit 0 (got $st)" "$st"
has "--keyed: the read is reached" "reached${tab}tree-key${tab}tests/unkeyed.rs:6${tab}docs/live.md${tab}docs/live.md" "$out"

# the readers outside the key gone: exit 0
git -C "$t" rm -q tests/unkeyed.rs src/a/check/parent.rs
git -C "$t" -c user.name=t -c user.email=t@t commit -qm keyed
commit=$(git -C "$t" rev-parse HEAD)
out=$(inv); st=$?
check "every literal reached or a fixture: exit 0 (got $st)" "$st"
has "the summary, none unresolved" "check_reader_inventory.py: 4 entries: 2 reached, 2 fixture, 0 unresolved" "$out"

# the record source
cat > "$tmp/record.json" <<EOF
{"commit": "$commit", "rows": {
  "tools   doc self-test": {"files": ["tools/doc_selftest.sh", "docs/live.md"], "dirs": ["tools/testdata"]},
  "test    host-test (tests/reads.rs)": {"files": ["tests/reads.rs"], "dirs": ["tools/shaders"], "git": ["names"]},
  "tools   lint": {"files": ["tools/lint.py", "docs/live.md"]},
  "tools   new self-test": {"files": ["tools/new_selftest.sh", "docs/keyed.md"]}}}
EOF
# the selection a pull request's run is given: its doc self-test's record
# lacks the document (c35b3702), and it has no record of the new self-test
cat > "$tmp/selection.json" <<EOF
{"commit": "$commit", "rows": {
  "tools   doc self-test": {"files": ["tools/doc_selftest.sh"], "dirs": ["tools/testdata"]},
  "test    host-test (tests/reads.rs)": {"files": ["tests/reads.rs"], "dirs": ["tools/shaders"], "git": ["names"]},
  "tools   lint": {"files": ["tools/lint.py", "docs/live.md"]}}}
EOF
out=$(inv --record "$tmp/record.json"); st=$?
check "the record against itself: exit 0 (got $st)" "$st"
has "a self-test's document read is reached" "reached${tab}record${tab}tools   doc self-test${tab}docs/live.md${tab}files" "$out"
has "a self-test's listing of test data is a fixture" "fixture${tab}record${tab}tools   doc self-test${tab}tools/testdata${tab}dirs" "$out"
has "a test row's listing of a growing tree is reached" "reached${tab}record${tab}test    host-test (tests/reads.rs)${tab}tools/shaders${tab}dirs" "$out"
has "a test row's git read of the names is reached" "reached${tab}record${tab}test    host-test (tests/reads.rs)${tab}names${tab}git" "$out"
hasnt "a program is no live path" "reached${tab}record${tab}tools   doc self-test${tab}tools/doc_selftest.sh${tab}files" "$out"
hasnt "a row that is no self-test or test is no reader" "reached${tab}record${tab}tools   lint${tab}docs/live.md${tab}files" "$out"

out=$(inv --record "$tmp/record.json" --selection "$tmp/selection.json"); st=$?
check "the c35b3702 selection: exit 1 (got $st)" $((st != 1))
has "the self-test's read the selection does not reach is unresolved" "unresolved${tab}record${tab}tools   doc self-test${tab}docs/live.md${tab}files" "$out"
has "a row the selection has no record of runs for any change: reached" "reached${tab}record${tab}tools   new self-test${tab}docs/keyed.md${tab}files" "$out"
has "the c35b3702 summary" "check_reader_inventory.py: 9 entries: 5 reached, 3 fixture, 1 unresolved" "$out"

# a recording run's rows (tools/check.sh's READS_DIR/rows/*.json), at HEAD
mkdir -p "$tmp/rec/rows"
python3 -I -c 'import json, sys; json.dump(json.load(open(sys.argv[1]))["rows"], open(sys.argv[2], "w"))' \
  "$tmp/record.json" "$tmp/rec/rows/1.json"
out=$(YAKOGL_CHECK_READS_PRELOADED=$tmp/rec inv); st=$?
check "a recording run's rows: exit 0 (got $st)" "$st"
has "a recording run's rows are read" "reached${tab}record${tab}tools   doc self-test${tab}docs/live.md${tab}files" "$out"

# a record of a commit that is not here, and --selection alone
sed "s/$commit/0000000000000000000000000000000000000000/" "$tmp/record.json" > "$tmp/gone.json"
out=$(inv --record "$tmp/gone.json"); st=$?
check "a record whose commit is not here: refused (got $st)" $((st != 1))
has "a record whose commit is not here: said" "check_reader_inventory.py: the record's commit 0000000000000000000000000000000000000000 is not here" "$out"
inv --selection "$tmp/selection.json" > /dev/null; st=$?
check "--selection without --record: usage error (got $st)" $((st != 2))

checks_end || exit 1
if [ "$fails" -ne 0 ]; then
  echo "check_reader_inventory_selftest: $fails check(s) failed"
  exit 1
fi
echo "check_reader_inventory_selftest: ok"
