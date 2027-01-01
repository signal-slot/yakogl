<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-pi4-glmark2-ad3996d3-arms: glmark2 at terrain's suspect, a window's swap waits for its previous frame

commit: ad3996d3c81d5387bcff045ef0f325f45b0665e3

Plan #278 item pi4-slowdown-arms, issue #1209. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2027-01-01 (UTC), 5 arms, one boot each, in the order
AR1-8316b958, AR2-5378294b, AR3-ad3996d3, AR4-c1c68550, AR5-f868cbd8.
The arms' slices are `2027-01-01-pi4-glmark2-<sha8>-arms`.

This arm is the commit suspected of terrain's slowdown.

## What ran

- `ad3996d3` alone, from a worktree of it: `west build -p always -b rpi_4b
  <checkout>/driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC> -DCONFIG_YAKOGL_RAMLOG=y
  -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000 -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`.
  rustc 1.101.0-nightly (5d8fec066 2026-10-16), Zephyr `af17c0c8aa2a`, SDK 1.0.1,
  glmark2 `22c527cb`; the same for every arm.
- Image sha256 `22ac4aacf146e8db10764cb29249c05ba5fdad73c2db598fe27e71b21f9811ae`.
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
board.sh pi4 AR3-ad3996d3 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=429s
```

As `tools/board.sh pi4 tally` gives them on a copy of the records with the ring's
text as `console.txt`:

```
board.sh pi4 AR3-ad3996d3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00af,6184003f,00258320 back_after=429s unsupported=0
```

The console: 33 scenes ran, `glmark2: PASS`, draws refused 0.

## Clocks and throttling

ARM clock measured at the image's boot: 1800404352 Hz.
V3D clock 250000000 -> 500000000 Hz. From Linux before and after: throttled=0x0, 67.2 to 67.6 C.

## Times

Microseconds. `frame`, `gl` and `swap` are fields of `glmark2-frame:`, `wait` is
`wait.ns / frames` of `glmark2-counters:`, the job times are `glmark2-jobs:`. The
other arms' rows are copied from their slices of this session.

### terrain

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| 8316b958 | 33219 | 27991 | 5226 | 25381 | 4912, 4091, 5208, 190, 8572, 459, 289, 1756 | 25477 | 2630 |
| 5378294b | 32154 | 23137 | 9015 | 25075 | 4895, 5208, 191, 8559, 457, 288, 1766, 2844 | 24208 | 2643 |
| **ad3996d3** | 33381 | 28108 | 5272 | 25466 | 5089, 4108, 5207, 193, 8715, 459, 287, 1790 | 25848 | 2727 |
| c1c68550 | 33393 | 28121 | 5271 | 25456 | 5082, 4113, 5207, 191, 8712, 461, 290, 1794 | 25850 | 2729 |
| f868cbd8 | 33390 | 28118 | 5270 | 25450 | 5095, 4105, 5208, 192, 8708, 463, 292, 1800 | 25863 | 2733 |

### refract

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| 8316b958 | 17829 | 10657 | 7170 | 6009 | 5719, 4446, 715 | 10880 | 3219 |
| 5378294b | 18515 | 2129 | 16384 | 9121 | 7067, 714, 4182 | 11963 | 3217 |
| **ad3996d3** | 17887 | 10677 | 7208 | 6004 | 5963, 4543, 738 | 11244 | 3325 |
| c1c68550 | 17828 | 10657 | 7169 | 6011 | 5715, 4447, 716 | 10878 | 3220 |
| f868cbd8 | 19335 | 12123 | 7210 | 7358 | 5952, 6248, 728 | 12928 | 3333 |

### All scenes, frame

| scene | 5378294b | ad3996d3 | ad3996d3 - 5378294b |
|---|---|---|---|
| [build] use-vbo=false | 4905 | 4925 | +20 |
| [build] use-vbo=true | 3767 | 3766 | -1 |
| [texture] texture-filter=nearest | 3920 | 3920 | +0 |
| [texture] texture-filter=linear | 3858 | 3858 | +0 |
| [texture] texture-filter=mipmap | 3827 | 3827 | +0 |
| [shading] shading=gouraud | 3838 | 3838 | +0 |
| [shading] shading=blinn-phong-inf | 5130 | 5130 | +0 |
| [shading] shading=phong | 5203 | 5202 | -1 |
| [shading] shading=cel | 5127 | 5128 | +1 |
| [bump] bump-render=high-poly | 5371 | 5372 | +1 |
| [bump] bump-render=normals | 5129 | 5130 | +1 |
| [bump] bump-render=height | 5202 | 5203 | +1 |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 5167 | 5168 | +1 |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 5165 | 5166 | +1 |
| [pulsar] light=false:quads=5:texture=false | 5279 | 5280 | +1 |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 11957 | 11981 | +24 |
| [desktop] effect=shadow:windows=4 | 7526 | 7419 | -107 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 11481 | 11481 | +0 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 10298 | 10301 | +3 |
| [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 10172 | 10190 | +18 |
| [ideas] speed=duration | 13713 | 13786 | +73 |
| [jellyfish] <default> | 5190 | 5193 | +3 |
| [terrain] <default> | 32154 | 33381 | +1227 |
| [shadow] <default> | 8163 | 7736 | -427 |
| [refract] <default> | 18515 | 17887 | -628 |
| [conditionals] fragment-steps=0:vertex-steps=0 | 5065 | 5065 | +0 |
| [conditionals] fragment-steps=5:vertex-steps=0 | 5066 | 5065 | -1 |
| [conditionals] fragment-steps=0:vertex-steps=5 | 5065 | 5066 | +1 |
| [function] fragment-complexity=low:fragment-steps=5 | 5065 | 5066 | +1 |
| [function] fragment-complexity=medium:fragment-steps=5 | 5064 | 5065 | +1 |
| [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 5066 | 5067 | +1 |
| [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 5066 | 5066 | +0 |
| [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 5048 | 5066 | +18 |

## What it says

Measured, against the direct parent 5378294b in the boot before: terrain's frame is
1227 us longer (32154 -> 33381). `swap` falls by 3743 us, `gl` rises by 4971 us, `wait`
by 391 us a frame. The control 8316b958 (33219) is 1065 us above the parent: the
commit is the whole step between 07d901c6 and 8316b958. The same commit makes refract
628 us, shadow 427 us and desktop shadow 107 us faster.

Where it goes, in the jobs of frame 10: only the last two jobs of a frame change. The job
before the window's draw reads 2844 us at the parent and 5089~ here, the window's
draw 4895~ and 4108 (`~`: the end was seen late, so the value is an upper bound,
`docs/notes/v3d-jobs-readout.md`). The two together grow by 1458 us; the other six agree
within 160 us.

Inferred from these numbers and the code, not measured directly: a queued job starts
only when the CPU looks at the GPU (`start_pending` in `src/osal/zephyr_v3d.c`), and
`eglSwapBuffers` copies the window to the screen after its wait, with no look. At the
parent the swap waited for the job before the window's draw, so the window's draw
started and ran during the copy. Here the swap waits for the previous frame only,
which has finished already; the job before the window's draw ends during the copy
(5272 us of swap) and the window's draw starts after it. The GPU is idle for about
2.2 ms there (5089 - 2844), against about 0.8 ms at the parent (4895 - 4108).
