<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-25-reterminal-gles3-eb7a9fcd-msaa-ms3: Pi 4 dEQP-GLES3 msaa-ms3 at eb7a9fcd, measured on the reTerminal (CM4)

commit: eb7a9fcdd86e685c994022fdc3ec08e9618a1092

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-25-reterminal-pi4-gles3-eb7a9fcd-msaa-ms3` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #592, item `rt-msaa-run2` (ROADMAP stage 4, cause RC8): image MS3 of
`tools/cts/reterminal-msaa-tree.txt`, built from origin/main eb7a9fcdd (the
msaa-flip commit, with the RC8 fix commits before it) **without** `MSAA_FBO`
in the environment: since eb7a9fcdd the rpi_4b dEQP-GLES3 images take
msaa-fbo by default, and the image's build has
`EXTRA_CONF_FILE=msaa-fbo.conf` and `CONFIG_YAKOGL_MSAA_FBO=y` (the crate's
`msaa-fbo` feature on). Measured on the reTerminal (CM4: Compute Module 4,
BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.
The rerun of rt-msaa-run1's image of the same label
(`2026-12-24-reterminal-gles3-39c826f5-msaa-ms3`).

## The run

| Image | Filter | Image sha256 |
|---|---|---|
| MS3 | `dEQP-GLES3.functional.shaders.derivate.dfdx.texture.msaa4.*,dEQP-GLES3.functional.shaders.derivate.dfdy.texture.msaa4.*,dEQP-GLES3.functional.shaders.derivate.fwidth.texture.msaa4.*` | `f52681a75fc87a9b1160d5c79b3a880611374bc2e2e02fb6a189bb1f2f4812a1` |

Rows: shaders.derivate dfdx, dfdy and fwidth texture.msaa4.

Verdict line (as `tools/board.sh` printed it) and the image's end line:

```
board.sh reterminal MS3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
v3d_deqp: build eb7a9fcdd DONE: 24 cases, P 0 F 24 R 0 N 0 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/reterminal-msaa-tree.txt <img-dir>`
  (no `MSAA_FBO`) from a clean checkout of origin/main eb7a9fcdd.
- `RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin> <rundir> MS3`
  (`RETERMINAL_HOST` and `RETERMINAL_UART`, the farm console's RFC 2217
  URL, from the lease environment). The run came back to Linux through the PM
  watchdog.

## Files

- `MS3.console.txt`: the UART console of the run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed, through `tools/cts/console-redact.py`;
  the root PARTUUID on the firmware's command-line echo is `<partuuid>`.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`).
