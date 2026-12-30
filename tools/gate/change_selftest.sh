#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of what a change of the gate's row definitions reaches
# (tools/gate/change.sh: rows_changed_by_script, script_rows_changed,
# script_row_wanted; tools/gate/defs.sh: row_def, row_defs_end). The mapping
# is by the rows' definitions (YAKOGL_CHECK_ROW_DEFS=1 listings of the merge
# base's script and this one), not by the lines of the diff.
#
# Each case is tools/check.sh's plan (YAKOGL_CHECK_PLAN=1, nothing runs) of
# this tree with a merge base that is this script with its parts in their
# places, edited (YAKOGL_CHECK_BASE_SCRIPT), and a reads record made here in
# which every row this tree lists answers by what it read: each read
# README.md, which no case changes, and the notice row read docs/ci.md. So a
# row a case plans is planned by the change's row definitions, by reading
# tools/check.sh (the gate's self-tests), or by a path of the change the
# record says it read; any other row is skipped.
#   feature   #23638's shape: one row's feature list, today in a check.rows
#             file (the merge base is a commit with tools/precompile/check.rows
#             edited, in an object directory of its own whose alternates are
#             the repository's objects, so nothing is written into them):
#             that row and the gate's self-tests run, and nothing else
#   defs      a comment of tools/gate/defs.sh: no row's definition changes;
#             the gate's self-tests run, no other row
#   flow      a statement of the set-up (another default of --jobs) and a
#             test file: every row, as before
#   mixed     the feature case's diff, docs/ci.md, a test file and
#             src/lib.rs: the row that read docs/ci.md keeps its scope, beside
#             the changed row
#   list      f2b57cc14's shape, from the record's side: the record's commit
#             has one TEST_TREE_PATHS entry less (and the feature case's
#             check.rows), the change is docs/ci.md: the test rows' records
#             answer, but for the row whose command differs; the tree key
#             row, whose program gets the list, runs
#   own       the change itself adds the entry: every test row runs
#   narrow    two test files, which the whole-suite rows of tests/check.rows
#             read: those rows run the targets the files are, but for one
#             that holds no code in the V3D's feature set
#   none      the file with no code in the V3D's set alone: its row says so
#   widen     the test files and a file of tests/ that something outside tests/
#             reads: the whole-suite rows run every target
# and in the mixed case, which edits a test file and src/lib.rs, and the flow
# case, where every row runs, they run every target.
# The rows a narrower plan leaves out run in the nightly on main (docs/ci.md).
#
# what a change of only the gate's row definitions runs
# gate-row: row: tools   gate change.sh: a diff of only row definitions runs its rows and the gate's self-tests (change_selftest.sh)
# gate-row: run: tools/gate/change_selftest.sh
set -u
cd "$(dirname "$0")/../.." || exit 2
top=$PWD
# shellcheck source=tools/selftest_checks.sh
. tools/selftest_checks.sh
checks_sites check has hasnt targets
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
tmp=$(mktemp -d "${TMPDIR:-/tmp}/change_selftest.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
# the plans below are of this tree alone: no outer run's record, base,
# paths or layout
unset YAKOGL_CHECK_CONFIGS MESA_V3D_TREE YAKOGL_CHECK_READS YAKOGL_CHECK_READS_SCRIPT \
  YAKOGL_CHECK_BASE_SCRIPT YAKOGL_CHECK_BASE_ROWS_AT YAKOGL_CHECK_PATHS YAKOGL_CHECK_ROWS_AT
export CONNECTED_DEPS_DIR=$top/build/check/no-layout

# this tree's rows, as change.sh lists them
env -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_ROW_DEFS=1 tools/check.sh 2>/dev/null |
  grep -E $'^(rowdef|machinery)\t' > "$tmp/defs"
grep -q $'^machinery\tsetup\t' "$tmp/defs" || { echo "FAIL: tools/check.sh did not list its row definitions"; exit 1; }
own="tools   gate change.sh: a diff of only row definitions runs its rows and the gate's self-tests (change_selftest.sh)"
reads="tools   tools/check_reads_selftest.sh"
notice="tools   tools/notice_selftest.py"
treekey="tools   tree key: every path a test names is under TEST_TREE_PATHS"
IFS=$'\x1f' read -r -a pc_block < <(python3 -I tools/check_rows.py --blocks |
  awk -F'\x1f' '$1 == "row" && $2 == "tools/precompile/check.rows" && $3 ~ /^test / { print; exit }')
pcrow=${pc_block[2]-}
# two test rows no case changes: a record without the functions the row ran
# and one with them
{ read -r testrow; read -r fnsrow; } < <(cut -f2 "$tmp/defs" | grep '^test .*(tests/' | grep -vxF -- "$pcrow")
# the whole-suite rows of tests/check.rows
mapfile -t whole < <(python3 -I tools/check_rows.py --blocks |
  awk -F'\x1f' '$1 == "row" && $2 == "tests/check.rows" && / *@same-ran/ { print $3 }')
v3dset=host-test,gpu-v3d,shaderc-online,no-shader-table
v3drow="test    $v3dset (every tests/ target)"
[ "${#whole[@]}" -gt 0 ] || { echo "FAIL: tests/check.rows declares no whole-suite row"; exit 1; }
# the test files of the narrow case, by what the gate's own tools say of
# them: each reaches the target it is and no other
alone_of() {
  local t
  while read -r t; do
    [ -f "tests/$t.rs" ] && [ "$(python3 -I tools/check_tests_reach.py "tests/$t.rs")" = "$t" ] && { echo "$t"; return 0; }
  done
  return 1
}
same_code=$(python3 -I tools/check_live_tests.py --same host-test | sed -n 's/^same //p')
v3d_split=$(python3 -I tools/check_live_tests.py --split --no-default-features "$v3dset")
# those with code in the set of every whole-suite row
live=$(sed -n 's/^live //p' <<<"$v3d_split")
for l in "${whole[@]}"; do
  l=${l#test    }
  live=$(python3 -I tools/check_live_tests.py --split --no-default-features "${l%% *}" | sed -n 's/^live //p' | grep -xF -- "$live")
done
t_same=$(alone_of <<<"$same_code") &&
  t_live=$(grep -vxF -- "$same_code" <<<"$live" | alone_of) &&
  t_empty=$(sed -n 's/^empty //p' <<<"$v3d_split" | alone_of) ||
  { echo "FAIL: no test file for the narrow case (same '${t_same-}', live '${t_live-}', empty '${t_empty-}')"; exit 1; }
t_paths="tests/$t_live.rs tests/$t_empty.rs"
t_wide=tests/fixtures/v3d_mesa_programs.txt
for l in "$own" "$reads" "$notice" "$treekey" "$pcrow" "$testrow" "$fnsrow" "$v3drow" "${whole[@]}"; do
  grep -qxF -- "$l" <(grep $'^rowdef\t' "$tmp/defs" | cut -f2) || { echo "FAIL: no row '$l' in this tree's listing"; exit 1; }
done
python3 -I -c '
import json, sys
labels = [l.split("\t")[1] for l in open(sys.argv[1]) if l.startswith("rowdef\t")]
rows = {l: {"files": ["README.md"], "dirs": [], "git": []} for l in labels}
rows[sys.argv[3]] = {"files": ["docs/ci.md"], "dirs": [], "git": []}
rows[sys.argv[5]]["fns"] = ["cargo_test", "test_env_key", "test_tree_key", "tree_listing", "untraced"]
for l in sys.argv[7:]:
    rows[l] = {"files": ["src/lib.rs"] + sys.argv[6].split(), "dirs": [], "git": []}
json.dump({"commit": sys.argv[2], "rows": rows}, open(sys.argv[4], "w"))' \
  "$tmp/defs" "$(git rev-parse HEAD)" "$notice" "$tmp/record.json" "$fnsrow" "$t_paths $t_wide" "${whole[@]}" || exit 1
cp tools/check.sh "$tmp/record-check.sh" || exit 1

# base <case> <python expression of s, the script with its parts; part, the
# text of each part by its path>: the merge base's script of the case
base() {
  python3 -I -c '
import re, sys
part = {}
def text(m):
    part[m.group(1)] = open(m.group(1)).read()
    return "@@%s@@" % m.group(1)
s0 = re.sub(r"(?m)^gate_file=(tools/gate/[a-z_]+\.sh); eval \"\$GATE_PART\"\n", text, open("tools/check.sh").read())
def whole():
    return re.sub(r"@@(tools/gate/[a-z_]+\.sh)@@", lambda m: part[m.group(1)], s0)
plain = whole()
exec(sys.argv[3]) if len(sys.argv) > 3 else None
s = whole()
t = eval(sys.argv[1])
assert t != plain, "the edit changed nothing"
open(sys.argv[2], "w").write(t)' "$2" "$tmp/base-$1.sh" ${3+"$3"}
}
# plan <case> <paths> [<env>...]: check.sh's plan of the case, in the
# background: plan.<case>, and with each row's command plan.<case>.commands
plan() {
  local c=$1 paths=$2
  shift 2
  env YAKOGL_CHECK_BASE_SCRIPT="$tmp/base-$c.sh" YAKOGL_CHECK_READS="$tmp/record.json" \
    YAKOGL_CHECK_READS_SCRIPT="$tmp/record-check.sh" YAKOGL_CHECK_PLAN=command YAKOGL_CHECK_PATHS="$paths" "$@" \
    tools/check.sh --no-clippy --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g' |
    tee "$tmp/plan.$c.commands" | sed '/^plan  /s/\t.*//' > "$tmp/plan.$c" &
}
ok=1
base flow 's.replace("JOBS=${YAKOGL_CHECK_JOBS:-1}\n", "JOBS=${YAKOGL_CHECK_JOBS:-2}\n", 1)' || ok=0
check "flow: the base's set-up statement is edited" $((1 - ok))
ok=1
base defs 's' 'part["tools/gate/defs.sh"] = part["tools/gate/defs.sh"].replace("\n", "\n# a comment of the merge base\n", 1)' || ok=0
check "defs: the base's tools/gate/defs.sh has another comment" $((1 - ok))
# the feature case's base: this script, with the rows of a commit whose
# tools/precompile/check.rows gives the row one feature more
cp tools/check.sh "$tmp/base-feature.sh" || exit 1
objs=$tmp/objects
mkdir -p "$objs" || exit 1
git_objs=(GIT_OBJECT_DIRECTORY="$objs" GIT_ALTERNATE_OBJECT_DIRECTORIES="$(git rev-parse --path-format=absolute --git-path objects)")
pc_file=tools/precompile/check.rows
pc_commit=
pc_blob=$(python3 -I -c '
import sys
s = open(sys.argv[1]).read()
row = "\nrow: %s\nrun: " % sys.argv[2]
assert row in s, "no row %r" % sys.argv[2]
head, _, rest = s.partition(row)
run, nl, tail = rest.partition("\n")
assert "--features " in run, "no feature list in the run line"
sys.stdout.write(head + row + run + ",report-es2" + nl + tail)' "$pc_file" "$pcrow" | env "${git_objs[@]}" git hash-object -w --stdin) &&
  cp "$(git rev-parse --git-path index)" "$tmp/pc-index" &&
  pc_tree=$(env "${git_objs[@]}" GIT_INDEX_FILE="$tmp/pc-index" sh -c \
    'git read-tree HEAD && git add -u && git update-index --cacheinfo "100644,$1,$2" && git write-tree' - "$pc_blob" "$pc_file") &&
  pc_commit=$(env "${git_objs[@]}" GIT_AUTHOR_NAME=selftest GIT_AUTHOR_EMAIL=selftest@invalid GIT_COMMITTER_NAME=selftest \
    GIT_COMMITTER_EMAIL=selftest@invalid git commit-tree "$pc_tree" -m "change_selftest: feature case")
[ -n "$pc_commit" ]
check "feature: a base commit with $pc_file giving '$pcrow' one feature more" $?
cp "$tmp/base-feature.sh" "$tmp/base-mixed.sh" || exit 1
# list_less: a python expression of s, tools/gate/tests.sh: s without the last entry of TEST_TREE_PATHS
list_less='re.sub(r"(?ms)^(TEST_TREE_PATHS=\(\n.*?)^  [^\s#][^\n]*\n((?:  #[^\n]*\n)*\)\n)", r"\1\2", s, count=1)'
ok=1
base own s "part['tools/gate/tests.sh'] = (lambda s: $list_less)(part['tools/gate/tests.sh'])" || ok=0
check "own: the base's TEST_TREE_PATHS has one entry less" $((1 - ok))
# the list case's record: made at a commit that is the feature case's with
# that list; its own script lists its rows, as for a record on main
list_commit=
list_blob=$(python3 -I -c '
import re, sys
s = open("tools/gate/tests.sh").read()
t = eval(sys.argv[1])
assert t != s, "no entry taken out"
sys.stdout.write(t)' "$list_less" | env "${git_objs[@]}" git hash-object -w --stdin) &&
  list_tree=$(env "${git_objs[@]}" GIT_INDEX_FILE="$tmp/pc-index" sh -c \
    'git update-index --cacheinfo "100644,$1,tools/gate/tests.sh" && git write-tree' - "$list_blob") &&
  list_commit=$(env "${git_objs[@]}" GIT_AUTHOR_NAME=selftest GIT_AUTHOR_EMAIL=selftest@invalid GIT_COMMITTER_NAME=selftest \
    GIT_COMMITTER_EMAIL=selftest@invalid git commit-tree "$list_tree" -m "change_selftest: list case") &&
  python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
r["commit"] = sys.argv[2]
json.dump(r, open(sys.argv[3], "w"))' "$tmp/record.json" "$list_commit" "$tmp/record-list.json"
[ -n "$list_commit" ] && [ -s "$tmp/record-list.json" ]
check "list: a record at a commit with one TEST_TREE_PATHS entry less" $?
cp "$tmp/base-feature.sh" "$tmp/base-list.sh" || exit 1
plan flow "tools/check.sh tests/$t_live.rs"
plan defs tools/gate/defs.sh
plan feature "$pc_file" "${git_objs[@]}" YAKOGL_CHECK_BASE_ROWS_AT="$pc_commit"
plan mixed "$pc_file docs/ci.md tests/$t_live.rs src/lib.rs" "${git_objs[@]}" YAKOGL_CHECK_BASE_ROWS_AT="$pc_commit"
plan own tools/gate/tests.sh
plan narrow "$t_paths"
plan none "tests/$t_empty.rs"
plan widen "$t_paths $t_wide"
plan list docs/ci.md "${git_objs[@]}" YAKOGL_CHECK_READS="$tmp/record-list.json" YAKOGL_CHECK_READS_SCRIPT=
wait
every_line='^      every row: '
changed_rows() { sed -n 's/^      changed: //p' "$tmp/plan.$1"; }
planned() { sed -n 's/^plan  //p' "$tmp/plan.$1" | sort -u; }
notice_of() { grep '^check\.sh: tools/check\.sh and the check\.rows files changed the definition of ' "$tmp/plan.$1"; }

# feature (#23638): that row and the gate's self-tests, nothing else
out=$(cat "$tmp/plan.feature")
! grep -qE "$every_line|: every row" <<<"$out"
st=$?
check "feature: not every row ($(grep -E "$every_line|: every row" <<<"$out"))" $st
[ "$(changed_rows feature)" = "$pcrow" ]
st=$?
check "feature: the row whose feature list changed is the one changed ($(changed_rows feature | tr '\n' ';'))" $st
[[ "$(notice_of feature)" == *"(only row definitions changed in: $pc_file; "* ]]
st=$?
check "feature: the scope notice names why: only row definitions of $pc_file ($(notice_of feature))" $st
has "feature: the changed row runs" "plan  $pcrow" "$out"
has "feature: the reads self-test (reads tools/check.sh) runs" "plan  $reads" "$out"
has "feature: this self-test (reads tools/check.sh) runs" "plan  $own" "$out"
has "feature: a recorded row that does not read the change is skipped" "skip  $notice" "$out"
has "feature: another recorded row is skipped" "skip  $treekey" "$out"

# defs: a comment of a part: no row changed, the self-tests alone
out=$(cat "$tmp/plan.defs")
! grep -qE "$every_line|: every row" <<<"$out"
st=$?
check "defs: a comment of tools/gate/defs.sh is not every row ($(grep -E "$every_line|: every row" <<<"$out"))" $st
[ -z "$(changed_rows defs)" ] && [ -n "$(notice_of defs)" ]
st=$?
check "defs: no row's definition changes ($(changed_rows defs | tr '\n' ';'))" $st
has "defs: the reads self-test runs" "plan  $reads" "$out"
has "defs: this self-test runs" "plan  $own" "$out"
has "defs: a recorded row that does not read the change is skipped" "skip  $notice" "$out"
hasnt "defs: the feature row is not run" "plan  $pcrow" "$out"
# the feature case plans the defs case's rows (the self-tests, and the rows
# no listing names) and the changed row more: nothing else
extra=$(comm -13 <(planned defs) <(planned feature))
[ "$extra" = "$pcrow" ]
st=$?
check "feature: only the changed row runs beside the self-tests ($(tr '\n' ';' <<<"$extra"))" $st
[ -z "$(comm -23 <(planned defs) <(planned feature))" ]
check "feature: every row the defs case runs runs too" $?

# flow: machinery, every row as before
out=$(cat "$tmp/plan.flow")
has "flow: a statement of the set-up is every row, by the set-up" "      every row: tools/check.sh (outside the row definitions: setup)" "$out"
! grep -q '^skip  ' <<<"$out"
st=$?
check "flow: no row is skipped ($(grep -m1 '^skip  ' <<<"$out"))" $st
has "flow: a recorded row that does not read it runs" "plan  $notice" "$out"
has "flow: another recorded row runs" "plan  $treekey" "$out"

# mixed: the other path keeps its scope
out=$(cat "$tmp/plan.mixed")
! grep -qE "$every_line|: every row" <<<"$out"
st=$?
check "mixed: not every row ($(grep -E "$every_line|: every row" <<<"$out"))" $st
[ "$(changed_rows mixed)" = "$pcrow" ]
st=$?
check "mixed: the changed row is the feature row ($(changed_rows mixed | tr '\n' ';'))" $st
[[ "$(notice_of mixed)" == *"(only row definitions changed in: $pc_file; "* ]]
st=$?
check "mixed: the scope notice names only the gate's path ($(notice_of mixed))" $st
has "mixed: the changed row runs" "plan  $pcrow" "$out"
has "mixed: the row that read docs/ci.md runs" "plan  $notice" "$out"
has "mixed: the reads self-test runs" "plan  $reads" "$out"
has "mixed: a recorded row that read neither is skipped" "skip  $treekey" "$out"

# list (f2b57cc14): the record's commit has another TEST_TREE_PATHS
out=$(cat "$tmp/plan.list")
! grep -qE "$every_line|: every row" <<<"$out"
st=$?
check "list: the record is used ($(grep -E "$every_line|: every row" <<<"$out"))" $st
has "list: a test row's record answers: the list serves only its cache key" "skip  $testrow" "$out"
has "list: the same with the functions the row ran recorded" "skip  $fnsrow" "$out"
has "list: the tree key row, whose program gets the list, runs" "plan  $treekey" "$out"
has "list: a test row whose command differs from the record's runs" "plan  $pcrow" "$out"
[ "$(planned list | grep '^test ')" = "$pcrow" ]
st=$?
check "list: no other test row runs ($(planned list | grep -c '^test ') planned)" $st
has "list: the row that read docs/ci.md runs" "plan  $notice" "$out"

# own: a change that itself edits the list
out=$(cat "$tmp/plan.own")
! grep -qE "$every_line|: every row" <<<"$out"
st=$?
check "own: not every row ($(grep -E "$every_line|: every row" <<<"$out"))" $st
has "own: a test row runs" "plan  $testrow" "$out"
has "own: another test row runs" "plan  $fnsrow" "$out"
has "own: the tree key row runs" "plan  $treekey" "$out"
has "own: a row without the list is skipped" "skip  $notice" "$out"

# The whole-suite rows of tests/check.rows
# targets_of <case> <row>: what the row's command says of the targets of
# tests/: `every` (--tests), or the ones it names, or `none: <its words>`
targets_of() {
  local -a w
  local a prev= named=
  eval "w=($(awk -F'\t' -v l="plan  $2" '$1 == l { print $2; exit }' "$tmp/plan.$1.commands"))"
  [ "${w[0]-}" = cargo_test ] || { echo "none: ${w[*]}"; return; }
  for a in "${w[@]}"; do
    [ "$a" != --tests ] || named="$named every"
    [ "$prev" != --test ] || named="$named $a"
    prev=$a
  done
  echo "${named# }"
}
# targets <what> <case> <row> <want>
targets() {
  checks_ran
  local got
  got=$(targets_of "$2" "$3")
  [ "$got" = "$4" ]
  check "$1 (want '$4', got '$got')" $?
}
[ "$(python3 -I tools/check_tests_reach.py "$t_wide")" = WIDEN ]
check "widen: $t_wide is a path the targets cannot be told for" $?
targets "narrow: the V3D row runs the reached target with code in its set" narrow "$v3drow" "$t_live"
# a target an earlier row of the run ran to the same code is left out, as
# `--leave @same-ran` does for the full row (a plan runs no row: SAME_RAN is
# empty there)
picked=$(. tools/gate/select.sh; SAME_RAN="$t_same " TEST_TARGETS="$t_live $t_same "
  tests_narrow_pick "$v3dset"; echo "${NARROW_PICK[*]}|$NARROW_NONE"
  TEST_TARGETS="$t_same "; tests_narrow_pick "$v3dset"; echo "${NARROW_PICK[*]}|$NARROW_NONE")
[ "$(sed -n 1p <<<"$picked")" = "--test $t_live|" ] &&
  [[ "$(sed -n 2p <<<"$picked")" == "|none of the targets the change reaches holds code in $v3dset that an earlier row did not run "*": $t_same" ]]
st=$?
check "pick: a target an earlier row ran is left out ($picked)" $st
for l in "${whole[@]}"; do
  # a set check_live_tests.py cannot read keeps the target with no code
  got=" $(targets_of narrow "$l") "
  [[ $got == *" $t_live "* ]] && [ -z "$(tr ' ' '\n' <<<"$got" | grep . | grep -vxF -e "$t_live" -e "$t_empty")" ]
  st=$?
  check "narrow: $l runs reached targets only ($got)" $st
  # as in the full row, a named target may hold no test
  got=$(awk -F'\t' -v l="plan  $l" '$1 == l { print $2 }' "$tmp/plan.narrow.commands")
  [[ $got == *"cargo_test env YAKOGL_CHECK_ZERO_TESTS_OK="*"$t_live"*" --no-fail-fast "* ]]
  st=$?
  check "narrow: $l may find no test in one ($got)" $st
  targets "widen: $l runs every target" widen "$l" every
  targets "mixed: $l runs every target: src/lib.rs reaches it too" mixed "$l" every
  targets "flow: $l runs every target" flow "$l" every
done
targets "none: the V3D row says no reached target holds code in its set" none "$v3drow" \
  "none: echo none of the targets the change reaches holds code in $v3dset (tools/check_live_tests.py): $t_empty"

for c in feature defs flow mixed list own narrow none widen; do
  [ "$fails" -eq 0 ] || { echo "  the $c plan:"; grep -v '^skip  \|^left  \|^gap   ' "$tmp/plan.$c" | sed 's/^/  | /' | head -n 30; }
done
cd "$top" || exit 2
checks_end || fails=$((fails + 1))
echo "change_selftest: $fails failed"
[ "$fails" -eq 0 ]
