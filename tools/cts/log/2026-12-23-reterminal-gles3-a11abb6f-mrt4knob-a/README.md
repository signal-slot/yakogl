<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-reterminal-gles3-a11abb6f-mrt4knob-a: Pi 4 dEQP-GLES3 mrt4knob-a at a11abb6f, measured on the reTerminal (CM4)

commit: a11abb6fad15855d146f3b1114ca75349c3832ae

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-23-reterminal-pi4-gles3-a11abb6f-mrt4knob-a` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

**Four-target knob on:** every image was built with `V3D_DEQP_MRT4=1`
(`-DCONFIG_V3D_DEQP_MRT4=y`, which calls `v3d_debug_set_draw_targets(4)`), so
V3D answered four draw buffers and four colour attachments. This is not the
default (knob-off, three-target) driver of this commit.

Plan #505 (ROADMAP stage 4, cause RC14, multiple render targets on V3D 4.2),
item `rt-mrt4knob-a3`: the fragment_out, state_query and
shaders.constant_expressions rows of `tools/cts/reterminal-mrt4-tree.txt`
(images M4FR1, M4FR2, M4SQ, M4S01) and, as the regression guard of the
fragment outputs, the table's fragment_ops.blend rows (M4FO1 .. M4FO4).
One image per run, each on a freshly booted board.

## Results (the images' own end lines)

| Image | Filter | End line |
|---|---|---|
| M4FR1 | `fragment_out.array.*` | 420 cases, P 372 F 0 R 0 N 48 |
| M4FR2 | `fragment_out.basic.*`, `fragment_out.random.*` | 520 cases, P 453 F 0 R 0 N 67 |
| M4SQ | `state_query.*` | 952 cases, P 941 F 2 R 0 N 9 |
| M4S01 | `shaders.constant_expressions.*` | 778 cases, P 778 |
| M4FO1 | `fragment_ops.blend.default_framebuffer.equation_src_func_dst_func.*` | 677 cases, P 677 |
| M4FO2 | `fragment_ops.blend.default_framebuffer.{rgb_equation_alpha_equation,rgb_func_alpha_func}.*` | 475 cases, P 475 |
| M4FO3 | `fragment_ops.blend.fbo_srgb.equation_src_func_dst_func.*` | 677 cases, P 677 |
| M4FO4 | `fragment_ops.blend.fbo_srgb.{rgb_equation_alpha_equation,rgb_func_alpha_func}.*` | 475 cases, P 475 |

The two Fails are `state_query.integers.max_samples_getfloat` and
`max_samples_getinteger64` (multisample, RC8, not the draw-target count).
`max_draw_buffers` and `max_color_attachments` in their `getfloat` and
`getinteger64` forms Pass with four targets; the 26 `fragment_out.random`
seeds that failed at three targets Pass; `constant_expressions.other.complex_*`
Pass. No ResourceError, Crash or GPU recovery.

## Verdict lines (as `tools/board.sh` printed them)

```
board.sh reterminal M4FR1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal M4FR2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal M4SQ rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal M4S01 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal M4FO1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal M4FO2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal M4FO3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal M4FO4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=353s measured_on=reTerminal(CM4)
```

## Images

Built from a clean checkout of origin/main a11abb6fa:

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
  (VK-GL-CTS at 93bca01).
- Stage 2: `V3D_DEQP_MRT4=1 DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh
  tools/cts/reterminal-mrt4-tree.txt <img-dir> M4FR1 M4FR2 M4SQ M4S01 M4FO1
  M4FO2 M4FO3 M4FO4`.

| Image | sha256 |
|---|---|
| M4FR1 | `85c82486d2070229ebb529e3a5ee4665ffe870380b36c65e2ee2e57db7676098` |
| M4FR2 | `e92259f0e47bcdc8c0e7b20e48a51e1c23dd50d17bdc13c49ba1226c37296b11` |
| M4SQ | `dc937fb070576e0c09ab4b9ffa8cdf1ef7d0dbb47369499fe38230975340075d` |
| M4S01 | `1ed7fad5449a3de98a4184e533271c57b1c6914b8c6d91d4afa77d6317310c9b` |
| M4FO1 | `71eeefdf697dd6e392898c2a159945f8ae7ec34bc9efb74e24493e4615ad2c9c` |
| M4FO2 | `c2a316be7946b0169be92a42e68b18a817c533c16ce7fc9b792ff700303b1a24` |
| M4FO3 | `357307a94a87a50bd4504efac1650761d2d06a567ff7b08758950b3fe0f329f1` |
| M4FO4 | `ce59be3c9008927e058f749d717f5a514911b77b016e3ae214bac33bf81cfad4` |

## How it was run

Each image with `RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin>
<rundir> <LABEL>` (`RETERMINAL_HOST` from the lease), in the order of the
table above. The console came by the file route of
`docs/notes/reterminal-cm4.md`: `BOARD_UART=file:<path>`, the file filled
during the whole session by `tools/uart_rfc2217.py capture` on the leased
`reterminal-console` bridge (one client; no MCP read loop was needed). Each
run came back to Linux through the PM watchdog; no run needed a person.

## Files

- `<LABEL>.console.txt`: the UART console of the run, from the firmware's
  first line to the image's `v3d_deqp: build ... DONE` line, the host clock
  prefix, carriage returns and NUL bytes removed, through
  `tools/cts/console-redact.py`. The root partition's PARTUUID on the
  firmware's command-line echo is replaced by `<partuuid>`. The Linux
  shutdown before the tryboot and the login after the watchdog reset are not
  kept.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
