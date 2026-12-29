<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-reterminal-gles3-449c7443-mrt4knob-fbo: Pi 4 dEQP-GLES3 mrt4knob-fbo at 449c7443, measured on the reTerminal (CM4)

commit: 449c7443f658cd51cba48212e2e9b4d2f8913029

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-23-reterminal-pi4-gles3-449c7443-mrt4knob-fbo` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.



Plan #505, item `rt-mrt4knob-fbo` (ROADMAP stage 4, cause RC14): the fbo rows
of `tools/cts/reterminal-mrt4-tree.txt` with four draw targets. Every image was
built with `V3D_DEQP_MRT4=1` (`CONFIG_V3D_DEQP_MRT4=y`, the knob on); each
console shows `deqp: v3d_debug_set_draw_targets(4) -> 3 (CONFIG_V3D_DEQP_MRT4=y)`
(the setter returns the previous count). fbo.render and fbo.msaa are not in the
table and did not run.

## The runs

| Image | Filter | Image sha256 |
|---|---|---|
| M4FB1 | `dEQP-GLES3.functional.fbo.api.*,dEQP-GLES3.functional.fbo.completeness.*` | `bf14fb4986a721bc98dae8fc250fba093e4a85f5622012eaa2cf6f34445f0859` |
| M4FB2 | `dEQP-GLES3.functional.fbo.blit.*` | `34b750bf4db01b85a9bad9bce4d2cc4e8b842c61c2cbe3f0e9f6ebc78371e4f2` |
| M4FB3 | `dEQP-GLES3.functional.fbo.color.*,dEQP-GLES3.functional.fbo.invalidate.*` | `d1ab9ea9141e2ccc2d8daf0c2fcda1eb01f2553a66ce75e1f77bf8038f353b14` |

Verdict lines (as `tools/board.sh` printed them) and the images' end lines:

```
board.sh reterminal M4FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal M4FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal M4FB3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=353s measured_on=reTerminal(CM4)
v3d_deqp: build 449c7443f DONE, none failed: 598 cases, P 591 F 0 R 0 N 7 other 0
v3d_deqp: build 449c7443f DONE, none failed: 641 cases, P 495 F 0 R 0 N 146 other 0
v3d_deqp: build 449c7443f DONE: 433 cases, P 388 F 8 R 0 N 37 other 0
```

The eight Fails are `fbo.invalidate.{sub,whole}.unbind_blit_msaa_{color,depth,depth_stencil,stencil}`
(`GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT` at es3fFboTestCase.cpp:146), the multisample
cases of RC8, not of RC14. Each case's status equals the knob-free reTerminal
slices `2026-12-15-reterminal-gles3-e8817665-fb1`, `2026-12-22-reterminal-gles3-1496ad6a-fb2`,
`-fb3` and `-fb4`: no case changed with four targets.

`python3 -I tools/cts/mrt4-verdict.py --gpu v3d cases.tsv` prints
`MRT4 VERDICT v3d FAIL n_match=0 n_regress=0 n_missing=157`: `docs/es3/mrt4-expected.tsv`
has no fbo rows for v3d42, so none of these cases is judged, and the 157 missing
are the expected cases of the other rows (implementation_limits, state_query,
draw_buffers_indexed, fragment_out, constant_expressions, precision, gl_test 245),
which this slice does not hold.

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01). Stage 2: `V3D_DEQP_MRT4=1 DEQP_MODULE=gles3
  tools/cts/pi4-deqp-images.sh tools/cts/reterminal-mrt4-tree.txt <img-dir> M4FB1 M4FB2 M4FB3`
  from a clean checkout of origin/main 449c7443f.
- Each image on a freshly booted board, in the order M4FB1, M4FB2, M4FB3, with
  `RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin> <rundir> <LABEL>`
  (`RETERMINAL_HOST` and `RETERMINAL_UART`, the farm console's RFC 2217 URL,
  from the lease environment, read while the console's MCP did not hold the
  bridge). Each run came back to Linux through the PM watchdog.

## Files

- `<LABEL>.console.txt`: the UART console of each run, from the firmware's first
  line to the image's `v3d_deqp: build ... DONE` line, the host clock prefix,
  carriage returns and NUL bytes removed, through `tools/cts/console-redact.py`;
  the root PARTUUID on the firmware's command-line echo is `<partuuid>`.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`).
