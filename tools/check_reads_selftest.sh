#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of the reads record (issue #25328): tools/reads/rowtrace.c (what
# a process tree reads), tools/check_reads.py (the record and the rows a
# change reaches by it) and tools/check.sh's use of a record
# (YAKOGL_CHECK_READS). A stand-in tree for the record and the plan, the
# real shim on a small shell row, then check.sh's plans of this tree with a
# record made here.
set -u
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
  printf '%s\n' "$3" | grep -qxF -- "$2"
  check "$1" $?
}
hasnt() {
  checks_ran
  ! printf '%s\n' "$3" | grep -qxF -- "$2"
  check "$1" $?
}
command -v cc > /dev/null 2>&1 || { echo "check_reads_selftest: no cc for tools/reads/rowtrace.c"; exit 77; }
tmp=$(mktemp -d "${TMPDIR:-/tmp}/check_reads.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT

# A stand-in tree, committed: two documents, two tools, a listed directory.
tree=$tmp/tree
mkdir -p "$tree/docs" "$tree/tools" "$tree/data" || exit 1
for f in docs/a.md docs/b.md tools/a.sh tools/b.sh tools/c.py data/one.txt data/two.txt; do echo "$f" > "$tree/$f"; done
git -C "$tree" init -q && git -C "$tree" add . && git -C "$tree" -c user.name=t -c user.email=t@t commit -qm t || exit 1
commit=$(git -C "$tree" rev-parse HEAD)
root=$(cd "$tree" && pwd -P)
# A trace as the shim writes it: one file per process, `P <parent>` first.
tr=$tmp/trace
mkdir "$tr" || exit 1
printf 'P 1.1\no %s/tools/a.sh\no %s/docs/a.md\n' "$root" "$root" > "$tr/10.5"   # row A's shell
printf 'P 10.5\ns %s/data/one.txt\n' "$root" > "$tr/11.6"                         # its child
printf 'P 11.6\nd %s/data\n' "$root" > "$tr/12.7"                                  # its grandchild
printf 'P 1.1\no %s/docs/b.md\n' "$root" > "$tr/20.5"                              # row B: not its program
printf 'P 1.1\no %s/tools/a.sh\n' "$root" > "$tr/30.5"                             # row C: failed
printf 'P 1.1\ng %s\x1frev-parse\x1fHEAD\ng %s\x1fshow\x1fHEAD:docs/b.md\n' "$root" "$root" > "$tr/40.5"   # row D
printf 'P 40.5\ne /usr/bin/git\ns %s/docs/a.md\no %s/tools/c.py\n' "$root" "$root" > "$tr/41.6"     # its git
printf 'P 1.1\ng %s\x1fgrep\x1f-n\x1fx\n' "$root" > "$tr/50.5"                    # row E
printf 'P 1.1\ng %s\x1fls-files\n' "$root" > "$tr/60.5"                            # row F
# its cargo: it looks at every file (not a read), its sources are its dep-info's
printf 'P 60.5\ne /usr/bin/cargo\ns %s/docs/b.md\nd %s/docs\n' "$root" "$root" > "$tr/61.6"
printf 'P 1.1\ng /elsewhere\x1fdiff\n' > "$tr/70.5"                                 # row G: another repository
printf 'P 1.1\n' > "$tr/90.5"                                                     # row I: cargo, no dep-info
printf 'P 90.5\ne /usr/bin/cargo\n' > "$tr/91.6"
# row J: cargo found a unit fresh; its fingerprint names the unit's dep-info
h=0123456789abcdef
mkdir -p "$tmp/target/debug/.fingerprint/pkg-$h" "$tmp/target/debug/deps" || exit 1
printf 'x: docs/b.md\n' > "$tmp/target/debug/deps/pkg-$h.d"
printf 'P 1.1\n' > "$tr/95.5"
printf 'P 95.5\ne /usr/bin/cargo\no %s/target/debug/.fingerprint/pkg-%s/dep-lib-pkg\n' "$tmp" "$h" > "$tr/96.6"
mkdir "$tmp/deps" || exit 1
printf 'target/x.d: tools/c.py\n\ntools/c.py:\n' > "$tmp/x.d"
printf 'cargo:rerun-if-changed=%s/docs\n' "$root" > "$tmp/output"
printf 'd %s\nb %s\n' "$tmp/x.d" "$tmp/output" > "$tmp/deps/F"
{
  printf 'A\tok\t10.5\t-\tbash\ttools/a.sh\n'
  printf 'B\tok\t20.5\t-\tbash\ttools/b.sh\n'
  printf 'C\tfail\t30.5\t-\tbash\ttools/a.sh\n'
  printf 'D\tok\t40.5\t-\tgit_show\n'
  printf 'E\tok\t50.5\t-\tgit_grep\n'
  printf 'F\tok\t60.5\t%s\tcargo_test\n' "$tmp/deps/F"
  printf 'G\tok\t70.5\t-\tother_repo\n'
  printf 'H\tok\t80.5\t-\tnothing_traced\n'
  printf 'I\tok\t90.5\t%s\tcargo_test\n' "$tmp/deps/I"
  printf 'J\tok\t95.5\t%s\tcargo_build\n' "$tmp/deps/J"
  printf '#tree data\n'
} > "$tmp/rows.tsv"
(cd "$tree" && python3 -I "$top/tools/check_reads.py" reduce "$tr" "$tmp/rows.tsv" "$commit" "$tmp/record.json")
check "reduce: the record is made" $?
rec=$(python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
print("commit " + r["commit"])
for label, v in sorted(r["rows"].items()):
    print(label + " files " + " ".join(v["files"]))
    print(label + " dirs " + " ".join(v["dirs"]))
    print(label + " git " + " ".join(v["git"]))' "$tmp/record.json")
has "reduce: the record names its commit" "commit $commit" "$rec"
has "reduce: a row's files, its children's and grandchildren's included" "A files data/one.txt docs/a.md tools/a.sh" "$rec"
has "reduce: a directory a row listed" "A dirs data" "$rec"
hasnt "reduce: a row whose own program is not among its reads has no record (the trace missed what it ran)" "B files docs/b.md" "$rec"
hasnt "reduce: a row that failed has no record (its reads stop where it failed)" "C files tools/a.sh" "$rec"
has "reduce: git show <rev>:<path> reads the path, git rev-parse no file, git's own looks are not reads" "D files docs/b.md" "$rec"
has "reduce: git grep reads every file" "E git contents" "$rec"
has "reduce: git ls-files reads the names" "F git names" "$rec"
has "reduce: cargo's own looks are not reads; its units' dep-info, the build scripts' inputs and the test tree paths are" \
  "F files data/one.txt data/two.txt docs/a.md docs/b.md tools/c.py" "$rec"
hasnt "reduce: a row that ran cargo with no dep-info has no record" "I files " "$rec"
has "reduce: a unit cargo found fresh is known by its fingerprint, and the test tree paths only come with cargo_test" "J files docs/b.md" "$rec"
has "reduce: git in another repository reads nothing of the tree" "G git " "$rec"
hasnt "reduce: a row the trace never saw has no record" "H files " "$rec"

# plan <stale labels> <paths...>: tools/check_reads.py plan in the stand-in tree
plan() {
  printf '%s\n' "$1" > "$tmp/stale"
  shift
  (cd "$tree" && python3 -I "$top/tools/check_reads.py" plan "$tmp/record.json" "$tmp/stale" "$@")
}
out=$(plan "" docs/a.md)
has "plan: a row the record answers for is valid" "valid A" "$out"
# issue #25243: tools/cts/RESULTS.md, read by one tools row (cts-selftest
# check 38), changed alone; the docs scope did not reach that row and main
# stayed red for 30 hours. Now the document reaches the row that read it.
has "plan: the #25243 case, a document reaches the row that read it" "want A" "$out"
hasnt "plan: a row that did not read the document is not reached" "want D" "$out"
has "plan: a row that reads every file is reached by any path" "want E" "$out"
out=$(plan "" tools/a.sh)
hasnt "plan: a row that reads the names is not reached by a changed content" "want F" "$out"
out=$(plan "A" docs/a.md)
hasnt "plan: a row whose definition changed since the record answers by its scopes, not its record" "valid A" "$out"
out=$(plan "ALL" docs/a.md)
hasnt "plan: when the machinery changed, no record answers" "valid D" "$out"
echo new > "$tree/docs/new.md"
out=$(plan "" docs/new.md)
has "plan: a new path no record knows reaches by its scopes (wide)" "wide docs/new.md" "$out"
has "plan: a new path reaches a row that reads the names" "want F" "$out"
git -C "$tree" rm -q data/two.txt || exit 1
out=$(plan "" data/two.txt)
has "plan: a path removed under a directory a row listed reaches it" "want A" "$out"
hasnt "plan: a path known at the record's commit is not wide" "wide data/two.txt" "$out"

# The real shim on a small row: its shell's own builtins (a $(<file) read and
# a [ -f ] test), a child process and a git command, all under the tree.
cc -O2 -shared -fPIC -o "$tmp/rowtrace.so" tools/reads/rowtrace.c -ldl
check "the shim builds" $?
mkdir "$tmp/shim" || exit 1
(cd "$tree" && ROWTRACE_DIR="$tmp/shim" ROWTRACE_ROOT="$root" LD_PRELOAD="$tmp/rowtrace.so" \
  bash -c 'x=$(<docs/a.md); [ -f docs/b.md ]; cat tools/c.py > /dev/null; git rev-parse HEAD > /dev/null; cat /etc/hostname > /dev/null 2>&1; :')
events=$(cat "$tmp/shim"/* 2>/dev/null | sed "s#$root#ROOT#")
has "shim: a bash builtin's read in the row's own shell is seen" "o ROOT/docs/a.md" "$events"
has "shim: a bash builtin's test of a file is seen" "s ROOT/docs/b.md" "$events"
has "shim: a child's read is seen" "o ROOT/tools/c.py" "$events"
has "shim: a git command's words are written" "$(printf 'g ROOT\x1frev-parse\x1fHEAD')" "$events"
hasnt "shim: a path outside the tree is not written" "o /etc/hostname" "$events"

# check.sh with a record of this tree: a recorded row is reached by what it
# read, a recorded row that did not read the path is skipped, a row with no
# record reaches by its scopes, a new path reaches by its scopes.
unset YAKOGL_CHECK_CONFIGS MESA_V3D_TREE CCFARM_DEPS_DIR
export CONNECTED_DEPS_DIR=$top/build/check/no-layout
reader="tools   tools/check_rows_selftest.sh"
other="tools   tools/check_selftests_selftest.sh"
python3 -I -c '
import json, sys
json.dump({"commit": sys.argv[1], "rows": {
    sys.argv[2]: {"files": ["tools/check_rows.py", "docs/ci.md"], "dirs": [], "git": []},
    sys.argv[3]: {"files": ["tools/check_selftests.py"], "dirs": [], "git": []}}}, open(sys.argv[4], "w"))' \
  "$(git rev-parse HEAD)" "$reader" "$other" "$tmp/here.json" || exit 1
cp tools/check.sh "$tmp/record-check.sh" || exit 1
gate_plan() {
  YAKOGL_CHECK_READS=$tmp/here.json YAKOGL_CHECK_READS_SCRIPT=$tmp/record-check.sh YAKOGL_CHECK_PLAN=1 \
    YAKOGL_CHECK_PATHS="$1" tools/check.sh --no-clippy --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
gate_plan docs/ci.md > "$tmp/known" &
gate_plan docs/a-new-document.md > "$tmp/new" &
wait
out=$(cat "$tmp/known")
has "check.sh: the row that read the document is planned" "plan  $reader" "$out"
has "check.sh: the recorded row that did not read it is skipped" "skip  $other" "$out"
printf '%s\n' "$out" | grep -qE '^plan  tools   cts-selftest\.sh '
check "check.sh: a row with no record reaches by its scopes (a document still reaches the tools rows)" $?
printf '%s\n' "$out" | grep -qE '^check\.sh: reads record of [0-9a-f]{10}: 2 row\(s\) answer by what they read, 1 of them reached; 0 path\(s\) new since it'
check "check.sh: it says how many rows the record answers for" $?
out=$(cat "$tmp/new")
has "check.sh: a new document reaches the recorded rows by its scopes" "plan  $other" "$out"
cd "$top" || exit 2
checks_end || fails=$((fails + 1))
echo "check_reads_selftest: $fails failed"
[ "$fails" -eq 0 ]
