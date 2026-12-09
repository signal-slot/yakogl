<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P: common row GT (gl_test, default case list) at 07d901c6

commit: 07d901c6157861e1b6f8b847923a4c64433641ee

Item run-am62p-slices-07d901c6 of plan #362 (issue #1196). Row GT of
`tools/cts/common-tree.txt` on the Toradex Verdin AM62P (PowerVR BXS-4-64),
run day 2026-12-09, board clock (JST). Its twin is the GM row,
`../2026-12-09-am62p-glmark2-07d901c6/`, of the same session.

## What ran, against what

- Commit `07d901c6` (`07d901c6157861e1b6f8b847923a4c64433641ee`, on
  `origin/main`), checked out detached in a worktree of its own; nothing on
  top of it.
- Image `driver/samples/zephyr/gl_test` (common-tree.txt's GT line: the
  default case list), built by `tools/cts/common-images.sh` through
  `cts-common.sh am62p build`:
  `GT rc=0 sha256=bc078264994b8835cf6ebe1dca9371d0ba50fd4bb1bcc73ebc726256fbf64555
  build=YAKOGL_SAMPLE_TABLE=6c5b8a70,YAKOGL_SAMPLE_TREE=07d901c61`;
  3,530,152 bytes, footprint 51,789,824 bytes; Zephyr `af17c0c8aa2a`.
  Staged on the board and read back equal before the reboot.

## The commands

One command, from the worktree, the board and console from the farm's
leases (`RESOURCE_AM62P_SSH`, `RESOURCE_AM62P_CONSOLE_HOST`/`_PORT`; names
only):

    tools/cts/board-stage.sh am62p common

It ran `tools/cts/cts-common.sh am62p build build/common/am62p-07d901c6`,
then `tools/cts/cts-common.sh am62p run build/common/am62p-07d901c6
records/am62p/common-07d901c6` (`tools/board.sh am62p tree`,
`BOARD_BOOT=uboot-mmc`), and left the dated record
`records/am62p/20261209-0809-common-07d901c6` (gitignored, on the host).
The stage ended `board-stage.sh: am62p common at 07d901c6 done`, exit 0.

## Verdict

The row's verdict line, verbatim as `tools/board.sh` printed it:

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s

The run's summary line, verbatim from `GT.console.txt`:

    gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 208

`tools/cts/common-tally.py` (run by the stage): `gl_test passed 50 of 50
(0 failed, 0 timed out); failing: none`.

## Resets and span

- GPU resets 0 (`resets=0`). The board reboots by design into the image and
  back to Linux (`back_after=98s`).
- Zephyr boot 08:19:52, summary 08:20:06, SoC reset 08:20:27 (JST).

## Files

- `GT.console.txt`: the run's console from `*** Booting Zephyr OS build` to
  the SoC reset (U-Boot and Linux left out: they carry the module's serial
  number). `cases.tsv` is read from it.
- `cases.tsv`: written by `python3 -I tools/cts/slices.py cases` (50
  `gl_test` cases).
