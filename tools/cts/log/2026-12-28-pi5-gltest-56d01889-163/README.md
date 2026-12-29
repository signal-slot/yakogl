<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-28-pi5-gltest-56d01889-163: gl_test 163 drawbuf0 and its controls on the Raspberry Pi 5 through the V3D 7.1 table

commit: 56d018892057df024ee8409ccbb66fcc3804571c

Plan #621, item board-163 (issue #7). Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-28 at 16:14 UTC, with the board and its console
leased together. The results are read from the console, which is whole.

## What ran, against what

- Commit: `56d01889` (`56d018892057df024ee8409ccbb66fcc3804571c`), the
  `origin/main` tip when the session started. It holds the output-mapping
  fix for 163 (`1d42673c4`, "v3d71: a fragment output with no draw buffer
  is written nowhere ({NONE, ATT1}: output 1 to RT 1)") on top of the four
  7.1 fixes that list A ran (`2026-12-28-pi5-gltest-e2ca75f9-A`). The image
  was built from this commit exactly, with no commit on top.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `tools/cts/common-images.sh --cases 163,106,111,172,162 pi5
  tools/cts/common-tree.txt <img-dir> GT` (`-DYAKOGL_WERROR=ON`,
  `-DCONFIG_V3D_GL_TEST_CASES="163,106,111,172,162"`; the record deadline
  and the hold are the Kconfig defaults, 75 s and 200 s). Image sha256
  `806b4f1feaf51ae7cc30d82b39c8ca280e54c9cfcf4a976f5da984cb91f21342`;
  `zephyr: af17c0c8aa2a`. The image printed `the list 163,106,111,172,162
  (5 cases) on one context`.
- The list, in order: 163 drawbuf0 (the case the fix is for), the earlier
  fixed cases 106 mrt3, 111 points and 172 swapzs as controls, and 162
  dskeep, the drawbuf/MRT neighbour, as a control.
- Command (knob names only): `RUN_BOUND=900 BOARD_UART=file:<console file>
  BOARD_HOST=<user@board> tools/board.sh pi5 run
  <img-dir>/GT/zephyr/zephyr.bin records/pi5/gltest-163-56d01889 GT`. This
  slice is that run's record
  (`records/pi5/gltest-163-56d01889/20261228-1614-GT-806b4f1f`).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=371s
```

`verdict=failed` means that a case failed (162). The boot and the record are
complete; no GPU recovery. The board went back to Linux by its watchdog.
The image's own lines:

```
gl_test: case 163 drawbuf0: PASS
gl_test: case 106 mrt3: PASS
gl_test: case 111 points: PASS
gl_test: case 172 swapzs: PASS
gl_test: case 162 dskeep: FAIL
gl_test: all: 1 of 5 cases failed (4 passed; 0 timed out; first failure case 162 at index 4; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 30
v3d_gl_test RECORD (the UART), build 56d018892, 0 s after boot: DONE
osal(v3d71): jobs 45 submitted, 45 completed (last rc 0); slow 0 (the slowest 0 ms); failed 0; MMU faults 0; recoveries 0; binner out of memory 0 (2 overflow blocks of 256 KiB); hung: none
v3d_gl_test: 4 of 5 cases passed (445 ms)
```

## The cases

- **163 drawbuf0** passes:
  `drawbuf0 {NONE, ATT1}: error 0x0 (drawn), attachment 0 = 0xff808080, 1 = 0xff00ff00`,
  `drawn: attachment 1 green = 1 want 1`. Attachment 1 now holds output 1
  (green); in list A it held output 2 (blue). No refusal of the program
  variant was printed.
- **106 mrt3** passes (`fail mask ... = 0 want 0`), with the hole clear and
  hole draw rows right.
- **111 points** passes: `0 of 4096 pixels differ` in all four pictures.
- **172 swapzs** passes: `frame 2: left from the clear depth (16,32) =
  0xff00ff00 want 0xff00ff00`.
- **162 dskeep** fails, as in list B (`2026-12-28-pi5-gltest-e2ca75f9-B`):
  `dskeep: 33 framebuffer(s) kept their depth, framebuffer -1 refused
  (GL_OUT_OF_MEMORY)`. The case expects the draw that needs one depth buffer
  past `DS_SLOTS` (32) to be `GL_OUT_OF_MEMORY`; on 7.1 all 33 framebuffers
  drew and none was refused. The cause is the one list B named: the 7.1
  backend does not bound the depth buffers it keeps by
  `src/core/ds_retention.rs`'s `DS_SLOTS`. The 163 fix did not change it.

## What the console file holds

The console reached `board.sh` through its console-file mode
(`BOARD_UART=file:<path>`). The farm's console connection held the bridge,
so the session read the console through its `serial_read` replies and
appended each one to the file with `tools/console_unescape.py --json` (the
procedure in `tools/board.sh`'s header). Every reply's byte count matched
what was written, with no gap. The image's whole run came in one reply, so
`board.sh` read all its lines in one step and they carry the same time.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to the record end, each line with the UTC time
  `board.sh` read it. The boot loader's lines are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GT.console.txt`
  (5 cases, `gl_test.<N>`).
