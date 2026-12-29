<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-24-reterminal-gles3-55c2211e-mrt4flip-x2: Pi 4 dEQP-GLES3 mrt4flip-x2 at 55c2211e, measured on the reTerminal (CM4)

commit: 55c2211eef5dcaf0d53c12247349e87aa5484026

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-24-reterminal-pi4-gles3-55c2211e-mrt4flip-x2` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Measured on the reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), not on the Raspberry Pi 4.

Plan #505, item `rt-mrt4flip-confirm-3` (ROADMAP stage 4, cause RC14): image F4X2 of
`tools/cts/reterminal-mrt4flip-tree.txt`, built from origin/main 55c2211ee, which holds the
V3D DRAW_TARGETS flip (fef857bc7: the V3D arm answers 4 draw targets in the ES 3.0 report).
Built without the knob: `V3D_DEQP_MRT4` unset, the image's .config has
`# CONFIG_V3D_DEQP_MRT4 is not set`, and the console has no `v3d_debug_set_draw_targets` line,
so the four draw targets come from the default.

| Image | Filter | Image sha256 |
|---|---|---|
| F4X2 | `dEQP-GLES3.functional.shaders.matrix.sub.*,dEQP-GLES3.functional.shaders.matrix.sub_assign.*,dEQP-GLES3.functional.shaders.matrix.negation.*,dEQP-GLES3.functional.shaders.matrix.unary_addition.*,dEQP-GLES3.functional.shaders.matrix.pre_decrement.*,dEQP-GLES3.functional.shaders.matrix.pre_increment.*,dEQP-GLES3.functional.shaders.matrix.post_decrement.*,dEQP-GLES3.functional.shaders.matrix.post_increment.*,dEQP-GLES3.functional.shaders.matrix.determinant.*,dEQP-GLES3.functional.shaders.matrix.inverse.*,dEQP-GLES3.functional.shaders.matrix.matrixcompmult.*,dEQP-GLES3.functional.shaders.matrix.outerproduct.*,dEQP-GLES3.functional.shaders.matrix.transpose.*` | `63fe13b59fa44d1edbba3ca56ccfe8fd481cdd29a6498e9e84a30f2f55f63261` |

Verdict line (as `tools/board.sh` printed it) and the image's end line:

```
board.sh reterminal F4X2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=352s measured_on=reTerminal(CM4)
v3d_deqp: build 55c2211ee DONE, all passed: 900 cases, P 900 F 0 R 0 N 0 other 0
```

How it was built and run:

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b` (VK-GL-CTS at 93bca01).
  Stage 2: `DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh tools/cts/reterminal-mrt4flip-tree.txt <img-dir>`
  from a clean checkout of 55c2211ee, `V3D_DEQP_MRT4` not set.
- The image with `RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin> <rundir> F4X2`
  (`RETERMINAL_HOST` and `RETERMINAL_UART`, the farm console's RFC 2217 URL, from the lease
  environment, read while the console's MCP did not hold the bridge); the images ran one after
  another, each booted from Linux by tryboot and back to Linux through the PM watchdog.
- `F4X2.console.txt`: the run's UART console (host clock prefix kept), through `tools/cts/console-redact.py`.
