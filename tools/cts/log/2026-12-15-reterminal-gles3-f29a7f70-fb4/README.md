<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-15-reterminal-gles3-f29a7f70-fb4: Pi 4 dEQP-GLES3 fb4 at f29a7f70, measured on the reTerminal (CM4)

commit: f29a7f7031ac1ccd180bfeb7e2de417ba2d895c0

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-15-reterminal-pi4-gles3-f29a7f70-fb4` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

Plan #447, item `rt-fbo-render-verify`: board check of b59d466df ("v3d:
R32I/R32UI targets take 32-bit TLB writes from the clear quad, no forced alpha
on their loads") for family `v3d-fbo-render-depth-stencil`
(`tools/cts/pi4-gles3-families.txt`). At d23072f9 the 24 cases of the family
failed after `recreate_color.rbo_r32i_depth_stencil_rbo_depth24_stencil8`
(slice `2026-12-14-reterminal-gles3-d23072f9-fboorder2`) and after the rbo_r32ui
case (`...-fboorder6`). This session ran three images from origin/main
f29a7f703 (which contains b59d466df), each on a freshly booted board: FB4 (the
Pi 4 gles3 tree row), O2 and O6 (the fboorder2 and fboorder6 filters again).
One slice per image (`-fb4`, `-fboorder2`, `-fboorder6`).

## This run: image FB4 (the tree row)

Filter: `dEQP-GLES3.functional.fbo.invalidate.*,dEQP-GLES3.functional.fbo.msaa.*,dEQP-GLES3.functional.fbo.render.*`,
the `# image FB4:` row of `tools/cts/pi4-gles3-tree.txt`, in mustpass order on one GL context.

Result: `recreate_color.rbo_r32i_depth_stencil_rbo_depth24_stencil8` and
`recreate_color.rbo_r32ui_depth_stencil_rbo_depth24_stencil8` Pass, and every one of the
24 cases of `v3d-fbo-render-depth-stencil` after them Pass (`recreate_depth_stencil.*` 11,
`shared_depth_stencil.*` 10, `stencil_clear.*` 3). The image's other Fails are in
`fbo.invalidate.*` and `fbo.msaa.*` (other families; `cases.tsv`).

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal FB4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
v3d_deqp: build f29a7f703 DONE: 509 cases, P 401 F 42 R 0 N 66 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh <table> <img-dir>` from a clean checkout of
  origin/main f29a7f703, one `# image` row per image: FB4's filter is the
  `# image FB4:` row of `tools/cts/pi4-gles3-tree.txt`, O2's and O6's are the
  filters of the fboorder2 and fboorder6 slices (the stock `rpi_4b` deqp sample;
  only the filter differs).
- The session ran the watchdog image first (`docs/notes/reterminal-cm4.md`):
  `gl_test` with `CONFIG_V3D_GL_TEST_CASE=66` (`tools/cts/common-images.sh
  --cases 66 reterminal tools/cts/common-tree.txt <dir> GT`):

```
board.sh reterminal GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=303s measured_on=reTerminal(CM4)
```

- Then FB4, O2, O6, each with `RUN_BOUND=3600 tools/board.sh reterminal run
  <zephyr.bin> <rundir> <LABEL>` (`RETERMINAL_HOST`, and `RETERMINAL_UART` the
  farm console's RFC 2217 URL, from the environment). Each run came back to
  Linux through the PM watchdog; no run needed a person.

## Files

- `FB4.console.txt`: the UART console of the run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed. The root partition's PARTUUID on the
  firmware's command-line echo is replaced by `<partuuid>`. The Linux shutdown
  before the tryboot and the login after the watchdog reset are not kept.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
