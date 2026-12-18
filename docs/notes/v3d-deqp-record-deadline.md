<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The V3D deqp image's photo deadline and the UART tally

The V3D deqp image (`driver/samples/zephyr/deqp/src/v3d_board.c`, the Pi 4's
and the reTerminal's; the Pi 5's includes it) prints its record on the screen
at the end of the run, or at the photo deadline
(`CONFIG_V3D_DEQP_LIFETIME_S - CONFIG_V3D_DEQP_PHOTO_S` after boot) when the
run is still going. The record is only for the screen. The tally of a board
run is read from the UART: dEQP's result line (`deqp: <Status> <case>`) and
the image's own `v3d_deqp: case #N <letter> ... <case>` line after it.
`tools/cts/deqp-uart-tally.py` treats a result line whose case name is on no
case line as damaged (the capture spliced two lines) and leaves it out, and
`tools/cts/slices.py cases` keeps only the cases the tally keeps.

## What the code relies on

- After the record, the screen stays as it is, but the tally goes on: the run
  keeps going until it ends or the watchdog resets the board, and each result
  line still gets its case line on the UART (`tap()`, `TAP_FROZEN`).
- The deadline does not print the record itself. It sets a flag, and the
  record is printed at the end of the next line, by the thread that printed
  that line, so the record never cuts a result line or a case line on the
  UART. If no line ends within `DEADLINE_LINE_WAIT_MS` (5 s), for example
  when a job hangs, the work queue prints the record.
- `driver/samples/zephyr/deqp/test/v3d_board_tap_mock.c` checks both rules
  on the host against `v3d_board.c` included unchanged (its row is in
  `driver/samples/zephyr/deqp/test/check.rows`).

## Why

Before this change, the image stopped its case lines when it took the record
(`TAP_FROZEN` returned before the tally). The deadline also printed the
record from the work queue while the dEQP thread was writing a case line, so
the record could cut that line. Image S1 (`dEQP-GLES2.functional.shaders.operator.*`)
on the reTerminal runs past the deadline: in both
`tools/cts/log/2026-12-15-reterminal-gles2-59697b9e/` and
`tools/cts/log/2026-12-16-reterminal-gles2-2bdda075/`, dEQP gave every case a
result, but the `unary_operator.pre_increment_*` cases after the record had
no case line. They were therefore missing from `cases.tsv` (they had no
result in the slice).
