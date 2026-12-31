<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-x2-glmark2-0d5fb15c-flip

commit: 0d5fb15cb4e95438b295a85d98b70dbb07a9e4e2

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.

Plan #634 item x2-flip-check, issue #34069: the board check of change 1 of `docs/notes/window-show-without-copy.md`, the flip that does not wait.

## What ran

Images from 0d5fb15cb (the flip change, on `origin/main`), and one control from its parent 6f4667dfc.
Zephyr af17c0c8aa2a, nightly rustc 1.101.0-nightly (5d8fec066 2026-10-16), board `armadillo_x2/mimx8ml8/a53`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`.
The HDMI output ran at 1920x1080 (adopted from Linux).

- `tools/probes/armadillo_x2/lcdif_flip`, two runs, `CONFIG_LCDIF_FLIP_HOLD_S=10`, `CONFIG_LCDIF_FLIP_STREAM_S=20`. The probe writes the LCDIF's registers itself; it does not call the changed `lcdifv3::flip`.
- glmark2, `CONFIG_GLMARK2_ARGS="-b build:use-vbo=false:duration=30 -b ideas:duration=30 -b terrain:duration=30"`, with `CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3`, then `=1`, then `=1` from 6f4667dfc (`image=before=6f4667df` in cases.tsv).

Run with `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=... tools/board.sh x2 run <image> records/x2 <name>` (kexec-dev, development runs).
Each console runs from the image's `sample:` line to U-Boot's `reset cause:` line.

## Verdict lines, in the order run

### flip-probe-1

- record: `20261231-1458-flip-probe-35191ea2`
- image sha256: `35191ea2e56ef29ac39e79910d44038630eadca69efa931edd79824e740dd99b`

```
board.sh x2 flip-probe rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=0 record=594b020e,00000402,00000000 back_after=131s (kexec-dev: a development run, never a row)
```

### flip-probe-2

- record: `20261231-1502-flip-probe2-35191ea2`
- image sha256: `35191ea2e56ef29ac39e79910d44038630eadca69efa931edd79824e740dd99b`

```
board.sh x2 flip-probe2 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=0 record=594b020e,00000402,00000000 back_after=130s (kexec-dev: a development run, never a row)
```

### gm-screens3

- record: `20261231-1505-gm-screens3-dd57079e`
- image sha256: `dd57079e3b6db1b53e06d8cd048a3daf4ffbb03294ddbd7c8443181be0f07034`

```
board.sh x2 gm-screens3 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f0029,610c003f back_after=135s unsupported=0 (kexec-dev: a development run, never a row)
```

### gm-screens1

- record: `20261231-1508-gm-screens1-9c8268b2`
- image sha256: `9c8268b20facbeaf153bc44dcd033c70141fe02b9388b6c291ce673f18e904f6`

```
board.sh x2 gm-screens1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f0021,610c003f back_after=139s unsupported=0 (kexec-dev: a development run, never a row)
```

### gm-before1

- record: `20261231-1510-gm-before1-a8070f1c`
- image sha256: `a8070f1cd2fc8d881cca52536104f175062336e68e1b96102e090497e3e6172e`

```
board.sh x2 gm-before1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f0021,610c003f back_after=140s unsupported=0 (kexec-dev: a development run, never a row)
```

The probe's `verdict=failed` is its own design: the address register reads back the last write, so it prints `lcdif_flip: verdict: unknown (...): judge the held pictures` and ends as a failure. The pictures are the result.

## Captures

Screenshots of the HDMI output through the NanoKVM, looked at in the session; the image files are not kept. A screenshot returns the frame of the request before it, so the first of each group was not counted.

Probe:

- The hold controls for blue and red (run 2) showed blue and red. The green control was not captured.
- The held pairs with the second write at 70-80 % and 90-100 % of the frame showed green, the second address. The pairs at 0-10 % and 50-60 % were not captured (the slice `2026-12-30-x2-probe-0cee9c6b-lcdif-flip` holds an earlier run of all of them).
- Seven captures during the stream of run 1 were plain green.

glmark2, three screen buffers: six captures during build, six during ideas, five during terrain.
glmark2, one screen buffer: three during build, two during ideas, two during terrain.
Each showed one whole picture in the 800x600 window at the top left, with the rest of the screen black: the horse, the ideas scene, the terrain.
No capture showed a torn frame, a mixture of two frames or an older scene. In some ideas captures the lamp is cut by the window's top edge.
The control at one buffer was not captured.

## Consoles

- No `recovering the GPU` line in any run; every verdict line says `resets=0`.
- No `display held every window buffer` line.
- One buffer: `board: a copied window is shown through 1 1920x1080 screen buffer(s)`; three: `... through 3 ...`.

## Timing at one screen buffer

In cases.tsv, `screens=1 image=flip` against `image=before=6f4667df`: build and terrain differ by under 0.2 %, ideas by under 0.5 %, one run each.

## What this does not show

The doubt the probe of 2026-12-30 left stays open: a flip loaded one frame late.

- A held pair ends on the second picture whether the first address was loaded in between or not.
- The stream writes the second address at once or halfway to the VSYNC, never just before it. A late load there would show red in a part of the frames only, and a few captures can miss that.
- No held pair writes the second address closer than 200 us to the VSYNC, and no VSYNC is placed between the steps of the write on purpose.
- With three buffers glmark2's flips fall at drifting times, but no line says when, and a buffer scanned one frame too long would be one frame on the screen, which a few screenshots a second will not catch.

The images on main cannot settle this. It needs a probe whose stream writes the second address at chosen times before the VSYNC (200, 60, 20 and 5 us), so that a late load is on the screen in a fixed part of all frames.
