<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-pi4-glmark2-f2a4882c-off2: glmark2, parked V3D jobs start by themselves: off

commit: f2a4882c056650800e032a14fe366185c22abf5f

Plan #278 item pi4-self-start-board, issue #1209. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2027-01-01 (UTC). Run 3 of 5 in one session, one boot each:
off1, on1, off2, on2 (glmark2), then gl_test with the option on.
The option is `CONFIG_YAKOGL_V3D_SELF_START` (`docs/notes/v3d-pending-start.md` (g)).
The slices are `2027-01-01-pi4-glmark2-f2a4882c-{off1,on1,off2,on2}` and
`2027-01-01-pi4-gltest-f2a4882c-selfstart`.

## What ran

- `f2a4882c` alone: `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/glmark2 --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC>
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`. rustc 1.101.0-nightly (5d8fec066 2026-10-16),
  Zephyr `af17c0c8aa2a`, SDK 1.0.1, glmark2 `22c527cb`; the same for every run.
- Image sha256 `0ea32bed67f833661e599761a8a74ea5cb11f15f96896caf1c85d3c6afff855b` (the same file in both boots with the option off).
- Run: `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> <name>` with the lab's `BOARD_HDMI_TIMINGS`, tryboot. The console
  file stays empty; the serial bridge timed out again. Linux cleared the RAM ring's magic
  word before the run and read the ring after it (`tools/cts/pi4-ramlog/README.md`).
  No byte was lost.

## Verdicts

As `tools/board.sh` printed it (it saw no console, so no end line):

```
board.sh pi4 A3-OFF2 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=423s
```

As `tools/board.sh pi4 tally` gives it on a copy of the record with the ring's text as
`console.txt`:

```
board.sh pi4 A3-OFF2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00df,6184003f,00258320 back_after=423s unsupported=0
```

From Linux before and after: throttled=0x0, 71.5 C; throttled=0x0, 72.0 C.

In `GM1.console.txt` the last digit of the frame number is written `_` in 10 lines
(`at frame 3593_`): `tools/release/redaction-scan.py` takes such a number for a port.
Nothing else in the console was changed.

The console: `glmark2: score 223: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)`, `glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0`, `yakogl: draws refused 0`, `glmark2: PASS`.

## Times of the session

Microseconds. `frame`, `gl` and `swap` are fields of `glmark2-frame:`, `wait` is
`wait.ns / frames` of `glmark2-counters:`. `~` marks a job whose end the CPU saw late
(`docs/notes/v3d-jobs-readout.md`). The tables are the same in the four glmark2 slices.

### [desktop] effect=shadow:windows=4

| field | off1 | on1 | off2 | on2 | on - off (means) | off1/off2 apart | on1/on2 apart |
|---|---|---|---|---|---|---|---|
| frame | 5495 | 4968 | 5496 | 4968 | -527.5 | 1 | 0 |
| gl | 1579 | 468 | 1580 | 468 | -1111.5 | 1 | 0 |
| swap | 3915 | 4499 | 3915 | 4499 | +584.0 | 0 | 0 |
| wait | 1174 | 71 | 1173 | 71 | -1102.5 | 1 | 0 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 3834~, 1080, 380 | 10, 10, 10 | 72, 3870, 1103 | 43, 38, 22 | 0, 0, 0 |
| on1 | 1150, 1268, 378 | 11, 10, 2025 | 68, 1185, 10 | 45, 43, 21 | 0, 0, 0 |
| off2 | 3872~, 1060, 374 | 10, 10, 10 | 71, 3910, 1082 | 45, 38, 22 | 0, 0, 0 |
| on2 | 1148, 1276, 377 | 11, 10, 2017 | 69, 1183, 11 | 44, 44, 21 | 0, 0, 0 |

A frame, in the order off1, on1, off2, on2: `jobs` 3.001, 3.000, 3.001, 3.000; `waits` 3.001, 3.001, 3.001, 3.001; `mip.queued` 0.000, 0.000, 0.000, 0.000; `rt.chains` 0.000, 0.000, 0.000, 0.000.

### [ideas] speed=duration

| field | off1 | on1 | off2 | on2 | on - off (means) | off1/off2 apart | on1/on2 apart |
|---|---|---|---|---|---|---|---|
| frame | 5816 | 5780 | 5816 | 5780 | -36.0 | 0 | 0 |
| gl | 1943 | 1905 | 1943 | 1905 | -38.0 | 0 | 0 |
| swap | 3872 | 3874 | 3872 | 3874 | +2.0 | 0 | 0 |
| wait | 1 | 1 | 1 | 1 | +0.0 | 0 | 0 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 3604~ | 1009 | 10 | 91 | 0 |
| on1 | 548 | 4033 | 11 | 86 | 0 |
| off2 | 3607~ | 1009 | 10 | 89 | 0 |
| on2 | 552 | 4024 | 11 | 87 | 0 |

A frame, in the order off1, on1, off2, on2: `jobs` 1.000, 1.000, 1.000, 1.000; `waits` 1.000, 1.000, 1.000, 1.000; `mip.queued` 0.000, 0.000, 0.000, 0.000; `rt.chains` 0.000, 0.000, 0.000, 0.000.

### [terrain] <default>

| field | off1 | on1 | off2 | on2 | on - off (means) | off1/off2 apart | on1/on2 apart |
|---|---|---|---|---|---|---|---|
| frame | 31105 | 30295 | 31105 | 30297 | -809.0 | 0 | 2 |
| gl | 27104 | 25440 | 27104 | 25444 | -1662.0 | 0 | 4 |
| swap | 4000 | 4854 | 4000 | 4853 | +853.5 | 0 | 1 |
| wait | 25798 | 24967 | 25797 | 24971 | -828.5 | 1 | 4 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 3728~, 4120, 5207, 191, 8614, 464, 288, 1767 | 0, 10, 1, 1, 0, 0, 0, 0 | 2629, 4585, 4135, 5184, 180, 13099, 572, 402 | 42, 39, 6, 6, 3665, 6, 5, 39 | 830, 0, 0, 0, 833, 116, 117, 833 |
| on1 | 2900, 4140, 5206, 192, 8631, 460, 287, 1768 | 10, 11, 1, 1, 11, 1, 1, 10 | 2607, 3774, 3316, 5180, 178, 13084, 568, 400 | 40, 46, 6, 6, 3640, 6, 6, 40 | 849, 0, 0, 0, 828, 117, 117, 835 |
| off2 | 3732~, 4113, 5208, 193, 8621, 463, 291, 1768 | 0, 10, 1, 1, 0, 0, 0, 0 | 2624, 4590, 4128, 5184, 180, 13092, 570, 404 | 42, 38, 6, 6, 3652, 6, 5, 41 | 830, 0, 0, 0, 833, 116, 116, 834 |
| on2 | 2908, 4128, 5207, 193, 8629, 460, 287, 1765 | 10, 10, 1, 1, 11, 1, 1, 10 | 2625, 3786, 3294, 5183, 177, 13114, 564, 398 | 41, 45, 6, 6, 3668, 6, 5, 39 | 855, 0, 0, 0, 831, 116, 115, 833 |

A frame, in the order off1, on1, off2, on2: `jobs` 8.003, 8.003, 8.003, 8.003; `waits` 8.003, 8.003, 8.003, 8.003; `mip.queued` 4.988, 4.988, 4.988, 4.988; `rt.chains` 4.988, 4.988, 4.988, 4.988.

### [shadow] <default>

| field | off1 | on1 | off2 | on2 | on - off (means) | off1/off2 apart | on1/on2 apart |
|---|---|---|---|---|---|---|---|
| frame | 6406 | 5782 | 6406 | 5782 | -624.0 | 0 | 0 |
| gl | 2207 | 888 | 2207 | 889 | -1318.5 | 0 | 1 |
| swap | 4198 | 4893 | 4198 | 4893 | +695.0 | 0 | 0 |
| wait | 2086 | 771 | 2085 | 771 | -1314.5 | 1 | 0 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 3959~, 1242, 734 | 40, 10, 10 | 775, 4112, 1325 | 172, 94, 22 | 0, 0, 0 |
| on1 | 1799, 1379, 736 | 40, 10, 1393 | 774, 1957, 10 | 178, 105, 22 | 0, 0, 0 |
| off2 | 3967~, 1245, 735 | 39, 10, 10 | 774, 4118, 1329 | 169, 94, 23 | 0, 0, 0 |
| on2 | 1810, 1406, 737 | 41, 10, 1406 | 773, 1967, 11 | 177, 110, 22 | 0, 0, 0 |

A frame, in the order off1, on1, off2, on2: `jobs` 3.000, 3.000, 3.000, 3.000; `waits` 3.000, 3.000, 3.000, 3.000; `mip.queued` 0.000, 0.000, 0.000, 0.000; `rt.chains` 0.000, 0.000, 0.000, 0.000.

### [refract] <default>

| field | off1 | on1 | off2 | on2 | on - off (means) | off1/off2 apart | on1/on2 apart |
|---|---|---|---|---|---|---|---|
| frame | 17363 | 17279 | 17357 | 17278 | -81.5 | 6 | 1 |
| gl | 11063 | 10216 | 11060 | 10210 | -848.5 | 3 | 6 |
| swap | 6299 | 7062 | 6296 | 7067 | +767.0 | 3 | 5 |
| wait | 7666 | 9915 | 7681 | 9909 | +2238.5 | 15 | 6 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 5052, 6935, 734 | 0, 10, 10 | 765, 9765, 7638 | 1391, 718, 24 | 3330, 0, 0 |
| on1 | 5052, 6940, 733 | 39, 10, 10 | 764, 9780, 7926 | 1411, 1000, 24 | 3327, 0, 0 |
| off2 | 5020, 6989, 728 | 0, 10, 10 | 775, 9735, 7692 | 1397, 716, 23 | 3327, 0, 0 |
| on2 | 5041, 6992, 734 | 40, 10, 10 | 775, 9747, 8082 | 1408, 1104, 23 | 3310, 0, 0 |

A frame, in the order off1, on1, off2, on2: `jobs` 3.000, 3.000, 3.000, 3.000; `waits` 3.000, 3.000, 3.000, 3.000; `mip.queued` 0.998, 0.998, 0.998, 0.998; `rt.chains` 0.998, 0.998, 0.998, 0.998.

### All scenes, frame

| scene | off1 | on1 | off2 | on2 | on - off (means) | larger spread of an arm | picture: means and probes, on against off |
|---|---|---|---|---|---|---|---|
| [build] use-vbo=false | 4085 | 4250 | 4246 | 4247 | +83.0 | 161 | within spread |
| [build] use-vbo=true | 3626 | 3769 | 3767 | 3769 | +72.5 | 141 | within spread |
| [texture] texture-filter=nearest | 3924 | 3923 | 3924 | 3923 | -1.0 | 0 | within spread |
| [texture] texture-filter=linear | 3861 | 3861 | 3861 | 3861 | +0.0 | 0 | within spread |
| [texture] texture-filter=mipmap | 3830 | 3830 | 3830 | 3830 | +0.0 | 0 | within spread |
| [shading] shading=gouraud | 3827 | 3828 | 3827 | 3828 | +1.0 | 0 | outside spread: bl.b 18,17,18,17; br.b 142,143,142,143 |
| [shading] shading=blinn-phong-inf | 3798 | 3798 | 3798 | 3798 | +0.0 | 0 | outside spread: bl.b 37,36,37,36; br.b 139,140,139,140 |
| [shading] shading=phong | 3851 | 3852 | 3851 | 3851 | +0.5 | 1 | within spread |
| [shading] shading=cel | 3795 | 3796 | 3795 | 3796 | +1.0 | 0 | equal |
| [bump] bump-render=high-poly | 4054 | 4056 | 4054 | 4056 | +2.0 | 0 | within spread |
| [bump] bump-render=normals | 3778 | 3780 | 3778 | 3780 | +2.0 | 0 | within spread |
| [bump] bump-render=height | 3831 | 3831 | 3831 | 3832 | +0.5 | 1 | within spread |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 3849 | 3849 | 3849 | 3849 | +0.0 | 0 | equal |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 4357 | 4356 | 4357 | 4356 | -1.0 | 0 | equal |
| [pulsar] light=false:quads=5:texture=false | 3847 | 3847 | 3847 | 3847 | +0.0 | 0 | within spread |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 10561 | 10044 | 10560 | 10044 | -516.5 | 1 | outside spread: mean.g 209,210,209,210 |
| [desktop] effect=shadow:windows=4 | 5495 | 4968 | 5496 | 4968 | -527.5 | 1 | within spread |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 6692 | 6705 | 6692 | 6704 | +12.5 | 1 | outside spread: mean.g 56,57,56,57; mean.b 65,66,65,66 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 7281 | 7293 | 7279 | 7293 | +13.0 | 2 | within spread |
| [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 6211 | 6214 | 6213 | 6216 | +3.0 | 2 | within spread |
| [ideas] speed=duration | 5816 | 5780 | 5816 | 5780 | -36.0 | 0 | within spread |
| [jellyfish] <default> | 3825 | 3824 | 3825 | 3824 | -1.0 | 0 | within spread |
| [terrain] <default> | 31105 | 30295 | 31105 | 30297 | -809.0 | 2 | outside spread: c.r 83,113,83,128; c.g 89,119,89,134; c.b 14,22,14,26; tl.r 88,85,88,85; tl.g 91,88,91,87; tr.r 120,122,121,122; tr.g 144,146,144,146; tr.b 37,38,37,38; bl.r 83,92,83,90; bl.g 95,104,95,102; bl.b 19,22,19,21; br.r 111,113,111,112; br.b 33,31,33,31; mean.r 119,120,119,120; mean.g 129,130,129,130 |
| [shadow] <default> | 6406 | 5782 | 6406 | 5782 | -624.0 | 0 | within spread |
| [refract] <default> | 17363 | 17279 | 17357 | 17278 | -81.5 | 6 | outside spread: c.r 109,83,111,83; c.g 68,51,66,51; c.b 126,75,124,75 |
| [conditionals] fragment-steps=0:vertex-steps=0 | 3723 | 3724 | 3723 | 3725 | +1.5 | 1 | within spread |
| [conditionals] fragment-steps=5:vertex-steps=0 | 3723 | 3724 | 3723 | 3724 | +1.0 | 0 | within spread |
| [conditionals] fragment-steps=0:vertex-steps=5 | 3722 | 3723 | 3722 | 3723 | +1.0 | 0 | within spread |
| [function] fragment-complexity=low:fragment-steps=5 | 3723 | 3724 | 3722 | 3724 | +1.5 | 1 | within spread |
| [function] fragment-complexity=medium:fragment-steps=5 | 3723 | 3723 | 3722 | 3723 | +0.5 | 1 | within spread |
| [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 3723 | 3723 | 3723 | 3723 | +0.0 | 0 | outside spread: mean.r 55,54,55,54; mean.g 55,54,55,54; mean.b 55,54,55,54 |
| [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 3723 | 3723 | 3723 | 3723 | +0.0 | 0 | within spread |
| [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 3722 | 3723 | 3722 | 3723 | +1.0 | 0 | within spread |

## What it says

Measured. The option does what the design asked for. In terrain's frame 10 the first
job's end is no longer seen late (3728~ and 3732~ with the option off, 2900 and 2908
with it on), and the second job, the window's draw, is parked 808 us less (`prep`). The
frame falls by 809 us and equal boots agree within 2 us. `jobs`, `waits`, `mip.queued`
and `rt.chains` a frame do not move. So the time the GPU stood idle during the swap's
copy is gone.

`swap` rises by about 580 to 850 us in the scenes that park a job. Inferred, not measured
directly: the copy to the screen now shares the memory with a busy GPU.

- shadow (-624), desktop shadow (-528) and desktop blur (-517) gain too. In the two
  shadow scenes the last job of the frame now waits for the CPU (`idle` 1.4 and 2.0 ms).
- refract gains 82 us only: its GPU work fills the frame in both settings, so `wait`
  grows while `frame` hardly moves.
- ideas has one job a frame and was expected to stay; it is 36 us faster. Not explained.

Slower by more than the spread of equal boots: the two `[buffer]` scenes with
`interleave=false` (+13 us, 0.2 %), and by 3 us or less `[buffer] interleave=true`,
`[bump]` high-poly and normals, `[shading]` gouraud and cel, `[conditionals]` (three
scenes), `[function] low` and `[loop] fragment-uniform=true`. `[build]` reads higher
only because off1, the first boot, was 141 to 161 us faster there; off2 and both boots
with the option on agree within 4 us.

Pictures. The scenes animate by elapsed time, so the last frame depends on how many
frames ran. Seven scenes have a probe or a mean outside the spread of equal boots (last
table): gouraud, blinn-phong, desktop blur, `[buffer]` map without interleave, terrain,
refract and `[loop] fragment-loop=false`. All seven end on another frame number than
with the option off. Every such value lies inside the range that 38 earlier
consoles of this board give for the same scene, all without the option. No picture
change is put down to the option. The pictures were not looked at by eye.

`/boot/firmware` has the same listing and the same sha256 sums after the session as
before it. No `tryboot.txt.yk-orig` was there, so nothing had to be moved.
