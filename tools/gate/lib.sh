# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# What a gate row's script shares with tools/check.sh, which sources this
# file too. A row's script sources it from the top of the checkout (rows run
# there): `. tools/gate/lib.sh`.
#
# run_row exports ROW_SEQ (the row's number) and ROWS_ABS (the run's row
# directory) to the row's command. Outside a gate run both are unset and
# these functions do nothing, so a row's script also runs by hand.

# row_gap: this row could not run (a host input it needs is missing). The
# row's command then exits non-zero (77 by convention): the row is counted
# as a gap, not as a pass and not as a failure of the code. Only the row's
# own command calls it, never a tool that command runs.
row_gap() {
  [ -n "${ROW_SEQ-}" ] && [ -n "${ROWS_ABS-}" ] || return 0
  : > "$ROWS_ABS/$ROW_SEQ.gap"
}

# row_private <dir>...: the directories only this row reads. With
# YAKOGL_CHECK_PRUNE=1, check.sh removes them after the row passed.
row_private() {
  [ -n "${ROW_SEQ-}" ] && [ -n "${ROWS_ABS-}" ] || return 0
  printf '%s\n' "$@" >> "$ROWS_ABS/$ROW_SEQ.prune"
}
