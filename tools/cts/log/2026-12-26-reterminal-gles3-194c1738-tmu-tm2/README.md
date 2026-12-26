<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-26-reterminal-gles3-194c1738-tmu-tm2: Pi 4 dEQP-GLES3 tmu-tm2 at 194c1738, measured on the reTerminal (CM4)

commit: 194c17389ebf713927c3072031d1702cf873016a

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-26-reterminal-pi4-gles3-194c1738-tmu-tm2` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #592, item `rt-msaa-run3`: image TM2 of `tools/cts/reterminal-tmu-tree.txt` (shaders.derivate dfdx, dfdy and fwidth texture.basic, texture.float_fastest and texture.float_nicest), built from origin/main 194c17389 with `DEQP_MODULE=gles3 MSAA_FBO=1` (msaa-fbo on, `CONFIG_YAKOGL_MSAA_FBO=y`), after the A2C, S8 and TMU helper-lane fixes. Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2), not on the Raspberry Pi 4.

Image sha256: `1091d5beca7f17f633fad110ffe57860a1ea611c0620f87be4490e4f243f0b4e`

```
board.sh reterminal TM2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=352s measured_on=reTerminal(CM4)
v3d_deqp: build 194c17389 DONE, all passed: 96 cases, P 96 F 0 R 0 N 0 other 0
```

`RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin> <rundir> TM2`, back to Linux through the PM watchdog.
