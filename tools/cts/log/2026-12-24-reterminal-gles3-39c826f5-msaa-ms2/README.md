<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-24-reterminal-gles3-39c826f5-msaa-ms2: Pi 4 dEQP-GLES3 msaa-ms2 at 39c826f5, measured on the reTerminal (CM4)

commit: 39c826f56bb42917b70a967fae0dd44af3acd1ca

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-24-reterminal-pi4-gles3-39c826f5-msaa-ms2` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #592, item `rt-msaa-run1` (ROADMAP stage 4, cause RC8): image MS2 of
`tools/cts/reterminal-msaa-tree.txt`, built with `MSAA_FBO=1`
(`driver/samples/zephyr/deqp/msaa-fbo.conf`, `CONFIG_YAKOGL_MSAA_FBO=y`: the
crate's `msaa-fbo` feature on; the build log names the merged
`msaa-fbo.conf` and `msaa-fbo=ON`). Measured on the reTerminal (CM4:
Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not
on the Raspberry Pi 4.

## The run

| Image | Filter | Image sha256 |
|---|---|---|
| MS2 | `dEQP-GLES3.functional.multisample.fbo_4_samples.*,dEQP-GLES3.functional.multisample.fbo_8_samples.*,dEQP-GLES3.functional.multisample.fbo_max_samples.*,dEQP-GLES3.functional.rasterization.fbo.rbo_multisample_4.*,dEQP-GLES3.functional.rasterization.fbo.rbo_multisample_max.*` | `1257555daf94bbe2bd388e9f662a0af4c93a48756201fc228dc77c9b1b4d147f` |

Verdict line (as `tools/board.sh` printed it) and the image's end line:

```
board.sh reterminal MS2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
v3d_deqp: build 39c826f56 DONE: 72 cases, P 48 F 0 R 8 N 16 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `MSAA_FBO=1 DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/reterminal-msaa-tree.txt <img-dir>`
  from a clean checkout of origin/main 39c826f56.
- On a freshly booted board, `RUN_BOUND=1800 tools/board.sh reterminal run
  <zephyr.bin> <rundir> MS2` (`RETERMINAL_HOST` and `RETERMINAL_UART`, the
  farm console's RFC 2217 URL, from the lease environment). The run came back to
  Linux through the PM watchdog.

## Files

- `MS2.console.txt`: the UART console of the run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed, through `tools/cts/console-redact.py`;
  the root PARTUUID on the firmware's command-line echo is `<partuuid>`.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`).
