<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-pi4-glmark2-5378294b-arms: glmark2 at the parent of ad3996d3, terrain's suspect

commit: 5378294b3fd6e4dc84e044eef03668caf007af67

Plan #278 item pi4-slowdown-arms, issue #1209. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2027-01-01 (UTC), 5 arms, one boot each, in the order
AR1-8316b958, AR2-5378294b, AR3-ad3996d3, AR4-c1c68550, AR5-f868cbd8.
The arms' slices are `2027-01-01-pi4-glmark2-<sha8>-arms`.

This arm is ad3996d3's first parent.

## What ran

- `5378294b` alone, from a worktree of it: `west build -p always -b rpi_4b
  <checkout>/driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC> -DCONFIG_YAKOGL_RAMLOG=y
  -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000 -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`.
  rustc 1.101.0-nightly (5d8fec066 2026-10-16), Zephyr `af17c0c8aa2a`, SDK 1.0.1,
  glmark2 `22c527cb`; the same for every arm.
- Image sha256 `f4e0d16e63badee2467b109ba75bc05c38221514816a507e0edc1fb0d7c85146`.
- Run: `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> <name>` with the lab's `BOARD_HDMI_TIMINGS`, tryboot, the
  runner of `e88387818`. The console file stays empty, so the two bounds only make the
  runner look for Linux from 60 s on instead of 420 s; their sum is the default's.
  Before each run the ring's magic word was cleared from Linux; after it Linux
  read the ring (`tools/cts/pi4-ramlog/README.md`). No byte was lost.

The ring was used because the serial bridge of the board's console still timed
out. `2026-12-31-pi4-glmark2-8316b958-rerun` shows that the ring does not change
the times.

Before the session `/boot/firmware` held what an earlier run named GT had left: its
image, its `tryboot.txt`, and `tryboot.txt.yk-orig`, whose presence makes the runner
refuse. The `.yk-orig` file was moved to the home directory for the session and moved
back after it; the listing and the sha256 sums after the session are those before it.

## Verdicts

As `tools/board.sh` printed them (it saw no console, so no end line):

```
board.sh pi4 AR2-5378294b rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=430s
```

As `tools/board.sh pi4 tally` gives them on a copy of the records with the ring's
text as `console.txt`:

```
board.sh pi4 AR2-5378294b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00ae,6184003f,00258320 back_after=430s unsupported=0
```

The console: 33 scenes ran, `glmark2: PASS`, draws refused 0.

## Clocks and throttling

ARM clock measured at the image's boot: 1800457088 Hz.
V3D clock 250000000 -> 500000000 Hz. From Linux before and after: throttled=0x0, 67.2 to 67.6 C.

## Times

Microseconds. `frame`, `gl` and `swap` are fields of `glmark2-frame:`, `wait` is
`wait.ns / frames` of `glmark2-counters:`, the job times are `glmark2-jobs:`. The
other arms' rows are copied from their slices of this session.

### terrain

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| 8316b958 | 33219 | 27991 | 5226 | 25381 | 4912, 4091, 5208, 190, 8572, 459, 289, 1756 | 25477 | 2630 |
| **5378294b** | 32154 | 23137 | 9015 | 25075 | 4895, 5208, 191, 8559, 457, 288, 1766, 2844 | 24208 | 2643 |
| ad3996d3 | 33381 | 28108 | 5272 | 25466 | 5089, 4108, 5207, 193, 8715, 459, 287, 1790 | 25848 | 2727 |
| c1c68550 | 33393 | 28121 | 5271 | 25456 | 5082, 4113, 5207, 191, 8712, 461, 290, 1794 | 25850 | 2729 |
| f868cbd8 | 33390 | 28118 | 5270 | 25450 | 5095, 4105, 5208, 192, 8708, 463, 292, 1800 | 25863 | 2733 |

### refract

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| 8316b958 | 17829 | 10657 | 7170 | 6009 | 5719, 4446, 715 | 10880 | 3219 |
| **5378294b** | 18515 | 2129 | 16384 | 9121 | 7067, 714, 4182 | 11963 | 3217 |
| ad3996d3 | 17887 | 10677 | 7208 | 6004 | 5963, 4543, 738 | 11244 | 3325 |
| c1c68550 | 17828 | 10657 | 7169 | 6011 | 5715, 4447, 716 | 10878 | 3220 |
| f868cbd8 | 19335 | 12123 | 7210 | 7358 | 5952, 6248, 728 | 12928 | 3333 |

### All scenes, frame

| scene | 8316b958 | 5378294b | 5378294b - 8316b958 |
|---|---|---|---|
| [build] use-vbo=false | 4756 | 4905 | +149 |
| [build] use-vbo=true | 3713 | 3767 | +54 |
| [texture] texture-filter=nearest | 3920 | 3920 | +0 |
| [texture] texture-filter=linear | 3858 | 3858 | +0 |
| [texture] texture-filter=mipmap | 3827 | 3827 | +0 |
| [shading] shading=gouraud | 3834 | 3838 | +4 |
| [shading] shading=blinn-phong-inf | 5131 | 5130 | -1 |
| [shading] shading=phong | 5203 | 5203 | +0 |
| [shading] shading=cel | 5129 | 5127 | -2 |
| [bump] bump-render=high-poly | 5374 | 5371 | -3 |
| [bump] bump-render=normals | 5130 | 5129 | -1 |
| [bump] bump-render=height | 5204 | 5202 | -2 |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 5168 | 5167 | -1 |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 5167 | 5165 | -2 |
| [pulsar] light=false:quads=5:texture=false | 5291 | 5279 | -12 |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 11981 | 11957 | -24 |
| [desktop] effect=shadow:windows=4 | 7501 | 7526 | +25 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 11497 | 11481 | -16 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 10273 | 10298 | +25 |
| [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 10182 | 10172 | -10 |
| [ideas] speed=duration | 14131 | 13713 | -418 |
| [jellyfish] <default> | 5175 | 5190 | +15 |
| [terrain] <default> | 33219 | 32154 | -1065 |
| [shadow] <default> | 7739 | 8163 | +424 |
| [refract] <default> | 17829 | 18515 | +686 |
| [conditionals] fragment-steps=0:vertex-steps=0 | 5067 | 5065 | -2 |
| [conditionals] fragment-steps=5:vertex-steps=0 | 5067 | 5066 | -1 |
| [conditionals] fragment-steps=0:vertex-steps=5 | 5067 | 5065 | -2 |
| [function] fragment-complexity=low:fragment-steps=5 | 5067 | 5065 | -2 |
| [function] fragment-complexity=medium:fragment-steps=5 | 5067 | 5064 | -3 |
| [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 5069 | 5066 | -3 |
| [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 5069 | 5066 | -3 |
| [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 5068 | 5048 | -20 |

## What it says

Measured: terrain 32154, refract 18515. It is the control for ad3996d3; the verdict is in
`2027-01-01-pi4-glmark2-ad3996d3-arms`.
