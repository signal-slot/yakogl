<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-24-pi5-gltest-0e958d2a-wide: gl_test with a wider case list on the Raspberry Pi 5 through the V3D 7.1 table

commit: 0e958d2a8c345477560f54472be2256da21b9077

Plan #379 item gt-wide-board (issue #7). Run on the Raspberry Pi 5 (BCM2712
D0, V3D 7.1.10) on 2026-12-24 (UTC), with the board and its console leased
together. The results are read from the console.

## What ran, against what

- Commit: `0e958d2a` (`0e958d2a8c345477560f54472be2256da21b9077`). This is
  the newest `origin/main` commit with a completed green gate.yml run on
  main: run 51186703501 (`workflow_dispatch`, every row), conclusion
  `success`. The nightly after it (51390267761, on a later commit) was
  `cancelled` with no failed step. The image was built and run from this
  commit exactly, with no commit on top. It is the commit of
  `2026-12-23-pi5-gltest-0e958d2a`, which ran the default list.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `tools/cts/common-images.sh --cases <list> pi5 tools/cts/common-tree.txt
  <img-dir> GT` (`-DYAKOGL_WERROR=ON`,
  `-DCONFIG_V3D_GL_TEST_CASES="<list>"`; the Kconfig default is not
  changed). Image sha256
  `ce4585e1fb18bae6315ea2e5024dd5d80ff04ab152f5c906dae7fc68034533f5`;
  `zephyr: af17c0c8aa2a`. The image printed `the list ... (64 cases) on one
  context`.
- The list (64 cases, the most `main_rpi5.c`'s `parse_list` takes), in
  order:
  - the image's default list, `5,58,59,66,67,102`;
  - 49 cases that give PASS with no table refusal logged when run one at a
    time through `tools/hostharness/gltest71.sh`'s gpu-v3d71 host build at
    the same commit: `0,1,2,3,4,6,8,9,10,11,12,13,19,22,23,24,34,35,40,47,
    60,61,62,63,64,65,68,69,70,72,74,77,82,83,84,89,100,103,106,107,109,
    111,113,118,125,127,138,163,172`. Long or display-bound cases (25, 26,
    39, 51, 90, 124, 220, 248) were left out, and so were cases where the
    host logged a refusal next to a PASS (177, 178, 179, 215);
  - the nine cases the host cannot judge because they read pixels the host
    model never draws: `27,28,29,30,31,32,33,52,55`.
- Command (knob names only): `BOARD_UART=file:<console file>
  BOARD_HOST=<user@board> tools/board.sh pi5 run <img-dir>/GT/zephyr/zephyr.bin
  records/pi5/gt-wide-0e958d2a GT`. This slice is that run's record
  (`records/pi5/gt-wide-0e958d2a/20261224-0739-GT-ce4585e1`).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=374s
```

`verdict=failed` means that cases failed. The boot and the record are
complete. The image's own lines:

```
gl_test: all: 4 of 64 cases failed (60 passed; 0 timed out; first failure case 106 at index 44; second failure case 111; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 232
v3d_gl_test RECORD (the UART), build 0e958d2a8, 11 s after boot: DONE
osal(v3d71): jobs 241 submitted, 241 completed (last rc 0); slow 0 (the slowest 0 ms); failed 0; MMU faults 0; recoveries 0; binner out of memory 0 (2 overflow blocks of 256 KiB); hung: none
v3d_gl_test: 60 of 64 cases passed (10954 ms)
```

All nine pixel-blind cases pass on the board: 27-33 (fvg*), 52 (es3split)
and 55 (es3mrt).

## Cases that did not pass

The lines below were read from the console (the MCP's `serial_read`) after
the run. They are not in `GT.console.txt` (see the next section).

- **106 mrt3**: `mrt3 hole clear attachment 2 = 0xffff0000 want 0xff000000`,
  `mrt3 hole draw attachment 0 = 0x00000000 want 0xff0000ff`, `mrt3 fail mask
  (0-2 clear, 3-5 draw, 6-8 NONE draw, 9-11 NONE clear) = 2112 want 0`. The
  plain three-target clear and draw are right. Both failures come with a
  `GL_NONE` hole in the draw-buffer list: a clear writes the target behind
  the hole, and a draw leaves attachment 0 at zero. Cause: the 7.1 table
  does not map draw buffers to render targets around a `GL_NONE` entry.
- **111 points**: `points window: NOT EXERCISED: no draw carried the point
  size (the compiler dropped gl_PointSize)`, the same for the fbo. The
  pictures match (0 of 4096 pixels differ), but the case fails because no
  draw carried the point size. Cause: the 7.1 vertex shader path does not
  emit `gl_PointSize` (no point-size output reaches the draw).
- **163 drawbuf0**: `yakogl/v3d71: flush: the job does not assemble
  (backend71: v3d_job71 chose a 64x64 tile, limits71 64x32): not submitted`,
  then `GPU work lost: backend flush returned -5`, `attachment 0 keeps its
  grey = 0 want 1`, `drawn: attachment 1 green = 0 want 1`. Cause: with the
  draw buffers `{NONE, ATT1}`, `v3d_job71` picks a 64x64 tile where
  `limits71` allows 64x32 for that target set, so the job is refused and its
  work is lost.
- **172 swapzs**: frame 1 is right. In frame 2, `left from the clear depth
  (16,32) = 0xff000000 want 0xff00ff00` (check 6) and the right half is
  green. Cause: after `eglSwapBuffers`, the window's depth buffer is not the
  cleared depth on the second frame (lost or not reloaded across the swap),
  so the draw that should pass against the cleared depth fails on the left.

## What the console file holds

The console reached `board.sh` through its console-file mode. The session
agent copied the console MCP's `serial_read` replies into the file through
`tools/console_unescape.py --json`. This run printed about 130 KB, mostly
`gl_test: px` picture dumps, where the default list prints 18 KB. A relay by
hand could not carry that within the run's 420 s bound. So the file got the
boot loader's lines up to the image load, then the console's last 5.7 KB
(offsets 124000-129685): the end of case 32, cases 33, 52 and 55, the
`gl_test: all` line and the whole end record with every case's verdict. The
bytes between (offsets 6943-124000: the image header, the first 60
cases and the start of case 32) were not fed. `board.sh`'s `console.txt` therefore jumps from
`Loading 'yakogl-GT.bin'` into the middle of case 32. `cases.tsv` is read
from the end record's `v3d_gl_test: case N PASS|FAIL` lines, which cover all
64 cases. A later session can keep the whole console by relaying the
console's raw bytes, as tree14-a did.

## Files

- `GT.console.txt`: the part of the record's `console.txt` that `board.sh`
  captured from the run (the last cases and the end record), each line with
  the UTC time `board.sh` read it. The boot loader's lines and the partial
  first line after the gap are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GT.console.txt`
  (64 cases, `gl_test.<N>`).
