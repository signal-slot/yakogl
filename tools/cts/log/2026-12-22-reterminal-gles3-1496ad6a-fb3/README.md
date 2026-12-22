<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-22-reterminal-gles3-1496ad6a-fb3: Pi 4 dEQP-GLES3 fb3 at 1496ad6a, measured on the reTerminal (CM4)

commit: 1496ad6aefa6a2183687f9037db872756c687e73

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-22-reterminal-pi4-gles3-1496ad6a-fb3` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

Plan #578, item `rt-fbo-sq` (ROADMAP stage 4, issue #339): the first board
verdicts at origin/main 1496ad6ae of the V3D host fixes merged since the
reTerminal slices of 2026-12-15. One image per slice; this slice is image FB3.

## This run: image FB3

Filter: `dEQP-GLES3.functional.fbo.color.*,dEQP-GLES3.functional.fbo.depth.*,dEQP-GLES3.functional.fbo.multiview.*,dEQP-GLES3.functional.fbo.stencil.*`, the `# image FB3:` row of `tools/cts/pi4-gles3-tree.txt`,
in mustpass order on one GL context. Image sha256 `3410b9a4d17fd7c3c9803e2d497bdc57e0da7f80f48c429465ae2feb813ed171`.

Result: every `fbo.color.*`, `fbo.depth.*`, `fbo.multiview.*` and `fbo.stencil.*` case Pass or NotSupported: no Fail, ResourceError or Crash (`cases.tsv`).

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal FB3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
v3d_deqp: build 1496ad6ae DONE, none failed: 329 cases, P 293 F 0 R 0 N 36 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt <img-dir> FB2 FB3 FB4 SQ`
  from a clean checkout of origin/main 1496ad6ae.
- Each image on a freshly booted board, in the order FB4, FB2, FB3, SQ, with
  `RUN_BOUND=3600 tools/board.sh reterminal run <zephyr.bin> <rundir> <LABEL>`
  (`RETERMINAL_HOST`, and `RETERMINAL_UART` the farm console's RFC 2217
  URL, from the environment). Each run came back to Linux through the PM
  watchdog; no run needed a person.

## Files

- `FB3.console.txt`: the UART console of the run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed, through `tools/cts/console-redact.py`.
  The root partition's PARTUUID on the firmware's command-line echo is
  replaced by `<partuuid>`. The Linux shutdown before the tryboot and the
  login after the watchdog reset are not kept.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
