<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-reterminal-gles3-f521b3ae-r32i-fb4: Pi 4 dEQP-GLES3 r32i-fb4 at f521b3ae, measured on the reTerminal (CM4)

commit: f521b3ae963c37312a16561a3e1b209ea62800c8

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-30-reterminal-pi4-gles3-f521b3ae-r32i-fb4` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

Plan #377 (Pi 4 / V3D 4.2 half of ROADMAP stage 4), item `rt-verdict-fbo-r32i`:
the board verdict for the fix "v3d: R32I/R32UI targets take 32-bit TLB writes
from the clear quad, no forced alpha on their loads" (b59d466df on its branch;
on main it is 79387236d, the same patch). Before the fix, at d23072f9,
`recreate_color.rbo_r32i_depth_stencil_rbo_depth24_stencil8` failed alone and
it (and the rbo_r32ui case) made the 24 cases of family
`v3d-fbo-render-depth-stencil` (`tools/cts/pi4-gles3-families.txt`) fail after
it (slices `2026-12-14-reterminal-gles3-d23072f9-fboorder{1,2,3,5,6,7}`).

This session built every image from origin/main f521b3ae9 (which contains
79387236d) and ran them in this order, each on a freshly booted board: O1, O2,
O6, FB4 (the Pi 4 gles3 tree row), then the controls O3, O5 and O7. One slice
per image (`-r32i<N>` is image O<N>, `-r32i-fb4` is FB4). The filters of the O
images are those of the fboorder slices of 2026-12-14, unchanged.

## This run: image FB4 (r32i-fb4)

The Pi 4 gles3 tree image FB4 (`# image FB4:` of `tools/cts/pi4-gles3-tree.txt`): every `fbo.invalidate.*`, `fbo.msaa.*` and `fbo.render.*` case in mustpass order on one GL context, so the rbo_r32i and rbo_r32ui cases run before the 24 cases of `v3d-fbo-render-depth-stencil` (`recreate_depth_stencil.*` 11, `shared_depth_stencil.*` 10, `stencil_clear.*` 3).

Filter, as the image printed it:

```
deqp: case filter 'dEQP-GLES3.functional.fbo.invalidate.*,dEQP-GLES3.functional.fbo.msaa.*,dEQP-GLES3.functional.fbo.render.*'
```

Result: 509 cases: 444 Pass, 65 NotSupported, 0 Fail. `recreate_color.rbo_r32i_depth_stencil_rbo_depth24_stencil8` and the rbo_r32ui case pass, and the 24 depth/stencil cases pass after them. No `fbo.invalidate` or `fbo.msaa` case fails in this image: the multisample renderbuffer failures the image had at d23072f9 and f29a7f70 are not there at this commit (the image is built with `msaa-fbo.conf`, below). The 65 NotSupported are the test's own refusals: "Format not supported, requires GL_EXT_color_buffer_float" 30, "Sample count not supported" 19, "Format not supported" 16 (`cases.tsv`).

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal FB4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
v3d_deqp: build f521b3ae9 DONE, none failed: 509 cases, P 444 F 0 R 0 N 65 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh <table> <img-dir>` from a clean checkout of
  origin/main f521b3ae9, one `# image` row per image: FB4's filter is the
  `# image FB4:` row of `tools/cts/pi4-gles3-tree.txt`, the O images' filters
  are those of the fboorder slices (the stock `rpi_4b` deqp sample; only the
  filter differs). At this commit the builder adds `msaa-fbo.conf` to every
  `rpi_4b` gles3 image (its `MSAA_FBO` default, `docs/notes/v3d-msaa-es3.md`);
  the images of 2026-12-14 were built before that default existed.
- The session ran the watchdog image first (`docs/notes/reterminal-cm4.md`):
  `gl_test` with `CONFIG_V3D_GL_TEST_CASE=66` (`tools/cts/common-images.sh
  --cases 66 reterminal tools/cts/common-tree.txt <dir> GT`), which came back
  to Linux through the PM watchdog:

```
board.sh reterminal GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=303s measured_on=reTerminal(CM4)
```

- Then each image with `RUN_BOUND=3600 tools/board.sh reterminal run
  <zephyr.bin> <rundir> <LABEL>` (`RETERMINAL_HOST`, and `RETERMINAL_UART` the
  farm console's RFC 2217 URL, from the environment). Every run of the session
  came back to Linux through the PM watchdog; no run needed a person and no
  run was repeated.

## Files

- `FB4.console.txt`: the UART console of the run, from the firmware's
  first line to the image's `v3d_deqp: build ... DONE` line, the host clock
  prefix, carriage returns and NUL bytes removed. The root partition's
  PARTUUID on the firmware's command-line echo is replaced by `<partuuid>`.
  The Linux shutdown before the tryboot and the login after the watchdog reset
  are not kept.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
