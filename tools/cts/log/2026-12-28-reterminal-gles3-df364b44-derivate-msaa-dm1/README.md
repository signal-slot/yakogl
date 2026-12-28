<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-28-reterminal-gles3-df364b44-derivate-msaa-dm1: Pi 4 dEQP-GLES3 derivate-msaa-dm1 at df364b44, measured on the reTerminal (CM4)

commit: df364b44d47f98c7e6e20800e9d2f6f55ce18e49

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-28-reterminal-pi4-gles3-df364b44-derivate-msaa-dm1` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #592, item `rt-msaa-run5`: image DM1 of `tools/cts/reterminal-derivate-msaa-tree.txt` (dEQP-GLES3.functional.shaders.derivate dfdx, dfdy and fwidth: fbo_msaa2, fbo_msaa4, fastest.fbo_msaa4, nicest.fbo_msaa4), built from origin/main df364b44d (which holds the TMU helper-lane fix f868cbd8f) with `DEQP_MODULE=gles3 MSAA_FBO=1` (build log `msaa-fbo=ON`, `CONFIG_YAKOGL_MSAA_FBO=y`). Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2), not on the Raspberry Pi 4.

Image sha256: `b8de21c691362b27c3532a67cf57e3696e7fa296431384cfc92f0c5527039afe`

The console came from the image's RAM ring (`CONFIG_YAKOGL_RAMLOG`, 0x30000000, 4 MiB), not from the serial console: `tools/cts/pi4-ring-session.sh` with its board.sh pointed at `tools/board.sh reterminal`, after `tools/cts/pi4-ramlog/install.sh` had reserved the region on the reTerminal's Linux (`/proc/iomem`: `30000000-303fffff : reserved`). board.sh had an empty console file, so its own verdict is no_end_line (rc 4; back to Linux through the PM watchdog, 1803 s after the reboot with RUN_BOUND=1800); the ring's verdict is the run's.

```
pi4-ring-session 2026-12-28-reterminal-pi4-gles3-df364b44-derivate-msaa-dm1 DM1 verdict=complete board_rc=4 ring_rc=0 lost=0 build=df364b44d expected=df364b44 end_line=1 stale=1 console=DM1.console.txt
v3d_deqp: build df364b44d DONE, all passed: 96 cases, P 96 F 0 R 0 N 0 other 0
```
