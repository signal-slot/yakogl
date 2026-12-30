# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Which rows of the plan run: the rows the change reaches, the clippy rows
# left to the nightly, --only, and the row that is skipped. A part of
# tools/check.sh.

# A row's marks: `local` puts it in the --local set (scope local). A
# change reaches a row by the reads record (change.sh, reads_plan).
ROW_SCOPES=
ROW_TESTS=
scope() { ROW_SCOPES="$*"; }
# tests_row <target>...: the next row runs those root integration test
# targets (tests/<target>.rs) from a function, so `step` cannot see a
# `--test` in its arguments. A step also reads its own `--test <name>`.
tests_row() { ROW_TESTS="$*"; }
# tests_narrow_row <label>: 0 when the change reaches the row <label> only
# through the paths of tests/ (READ_TESTS) and the targets they reach are
# known (TESTS_NARROW): it runs just those targets.
tests_narrow_row() {
  [ "$TESTS_NARROW" -eq 1 ] && [ "$EVERY_ROW" -eq 0 ] && [ -n "${READ_TESTS[$1]+x}" ]
}
# tests_narrow_pick <features>: what a whole-suite row in that feature set
# runs when tests_narrow_row says it narrows. NARROW_PICK: a `--test
# <target>` for each target the change reaches (TEST_TARGETS) that holds
# code in the set (tools/check_live_tests.py; when it cannot tell, every
# one) and that no earlier row of the run ran to the same code (SAME_RAN).
# NARROW_NONE: when there is none, the line the row prints instead.
NARROW_PICK=()
NARROW_NONE=
tests_narrow_pick() {
  local t empty left_same=0
  NARROW_PICK=()
  NARROW_NONE=
  empty=$(python3 -I tools/check_live_tests.py --split --no-default-features "$1" 2>/dev/null | sed -n 's/^empty //p' | tr '\n' ' ')
  for t in $TEST_TARGETS; do
    case " $SAME_RAN " in *" $t "*) left_same=1; continue ;; esac
    case " $empty " in *" $t "*) ;; *) NARROW_PICK+=(--test "$t") ;; esac
  done
  [ "${#NARROW_PICK[@]}" -eq 0 ] || return 0
  if [ "$left_same" -eq 1 ]; then
    NARROW_NONE="none of the targets the change reaches holds code in $1 that an earlier row did not run (tools/check_live_tests.py; --same: ${SAME_RAN% }): ${TEST_TARGETS% }"
  else
    NARROW_NONE="none of the targets the change reaches holds code in $1 (tools/check_live_tests.py): ${TEST_TARGETS% }"
  fi
}
# 0 when the row <label> (the current step's, or a gap's) is selected: every
# row without --changed; with it, a row the reads record does not answer
# for (no record, or not for this row: a new row, one whose definition
# changed, one that failed or was not traced) and a row the change reaches
# by what it read. When that is every row, --local keeps the rows marked
# `local`.
wanted() {
  local l=${1-${label-}}
  if [ -n "$CHANGED_BASE" ] && [ "$EVERY_ROW" -eq 1 ] && [ "$LOCAL" -eq 1 ]; then
    case " $ROW_SCOPES " in *" local "*) return 0 ;; *) return 1 ;; esac
  fi
  [ -n "$CHANGED_BASE" ] && [ "$EVERY_ROW" -eq 0 ] && [ -n "$l" ] || return 0
  [ -n "${READ_VALID[$l]+x}" ] || return 0
  [ -n "${READ_WANT[$l]+x}" ]
}
skips=0
rows_cached=0
# --no-clippy: a clippy row (its label starts with "clippy") is left out by
# choice, for the nightly gate to run. It is counted apart, never as a skip
# of the change and never as a gap.
clippy_left_n=0
is_clippy_row() {
  [ "$NO_CLIPPY" -eq 1 ] && [[ "$1" == "clippy "* ]]
}
clippy_left() {
  local text
  printf -v text '\033[2mleft  %s (clippy: left to the nightly)\033[0m' "$*"
  queue_line "$text"
  clippy_left_n=$((clippy_left_n + 1))
}
# --only <ERE>: a row the mode selects whose title does not match is left
# out by choice, counted apart like the clippy rows above.
only_left_n=0
only_left() {
  [ -n "$ONLY" ] && ! [[ "$1" =~ $ONLY ]] || return 1
  only_mark "$1"
}
only_mark() {
  queue_line "$(printf '\033[2mleft  %s (--only)\033[0m' "$1")"
  only_left_n=$((only_left_n + 1))
}
# --until <T>: a row the mode selects that would start at or after T is
# left out, counted apart (until_left_n). It is not run, so it is not a
# pass: summary exits 3 when it is the only reason the run is not clean.
# Time only moves on, so every row after it in the script's order is left
# out too, and no row that started reads a lane such a row writes.
until_left_n=0
until_passed() {
  [ -n "$UNTIL" ] && [ "$EPOCHSECONDS" -ge "$UNTIL" ]
}
until_mark() {
  queue_line "$(printf '\033[33mleft  %s (not started: --until passed; not run, not a pass)\033[0m' "$1")"
  until_left_n=$((until_left_n + 1))
}
# --stop-at-failure: a row the mode selects that would start after a row
# has failed is left out, counted apart (stop_left_n). A failed row is one
# whose verdict is a failure or warnings (run_row leaves $ROWS/failed when
# it writes such a verdict, before the row's process ends); a gap is not
# one. As with --until, every later row in the script's order is left out
# too, so no row that started reads a lane such a row writes. The run is
# red by the failed row, and the rows left are not a pass.
stop_left_n=0
failure_seen() {
  [ "$STOP_AT_FAILURE" -eq 1 ] && [ -e "$ROWS/failed" ]
}
stop_mark() {
  queue_line "$(printf '\033[33mleft  %s (not started: a row failed, --stop-at-failure; not run, not a pass)\033[0m' "$1")"
  stop_left_n=$((stop_left_n + 1))
}
# not_started <label>: 0 when the row is left out by --until or
# --stop-at-failure, with its line queued.
not_started() {
  if until_passed; then until_mark "$1"; return 0; fi
  if failure_seen; then stop_mark "$1"; return 0; fi
  return 1
}
skip() {
  local text
  printf -v text '\033[2mskip  %s\033[0m' "$*"
  queue_line "$text"
  skips=$((skips + 1))
}
