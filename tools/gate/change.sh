# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# What a change reaches (--changed, --local): the rows whose definition a
# change of the script or of a check.rows file changed, the rows a reads
# record keeps, the changed claims, the scopes of the changed paths and the
# test targets among them. A part of tools/check.sh, which loads it once
# its arguments are read.

# What a change of this script reaches (issue #25313: 36 of 53 slow every-row
# pull request runs had tools/check.sh among their reasons, 27 as the only
# one). The script is two parts:
#
#   the set-up    everything above the line "# ==== the rows ====" except its
#                 functions: the options, the environment, the pool, the
#                 jobserver, the selection. A change there can reach any row.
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
# check_scope_selftest.sh, check_pool_selftest.sh, check_testcache_selftest.sh,
# check_selftests_selftest.sh, check_live_tests_selftest.py, and any other
# program that names check.sh). Every row runs when the machinery differs,
# when the merge base's script cannot list its rows (from before this rule),
# or when a label is not unique. The nightly run on main runs every row: the
# backstop for what this misses (a script a row runs that reads check.sh
# through another script). tools/check_scope_selftest.sh pins each rule.
#
# The rows the check.rows files and the scripts' headers declare
# (tools/check_rows.py --blocks) are rows of the script too: a change of a
# check.rows file is read as a change of this script is (a script's header
# rows are reached by the scopes of the script's path, which each has). The merge base's script lists its rows with the merge
# base's check.rows files (YAKOGL_CHECK_ROWS_AT), so a row block that was
# added or changed is a row whose definition differs (a row's default scope,
# its directory's claim, is part of its definition). A claim that changed
# reaches what the paths it moved reach (claim_changes, below), not every
# row.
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
# script_rows_changed <base script> <out file> [<commit>]: 0 and the labels
# of the rows whose definition differs between <base script> with the
# check.rows files of <commit> (the work tree's when empty) and this script
# with the work tree's (new rows included) in <out file>; 1 and the reason
# (`every row: ...`) when it cannot tell or the machinery differs.
script_rows_changed() {
  local d base_sh=$1 out=$2 rows_at=${3-} base_defs head_defs quick=() why part
  d=$(mktemp -d "$PWD/build/check/rowdefs.XXXXXX") || return 1
  # the merge base's script is its file and the parts the file loads
  if ! { cat "$base_sh"
    sed -nE "s,$GATE_PART_LINE,\\1,p" "$base_sh" | while IFS= read -r part; do
      YAKOGL_CHECK_ROWS_AT=$rows_at gate_text "$part"
    done; } 2>/dev/null | grep -q 'YAKOGL_CHECK_ROW_DEFS'; then
    rm -rf "$d"
    echo "      every row: tools/check.sh (the merge base's script cannot list its row definitions)"
    return 1
  fi
  [ "$QUICK" -eq 0 ] || quick=(--quick)
  # row_defs_of <script> <commit of the check.rows files, or empty>
  row_defs_of() {
    env -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_ROWS_AT="$2" YAKOGL_CHECK_ROW_DEFS=1 YAKOGL_CHECK_ROOT="$PWD" \
      bash "$1" ${quick[@]+"${quick[@]}"} 2>/dev/null | grep -E $'^(rowdef|machinery)\t'
  }
  # the two at once: each takes about 7 s
  row_defs_of "$base_sh" "$rows_at" > "$d/base" &
  row_defs_of "$PWD/tools/check.sh" "" > "$d/head" || { wait; rm -rf "$d"; echo "      every row: tools/check.sh (this script did not list its row definitions)"; return 1; }
  wait $! || { rm -rf "$d"; echo "      every row: tools/check.sh (the merge base's script did not list its row definitions)"; return 1; }
  base_defs=$(cat "$d/base") head_defs=$(cat "$d/head")
  rm -rf "$d"
  if ! grep -q $'^machinery\tsetup\t' <<<"$head_defs" || ! grep -q $'^machinery\tsetup\t' <<<"$base_defs"; then
    echo "      every row: tools/check.sh (a script's list of row definitions is incomplete)"
    return 1
  fi
  why=$(diff <(printf '%s\n' "$base_defs" | grep $'^machinery\t' | sort) <(printf '%s\n' "$head_defs" | grep $'^machinery\t' | sort) |
    sed -n 's/^[<>] machinery\t\([^\t]*\)\t.*/\1/p' | sort -u | tr '\n' ' ')
  if [ -n "$why" ]; then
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
# the record answers for (READ_VALID) is reached by what it read
# (READ_WANT), not by its scopes; any other row by its scopes, as before.
# A row's record does not answer when the row is not in it (new, failed,
# a gap, or its reads were not all seen), when its definition differs
# from the record's commit's script (script_rows_changed; when the
# machinery differs, no record answers), or when the change from the
# record's commit to the merge base reaches it (it may read other files
# now). A new path reaches the rows that list its directory or looked for
# it by name (tools/check_reads.py plan). An added path the record cannot
# answer for (a target cargo would find, a path .gitignore ignores) reaches
# by its scopes every row, recorded or not (SCOPES_WIDE), and a row that
# runs a tests/ target the path reaches (TESTS_WIDE, check_tests_reach.py).
declare -A READ_VALID=() READ_WANT=()
SCOPES_WIDE=
TESTS_WIDE=
reads_plan() {
  local commit base_sh stale line wide=() why drift=
  commit=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["commit"])' "$YAKOGL_CHECK_READS" 2>/dev/null)
  if [ -z "$commit" ] || ! git cat-file -e "$commit^{commit}" 2>/dev/null; then
    echo "check.sh: reads record $YAKOGL_CHECK_READS: unreadable, or its commit is not here: every row by its scopes"
    return 0
  fi
  base_sh=$(mktemp "$PWD/build/check/reads-check.XXXXXX") || return 0
  stale=$base_sh.stale
  # YAKOGL_CHECK_READS_SCRIPT=<file> stands in for the record's script (the
  # self-test, which records on a tree that is not committed), with the work
  # tree's check.rows files; else the record's commit's script and files
  local rows_at=$commit
  [ -z "${YAKOGL_CHECK_READS_SCRIPT-}" ] || rows_at=
  if ! { if [ -n "${YAKOGL_CHECK_READS_SCRIPT-}" ]; then cat "$YAKOGL_CHECK_READS_SCRIPT"; else git show "$commit:tools/check.sh"; fi; } > "$base_sh" 2>/dev/null ||
    ! why=$(script_rows_changed "$base_sh" "$stale" "$rows_at"); then
    echo "check.sh: reads record of ${commit:0:10}: not used, every row by its scopes: ${why#*every row: }"
    rm -f "$base_sh" "$stale"
    return 0
  fi
  # shellcheck disable=SC2086  # the paths are words
  while IFS= read -r line; do
    case "$line" in
    "valid "*) READ_VALID[${line#valid }]=1 ;;
    "want "*) READ_WANT[${line#want }]=1 ;;
    "wide "*) wide+=("${line#wide }") ;;
    "drift "*) drift=${line#drift } ;;
    esac
  done < <(python3 -I tools/check_reads.py plan "$YAKOGL_CHECK_READS" "$stale" "$CHANGED_BASE" $changed_paths)
  rm -f "$base_sh" "$stale"
  if [ "${#wide[@]}" -gt 0 ]; then
    owned_scopes_load "${wide[@]}"
    SCOPES_WIDE=$(for line in "${wide[@]}"; do scope_of_path "$line"; done | sort -u | tr '\n' ' ')
    case " $SCOPES_WIDE " in *" all "*) SCOPES_WIDE=all ;; esac
    # the targets of tests/ the wide paths there reach (ALL: every one)
    line=$(for why in "${wide[@]}"; do case "$why" in tests/*) echo "$why" ;; esac; done)
    if [ -n "$line" ]; then
      # shellcheck disable=SC2086  # the paths are words
      TESTS_WIDE=$(python3 -I tools/check_tests_reach.py $line 2>/dev/null) || TESTS_WIDE=ALL
      case "$TESTS_WIDE" in WIDEN) SCOPES_WIDE=all ;; "") TESTS_WIDE=ALL ;; esac
    fi
  fi
  [ -z "$drift" ] || echo "check.sh: reads record of ${commit:0:10}: the change from it to ${CHANGED_BASE:0:10} (${drift% *} path(s)) reaches ${drift#* } recorded row(s); they reach by their scopes"
  echo "check.sh: reads record of ${commit:0:10}: ${#READ_VALID[@]} row(s) answer by what they read, ${#READ_WANT[@]} of them reached; ${#wide[@]} added path(s) it cannot answer for, by their scopes: ${SCOPES_WIDE:-none}${TESTS_WIDE:+; tests/ targets: ${TESTS_WIDE% }}"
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
  # a row that declares its reads is reached by a change of this script
  # when it reads the script (wanted)
  [ -z "${row_reads-}" ] || return 1
  for w in "$@"; do
    case "$w" in *.sh | *.py) ;; */*) [ -x "$w" ] || continue ;; *) continue ;; esac
    [ -f "$w" ] && grep -qE '^[[:space:]]*[^#[:space:]].*(^|[^A-Za-z0-9_.-])check\.sh' -- "$w" && return 0
  done
  return 1
}
# claim_changes: for a change of check.rows files, the tracked paths whose
# scopes differ between the claims of the merge base (ROWS_BASE) and those
# of the work tree, in CLAIM_PATHS, and the scopes they had or have, in
# CLAIM_SCOPES (tools/check_rows.py --claim-changes). Such a path reaches
# what it reached and what it reaches now, as a change of it would: a claim
# added, removed, or a path moved from one claim to another reaches the
# rows of those scopes, and nothing else does. A check.rows file the
# collector refuses, on either side, is every row (CLAIM_SCOPES=all).
CLAIM_PATHS=
CLAIM_SCOPES=
claim_changes() {
  local out
  [ -n "$ROWS_BASE" ] || return 0
  if ! out=$(YAKOGL_CHECK_ROWS_AT= python3 -I tools/check_rows.py --claim-changes "$ROWS_BASE" 2>&1); then
    echo "      every row: a check.rows file is refused, here or at ${ROWS_BASE:0:10}:"
    printf '%s\n' "$out" | sed 's/^/        /'
    CLAIM_SCOPES=all
    return 0
  fi
  CLAIM_PATHS=$(printf '%s\n' "$out" | cut -f1 | grep .)
  CLAIM_SCOPES=$(printf '%s\n' "$out" | cut -f2,3 | tr '\t ' '\n\n' | grep . | sort -u | tr '\n' ' ')
  echo "check.sh: the claims of $(printf '%s\n' "$CLAIM_PATHS" | grep -c .) path(s) changed; they reach the scopes they had and have: ${CLAIM_SCOPES:-none}"
}
SCOPES=all
# 1: the change reaches every row that declares its reads (wanted): this
# script's machinery changed, or what its change reaches cannot be told
GATE_ALL=0
TEST_TARGETS=
TESTS_NARROW=0
# The targets of tests/ whose test code the change adds or edits (issue
# #25448): cargo_test runs each of them again in other orders (order_runs).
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
if [ -n "$CHANGED_BASE" ]; then
  # YAKOGL_CHECK_PATHS="<path> ..." stands in for the diff (the self-test).
  if [ -n "${YAKOGL_CHECK_PATHS-}" ]; then
    changed_paths=$(printf '%s\n' $YAKOGL_CHECK_PATHS)
  else
    # --no-renames: a moved file is its old path removed and its new one
    # added; a rename shows only the new path, and the old one's readers
    # and scopes would not be reached
    changed_paths=$( { git diff --no-renames --name-only "$CHANGED_BASE" HEAD
      git status --porcelain --no-renames | cut -c4-; } | sort -u | grep . )
  fi
  # A change of this script, of one of its parts or of a check.rows file runs the rows whose
  # definition it changed, not every row (rows_changed_by_script below); when
  # it cannot tell, or the change is outside the row definitions (a claim
  # of a check.rows file among them), every row.
  # shellcheck disable=SC2086  # the paths are words
  owned_scopes_load $changed_paths
  scope_paths=$changed_paths
  defs_re='tools/check\.sh|(.*/)?check\.rows'
  # a part of this script is this script (GATE_PARTS)
  for gate_file in ${GATE_PARTS[@]+"${GATE_PARTS[@]}"}; do defs_re="$defs_re|${gate_file//./\\.}"; done
  if grep -qxE "$defs_re" <<<"$changed_paths"; then
    if rows_changed_by_script; then
      scope_paths=$(printf '%s\n' "$changed_paths" | grep -vxE "$defs_re")
      grep -qxE '(.*/)?check\.rows' <<<"$changed_paths" && claim_changes
    else
      GATE_ALL=1
    fi
  fi
  # shellcheck disable=SC2086  # the scopes are words
  SCOPES=$( { for cp in $scope_paths; do scope_of_path "$cp"; done; printf '%s\n' $CLAIM_SCOPES; } | grep . | sort -u | tr '\n' ' ')
  case " $SCOPES " in *" all "*) SCOPES=all ;; esac
  # `tests`: which integration test targets the paths confined to tests/ reach.
  # ALL: cannot tell, every target of the test rows; WIDEN: a reader outside
  # tests/ (a tool, a table proof) reads a changed file, so every row; else
  # the targets. The rules about the text of tests/ are the row `tools   source
  # rules` (tools/source_rules.py, reached by its reads), not a test target; the scan
  # of the whole tree for private values is the row `tools   redaction scan`
  # (tools/release/check.rows, which reads every tracked file: every change reaches it).
  case " $SCOPES " in *" tests "*)
    tests_paths=$(for cp in $changed_paths; do case " $(scope_of_path "$cp") " in *" tests "*) echo "$cp" ;; esac; done
      # a path whose claim changed, as a changed path
      [ -z "$CLAIM_PATHS" ] || YAKOGL_CHECK_ROWS_AT= python3 -I tools/check_rows.py --claim-changes "$ROWS_BASE" 2>/dev/null |
        awk -F'\t' '(" " $2 " " $3 " ") ~ / tests / { print $1 }')
    TEST_TARGETS=$(python3 -I tools/check_tests_reach.py $tests_paths 2>/dev/null) || TEST_TARGETS=ALL
    case "$TEST_TARGETS" in
    WIDEN) SCOPES=all; TEST_TARGETS= ;;
    ALL | "") TEST_TARGETS=ALL ;;
    *) TEST_TARGETS=$(printf '%s\n' $TEST_TARGETS | sort -u | tr '\n' ' '); TESTS_NARROW=1 ;;
    esac ;;
  esac
  order_targets_of_change
  echo "check.sh: --changed $CHANGED_BASE: $(printf '%s\n' "$changed_paths" | grep -c .) path(s), scopes: ${SCOPES:-none}"
  [ -n "$ORDER_TARGETS" ] && echo "check.sh: order runs (cargo_test, order_runs) for the targets of tests/ the change edits: ${ORDER_TARGETS% }"
  if [ "$SCOPES" = all ]; then
    for cp in $scope_paths; do
      case " $(scope_of_path "$cp") " in *" all "*) echo "      every row: $cp" ;; *" tests "*) echo "      every row: $cp (read outside tests/)" ;; esac
    done
  fi
  [ -n "$TEST_TARGETS" ] && echo "check.sh: tests scope: targets ${TEST_TARGETS% }"
  if [ -n "$SCRIPT_ROWS" ]; then
    echo "check.sh: tools/check.sh and the check.rows files changed the definition of $(grep -c . "$SCRIPT_ROWS") row(s); they run, with the rows whose program reads tools/check.sh:"
    sed 's/^/      changed: /' "$SCRIPT_ROWS"
  fi
  [ -n "${YAKOGL_CHECK_READS-}" ] && [ "$LOCAL" -eq 0 ] && reads_plan
fi
# The record chose this run's rows, above. A check.sh that a row starts (a
# self-test, on a tree and a change of its own) reads one only when its row
# gives it one.
unset YAKOGL_CHECK_READS YAKOGL_CHECK_READS_SCRIPT
