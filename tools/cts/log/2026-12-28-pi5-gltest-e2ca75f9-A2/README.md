<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-28-pi5-gltest-e2ca75f9-A2: the slow gl_test cases 90, 26, 25 on the Raspberry Pi 5 through the V3D 7.1 table

commit: e2ca75f98258b976809548014a284bd3a87afb0a

Plan #621, item board-a (issue #7), list A2. Run on the Raspberry Pi 5
(BCM2712 D0, V3D 7.1.10) on 2026-12-28 at 01:19 UTC, with the board and its
console leased together. The results are read from the console, which is
whole.

## What ran, against what

- Commit: `e2ca75f9` (`e2ca75f98258b976809548014a284bd3a87afb0a`), an
  `origin/main` commit, the same as `2026-12-28-pi5-gltest-e2ca75f9-A`.
  The image was built from this commit exactly, with no commit on top.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `V3D_GL_TEST_RECORD_AT_S=180 V3D_GL_TEST_HOLD_S=290
  tools/cts/common-images.sh --cases 90,26,25 pi5 tools/cts/common-tree.txt
  <img-dir> GT` (`-DYAKOGL_WERROR=ON`, `-DCONFIG_V3D_GL_TEST_CASES="90,26,25"`,
  `-DCONFIG_V3D_GL_TEST_RECORD_AT_S=180`, `-DCONFIG_V3D_GL_TEST_HOLD_S=290`),
  so a hang in one slow case would still give a record before the
  watchdog. Image sha256
  `640b2cf6f2373c61c1ea829c38a0006897df54dbe78551b0c14a86b080331883`;
  `zephyr: af17c0c8aa2a`. The image printed `the record at the end or at
  180 s`, `PM watchdog resets the SoC ~300 s after boot` and `the list
  90,26,25 (3 cases) on one context`.
- Command (knob names only): `RUN_BOUND=<s> BOARD_UART=file:<console file>
  BOARD_HOST=<user@board> tools/board.sh pi5 run
  <img-dir>/GT/zephyr/zephyr.bin records/pi5/gltest-a2-e2ca75f9 GT`. This
  slice is that run's record
  (`records/pi5/gltest-a2-e2ca75f9/20261228-0118-GT-640b2cf6`).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=467s
```

The image's own lines:

```
gl_test: all: 0 of 3 cases failed (3 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 4005
v3d_gl_test RECORD (the UART), build e2ca75f98, 16 s after boot: DONE
osal(v3d71): jobs 10000 submitted, 10000 completed (last rc 0); slow 0 (the slowest 0 ms); failed 0; MMU faults 0; recoveries 0; binner out of memory 0 (2 overflow blocks of 256 KiB); hung: none
v3d_gl_test: 3 of 3 cases passed (16951 ms)
```

All three pass: `case 90 churn: PASS` (1000 program cycles, 0 refused),
`case 26 heavy: PASS` (3000 kicks, no HWR) and `case 25 stress: PASS`
(6000 kicks, no HWR). The whole list ended 16 s after boot, well inside
the default 75 s deadline as well.

## What the console file holds

The console reached `board.sh` through its console-file mode
(`BOARD_UART=file:<path>`). The farm's console connection held the bridge,
so the session read the console through its `serial_read` replies and
appended each one to the file with `tools/console_unescape.py --json` (the
procedure in `tools/board.sh`'s header). Every reply's byte count matched
what was written, with no gap.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to the record end, each line with the UTC time
  `board.sh` read it. The boot loader's lines are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GT.console.txt`
  (3 cases, `gl_test.<N>`).
