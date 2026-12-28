<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-28-pi5-gltest-e2ca75f9-B: gl_test list B on the Raspberry Pi 5 through the V3D 7.1 table

commit: e2ca75f98258b976809548014a284bd3a87afb0a

Plan #621, item board-bcd (issue #7). Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-28 at 08:07 UTC, with the board and its console
leased together. The results come from the console, which is complete.

## What ran, against what

- Commit: `e2ca75f9` (`e2ca75f98258b976809548014a284bd3a87afb0a`), the
  `origin/main` commit of list A (`2026-12-28-pi5-gltest-e2ca75f9-A`). The
  image was built from exactly this commit, with no commit on top. The
  gl_test change for case 123 (`6d4d98a98`, zsapart as a SKIP) came after
  it, so 123 prints its old FAIL here.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `V3D_GL_TEST_RECORD_AT_S=180 V3D_GL_TEST_HOLD_S=290
  tools/cts/common-images.sh --cases <list> pi5 tools/cts/common-tree.txt
  <img-dir> GT` (`-DYAKOGL_WERROR=ON`, `-DCONFIG_V3D_GL_TEST_CASES="<list>"`,
  `-DCONFIG_V3D_GL_TEST_RECORD_AT_S=180`, `-DCONFIG_V3D_GL_TEST_HOLD_S=290`).
  Image sha256
  `b8a01b4d1ef91f9ec21dc454856b67abb1cf5a35f3545c259848dbd73f29392f`;
  `zephyr: af17c0c8aa2a`. The image printed `the list ... (63 cases) on one
  context`.
- The list holds the gl_test cases from 119 to 208 that no earlier Pi 5
  slice had run, in ascending order, with 180 teardown moved to the end
  (the risky one):
  `120,121,122,123,126,128,129,130,131,132,133,134,135,136,137,140,141,142,
  145,148,149,150,162,164,165,166,167,168,169,171,173,174,175,176,181,182,
  183,184,185,186,187,188,189,190,191,192,193,194,195,196,197,198,199,200,
  201,202,203,204,205,206,207,208,180`.
- Command (knob names only): `RUN_BOUND=3000 BOARD_UART=file:<console file>
  BOARD_HOST=<user@board> tools/board.sh pi5 run
  <img-dir>/GT/zephyr/zephyr.bin records/pi5/gltest-b-e2ca75f9 GT`. This
  slice is that run's record
  (`records/pi5/gltest-b-e2ca75f9/20261228-0806-GT-b8a01b4d`).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=494s
```

`verdict=failed` means that some cases failed. The boot and the record are
complete, there were no GPU recoveries, and the watchdog brought the board
back to Linux. The image's own lines:

```
gl_test: all: 6 of 55 cases failed (49 passed; 0 timed out; first failure case 123 at index 3; second failure case 162; 8 skipped, first skip case 140); precompiled hits 0, compiler runs 450
v3d_gl_test RECORD (the UART), build e2ca75f98, 13 s after boot: DONE
osal(v3d71): jobs 655 submitted, 655 completed (last rc 0); slow 0 (the slowest 0 ms); failed 0; MMU faults 0; recoveries 0; binner out of memory 0 (2 overflow blocks of 256 KiB); hung: none
v3d_gl_test: 49 of 55 cases passed (13376 ms)
```

Cases 174 and 175 printed `no such case` (both are vendor-only) and are not
counted among the 55.

## Cases that did not pass

The lines below are in `GT.console.txt`.

- **123 zsapart**: `zsapart: fbo 0 incomplete` and `the recreate fbo is
  incomplete`. Cause: the ES 3.0 check in `src/gl/framebuffer.rs` refuses a
  depth attachment and a stencil attachment that are different images
  (`GL_FRAMEBUFFER_UNSUPPORTED`). Since `6d4d98a98`, gl_test prints this
  case as a named SKIP; this image predates that change.
- **162 dskeep**: `dskeep: 33 framebuffer(s) kept their depth, framebuffer
  -1 refused (GL_OUT_OF_MEMORY)`. The case expects the draw that needs one
  depth buffer past `DS_SLOTS` (32) to be `GL_OUT_OF_MEMORY`. On 7.1, all 33
  framebuffers drew and none was refused. Cause: the 7.1 backend does not
  bound the depth buffers it keeps by `src/core/ds_retention.rs`'s
  `DS_SLOTS`, so the refusal the case expects never comes.
- **183 unipad**: `unipad: 500 draws in 950 ms (1900 us a draw)` and
  `500 draws under 250 ms = 0 want 1`. The picture is right. Cause: one
  small draw costs about 1.9 ms on the 7.1 path, roughly ten times the
  bound the case uses to detect per-draw logging.
- **196 occl**: `GL error 0x502 in glBeginQuery` / `glEndQuery`, then
  `GL error 0x502 after occl draws`. Cause: occlusion queries are not
  implemented on 7.1; `glBeginQuery(GL_ANY_SAMPLES_PASSED*)` is
  `GL_INVALID_OPERATION`.

SKIP, as each one printed: 140 `needs the 4.2 TFU path`; 145, 198 and 208
`no 4x EGL config offered`; 207 `no 4x EGL config with depth and stencil
offered`; 200 `integer render targets are the PowerVR's only`; 201
`integer textures are the PowerVR's only`; 206 `the V3D does not sample 3D
or 2D-array textures`.

## What the console file holds

The console reached `board.sh` through its console-file mode
(`BOARD_UART=file:<path>`). The farm's console connection held the bridge,
so the session read the console with `serial_read` and appended each reply
to the file with `tools/console_unescape.py --json` (the procedure in
`tools/board.sh`'s header). Every reply's byte count matched what was
written, with no gap. After the run, the block of verdict lines in the file
was matched once more against the console with `serial_expect`.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to the record end. Each line has the UTC time
  `board.sh` read it. The boot loader's lines are left out.
- `cases.tsv`: the output of `python3 -I tools/cts/slices.py cases` on
  `GT.console.txt` (63 cases, `gl_test.<N>`).
