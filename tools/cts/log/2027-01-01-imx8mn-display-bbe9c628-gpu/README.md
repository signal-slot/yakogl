<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: a picture drawn by the GPU on the Waveshare panel, seen by the camera, at bbe9c628

Plan #598 item gpu-panel-session, issue #7 (ROADMAP stage 5). Measured on the
i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on 2027-01-01,
01:37 to 01:58 UTC (host clock). The HDMI cable is on the Waveshare round
3.4-inch 800x800 panel; the camera `tailvision-imx8mn` looks at it.

**Result.** All three cases passed in both cold starts. The Slint cluster,
drawn by the GC7000UL, is on the panel through `board_show()`, in the panel's
own mode, and it moves.

## What ran

- Commit `bbe9c628` (`bbe9c628e349`, on origin/main); it contains
  `e0c8cbab2`, the board's `board_show()`.
- `examples/slint` for `imx8m_nano_evk/mimx8mn6/a53` with
  `-DYAKOGL_WERROR=ON -DCONFIG_YAKOGL_BOARD_ANIMATE_S=120` (the default, 10 s,
  is short for a camera). Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1; the
  `slint-build:` line in `console.txt` names the Rust inputs.
- `zephyr.bin` 4431680 bytes, sha256
  `80643d82ed88453bb1c4ad4404396ac984ddaaef42c1f7f73f8c3a953bc56141`, CRC-32
  `0e1d738b`. `tools/imx8mn-image-preflight.py`: PASS.
- Route: `IMX8MN_FROM=power tools/board.sh imx8mn linux` and a power cycle,
  `tools/board.sh imx8mn stage <zephyr.bin> 2`, then per start
  `IMX8MN_FROM=power tools/board.sh imx8mn run --staged <zephyr.bin> records/imx8mn <name>`
  and a power cycle. Never `arm`.
- One more power cycle before the first start did not reach U-Boot's prompt:
  the jog image started (`verdict=jog_started`), our image did not run, and
  the same step was done again.

## The console (console.txt)

The same in both starts:

```
display: mode 800x800@59400000 from edid, fit ok
adv7535: up, 800x800 at 59400000 Hz, 4 lanes, hdmi
board: first show: the 800x800 window at 0x80060000 is scanned in place, 4 lanes at 356400000 a lane, rc 0
yakogl: draws refused 0
slint: PASS
```

The sample prints the first `board_show()` that fails; it printed none.
`slint: PASS` is about the run, not the picture: the sample's own pixel check
is for 1024x600 and is skipped at 800x800, so the camera is the evidence for
the picture. The `slint-frame:` lines are not a result of this session.

The runner's verdict lines:

```
board.sh imx8mn slint-gpu1b rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b0217,00000001,00000000,00000000 back_after=186s
board.sh imx8mn slint-gpu2 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b0217,00000001,00000000,00000000 back_after=186s
```

## What the camera saw

Two pictures in each start, `take_screenshot` with `manual_corners`
(583,661) (1157,335) (1483,909) (909,1235), which turns the panel upright (it
lies about 30 degrees counter-clockwise in the frame). "Drive time" is when
`demo_vehicle()` of `examples/slint/rust/src/lib.rs` has that speed.

| start | moment | speed | gear | fuel segments lit | left turn arrow | drive time |
|---|---|---|---|---|---|---|
| 1 | first | 90 | D3 | 4 | off | 12 s |
| 1 | second | 41 | D2 | 3 | off | 27 s |
| 2 | first | forties, second digit burnt out | not legible | 4 | on | about 7 s |
| 2 | second | 110 | D4 | 4 | off | 14 s |

The speed band, the RPM band and the power bar stand where the drive has them
at those times. In start 1's first picture the power bar shows two lengths,
one dim: the exposure spans the drop from 6000 to 1500 rpm that the drive has
at 12 s.

Against the layout in `examples/slint/cluster/ui/800x800`:

- **Orientation:** the RPM dial is on the left, the speed dial on the right,
  the indicators above and the bars below; the text reads the right way. Not
  mirrored, not turned.
- **Round fit:** everything is inside the visible circle, also the outermost
  parts, the left end of the power bar and the frame number at the right.
  The space above and below the cluster is the layout's own.
- **Colours:** red and blue are not swapped. The red ticks at the end of the
  RPM dial are pink beside white ones (lower green, same red), the RPM band
  (amber) is warm beside the cool speed band, and the power and fuel bars
  (blue) have a blue to cyan glow. Swapped, the ticks and the RPM band would be
  blue and the bars orange.
- **Torn or stale frames:** none seen. The camera's recordings of the moving
  picture (about 32 s in start 1, 45 s in start 2, 56 frames/s, none dropped)
  gave "No glitch found". The recordings are dark and noisy, so a faint tear could
  have been missed.

Limits: the room was dark, so the camera's exposure burns the lit parts out to
white and puts its own magenta and blue cast on the black background (the Jog
Display's picture has the same cast). Small text and exact colours could not be
judged, and this is not a pixel compare. The pictures stay out of the tree
(they show the room).

## The board afterwards

`tools/board.sh imx8mn linux`, then `tools/board.sh imx8mn disarm`
(`disarm done`), then a power cycle with nothing sent: the Jog Display started
by itself (the end of `console.txt`), and the camera shows it on the panel.
Nothing but the staged `/yakogl` files was written to the eMMC, and nothing to
U-Boot's environment.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`: both cold starts from SPL to the reset and the jog image's
  start, and the last power cycle.
