<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-reterminal-gles3-7d917455-mrt4knob-b: Pi 4 dEQP-GLES3 mrt4knob-b at 7d917455, measured on the reTerminal (CM4)

commit: 7d9174550abe73574cf8f271434c4ecd80f98ea0

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-23-reterminal-pi4-gles3-7d917455-mrt4knob-b` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

**Four draw targets, knob on:** the image was built with `V3D_DEQP_MRT4=1`
(`-DCONFIG_V3D_DEQP_MRT4=y` in the resolved `.config`: the image calls
`v3d_debug_set_draw_targets(4)` before dEQP starts). This is not the shipped
three-target V3D configuration.

Plan #505, item `rt-mrt4knob-b3` (ROADMAP stage 4, cause RC14): the
implementation_limits and draw_buffers_indexed rows of
`tools/cts/reterminal-mrt4-tree.txt`, with color_clear, the regression guard
that the table puts in the same image. One image: M4A1.

## This run: image M4A1

Filter: `dEQP-GLES3.functional.implementation_limits.*,dEQP-GLES3.functional.color_clear.*,dEQP-GLES3.functional.draw_buffers_indexed.*`,
the `# image M4A1:` row of `tools/cts/reterminal-mrt4-tree.txt`, in mustpass
order on one GL context. Image sha256 `81afb1bcc71b1e2d9d0147e4bb9f33cce08c9dbf45d7f13e0e30136435b9c490`.

Result: every implementation_limits and color_clear case Pass, among them
`implementation_limits.max_draw_buffers` and `max_color_attachments` (the
RC14-limit-max-draw-buffers cases); every draw_buffers_indexed case
NotSupported (`GL_EXT_draw_buffers_indexed` / `GL_KHR_blend_equation_advanced`
not exposed), as `docs/es3/mrt4-expected.tsv` predicts. No Fail,
ResourceError or Crash (`cases.tsv`).

## Verdict line (as `tools/board.sh` printed it) and the image's end line

```
board.sh reterminal M4A1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
v3d_deqp: build 7d9174550 DONE, none failed: 144 cases, P 68 F 0 R 0 N 76 other 0
```

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `V3D_DEQP_MRT4=1 DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/reterminal-mrt4-tree.txt <img-dir> M4A1`
  from a clean checkout of origin/main 7d9174550.
- `RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin> <rundir> M4A1`
  (`RETERMINAL_HOST` from the lease, and `RETERMINAL_UART` the leased
  `reterminal-console` bridge's RFC 2217 URL, from the environment). The run
  came back to Linux through the PM watchdog; it needed no person.

## Files

- `M4A1.console.txt`: the UART console of the run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed, through `tools/cts/console-redact.py`.
  The root partition's PARTUUID on the firmware's command-line echo is
  replaced by `<partuuid>`. The Linux shutdown before the tryboot and the
  login after the watchdog reset are not kept.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
