<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-15-reterminal-gles3-e8817665-fb1: Pi 4 dEQP-GLES3 fb1 at e8817665, measured on the reTerminal (CM4)

commit: e8817665eaf01471635cc7f86fd1ccc46bcf878a

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-15-reterminal-pi4-gles3-e8817665-fb1` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

Plan #454 (ROADMAP stage 4), item `reterminal-fb1-fix`: the Pi 4 dEQP-GLES3
tree image FB1 (`tools/cts/pi4-gles3-tree.txt`, `# image FB1`, filter
`dEQP-GLES3.functional.fbo.api.*,dEQP-GLES3.functional.fbo.completeness.*`)
rerun at an origin/main commit that contains 738257e5e (unsized GL_RED /
GL_RG float textures are colour-renderable only with
EXT_color_buffer_float). The same image before the fix is in slice
`2026-12-11-reterminal-gles3-84bc7a3e-rows00-15`.

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt <img-dir> FB1`,
  built from origin/main `e8817665e` (the tree's own row, unchanged).
- The session ran the watchdog image first (`docs/notes/reterminal-cm4.md`):
  `gl_test` with `CONFIG_V3D_GL_TEST_CASE=66` (`tools/cts/common-images.sh
  --cases 66 reterminal tools/cts/common-tree.txt <dir> GT`), which came back
  to Linux through the PM watchdog:

```
board.sh reterminal gltest rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=303s measured_on=reTerminal(CM4)
```

- Then `RUN_BOUND=3600 tools/board.sh reterminal run <zephyr.bin> <rundir> FB1`
  (`RETERMINAL_HOST`, and `RETERMINAL_UART` the farm console's RFC 2217 URL,
  from the environment). The run came back to Linux through the PM watchdog;
  no run of the session needed a person.

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
v3d_deqp: build e8817665e DONE, none failed: 598 cases, P 591 F 0 R 0 N 7 other 0
```

## Files

- `FB1.console.txt`: the UART console of the run, from the firmware's
  first line to the image's `v3d_deqp: build ... DONE` line, carriage returns
  and NUL bytes removed. The root partition's PARTUUID on the firmware's
  command-line echo is replaced by `<partuuid>`. The Linux shutdown before the
  tryboot and the login after the watchdog reset are not kept.
- `FB1.tally.txt`: `tools/cts/deqp-uart-tally.py --mustpass
  tools/cts/gles3-mustpass.txt --label FB1` over the console.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
