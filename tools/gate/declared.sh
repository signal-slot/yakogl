# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# declared_rows: the rows the check.rows files, the scripts' headers, the
# test files and the self-tests declare, each planned as a step from the
# fields of its line. A part of tools/check.sh, loaded among its rows.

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
#
# A scope of `@path` is the scopes of the declaring path by this script's
# map of paths (scopes_of), `tools` where the path reaches every row: the
# self-tests' rows (the caller has loaded the paths' claims).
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
    if [ "${block[3]}" = @path ]; then
      scopes_of "${block[1]}"
      [ "$SCOPES_OF" != all ] || SCOPES_OF=tools
      # shellcheck disable=SC2086  # a path may have two scopes, one word each
      scope $SCOPES_OF
    else
      scope "${block[3]}"
    fi
    # the root test targets the row runs (`tests:`): a change confined to
    # tests/ that reaches one reaches the row, or its gap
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
    [ -z "${block[13]}" ] || reads "${block[1]}" "${block[13]}"
    [ -z "${block[4]}" ] || uses "${block[4]}"
    [ -z "${block[5]}" ] || rowkey "${block[5]}"
    [ -z "${block[6]}" ] || needs "${block[6]}" "${block[7]}"
    [ -z "${block[10]}" ] || weight "${block[10]}"
    # The word `@same-ran` (a whole-suite row's `cargo_test --leave
    # @same-ran`, tests/check.rows) is the targets of tests/ whose code is the
    # same in every feature set that a CONFIGS row of this run builds and
    # runs (SAME_RAN, final here: the CONFIGS loop is above). Put in as the
    # row's word here, not read by cargo_test, so only these rows' definitions
    # hold it. Empty in the prove mode (the run on main): nothing is left out.
    # `$NAME` in a word is the gate's path of that name (ROW_PATHS).
    for block_w in "${!block[@]}"; do
      [ "$block_w" -ge 14 ] || continue
      [ "${block[$block_w]}" != @same-ran ] || block[block_w]=${SAME_RAN% }
      row_paths "${block[$block_w]}"
      block[block_w]=$ROW_PATHS_OUT
    done
    step "${block[2]}" "${block[@]:14}"
  done <<< "$1"
}
