<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-26-reterminal-gles3-58d31073-msaa-ms1: Pi 4 dEQP-GLES3 msaa-ms1 at 58d31073, measured on the reTerminal (CM4)

commit: 58d310732918d33352ca0b5b9aee6f6dd4f933d1

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-26-reterminal-pi4-gles3-58d31073-msaa-ms1` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #592, item `rt-msaa-run3`: image MS1 of tools/cts/reterminal-msaa-tree.txt (fbo.msaa, fbo.invalidate unbind_blit_msaa_*, fbo.completeness.samples, negative_api blit_framebuffer_multisample and read_pixels_fbo_format_mismatch, state_query max_samples_*), built from origin/main 58d310732 with `DEQP_MODULE=gles3 MSAA_FBO=1 tools/cts/pi4-deqp-images.sh` (the build log says msaa-fbo=ON). main holds fix-a2c-v3d, fix-s8-msaa-readback, fix-tmu-helper-lanes, rt-tmu-table and the msaa-flip. Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2), not on the Raspberry Pi 4.

Image sha256: `f0252aaf2747b7f657e69ba89801535589a4a21979e83523cd9f59f3bae42c04`

```
board.sh reterminal MS1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
v3d_deqp: build 58d310732 DONE, none failed: 96 cases, P 65 F 0 R 0 N 31 other 0
```

Run: `RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin> <rundir> MS1` (tryboot; console through the farm's RFC 2217 bridge). The console file runs from the firmware's first line to the image's DONE line, host clock prefix, carriage returns and NUL removed, through tools/cts/console-redact.py.
