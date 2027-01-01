<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-pi4-glmark2-f868cbd8-arms: glmark2 at refract's suspect, look-ups that helper lanes need

commit: f868cbd8fee69f403c4b256d8d8cce58e99463ba

Plan #278 item pi4-slowdown-arms, issue #1209. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2027-01-01 (UTC), 5 arms, one boot each, in the order
AR1-8316b958, AR2-5378294b, AR3-ad3996d3, AR4-c1c68550, AR5-f868cbd8.
The arms' slices are `2027-01-01-pi4-glmark2-<sha8>-arms`.

This arm is the commit suspected of refract's slowdown.

## What ran

- `f868cbd8` alone, from a worktree of it: `west build -p always -b rpi_4b
  <checkout>/driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC> -DCONFIG_YAKOGL_RAMLOG=y
  -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000 -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`.
  rustc 1.101.0-nightly (5d8fec066 2026-10-16), Zephyr `af17c0c8aa2a`, SDK 1.0.1,
  glmark2 `22c527cb`; the same for every arm.
- Image sha256 `3a97b6fec0b498b0044f9c3b1ad139c80ae4e8860cad808d0429bd1d49675ef0`.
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
board.sh pi4 AR5-f868cbd8 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=428s
```

As `tools/board.sh pi4 tally` gives them on a copy of the records with the ring's
text as `console.txt`:

```
board.sh pi4 AR5-f868cbd8 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00ae,6184003f,00258320 back_after=428s unsupported=0
```

The console: 33 scenes ran, `glmark2: PASS`, draws refused 0.

## Clocks and throttling

ARM clock measured at the image's boot: 1800457088 Hz.
V3D clock 250000000 -> 500000000 Hz. From Linux before and after: throttled=0x0, 68.1 to 68.6 C.

## Times

Microseconds. `frame`, `gl` and `swap` are fields of `glmark2-frame:`, `wait` is
`wait.ns / frames` of `glmark2-counters:`, the job times are `glmark2-jobs:`. The
other arms' rows are copied from their slices of this session.

### terrain

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| 8316b958 | 33219 | 27991 | 5226 | 25381 | 4912, 4091, 5208, 190, 8572, 459, 289, 1756 | 25477 | 2630 |
| 5378294b | 32154 | 23137 | 9015 | 25075 | 4895, 5208, 191, 8559, 457, 288, 1766, 2844 | 24208 | 2643 |
| ad3996d3 | 33381 | 28108 | 5272 | 25466 | 5089, 4108, 5207, 193, 8715, 459, 287, 1790 | 25848 | 2727 |
| c1c68550 | 33393 | 28121 | 5271 | 25456 | 5082, 4113, 5207, 191, 8712, 461, 290, 1794 | 25850 | 2729 |
| **f868cbd8** | 33390 | 28118 | 5270 | 25450 | 5095, 4105, 5208, 192, 8708, 463, 292, 1800 | 25863 | 2733 |

### refract

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| 8316b958 | 17829 | 10657 | 7170 | 6009 | 5719, 4446, 715 | 10880 | 3219 |
| 5378294b | 18515 | 2129 | 16384 | 9121 | 7067, 714, 4182 | 11963 | 3217 |
| ad3996d3 | 17887 | 10677 | 7208 | 6004 | 5963, 4543, 738 | 11244 | 3325 |
| c1c68550 | 17828 | 10657 | 7169 | 6011 | 5715, 4447, 716 | 10878 | 3220 |
| **f868cbd8** | 19335 | 12123 | 7210 | 7358 | 5952, 6248, 728 | 12928 | 3333 |

### All scenes, frame

| scene | c1c68550 | f868cbd8 | f868cbd8 - c1c68550 |
|---|---|---|---|
| [build] use-vbo=false | 4930 | 4924 | -6 |
| [build] use-vbo=true | 3768 | 3767 | -1 |
| [texture] texture-filter=nearest | 3920 | 3920 | +0 |
| [texture] texture-filter=linear | 3857 | 3857 | +0 |
| [texture] texture-filter=mipmap | 3827 | 3826 | -1 |
| [shading] shading=gouraud | 3835 | 3835 | +0 |
| [shading] shading=blinn-phong-inf | 5130 | 5131 | +1 |
| [shading] shading=phong | 5203 | 5203 | +0 |
| [shading] shading=cel | 5130 | 5131 | +1 |
| [bump] bump-render=high-poly | 5374 | 5372 | -2 |
| [bump] bump-render=normals | 5131 | 5130 | -1 |
| [bump] bump-render=height | 5204 | 5204 | +0 |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 5168 | 5167 | -1 |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 5167 | 5165 | -2 |
| [pulsar] light=false:quads=5:texture=false | 5291 | 5290 | -1 |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 11991 | 11992 | +1 |
| [desktop] effect=shadow:windows=4 | 7496 | 7496 | +0 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 11457 | 11457 | +0 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 10273 | 10273 | +0 |
| [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 10179 | 10180 | +1 |
| [ideas] speed=duration | 14506 | 14364 | -142 |
| [jellyfish] <default> | 5194 | 5195 | +1 |
| [terrain] <default> | 33393 | 33390 | -3 |
| [shadow] <default> | 7743 | 7741 | -2 |
| [refract] <default> | 17828 | 19335 | +1507 |
| [conditionals] fragment-steps=0:vertex-steps=0 | 5068 | 5068 | +0 |
| [conditionals] fragment-steps=5:vertex-steps=0 | 5068 | 5068 | +0 |
| [conditionals] fragment-steps=0:vertex-steps=5 | 5069 | 5068 | -1 |
| [function] fragment-complexity=low:fragment-steps=5 | 5069 | 5069 | +0 |
| [function] fragment-complexity=medium:fragment-steps=5 | 5069 | 5069 | +0 |
| [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 5068 | 5069 | +1 |
| [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 5069 | 5069 | +0 |
| [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 5068 | 5068 | +0 |

## What it says

Measured, against the direct parent c1c68550 in the boot before: refract's frame is
1507 us longer (17828 -> 19335). `gl` rises by 1466 us, `swap` by 41 us, `wait` by
1347 us a frame. That is the whole step between 0e958d2a and 18dd941b. Up to about 60 us
of it may be the board: ad3996d3, which has the parent's look-ups, read 17887 in
this session.

Where it goes: one job of three, the window's draw, 4447 -> 6248 us of render in frame
10 (+1801 us; its bin is 406 us shorter). The other two change by 237 us (`~`, an upper
bound) and 12 us. No other scene moves by more than 12 us except ideas (-142 us),
whose time differs between boots of one image by more than that.

Inferred from the shader, not measured: refract's fragment shader makes three look-ups in a
chain, each the coordinates of the next (`light-refract.frag`: DistanceMap, NormalMap,
ImageMap). The coordinates of a look-up with an implicit level need the helper
lanes, so the first two look-ups now fetch for them too. The commit's message says that
Mesa does the same.
