# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# What a change reaches (--changed, --local): the rows whose definition a
# change of the script or of a check.rows file changed, and the rows the
# reads record of main says read what it changed. A part of
# tools/check.sh, which loads it once its arguments are read.

# What a change of this script reaches (issue #25313: 36 of 53 slow every-row
# pull request runs had tools/check.sh among their reasons, 27 as the only
# one). The script is two parts:
#
#   the set-up    everything above the line "# ==== the rows ====" except its
#                 functions: the options, the environment, the pool, the
#                 jobserver, the selection. A change of what it does can
#                 reach any row; a change of its comments or layout reaches
#                 none, and the value of a constant it assigns reaches the
#                 rows whose functions read it, or every row when the
#                 machinery reads it (setup_split, setup_data_keys in
#                 tools/gate/defs.sh).
#   the rows      every `step`, with what defines it (row_def): its label,
#                 its command as `step` gets it, its scope, uses, rowkey,
#                 needs and tests lines, the environment it is started in,
#                 every function its command or rowkey names and, through
#                 their bodies, every function those name (the closure), and
#                 the value of every variable those functions name.
#
# A function no row's closure holds (step, run_row, report_row, wanted, ...)
# is the gate's machinery, and so are the set-up's statements outside its
# functions and the statements below the line that change the shell itself
# (cd, exec, trap, umask, ulimit, set, shopt, source). The merge base's
# script and this one each list their rows' definitions and the machinery
# (YAKOGL_CHECK_ROW_DEFS=1: row_def, row_defs_end); when the machinery is the
# same, the rows to run are the new ones and those whose definition differs,
# with the rows whose program reads this script (the gate's self-tests:
# check_pool_selftest.sh, check_testcache_selftest.sh,
# check_selftests_selftest.sh, check_live_tests_selftest.py, and any other
# program that names check.sh). Every row runs when the machinery differs,
# when the merge base's script cannot list its rows (from before this rule),
# or when a label is not unique. The nightly run on main runs every row: the
# backstop for what this misses (a script a row runs that reads check.sh
# through another script).
#
# The rows the check.rows files and the scripts' headers declare
# (tools/check_rows.py --blocks) are rows of the script too: a change of a
# check.rows file is read as a change of this script is. The merge base's
# script lists its rows with the merge base's check.rows files
# (YAKOGL_CHECK_ROWS_AT), so a row block that was added or changed is a row
# whose definition differs.
#
# YAKOGL_CHECK_BASE_SCRIPT=<file> stands in for the merge base's script (the
# self-test), with the rows of the commit YAKOGL_CHECK_BASE_ROWS_AT (the work
# tree's when unset).
SCRIPT_ROWS=
ROWS_BASE=
rows_changed_by_script() {
  local base_sh rows_at=$CHANGED_BASE
  mkdir -p build/check || return 1
  base_sh=$(mktemp "$PWD/build/check/base-check.XXXXXX") || return 1
  if [ -n "${YAKOGL_CHECK_BASE_SCRIPT-}" ]; then
    cp "$YAKOGL_CHECK_BASE_SCRIPT" "$base_sh" || { rm -f "$base_sh"; return 1; }
    rows_at=${YAKOGL_CHECK_BASE_ROWS_AT-}
  else
    git show "$CHANGED_BASE:tools/check.sh" > "$base_sh" 2>/dev/null ||
      { rm -f "$base_sh"; echo "      every row: tools/check.sh (the merge base has none)"; return 1; }
  fi
  SCRIPT_ROWS=$PWD/build/check/script-rows.$$
  script_rows_changed "$base_sh" "$SCRIPT_ROWS" "$rows_at" || { rm -f "$base_sh"; SCRIPT_ROWS=; return 1; }
  ROWS_BASE=$rows_at
  rm -f "$base_sh"
  return 0
}
# script_rows_changed <base script> <out file> [<commit> [rows]]: 0 and the
# labels of the rows whose definition differs between <base script> with the
# check.rows files of <commit> (the work tree's when empty) and this script
# with the work tree's (new rows included) in <out file>; 1 and the reason
# (`every row: ...`) when it cannot tell or the machinery differs. With
# `rows`, a machinery difference is no reason: only the rows' definitions
# are compared, and a difference in TEST_TREE_PATHS alone is none for a row
# that has the list only for the test cache's key (the record's list is
# given to this script's listing, YAKOGL_CHECK_ROW_KEY_VALUE in
# tools/gate/defs.sh). Without `rows` (rows_changed_by_script) it is one: a
# change that itself edits the list runs every test row.
#
# KEY_LIST names that list for the functions of the gate that compare it. It
# is not spelled in them: a constant whose name a function of the machinery
# holds is the machinery's (setup_data_keys, tools/gate/defs.sh), and a
# change that edits the list would run every row, not the rows that have it.
KEY_LIST=TEST_TREE_PATHS
script_rows_changed() {
  local d base_sh=$1 out=$2 rows_at=${3-} only_rows=${4-} base_defs head_defs quick=() why part
  d=$(mktemp -d "$PWD/build/check/rowdefs.XXXXXX") || return 1
  # the merge base's script is its file and the parts the file loads
  { cat "$base_sh"
    sed -nE "s,$GATE_PART_LINE,\\1,p" "$base_sh" | while IFS= read -r part; do
      YAKOGL_CHECK_ROWS_AT=$rows_at gate_text "$part"
    done; } > "$d/base-text" 2>/dev/null
  if ! grep -q 'YAKOGL_CHECK_ROW_DEFS' "$d/base-text"; then
    rm -rf "$d"
    echo "      every row: tools/check.sh (the merge base's script cannot list its row definitions)"
    return 1
  fi
  [ "$QUICK" -eq 0 ] || quick=(--quick)
  # the base's list (KEY_LIST) as bash prints it; empty when its text has
  # no such list, and the list then counts in every row as any value does
  : > "$d/key-value"
  [ "$only_rows" != rows ] || (
    unset "$KEY_LIST"
    eval "$(sed -n "/^$KEY_LIST=(\$/,/^)\$/p" "$d/base-text")" && declare -p "$KEY_LIST"
  ) > "$d/key-value" 2>/dev/null
  # row_defs_of <script> <commit of the check.rows files, or empty> [<key value file>]
  row_defs_of() {
    env -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_ROWS_AT="$2" YAKOGL_CHECK_ROW_DEFS=1 YAKOGL_CHECK_ROOT="$PWD" \
      ${3:+YAKOGL_CHECK_ROW_KEY_VALUE="$3"} \
      bash "$1" ${quick[@]+"${quick[@]}"} 2>/dev/null | grep -E $'^(rowdef|machinery)\t'
  }
  # the two at once: each takes about 7 s
  row_defs_of "$base_sh" "$rows_at" > "$d/base" &
  row_defs_of "$PWD/tools/check.sh" "" "$d/key-value" > "$d/head" || { wait; rm -rf "$d"; echo "      every row: tools/check.sh (this script did not list its row definitions)"; return 1; }
  wait $! || { rm -rf "$d"; echo "      every row: tools/check.sh (the merge base's script did not list its row definitions)"; return 1; }
  base_defs=$(cat "$d/base") head_defs=$(cat "$d/head")
  rm -rf "$d"
  if ! grep -q $'^machinery\tsetup\t' <<<"$head_defs" || ! grep -q $'^machinery\tsetup\t' <<<"$base_defs"; then
    echo "      every row: tools/check.sh (a script's list of row definitions is incomplete)"
    return 1
  fi
  why=$(diff <(printf '%s\n' "$base_defs" | grep $'^machinery\t' | sort) <(printf '%s\n' "$head_defs" | grep $'^machinery\t' | sort) |
    sed -n 's/^[<>] machinery\t\([^\t]*\)\t.*/\1/p' | sort -u | tr '\n' ' ')
  if [ -n "$why" ] && [ "$only_rows" != rows ]; then
    echo "      every row: tools/check.sh (outside the row definitions: ${why% })"
    return 1
  fi
  if [ -n "$(printf '%s\n' "$head_defs" | grep $'^rowdef\t' | cut -f2 | sort | uniq -d)" ]; then
    echo "      every row: tools/check.sh (a row label is not unique)"
    return 1
  fi
  comm -23 <(printf '%s\n' "$head_defs" | grep $'^rowdef\t' | cut -f2,3 | sort) \
    <(printf '%s\n' "$base_defs" | grep $'^rowdef\t' | cut -f2,3 | sort) | cut -f1 | sort -u > "$out"
  return 0
}
# YAKOGL_CHECK_READS=<record.json> (a pull request's --changed run, with the
# record of the last recording run on main, tools/check_reads.py): a row
# the record answers for (READ_VALID) runs when the change reaches what it
# read (READ_WANT); any other row runs. A row's record does not answer
# when the row is not in it (new, failed, a gap, or its reads were not all
# seen), or when its definition differs from the record's commit's script
# (script_rows_changed, the rows' definitions only: machinery that changed
# on main since the record changes no row's reads; the change's own
# machinery change is every row, rows_changed_by_script). A row whose
# record names the functions of the gate it ran (`fns`, issue #30781) is
# defined by those, not by the functions its command's words name
# (YAKOGL_CHECK_ROW_FNS, tools/gate/defs.sh): a change of report_row, which
# no row runs, made 1666 of 1924 rows' records not answer. The change's
# paths are taken against the record's commit; the change from it to the
# merge base reaches rows only through a file it modified that names a path
# of the change new since the record (tools/check_reads.py plan). A new path reaches the rows that list
# its directory or looked for it by name, a target cargo would find the rows
# that read its package's Cargo.toml, and a path .gitignore ignores every
# row (tools/check_reads.py plan). READ_TESTS: the rows the change reaches
# only through paths of tests/, which run only the targets those reach.
# EVERY_ROW=1: no record answers (none given, or unusable), every row runs.
declare -A READ_VALID=() READ_WANT=() READ_TESTS=()
EVERY_ROW=0
# The record and the record's script stand-in, kept for --carry
# (tools/gate/carry.sh), which plans against the same record after the
# environment's names are unset below.
READS_FILE=${YAKOGL_CHECK_READS-}
READS_SCRIPT=${YAKOGL_CHECK_READS_SCRIPT-}
# reads_stale: 0 when the record can answer, with its commit in
# READS_COMMIT and the rows whose definition differs from its script's in
# the file READS_STALE (the same for every base the change is taken from;
# tools/gate/carry.sh removes it); 1 when it cannot, with what reads_plan
# says then in READS_WHY.
READS_COMMIT=
READS_STALE=
READS_WHY=
reads_stale() {
  local commit base_sh stale fns why
  [ -z "$READS_STALE" ] || return 0
  [ -z "$READS_WHY" ] || return 1
  if [ -z "$READS_FILE" ]; then
    READS_WHY="check.sh: no reads record (YAKOGL_CHECK_READS): every row"
    return 1
  fi
  commit=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["commit"])' "$READS_FILE" 2>/dev/null)
  if [ -z "$commit" ] || ! git cat-file -e "$commit^{commit}" 2>/dev/null; then
    READS_WHY="check.sh: reads record $READS_FILE: unreadable, or its commit is not here: every row"
    return 1
  fi
  mkdir -p build/check
  base_sh=$(mktemp "$PWD/build/check/reads-check.XXXXXX") || { READS_WHY="check.sh: reads record: no temporary file: every row"; return 1; }
  stale=$base_sh.stale
  fns=$base_sh.fns
  # the functions each row ran, when the record has them; none, and every
  # row is defined by its command's words
  python3 -I tools/check_reads.py fns "$READS_FILE" > "$fns" 2>/dev/null || : > "$fns"
  [ -s "$fns" ] || fns=
  # YAKOGL_CHECK_READS_SCRIPT=<file> stands in for the record's script (the
  # self-test, which records on a tree that is not committed), with the work
  # tree's check.rows files; else the record's commit's script and files
  local rows_at=$commit
  [ -z "$READS_SCRIPT" ] || rows_at=
  if ! { if [ -n "$READS_SCRIPT" ]; then cat "$READS_SCRIPT"; else git show "$commit:tools/check.sh"; fi; } > "$base_sh" 2>/dev/null ||
    ! why=$(YAKOGL_CHECK_ROW_FNS=$fns script_rows_changed "$base_sh" "$stale" "$rows_at" rows); then
    READS_WHY="check.sh: reads record of ${commit:0:10}: not used, every row: ${why#*every row: }"
    rm -f "$base_sh" "$stale" "$base_sh.fns"
    return 1
  fi
  rm -f "$base_sh" "$base_sh.fns"
  READS_COMMIT=$commit
  READS_STALE=$stale
}
reads_plan() {
  local commit line drift= drift_new= wide=0 every=
  EVERY_ROW=1
  if ! reads_stale; then
    echo "$READS_WHY"
    return 0
  fi
  commit=$READS_COMMIT
  EVERY_ROW=0
  # shellcheck disable=SC2086  # the paths are words
  while IFS= read -r line; do
    case "$line" in
    "valid "*) READ_VALID[${line#valid }]=1 ;;
    "want "*) READ_WANT[${line#want }]=1 ;;
    "tests "*) READ_TESTS[${line#tests }]=1 ;;
    "wide "*) wide=$((wide + 1)) ;;
    "every "*) every="$every ${line#every }" ;;
    "drift "*) drift=${line#drift } ;;
    "drift-new "*) drift_new=${line#drift-new } ;;
    esac
  done < <(python3 -I tools/check_reads.py plan "$READS_FILE" "$READS_STALE" "$CHANGED_BASE" $changed_paths)
  if [ -n "$every" ]; then
    echo "check.sh: reads record of ${commit:0:10}: every row: added path(s) .gitignore ignores:$every"
    EVERY_ROW=1
    return 0
  fi
  [ -z "$drift" ] || echo "check.sh: reads record of ${commit:0:10}: the change from it to ${CHANGED_BASE:0:10}: ${drift% *} path(s), ${drift#* } added"
  if [ -n "$drift_new" ]; then
    local n_new n_named n_rows
    read -r n_new n_named n_rows <<<"$drift_new"
    echo "check.sh: reads record of ${commit:0:10}: $n_new path(s) of the change are new since it; $n_named file(s) changed since it name one: their $n_rows reader row(s) run"
  fi
  echo "check.sh: reads record of ${commit:0:10}: ${#READ_VALID[@]} row(s) answer by what they read, ${#READ_WANT[@]} of them reached; ${wide} added path(s) cargo would find as a target"
}
# 0 when the row with this label and command runs for a change of this
# script: its definition changed, or its program reads tools/check.sh (a
# script its command names, a .sh or .py file or an executable one, that
# names check.sh on a line that is not a comment). A C source the command
# compiles names check.sh in its comments only, and reads nothing.
script_row_wanted() {
  local label=$1 w
  shift
  [ -n "$SCRIPT_ROWS" ] || return 1
  grep -qxF -- "$label" "$SCRIPT_ROWS" && return 0
  for w in "$@"; do
    case "$w" in *.sh | *.py) ;; */*) [ -x "$w" ] || continue ;; *) continue ;; esac
    [ -f "$w" ] && grep -qE '^[[:space:]]*[^#[:space:]].*(^|[^A-Za-z0-9_.-])check\.sh' -- "$w" && return 0
  done
  return 1
}
TEST_TARGETS=
TESTS_NARROW=0
# The targets of tests/ whose test code the change adds or edits (issue
# #25448): the row order_row runs each of them again in other orders
# (tools/gate/order.sh).
# A test's outcome can depend on the tests that ran before it in the same
# process, or beside it on other threads; the row's own run tries one
# order. Issue #25433: a
# GL context inherited the render-target marks of the context that had its
# slot before, and a test pinned the value that leak gave in libtest's
# fixed order. The targets are those tools/check_tests_reach.py says the
# changed paths of tests/ reach; when it cannot tell (ALL, WIDEN), the root
# files the change edits. Paths of tests/ in other crates of the workspace
# are not looked at.
ORDER_TARGETS=
ORDER_MODE=once
order_targets_of_change() {
  local paths p t
  paths=$(for p in $changed_paths; do case "$p" in tests/*.rs) [ -f "$p" ] && echo "$p" ;; esac; done)
  [ -n "$paths" ] || return 0
  # shellcheck disable=SC2086  # the paths are words
  t=$(python3 -I tools/check_tests_reach.py $paths 2>/dev/null) || t=ALL
  case "$t" in
  ALL | WIDEN | "") t=$(printf '%s\n' $paths | sed -nE 's#^tests/([^/]+)\.rs$#\1#p; s#^tests/([^/]+)/main\.rs$#\1#p') ;;
  esac
  ORDER_TARGETS=$(printf '%s\n' $t | grep . | sort -u | tr '\n' ' ')
}
# paths_since <commit>: the paths of the change from <commit> to the work
# tree. --no-renames: a moved file is its old path removed and its new one
# added; a rename shows only the new path, and the old one's readers would
# not be reached.
paths_since() {
  { git diff --no-renames --name-only "$1" HEAD
    git status --porcelain --no-renames | cut -c4-; } | sort -u | grep .
}
# A change of this script, of one of its parts or of a check.rows file runs the rows whose
# definition it changed, not every row (rows_changed_by_script below); when
# it cannot tell, or the change is outside the row definitions, every row.
defs_re='tools/check\.sh|(.*/)?check\.rows'
# a part of this script is this script (GATE_PARTS)
for gate_file in ${GATE_PARTS[@]+"${GATE_PARTS[@]}"}; do defs_re="$defs_re|${gate_file//./\\.}"; done
if [ -n "$CHANGED_BASE" ]; then
  # YAKOGL_CHECK_PATHS="<path> ..." stands in for the diff (the self-test).
  if [ -n "${YAKOGL_CHECK_PATHS-}" ]; then
    changed_paths=$(printf '%s\n' $YAKOGL_CHECK_PATHS)
  else
    changed_paths=$(paths_since "$CHANGED_BASE")
  fi
  defs_every=0
  if grep -qxE "$defs_re" <<<"$changed_paths" && ! rows_changed_by_script; then
    defs_every=1
  fi
  # The targets of tests/ the changed paths there reach, for the rows the
  # change reaches only through them (READ_TESTS): such a row runs those
  # targets alone. ALL or WIDEN (tools/check_tests_reach.py cannot tell, or
  # a reader outside tests/ reads a changed file): no row is narrowed. Not
  # asked when every row runs whole anyway: the script's own change says so,
  # or no record answers.
  # shellcheck disable=SC2086  # the paths are words
  tests_paths=$(printf '%s\n' $changed_paths | grep '^tests/')
  if [ -n "$tests_paths" ] && [ "$defs_every" -eq 0 ] && reads_stale; then
    # shellcheck disable=SC2086  # the paths are words
    TEST_TARGETS=$(python3 -I tools/check_tests_reach.py $tests_paths 2>/dev/null) || TEST_TARGETS=ALL
    case "$TEST_TARGETS" in
    ALL | WIDEN | "") TEST_TARGETS= ;;
    *) TEST_TARGETS=$(printf '%s\n' $TEST_TARGETS | sort -u | tr '\n' ' '); TESTS_NARROW=1 ;;
    esac
  fi
  order_targets_of_change
  echo "check.sh: --changed $CHANGED_BASE: $(printf '%s\n' "$changed_paths" | grep -c .) path(s)"
  [ -n "$ORDER_TARGETS" ] && echo "check.sh: order runs (order_row, one binary a target) for the targets of tests/ the change edits: ${ORDER_TARGETS% }"
  [ -n "$TEST_TARGETS" ] && echo "check.sh: tests/ targets the change reaches: ${TEST_TARGETS% }"
  if [ -n "$SCRIPT_ROWS" ]; then
    # why: the change's paths of the gate, none of them outside the rows'
    # definitions; the rows it leaves out run in the nightly (docs/ci.md)
    echo "check.sh: tools/check.sh and the check.rows files changed the definition of $(grep -c . "$SCRIPT_ROWS") row(s) (only row definitions changed in: $(grep -xE "$defs_re" <<<"$changed_paths" | tr '\n' ' ' | sed 's/ $//'); a row it neither changed nor reaches runs in the nightly); they run, with the rows whose program reads tools/check.sh:"
    sed 's/^/      changed: /' "$SCRIPT_ROWS"
  fi
  if [ "$defs_every" -eq 1 ]; then
    EVERY_ROW=1
  else
    reads_plan
  fi
fi
# YAKOGL_CHECK_ORDER_BASE=<commit> (gate.yml's run of every row on main, from
# tools/ci/push_range.py --nightly): the commit of the last finished such run.
# A --changed run orders an edited target in one feature set; this run does
# it in the others, for the targets edited since that commit. Set but empty,
# or no ancestor of HEAD here: which run was the last is not known, and the
# targets edited on main in the ORDER_BACK_DAYS days before HEAD are taken,
# with a line that says so. Unset (a run by hand): no order run.
ORDER_BACK_DAYS=2
order_targets_since_nightly() {
  local base=$1 t
  if [ -z "$base" ] || ! git merge-base --is-ancestor "$base" HEAD 2>/dev/null; then
    t=$(git show -s --format=%ct HEAD)
    base=$(git rev-list -1 --first-parent --before="$((t - ORDER_BACK_DAYS * 86400))" HEAD)
    # a history shorter than that: its first commit
    [ -n "$base" ] || base=$(git rev-list --max-parents=0 HEAD | tail -1)
    echo "check.sh: order runs: the last finished run of every row on main is not known ('$1'): the targets edited in the last $ORDER_BACK_DAYS days (since ${base:0:10}) are taken; one edited before that, after that run, is NOT run in other orders in its other feature sets"
  fi
  if [ -n "${YAKOGL_CHECK_PATHS-}" ]; then
    changed_paths=$(printf '%s\n' $YAKOGL_CHECK_PATHS)
  else
    changed_paths=$(paths_since "$base")
  fi
  order_targets_of_change
  echo "check.sh: order runs (order_row, the binaries the push runs left) for the targets of tests/ edited since ${base:0:10}: ${ORDER_TARGETS:-none}"
}
if [ -z "$CHANGED_BASE" ] && [ -n "${YAKOGL_CHECK_ORDER_BASE+x}" ]; then
  ORDER_MODE=others
  order_targets_since_nightly "$YAKOGL_CHECK_ORDER_BASE"
fi
unset YAKOGL_CHECK_ORDER_BASE
# The record chose this run's rows, above. A check.sh that a row starts (a
# self-test, on a tree and a change of its own) reads one only when its row
# gives it one.
unset YAKOGL_CHECK_READS YAKOGL_CHECK_READS_SCRIPT
