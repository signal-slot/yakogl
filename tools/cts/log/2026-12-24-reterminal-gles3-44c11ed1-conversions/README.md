<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-24-reterminal-gles3-44c11ed1-conversions: Pi 4 dEQP-GLES3 conversions at 44c11ed1, measured on the reTerminal (CM4)

commit: 44c11ed13778521c40946ea75cc6ec441d54f370

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-24-reterminal-pi4-gles3-44c11ed1-conversions` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

Plan #589, item `board-conv2` (ROADMAP stage 4, issue #339): the board check of
1f389f2a8 (V3D: no uniform load in r5 while an ldvary's C term is unread; family
`v3d-conv-ldvary-r5-image` of `tools/cts/pi4-gles3-families.txt`, regression
test `tests/es3_v3d_conv_cterm.rs`) on the three cases that failed with
"Image comparison failed" in `tools/cts/log/2026-12-12-reterminal-gles3-84bc7a3e-rows32-47`:
`matrix_to_matrix.mat2_to_mat4_fragment`, `vector_combine.bool_ivec2_to_ivec3_fragment`
and `vector_combine.bool_ivec2_to_uvec3_fragment`. Built from origin/main
44c11ed13, which contains 1f389f2a8, in a clean checkout of that one commit
(stage 1 `tools/cts/cts-build-zephyr.sh` MODULE=gles3 BOARD=rpi_4b, stage 2
`DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt <dir> S09`).

## This run: image S09

Filter: `dEQP-GLES3.functional.shaders.conversions.*`, the `# image S09:` row of
`tools/cts/pi4-gles3-tree.txt`, in mustpass order on one GL context. Image
sha256 `cbba2c483468b29f31f82c8b8e2bb9b863352a6baf825f2c1e4d5404273ad5f5`.

Result: every case Pass (`cases.tsv`), the three cases above included.

The console came from the farm's `reterminal-console` through
`BOARD_UART=file:` (serial_read replies appended through
`tools/console_unescape.py --json`). It was copied after the image had ended,
so `back_after` counts the copy, not the board's return.

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal S09 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=549s measured_on=reTerminal(CM4)
v3d_deqp: build 44c11ed13 DONE, all passed: 1156 cases, P 1156 F 0 R 0 N 0 other 0
```
