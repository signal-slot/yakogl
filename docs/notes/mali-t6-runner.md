<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# NanoPC-T6 dEQP-GLES2 whole-tree runner: the unattended recipe

The runner is `tools/cts/t6-deqp-images.sh --run`. It runs the dEQP-GLES2
tree (`tools/cts/mali-gles2-tree.txt`, one Zephyr image per row) on the
NanoPC-T6 (RK3588, Mali-G610) through `tools/board.sh nanopc-t6 tree`. The
method and the counts of a run are in `tools/cts/RESULTS.md` and
`tools/cts/STATUS.md`; this note says how to start the runner with nobody at
the board. Environment names only: no address, port or device path belongs in
a file or a commit.

## Environment (names)

| name | what |
|---|---|
| `BOARD_HOST` | the board's ssh login; else `RESOURCE_NANOPC_T6_SSH` (lease of `target:nanopc-t6`) |
| `T6_CONSOLE_CMD` | a shell command whose stdout is the console's bytes; one session for the whole tree through `t6-console-pty.py` (read only) |
| `T6_UART`, `BOARD_UART` | a tty, or `rfc2217://<host>:<port>`, opened per row |
| `RESOURCE_NANOPC_T6_CONSOLE_HOST`, `_PORT` (or `RESOURCE_SERIAL_NANOPC_T6_HOST`, `_PORT`; prefix `T6_CONSOLE_LEASE`) | the lease of `target:nanopc-t6-console` (resource `serial-nanopc-t6`), taken as `rfc2217://` |
| `T6_ROW_TIMEOUT` | seconds a row may run before the runner stops the tree (default 3600) |
| `T6_ROW_POLL` | seconds between the runner's checks (default 2) |
| `T6_HAND` | legacy: the name of a person at the power switch; the run is then attended |

The first console source set wins in the order of the table. Two (a command
and a tty) are refused. Nothing is printed of a value, only which name it came
from.

## Start

```sh
tools/cts/t6-deqp-images.sh --plan  tools/cts/mali-gles2-tree.txt <img-dir>   # check the build environment
tools/cts/t6-deqp-images.sh         tools/cts/mali-gles2-tree.txt <img-dir>   # build the images
tools/cts/t6-deqp-images.sh --run   tools/cts/mali-gles2-tree.txt <img-dir> \
    records/nanopc-t6/<YYYYMMDD-HHMM>-<name>-<sha8>      # whole tree, unattended
```

`<out-dir>` is the tree's record directory (`records/` is gitignored; any other path inside a
checkout is refused unless git ignores it). Unattended is the
default: `--unattended` and `T6_UNATTENDED=1` say the same, and `T6_HAND`
is needed only to run attended as before (a hang then waits for that person).
`--dry-run` shows what would run and touches nothing.

## What each row leaves

Per row, `<out-dir>/<YYYYMMDD-HHMM>-<label>-<sha8>/` holds `uart.log` (the
row's full console, read only from before the jump until the board is back),
`linux-before.dmesg-w`, `linux-after.dmesg`, `record.txt`, `meta.txt`,
`INDEX.txt` and `console-verdict.txt`. The runner's lines are also in
`<out-dir>/run-<date>.log`.

`tools/cts/t6-console-verdict.py <uart.log>` judges a row from its console
text alone (no board). One line, `verdict=<v> ...`, and an exit code:

| verdict | rc | console |
|---|---|---|
| `pass` | 0 | a start line (`T6:A`/`T6:B`, `*** Booting Zephyr`, `deqp:` lines) and dEQP's `deqp: summary:` line |
| `reset` | 3 | started, then `PSCI SYSTEM_RESET`, a bootloader banner or a WDT0 line, no summary |
| `crash` | 4 | started, then `ZEPHYR FATAL ERROR`, no summary |
| `timeout` | 5 | started, never ended (a hang); with `--timeout S --elapsed E` and `E < S` it is `running` (7) |
| `noboot` | 6 | no start line: the image never ran or the wire is dead |

`last_case=` names the case in progress for reset, crash and timeout.
Host test: `tools/cts/cts-selftest.sh` checks 20c (runner on a fake console
and a fake `board.sh`) and 20d (the verdict on synthetic transcripts).

## Stops and the end

A row the board does not bring back (rc 5), a refused row (rc 3, e.g. a busy
console adapter or a board that does not answer) or a row longer than
`T6_ROW_TIMEOUT` (rc 124, `ROW-TIMEOUT.txt`) stops the tree there:
nothing keeps booting. `<out-dir>/INCOMPLETE.txt` names the row and the
reason, the rows incomplete, the rows left and the resume command. The same
command resumes: finished rows are skipped, and so is an incomplete row until
its directory is moved out of `<out-dir>`.

A finished run prints, after board.sh's per-row `=== <label> rc=0` lines,

```
t6-deqp-images: --run: console verdicts of N row(s) (...): pass=N ...
t6-deqp-images: --run: the tree is complete: every row of <out-dir>/tree.txt has its record
```

and removes `INCOMPLETE.txt`; `console-verdicts.txt` lists one line per row.
The exit code is board.sh's (0 for a complete tree). The tally of the cases
is then `tools/board.sh nanopc-t6 tree`'s own and the RESULTS.md/STATUS.md
method; this note changes neither.

## Limits

The board has no remote power control. A row that hangs leaves the board
where the image left it until WDT0 resets it or its power is cut; the stop
says so. Check that it answers over ssh before resuming.
