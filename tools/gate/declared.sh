# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# declared_rows: the rows the check.rows files, the scripts' headers, the
# test files and the self-tests declare, each planned as a step from the
# fields of its line. A part of tools/check.sh, loaded among its rows.

# narrow_whole_suite: `block`, a declared row that runs every target of
# tests/ (its command has the words `@same-ran` and `--tests`), when the
# change reaches the row only through tests/ (tests_narrow_row): the
# targets the change reaches in place of `--tests`, as the CONFIGS rows run
# them, or the line that none holds code in the row's feature set
# (tests_narrow_pick, which leaves out those of `@same-ran` too). Any other
# row, and every row when the change is wider, stays as declared.
#
# The full row says nothing of a target that holds no test in its feature set
# (each of its tests has a cfg of its own, or check_live_tests.py cannot
# read the set), but cargo_test fails a row that names one. So the targets
# the change picked, which the row's declaration does not name, are given as
# ones that may be empty (YAKOGL_CHECK_ZERO_TESTS_OK).
narrow_whole_suite() {
  local w prev= feats=
  local -a words=()
  case " ${block[*]:13} " in *" @same-ran "*) ;; *) return 0 ;; esac
  case " ${block[*]:13} " in *" --tests "*) ;; *) return 0 ;; esac
  tests_narrow_row "${block[2]}" || return 0
  for w in "${block[@]:13}"; do
    [ "$prev" != --features ] || feats=$w
    prev=$w
  done
  tests_narrow_pick "$feats"
  if [ -n "$NARROW_NONE" ]; then
    block=("${block[@]:0:13}" echo "$NARROW_NONE")
    return 0
  fi
  for w in "${block[@]:14}"; do
    case "$w" in
    --leave | @same-ran) ;;
    --tests) words+=("${NARROW_PICK[@]}") ;;
    *) words+=("$w") ;;
    esac
  done
  prev=" ${NARROW_PICK[*]}"
  prev=${prev# --test }
  block=("${block[@]:0:14}" env "YAKOGL_CHECK_ZERO_TESTS_OK=${prev// --test / }" "${words[@]}")
}

# The rows the check.rows files and the scripts' headers declare (`row:`,
# `run:` and the scope, lanes, input key, needed file and weight in the pool
# of its block;
# tools/check_rows.py --blocks, issue #25328): a row that runs one script in
# that script's header (`# gate-row:` lines; a row whose check is more than
# one command is a script of its own under tools/gate/rows/), another in the
# check.rows of the directory of what it checks. So a row is added, changed or removed
# beside what it runs, and a helper the row needs is a script beside it. A change of a check.rows file runs the rows
# whose block it changed (rows_changed_by_script). When the collector
# refuses the tree, it runs as a row of its own: red, with its reasons.
# A row of the zephyr kind (first field `zephyr`) is not run here: it runs
# with the zephyr rows, at the end of the ZEPHYR_WS branch below.
#
# A row with `quick: no` is not in --quick. A header row with `gap-unless:
# <command>` is planned when the command exits 0; otherwise it is a gap whose
# text is what the command printed, never a pass. A block with `rows-from:
# <command>` comes here as the rows check_rows.py made of the command's words
# (the cts-selftest.sh checks). A row made for the readers of a lane
# (`for:<lane>`) is planned by its first reader (FOR_READERS), not here.
# declared_rows <lines of --blocks>: plan them.
declared_rows() {
  while IFS=$'\x1f' read -r -a block; do
    [ "${block[0]-}" = row ] || continue
    [ "$QUICK" -eq 0 ] || [ "${block[9]}" != no ] || continue
    # `plan-if:`: the row is there when the command exits 0
    if [ -n "${block[12]}" ]; then
      read -r -a plan_if <<< "${block[12]}"
      "${plan_if[@]}" >/dev/null 2>&1 || continue
    fi
    scope "${block[3]}"
    # the root test targets the row runs (`tests:`)
    # shellcheck disable=SC2086  # the targets are words
    [ -z "${block[11]}" ] || tests_row ${block[11]}
    if [ -n "${block[8]}" ]; then
      read -r -a gap_unless <<< "${block[8]}"
      if ! gap_text=$("${gap_unless[@]}" 2>/dev/null); then
        gap "${gap_text:-${block[2]}: '${block[8]}' failed and printed no reason}"
        tests_row
        continue
      fi
    fi
    [ -z "${block[4]}" ] || uses "${block[4]}"
    [ -z "${block[5]}" ] || rowkey "${block[5]}"
    [ -z "${block[6]}" ] || needs "${block[6]}" "${block[7]}"
    [ -z "${block[10]}" ] || weight "${block[10]}"
    narrow_whole_suite
    # The word `@same-ran` (a whole-suite row's `cargo_test --leave
    # @same-ran`, tests/check.rows) is the targets of tests/ whose code is the
    # same in every feature set that a CONFIGS row of this run builds and
    # runs (SAME_RAN, final here: the CONFIGS loop is above). Put in as the
    # row's word here, not read by cargo_test, so only these rows' definitions
    # hold it. Empty in the prove mode (the run on main): nothing is left out.
    # `$NAME` in a word is the gate's path of that name (ROW_PATHS).
    for block_w in "${!block[@]}"; do
      [ "$block_w" -ge 13 ] || continue
      [ "${block[$block_w]}" != @same-ran ] || block[block_w]=${SAME_RAN% }
      row_paths "${block[$block_w]}"
      block[block_w]=$ROW_PATHS_OUT
    done
    step "${block[2]}" "${block[@]:13}"
  done <<< "$1"
}
