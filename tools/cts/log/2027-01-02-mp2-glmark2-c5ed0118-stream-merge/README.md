<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: one vertex stream for interleaved attributes and refract's extra reads

Plan #629 item stream-merge-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080. It repeats the run of
`2027-01-01-mp2-glmark2-c3d1894e-refract-streams` ("the earlier slice") on a
build that has `df5214965` (arrays interleaved in one buffer object share one
vertex stream).

## Result

**The extra reads of the interleaved bunny are still there.** Its mode 0 less
mode 4 is as large as before. No scene changed at either mode. So two streams
over one buffer are not what causes the extra reads.

The merge is in effect in this image: in both passes the command stream of
each kick of the interleaved bunny is 24 bytes shorter than in the earlier
slice (2032 to 2008, 1816 to 1792), and that of the two-buffer bunny is the
same.

**Unit.** KiB below are real KiB. This build's head line says `count 16 B`.
The earlier slice counted 8 B per unit, so its figures are doubled here.

## What ran

- Commit: origin/main `c5ed01184` (`c5ed0118463653f96298a9be6faf473ee17e91c9`),
  clean tree; Zephyr `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2
  `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus:
  - refract image (sha256
    `bd717c3662f26af02c4a0d2c06d95479d5d281e581d5e8e151d43724dd89c319`):
    the earlier slice's options, `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
    '-DCONFIG_GLMARK2_SIZE="400x300"' -DCONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y
    -DCONFIG_GLMARK2_GC_LANE_Z_MODE=4 -DCONFIG_GLMARK2_KICK_SERIES=y` and the
    same five `-b refract...:nframes=48` arguments;
  - look image (sha256
    `6952cf4d7f9efa3a48571d9a867e8a3ac6efe839dc64d87f17d0ffbdd02d3d06`):
    the same without `KICK_SERIES` and without `:nframes=48`, so each scene
    stays on the screen long enough to be captured;
  - 800x600 image (sha256
    `c98ef1d8c9b20cbcc774e4da234f552553750450ed075e733a4b185c937381f4`):
    `'-DCONFIG_GLMARK2_ARGS="-b build:use-vbo=true:interleave=true -b shading
    -b jellyfish"'`.
- Runs, from the board's own microSD: `BOARD_CONSOLE_LOG=<file>
  tools/mp2s_session.sh --count <2, 1, 1> --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <zephyr.bin>`
  (`BOARD_HOST` from the lease, `MP2_SUDO` empty).

The record check's verdict and the driver's last line, per session:

```
refract: VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
refract: mp2s-session: PASS
look:    VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
look:    mp2s-session: PASS
800x600: VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
800x600: mp2s-session: PASS
```

Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0.
Every scene of the refract image stored all its kicks. The date is the host's
(UTC). After each session the board was in OpenSTLinux, and its U-Boot
environment and `/boot` were as before.

## The interleaved bunny, before and after

KiB read a frame, boots 1 / 2. "Same angle" is the earlier slice's method: the
sum of a frame's kicks (without frame 0), the other run interpolated to the
time of that frame's first submit. "Page 3" is the scene's mean.

| | `c3d1894e`, two streams | `c5ed0118`, one stream |
| --- | --- | --- |
| page 3, mode 0 | 50464 / 51284 | 50803 / 50532 |
| page 3, mode 4 | 44416 / 44424 | 44406 / 44410 |
| mode 0 - 4, same angle | +7315 / +7308 | +7300 / +7304 |
| of it, the pass into the window | +7323 / +7311 | +7306 / +7317 |

## Every scene, mode 0 less mode 4 at the same angle

KiB read a frame, boots 1 / 2.

| scene | `c3d1894e` | `c5ed0118` |
| --- | --- | --- |
| bunny, two buffers | +133 / +110 | +155 / +147 |
| bunny, interleaved | +7315 / +7308 | +7300 / +7304 |
| cat, two buffers | +215 / +209 | +196 / +213 |
| cat, interleaved | +197 / +208 | +190 / +203 |
| bunny, interleaved, client arrays | +237 / +264 | +279 / +278 |

## New less old, each mode by itself, same angle

Both slices' kicks of one scene and mode, boots 1 / 2. Reads are KiB a frame,
busy is kcycles a frame in the pass into the window.

| scene | mode | reads | busy, window pass |
| --- | --- | --- | --- |
| bunny, two buffers | 0 | -6 / -3 | +5 / +4 |
| bunny, interleaved | 0 | +11 / -27 | +2 / -4 |
| cat, two buffers | 0 | -8 / -4 | +1 / 0 |
| cat, interleaved | 0 | -4 / -3 | -1 / -1 |
| bunny, client arrays | 0 | +26 / +7 | -17 / -21 |
| bunny, two buffers | 4 | +2 / -14 | +1 / 0 |
| bunny, interleaved | 4 | +8 / -2 | -1 / +1 |
| cat, two buffers | 4 | +11 / -7 | -1 / +1 |
| cat, interleaved | 4 | +4 / +4 | +1 / 0 |
| bunny, client arrays | 4 | -12 / -2 | -9 / -11 |

In the pass into the texture the interleaved bunny is 24 to 28 kcycles below
the earlier slice at both modes, of about 5540. The other scenes are within
12.

## Mode 4: is the merged buffer form slower too?

No. Interleaved bunny from its buffer less the same from client arrays, busy
kcycles of the window's pass at the same angle, boots 1 / 2:

| | `c3d1894e` | `c5ed0118` |
| --- | --- | --- |
| mode 0 | +516 / +520 | +544 / +542 |
| mode 4 | -685 / -684 | -680 / -668 |

The client-array arm is still the slower one at mode 4 by the same amount, and
the merged buffer form is as fast as the two-stream form was. One stream is
therefore not what makes the client-array arm slower there. Why it is stays
open.

## By eye (NanoKVM, HDMI)

Screenshots were taken against the console's scene headers. A shot just after
a header can still show the scene before (its last frame) while the next one
loads.

| scene | mode 0 | mode 4 |
| --- | --- | --- |
| refract, bunny, two buffers | whole | whole |
| refract, bunny, interleaved | whole | whole |
| refract, cat, two buffers | whole | whole |
| refract, cat, interleaved | whole | whole |
| refract, bunny, interleaved, client arrays | whole | whole |

800x600 image: `build:use-vbo=true:interleave=true` (horse) whole, `shading`
(cat) whole, `jellyfish` whole (bell and tentacles; the tentacles leave the
window at its lower edge). No speckle and no missing triangles in any of them.
The two measured boots of the refract image were too short to capture every
scene; the shots taken in them showed whole cats.

## What this leaves

- The one-stream client-array arm has no extra and the one-stream buffer form
  has it. They still differ in where the vertices lie (a buffer object against
  a copy made for each draw), which this run does not separate.
- Still needed for the extra, by the earlier slice: the interleaved layout,
  the long draw or large buffer, and the long vertex program of mode 0.
