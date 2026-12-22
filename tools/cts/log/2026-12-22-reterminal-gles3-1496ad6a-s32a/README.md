<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-22-reterminal-gles3-1496ad6a-s32a: Pi 4 dEQP-GLES3 s32a at 1496ad6a, measured on the reTerminal (CM4)

commit: 1496ad6aefa6a2183687f9037db872756c687e73

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-22-reterminal-pi4-gles3-1496ad6a-s32a` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

Plan #578, item `rt-texspec` (ROADMAP stage 4, issue #339): first reTerminal
verdicts at origin/main 1496ad6a for texture.specification (T10-T13) and
shaders.texture_functions (S32a, S32b, S32c1-S32c4). One slice per image.

## This run: image S32a

Filter: `dEQP-GLES3.functional.shaders.texture_functions.invalid.*,dEQP-GLES3.functional.shaders.texture_functions.texelfetch.*,dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.*,dEQP-GLES3.functional.shaders.texture_functions.texture.*,dEQP-GLES3.functional.shaders.texture_functions.texturegrad.*,dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.*,dEQP-GLES3.functional.shaders.texture_functions.texturelod.*,dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.*,dEQP-GLES3.functional.shaders.texture_functions.textureoffset.*,dEQP-GLES3.functional.shaders.texture_functions.textureproj.*,dEQP-GLES3.functional.shaders.texture_functions.textureprojgrad.*,dEQP-GLES3.functional.shaders.texture_functions.textureprojgradoffset.*,dEQP-GLES3.functional.shaders.texture_functions.textureprojlod.*,dEQP-GLES3.functional.shaders.texture_functions.textureprojlodoffset.*,dEQP-GLES3.functional.shaders.texture_functions.textureprojoffset.*`,
the `# image S32a:` row of `tools/cts/pi4-gles3-tree.txt`, in mustpass order on one GL context.

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal S32a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
v3d_deqp: build 1496ad6ae DONE, all passed: 571 cases, P 571 F 0 R 0 N 0 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt <img-dir> T10 T11 T12 T13 S32a S32b S32c1 S32c2 S32c3 S32c4`
  from a clean checkout of origin/main 1496ad6a (every image `rc=0 build=1496ad6ae`).
- Run: `RUN_BOUND=3600 tools/board.sh reterminal run <zephyr.bin> <rundir> S32a`, the console
  through `BOARD_UART=file:`, the file filled from the farm's reterminal-console by
  `tools/cts/imx8mp-glmark2-console-relay.py` (the console MCP's `serial_read`). The images
  ran one after another, each on a fresh tryboot, back to Linux by the PM watchdog.

## Files

- `S32a.console.txt`: the UART console of the run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed, the root PARTUUID replaced by `<partuuid>`,
  then `tools/cts/console-redact.py`.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
