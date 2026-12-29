<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-27-reterminal-gles3-57a0fa1c-msaa-ms1: Pi 4 dEQP-GLES3 msaa-ms1 at 57a0fa1c, measured on the reTerminal (CM4)

commit: 57a0fa1c489a5e58928231ebcef2689f524755a5

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-27-reterminal-pi4-gles3-57a0fa1c-msaa-ms1` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #592, item `rt-msaa-run4`: image MS1 of `tools/cts/reterminal-msaa-tree.txt` (fbo.msaa, fbo.invalidate unbind_blit_msaa_*, fbo.completeness.samples, negative_api blit_framebuffer_multisample and read_pixels_fbo_format_mismatch, state_query max_samples_*), built from origin/main 57a0fa1c4 with `DEQP_MODULE=gles3 MSAA_FBO=1` (build log `msaa-fbo=ON`, `CONFIG_YAKOGL_MSAA_FBO=y`), after the fixes 25567e2e4 (fbo.msaa.2_samples.rgba16f NotSupported is correct) and b25a04c31 (a 4x draw with no colour target is a 4x job). Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2), not on the Raspberry Pi 4.

Image sha256: `791837d04130bf5e4054dce69444b5f55afec43a724831a50e0f6c774484245d`

The console came from the image's RAM ring (`CONFIG_YAKOGL_RAMLOG`, 0x30000000, 4 MiB), not from the serial console: `tools/cts/pi4-ring-session.sh` with its board.sh pointed at `tools/board.sh reterminal`, after `tools/cts/pi4-ramlog/install.sh` reserved the region on the reTerminal's Linux. board.sh had an empty console file, so its own verdict is no_end_line (rc 4, back to Linux through the PM watchdog); the ring's verdict is the run's.

```
pi4-ring-session 2026-12-27-reterminal-pi4-gles3-57a0fa1c-msaa-ms1 MS1 verdict=complete board_rc=4 ring_rc=0 lost=0 build=57a0fa1c4 expected=57a0fa1c end_line=1 stale=1 console=MS1.console.txt
board.sh reterminal MS1 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=1802s measured_on=reTerminal(CM4)
v3d_deqp: build 57a0fa1c4 DONE, none failed: 96 cases, P 65 F 0 R 0 N 31 other 0
```
