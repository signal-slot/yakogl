<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-28-pi5-gltest-e2ca75f9-A: gl_test list A on the Raspberry Pi 5 through the V3D 7.1 table

commit: e2ca75f98258b976809548014a284bd3a87afb0a

Plan #621, item board-a (issue #7). Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-28 at 01:01 UTC, with the board and its console
leased together. The results are read from the console, which is whole.

## What ran, against what

- Commit: `e2ca75f9` (`e2ca75f98258b976809548014a284bd3a87afb0a`), an
  `origin/main` commit. It holds the four 7.1 fixes (106 mrt3, 111 points,
  163 drawbuf0, 172 swapzs, with their `tests/v3d71_case<N>_*.rs`), the
  gl_test SKIP change for 88, 140, 200 and 201, and the record-deadline knob
  of `tools/cts/common-images.sh`. The image was built from this commit
  exactly, with no commit on top.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `tools/cts/common-images.sh --cases <list> pi5 tools/cts/common-tree.txt
  <img-dir> GT` (`-DYAKOGL_WERROR=ON`, `-DCONFIG_V3D_GL_TEST_CASES="<list>"`;
  the record deadline and the hold are the Kconfig defaults, 75 s and
  200 s). Image sha256
  `3e402270112c0249edd8349ca03e4058fe7d53032a5afaf57ba5fccff8249aaf`;
  `zephyr: af17c0c8aa2a`. The image printed `the list ... (61 cases) on one
  context`.
- The list, in order: the four fixed cases `106,111,163,172`; the named
  left-outs of the wide run that are quick or risky but short,
  `177,178,179,215,39,51`; the never-run cases in ascending order
  `7,14,15,16,17,18,20,21,36,37,38,41,42,43,44,45,46,48,49,53,54,56,57,71,
  73,75,76,78,79,80,81,85,86,87,88,91,97,98,101,104,105,108,110,112,114,
  116,117,119`; last the left-outs that may take long, `220,248,124`. The
  slow cases 25, 26 and 90 ran in their own image
  (`2026-12-28-pi5-gltest-e2ca75f9-A2`).
- Command (knob names only): `RUN_BOUND=<s> BOARD_UART=file:<console file>
  BOARD_HOST=<user@board> tools/board.sh pi5 run
  <img-dir>/GT/zephyr/zephyr.bin records/pi5/gltest-a-e2ca75f9 GT`. This
  slice is that run's record
  (`records/pi5/gltest-a-e2ca75f9/20261228-0100-GT-3e402270`).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=18 record=absent back_after=511s
```

`verdict=failed` means that cases failed. The boot and the record are
complete. `resets=18` counts GPU recoveries, not board reboots: all 18 are
the binner running out of memory in case 51 es3heavy (`osal(v3d71): ...
recoveries 18; binner out of memory 18`), which passes; the board rebooted
only by its watchdog, back to Linux. The image's own lines:

```
gl_test: all: 15 of 60 cases failed (45 passed; 0 timed out; first failure case 163 at index 2; second failure case 179; 1 skipped, first skip case 88); precompiled hits 0, compiler runs 371
v3d_gl_test RECORD (the UART), build e2ca75f98, 22 s after boot: DONE
osal(v3d71): jobs 2571 submitted, 2571 completed (last rc 0); slow 0 (the slowest 0 ms); failed 18; MMU faults 0; recoveries 18; binner out of memory 18 (2 overflow blocks of 256 KiB); hung: none
v3d_gl_test: 45 of 60 cases passed (22891 ms)
```

Case 7 printed `no such case` and is not counted among the 60.

An earlier boot of the same image, at 00:44 UTC, ran to the same record
end, but its console reached the file too late for the default
`RUN_BOUND`, so `board.sh` gave `verdict=no_end_line` for it
(`records/pi5/gltest-a-e2ca75f9/20261228-0043-GT-3e402270`). This slice
is the second boot's record, run with a longer `RUN_BOUND`.

## Cases that did not pass

The lines below are in `GT.console.txt`.

- **163 drawbuf0**: the job now assembles and draws
  (`drawbuf0 {NONE, ATT1}: error 0x0 (drawn), attachment 0 = 0xff808080, 1 = 0xffff0000`),
  attachment 0 keeps its grey, but `drawn: attachment 1 green = 0 want 1`:
  attachment 1 holds blue, the shader's output 2, not its output 1 (green).
  The program has three outputs and the framebuffer two targets. Cause: with
  the draw buffers `{NONE, ATT1}`, the 7.1 program variant without output 0
  writes output 2 to render target 1.
- **179 retile**: every picture check passes;
  `retile: carve-out frame 2 - frame 1 = 0x00040000 want 0x00000000`
  (frame 1 3654912, frame 2 3917056 bytes). Cause: on 7.1, a second
  depth-pass-then-sample frame uses 256 KiB more carve-out than the first.
- **124 binovf**: `binovf 8 draws: 0 job(s), overflow blocks 1 of 2, picture right`,
  then `the frame split into 0 jobs`. The picture is right; the case reads
  0 kicks from `v3d_bin_last`. Cause: the binner reading that the case uses
  does not count 7.1 jobs.
- **14 api**: `constant attribs: cyan (32,32) = 0xff000080 want 0xffffff00`;
  the other 25 checks pass. Cause: a disabled vertex attribute array does
  not read its `glVertexAttrib*` constant on 7.1.
- **16 msaa**: `yakogl/v3d71: draw refused: glue71: V3D 7.1: no GL format is glued for this colour surface yet (RGBA8, RGB8 and SRGB8_ALPHA8 are)`.
- **17 ctx2**: `eglCreateContext: all 2 contexts are in use (the limit is the build option YAKOGL_MAX_CONTEXTS): EGL_BAD_ALLOC`
  (`two contexts created = 0 want 1`), then draws end in `GL error 0x502`.
- **18 image**: `GL error 0x502 after image texture draw`.
- **21 rgb565**: the RGB565 window is created; `GL error 0x502 after draw`.
- **44 es3hdr**: `GL error 0x502 after hdr clear`.
- **91 hdrblend**: `GL error 0x502 after hdrblend: blended draws`.
- **20 etc**: the ETC1 blocks are right;
  `draw refused: texglue71: texture 7.1: compressed format ETC2_RGBA8 is not laid out by texture71`.
- **42 es3array**: `texture glue 7.1: a 2D array texture is not laid out by texture71`.
- **46 es3size**: `GL error 0x502 after texsize draw`.
- **48 es3vol**: `texture glue 7.1: a 3D texture is not laid out by texture71`.
- **7**: `gl_test: no case 7` (case 7 `all` is not a case of the list
  walker).
- **88 rsflip**: `SKIP (the resolve engine is the GC7000's)`, the expected
  verdict on the Pi 5.

The four fixed cases: 106 mrt3, 111 points and 172 swapzs pass; 163
drawbuf0 no longer loses its job but fails as above.

## What the console file holds

The console reached `board.sh` through its console-file mode
(`BOARD_UART=file:<path>`). The farm's console connection held the bridge,
so the session read the console through its `serial_read` replies and
appended each one to the file with `tools/console_unescape.py --json` (the
procedure in `tools/board.sh`'s header). Every reply's byte count matched
what was written, with no gap. The block of verdict lines in the file was
matched once more against the console after the run.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to the record end, each line with the UTC time
  `board.sh` read it. The boot loader's lines are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GT.console.txt`
  (61 cases, `gl_test.<N>`).
