<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-25-reterminal-gles3-eb7a9fcd-msaa-ms2: Pi 4 dEQP-GLES3 msaa-ms2 at eb7a9fcd, measured on the reTerminal (CM4)

commit: eb7a9fcdd86e685c994022fdc3ec08e9618a1092

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-25-reterminal-pi4-gles3-eb7a9fcd-msaa-ms2` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #592, item `rt-msaa-run2` (ROADMAP stage 4, cause RC8): image MS2 of
`tools/cts/reterminal-msaa-tree.txt`, built from origin/main eb7a9fcdd (the
msaa-flip commit, with the RC8 fix commits before it) **without** `MSAA_FBO`
in the environment: since eb7a9fcdd the rpi_4b dEQP-GLES3 images take
msaa-fbo by default, and the image's build has
`EXTRA_CONF_FILE=msaa-fbo.conf` and `CONFIG_YAKOGL_MSAA_FBO=y` (the crate's
`msaa-fbo` feature on). Measured on the reTerminal (CM4: Compute Module 4,
BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.
The rerun of rt-msaa-run1's image of the same label
(`2026-12-24-reterminal-gles3-39c826f5-msaa-ms2`).

## The run

| Image | Filter | Image sha256 |
|---|---|---|
| MS2 | `dEQP-GLES3.functional.multisample.fbo_4_samples.*,dEQP-GLES3.functional.multisample.fbo_8_samples.*,dEQP-GLES3.functional.multisample.fbo_max_samples.*,dEQP-GLES3.functional.rasterization.fbo.rbo_multisample_4.*,dEQP-GLES3.functional.rasterization.fbo.rbo_multisample_max.*` | `4fc83610716d54231cac530e94cec035e0fc4123cdc90288d27419029d26d5df` |

Rows: multisample.fbo_4_samples, fbo_8_samples, fbo_max_samples and rasterization.fbo.rbo_multisample_4, rbo_multisample_max.

Verdict line (as `tools/board.sh` printed it) and the image's end line:

```
board.sh reterminal MS2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=355s measured_on=reTerminal(CM4)
v3d_deqp: build eb7a9fcdd DONE: 72 cases, P 48 F 0 R 8 N 16 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/reterminal-msaa-tree.txt <img-dir>`
  (no `MSAA_FBO`) from a clean checkout of origin/main eb7a9fcdd.
- `RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin> <rundir> MS2`
  (`RETERMINAL_HOST` and `RETERMINAL_UART`, the farm console's RFC 2217
  URL, from the lease environment). The run came back to Linux through the PM
  watchdog.

## Files

- `MS2.console.txt`: the UART console of the run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed, through `tools/cts/console-redact.py`;
  the root PARTUUID on the firmware's command-line echo is `<partuuid>`.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`).
