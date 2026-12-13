# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Which rows of the plan run: a row's scopes and test targets against
# the change's, the clippy rows left to the nightly, --only, and the row
# that is skipped. A part of tools/check.sh.

ROW_SCOPES=all
ROW_TESTS=
scope() { ROW_SCOPES="$*"; }
# reads <declaring path> <globs> [<label>]: the next row declares the
# tracked files its command reads (`reads:`, tools/check_rows.py); run_row
# traces it and fails it on a read the globs do not match
# (tools/check_reads.py check-row). With <label>, the row's label, for the
# gap the row is when it cannot run (wanted() outside step).
ROW_READS=
ROW_READS_AT=
ROW_READS_LABEL=
RUN_READS=
RUN_READS_AT=
reads() { ROW_READS_AT=$1; ROW_READS=$2; ROW_READS_LABEL=${3-}; }
# READS_REACHED[<label>]: the rows that declare their reads and read a
# changed path (tools/check_reads.py reached), for each list of rows as it
# is planned (reads_reached_add <lines of --blocks>).
declare -A READS_REACHED=()
reads_reached_add() {
  local l
  [ -n "$CHANGED_BASE" ] && [ -n "${changed_paths-}" ] || return 0
  # shellcheck disable=SC2086  # the paths are words
  while IFS= read -r l; do
    READS_REACHED[$l]=1
  done < <(cut -d$'\x1f' -f3,14 <<< "$1" | grep -v $'\x1f$' | python3 -I tools/check_reads.py reached $changed_paths)
}
# tests_row <target>...: the next row runs those root integration test
# targets (tests/<target>.rs) from a function, so `step` cannot see a
# `--test` in its arguments. A step also reads its own `--test <name>`.
tests_row() { ROW_TESTS="$*"; }
# 0 when the row under the current `scope` line is wanted only for the
# `tests` scope with a narrowed target list: it runs just those targets.
tests_narrow_row() {
  local s
  [ "$TESTS_NARROW" -eq 1 ] || return 1
  for s in $ROW_SCOPES; do
    [ "$s" = tests ] && continue
    case "$s" in all | local) return 1 ;; esac
    case " $SCOPES " in *" $s "*) return 1 ;; esac
  done
  return 0
}
# 0 when the rows under the current `scope` line are selected.
wanted() {
  local s r=$ROW_READS l=$ROW_READS_LABEL
  # in step, the row's own (its locals)
  [ -z "${row_reads+x}" ] || { r=$row_reads l=${label-}; }
  # a row that declares its reads (a script row): every row of a run
  # without --changed, every row when the gate's machinery changed (GATE_ALL),
  # else the rows that read a changed path. Its scopes, the claims and the
  # reads record do not reach it; a change of its definition does
  # (script_row_wanted). Under --local, a change that reaches every row
  # runs the local set (its scope `local`), as for every row.
  if [ -n "$r" ]; then
    if [ "$SCOPES" = all ] && [ "$LOCAL" -eq 1 ]; then
      case " $ROW_SCOPES " in *" local "*) return 0 ;; esac
      return 1
    fi
    [ -z "$CHANGED_BASE" ] || [ "$GATE_ALL" -eq 1 ] || [ -n "${READS_REACHED[$l]+x}" ]
    return
  fi
  # a row the reads record answers for: what it read, and the added paths
  # the record cannot answer for
  if [ -n "${label-}" ] && [ -n "${READ_VALID[$label]+x}" ]; then
    [ -n "${READ_WANT[$label]+x}" ] && return 0
    [ "$SCOPES_WIDE" = all ] && return 0
    for s in $ROW_SCOPES; do
      # `all` rows are reached by any such path, as before
      [ "$s" = all ] && [ -n "$SCOPES_WIDE" ] && return 0
      case " $SCOPES_WIDE " in *" $s "*) return 0 ;; esac
    done
    if [ -n "$ROW_TESTS" ] && [ -n "$TESTS_WIDE" ]; then
      [ "$TESTS_WIDE" = ALL ] && return 0
      for s in $ROW_TESTS; do case " $TESTS_WIDE " in *" $s "*) return 0 ;; esac; done
    fi
    return 1
  fi
  if [ "$SCOPES" = all ]; then
    [ "$LOCAL" -eq 0 ] && return 0
    for s in $ROW_SCOPES; do [ "$s" = local ] && return 0; done
    return 1
  fi
  # a row that runs target <t> of tests/ is wanted when the change reaches <t>
  if [ -n "$ROW_TESTS" ] && [ -n "$TEST_TARGETS" ]; then
    [ "$TEST_TARGETS" = ALL ] && return 0
    for s in $ROW_TESTS; do case " $TEST_TARGETS " in *" $s "*) return 0 ;; esac; done
  fi
  for s in $ROW_SCOPES; do
    [ "$s" = all ] && return 0
    case " $SCOPES " in *" $s "*) return 0 ;; esac
  done
  return 1
}
skips=0
rows_cached=0
# --no-clippy: a clippy row (its label starts with "clippy") is left out by
# choice, for the nightly gate to run. It is counted apart, never as a skip
# of the scope map and never as a gap.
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
skip() {
  local text
  printf -v text '\033[2mskip  %s\033[0m' "$*"
  queue_line "$text"
  skips=$((skips + 1))
}
