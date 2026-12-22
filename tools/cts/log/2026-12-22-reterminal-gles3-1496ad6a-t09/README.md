<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-22-reterminal-gles3-1496ad6a-t09: Pi 4 dEQP-GLES3 t09 at 1496ad6a, measured on the reTerminal (CM4)

commit: 1496ad6aefa6a2183687f9037db872756c687e73

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-22-reterminal-pi4-gles3-1496ad6a-t09` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

Plan #578, item `rt-texfmt` (ROADMAP stage 4, issue #339): the texture.format,
texture.mipmap and texture.size images of `tools/cts/pi4-gles3-tree.txt` (T05a,
T05b, T05c, T05ca, T05cb, T05cc, T05d, T06, T07, T09) from origin/main
1496ad6ae, one boot per image, one slice per image. This slice is image T09.
The texture.shadow.cube cases of this image belong to plan #428's unmerged work (fix-shadow): they are recorded as they came out and not judged here.

## This run: image T09

Tree row: `# image T09: 222 (with texture-2048.conf) (texture.size.2d.2048x2048_* tiled copies)`

Filter: `dEQP-GLES3.functional.texture.shadow.cube.*,dEQP-GLES3.functional.texture.size.*`, in mustpass order on one GL context.

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal T09 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
v3d_deqp: build 1496ad6ae DONE, all passed: 224 cases, P 224 F 0 R 0 N 0 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt <img-dir> T09` from a
  clean checkout of origin/main 1496ad6ae (image build stamp `1496ad6ae`).
- The session ran the watchdog image first (`docs/notes/reterminal-cm4.md`):
  `gl_test` with `CONFIG_V3D_GL_TEST_CASE=66` (`tools/cts/common-images.sh
  --cases 66 reterminal tools/cts/common-tree.txt <dir> GT`):

```
board.sh reterminal GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=304s measured_on=reTerminal(CM4)
```

- Then each image with `RUN_BOUND=3600 tools/board.sh reterminal run
  <zephyr.bin> <rundir> <LABEL>` (`RETERMINAL_HOST`, and `RETERMINAL_UART` the
  farm console's RFC 2217 URL, from the environment).

## Files

- `T09.console.txt`: the UART console of the run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed. The root partition's PARTUUID on the
  firmware's command-line echo is replaced by `<partuuid>`. The Linux shutdown
  before the tryboot and the login after the watchdog reset are not kept.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
