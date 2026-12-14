<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-14-reterminal-gles3-d23072f9-fboorder3: Pi 4 dEQP-GLES3 fboorder3 at d23072f9, measured on the reTerminal (CM4)

commit: d23072f95642e69763ede8de94b9b55cbd15325b

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-14-reterminal-pi4-gles3-d23072f9-fboorder3` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).


Plan #377 (Pi 4 / V3D 4.2 half of ROADMAP stage 4), item `rt-fbo-order-bisect`:
which earlier dEQP-GLES3 case makes the 24 cases of family
`v3d-fbo-render-depth-stencil` (`tools/cts/pi4-gles3-families.txt`) fail in
the Pi 4 tree image FB4, while they pass alone (slice
`2026-12-13-reterminal-gles3-44a4ad06-fbods`). One image per prefix, each run
on a freshly booted board; the cases of an image run in mustpass order on one
GL context, so the prefix runs first.

The session's images are O1 to O7, one slice each (`-fboorder<N>` is image
O<N>); O4 (every `recreate_color` case, then the 24) was built but not run,
because O2 had already shown a one-case prefix.

## This run: image O3 (fboorder3)

Prefix: the first five `recreate_color` cases in mustpass order, the ones before rbo_r32i (`rbo_r11f_g11f_b10f`, `rbo_r16f`, `rbo_r16i`, `rbo_r16ui`, `rbo_r32f`, each `_depth_stencil_rbo_depth24_stencil8`), then the 24 cases of `v3d-fbo-render-depth-stencil` (`recreate_depth_stencil.*` 11, `shared_depth_stencil.*` 10, `stencil_clear.*` 3).

Result: 27 Pass, 2 NotSupported (rbo_r11f_g11f_b10f and rbo_r32f: GL_EXT_color_buffer_float), 0 Fail: the 24 pass. The cases right before rbo_r32i in FB4 (16-bit integer and 16-bit float targets, and the two NotSupported cases that stop partway) leave nothing behind.

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh <table> <img-dir>`, one `# image O3:` row whose
  `CONFIG_DEQP_CASE` filter names the cases above, built from origin/main
  `d23072f95` (the stock `rpi_4b` deqp sample, PM watchdog armed by the board
  layer; only the filter differs from the tree's images).
- The session ran the watchdog image first (`docs/notes/reterminal-cm4.md`):
  `gl_test` with `CONFIG_V3D_GL_TEST_CASE=66` (`tools/cts/common-images.sh
  --cases 66 reterminal tools/cts/common-tree.txt <dir> GT`), which came back
  to Linux through the PM watchdog:

```
board.sh reterminal gltest rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=303s measured_on=reTerminal(CM4)
```

- Then `RUN_BOUND=3600 tools/board.sh reterminal run <zephyr.bin> <rundir> O3`
  (`RETERMINAL_HOST`, and `RETERMINAL_UART` the farm console's RFC 2217 URL,
  from the environment). The run came back to Linux through the PM watchdog
  (a new boot_id); no run of the session needed a person.

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal O3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
v3d_deqp: build d23072f95 DONE, none failed: 29 cases, P 27 F 0 R 0 N 2 other 0
```

## Files

- `O3.console.txt`: the UART console of the run, from the firmware's
  first line to the image's `v3d_deqp: build ... DONE` line, carriage returns
  and NUL bytes removed. The root partition's PARTUUID on the firmware's
  command-line echo is replaced by `<partuuid>`. The Linux shutdown before the
  tryboot and the login after the watchdog reset are not kept.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
