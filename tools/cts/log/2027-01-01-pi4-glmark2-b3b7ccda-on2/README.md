<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-pi4-glmark2-b3b7ccda-on2: glmark2, V3D fragment tail order: on

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Plan #278 item pi4-tail-order-board, issues #1209 and #36966. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2027-01-01 (UTC). Run 3 of 4 in one session, one boot each, in
the order off1, on1, on2, off2. The option is `CONFIG_YAKOGL_V3D_TAIL_ORDER`
(`zephyr/Kconfig`; `tests/v3d_tail_order.rs` pins the programs it changes).
The slices are `2027-01-01-pi4-glmark2-b3b7ccda-{off1,on1,on2,off2}`.

## What ran

- `b3b7ccda` alone: `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/glmark2 --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC> -DCONFIG_YAKOGL_V3D_TAIL_ORDER=y
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`. rustc 1.101.0-nightly (5d8fec066 2026-10-16),
  Zephyr `af17c0c8aa2a`, SDK 1.0.1, glmark2 `22c527cb`; the same for every run.
- The resolved `.config` files of the two images differ in one line, the option.
  `CONFIG_YAKOGL_V3D_SELF_START` is off in both, as the tree has it.
- Image sha256 `b7678396ca8a2ebae17432698fe2c84c716ba2ca85de0da6fc5b325535bb6cef` (the same file in both boots with the option on).
- Run: `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> <name>` with the lab's `BOARD_HDMI_TIMINGS`, tryboot. The console
  file stays empty; the serial bridge timed out. Linux cleared the RAM ring's magic
  word before the run and read the ring after it (`tools/cts/pi4-ramlog/README.md`).
  No byte was lost.

## Verdicts

As `tools/board.sh` printed it (it saw no console, so no end line):

```
board.sh pi4 T3-ON2 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=423s
```

As `tools/board.sh pi4 tally` gives it on a copy of the record with the ring's text as
`console.txt`:

```
board.sh pi4 T3-ON2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00df,6184003f,00258320 back_after=423s unsupported=0
```

From Linux before and after: throttled=0x0, 74.0 C; throttled=0x0, 73.5 C.

The console: `glmark2: score 223: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)`, `glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0`, `yakogl: draws refused 0`, `glmark2: PASS`.

## Times of the session

Microseconds. `frame`, `gl` and `swap` are fields of `glmark2-frame:`, `wait` is
`wait.ns / frames` of `glmark2-counters:`. `~` marks a job whose end the CPU saw late
(`docs/notes/v3d-jobs-readout.md`). The tables are the same in the four slices. In the
last table, "picture" compares the last frame's probes and means with the two boots
with the option off.

### [desktop] effect=shadow:windows=4

| field | off1 | on1 | on2 | off2 | on - off (means) | off boots apart | on boots apart |
|---|---|---|---|---|---|---|---|
| frames | 1820 | 1820 | 1820 | 1820 | +0.0 | 0 | 0 |
| frame | 5496 | 5495 | 5495 | 5496 | -1.0 | 0 | 0 |
| gl | 1579 | 1577 | 1577 | 1579 | -2.0 | 0 | 0 |
| swap | 3917 | 3917 | 3917 | 3916 | +0.5 | 1 | 0 |
| wait | 1184 | 1180 | 1181 | 1184 | -3.5 | 0 | 1 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 3877~, 1079, 377 | 10, 10, 10 | 76, 3914, 1102 | 45, 38, 22 | 0, 0, 0 |
| on1 | 3874~, 1079, 376 | 10, 10, 10 | 81, 3912, 1100 | 44, 39, 22 | 0, 0, 0 |
| on2 | 3835~, 1080, 376 | 10, 10, 10 | 80, 3872, 1103 | 43, 39, 22 | 0, 0, 0 |
| off2 | 3876~, 1080, 377 | 10, 10, 10 | 82, 3913, 1100 | 44, 38, 22 | 0, 0, 0 |

### [ideas] speed=duration

| field | off1 | on1 | on2 | off2 | on - off (means) | off boots apart | on boots apart |
|---|---|---|---|---|---|---|---|
| frames | 1756 | 1722 | 1722 | 1756 | -34.0 | 0 | 0 |
| frame | 5738 | 5851 | 5853 | 5737 | +114.5 | 1 | 2 |
| gl | 1866 | 1976 | 1979 | 1866 | +111.5 | 0 | 3 |
| swap | 3871 | 3874 | 3874 | 3871 | +3.0 | 0 | 0 |
| wait | 1 | 1 | 1 | 1 | +0.0 | 0 | 0 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 3569~ | 954 | 10 | 89 | 0 |
| on1 | 3603~ | 1025 | 10 | 90 | 0 |
| on2 | 3607~ | 1029 | 10 | 88 | 0 |
| off2 | 3567~ | 953 | 10 | 90 | 0 |

### [terrain] <default>

| field | off1 | on1 | on2 | off2 | on - off (means) | off boots apart | on boots apart |
|---|---|---|---|---|---|---|---|
| frames | 322 | 323 | 323 | 322 | +1.0 | 0 | 0 |
| frame | 31106 | 30977 | 30977 | 31106 | -129.0 | 0 | 0 |
| gl | 27105 | 26976 | 26977 | 27105 | -128.5 | 0 | 1 |
| swap | 4000 | 3999 | 3999 | 4000 | -1.0 | 0 | 0 |
| wait | 25797 | 25671 | 25671 | 25798 | -126.5 | 1 | 0 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 3734~, 4114, 5207, 191, 8623, 461, 290, 1769 | 0, 10, 1, 1, 0, 0, 0, 0 | 2625, 4588, 4129, 5184, 179, 13113, 568, 403 | 42, 38, 6, 6, 3670, 6, 5, 40 | 828, 0, 0, 0, 834, 116, 116, 832 |
| on1 | 3778~, 4103, 5207, 191, 8452, 464, 288, 1770 | 0, 10, 1, 1, 0, 0, 0, 0 | 2623, 4633, 4117, 5183, 178, 12945, 573, 403 | 42, 38, 6, 6, 3669, 6, 5, 39 | 829, 0, 0, 0, 837, 117, 117, 833 |
| on2 | 3779~, 4100, 5208, 191, 8450, 461, 287, 1769 | 0, 10, 1, 1, 0, 0, 0, 0 | 2626, 4635, 4113, 5184, 180, 12942, 570, 402 | 42, 39, 7, 6, 3669, 7, 5, 39 | 829, 0, 0, 0, 836, 117, 117, 833 |
| off2 | 3736~, 4108, 5208, 192, 8609, 465, 289, 1766 | 0, 10, 1, 1, 0, 0, 0, 0 | 2623, 4591, 4124, 5184, 180, 13096, 573, 404 | 42, 39, 6, 5, 3670, 6, 5, 39 | 827, 0, 0, 0, 830, 117, 116, 834 |

### [shadow] <default>

| field | off1 | on1 | on2 | off2 | on - off (means) | off boots apart | on boots apart |
|---|---|---|---|---|---|---|---|
| frames | 1561 | 1562 | 1562 | 1561 | +1.0 | 0 | 0 |
| frame | 6410 | 6404 | 6404 | 6409 | -5.5 | 1 | 0 |
| gl | 2207 | 2202 | 2202 | 2207 | -5.0 | 0 | 0 |
| swap | 4201 | 4201 | 4201 | 4201 | +0.0 | 0 | 0 |
| wait | 2086 | 2078 | 2079 | 2085 | -7.0 | 1 | 1 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 4023~, 1244, 734 | 40, 10, 10 | 776, 4179, 1328 | 175, 93, 23 | 0, 0, 0 |
| on1 | 4001~, 1236, 733 | 39, 10, 10 | 765, 4153, 1318 | 170, 93, 23 | 0, 0, 0 |
| on2 | 3977~, 1236, 735 | 40, 10, 10 | 775, 4135, 1318 | 176, 93, 23 | 0, 0, 0 |
| off2 | 4011~, 1244, 733 | 40, 10, 10 | 776, 4171, 1327 | 178, 94, 23 | 0, 0, 0 |

### [refract] <default>

| field | off1 | on1 | on2 | off2 | on - off (means) | off boots apart | on boots apart |
|---|---|---|---|---|---|---|---|
| frames | 577 | 577 | 576 | 576 | +0.0 | 1 | 1 |
| frame | 17354 | 17357 | 17367 | 17366 | +2.0 | 12 | 10 |
| gl | 11051 | 11058 | 11067 | 11065 | +4.5 | 14 | 9 |
| swap | 6303 | 6298 | 6299 | 6301 | -3.5 | 2 | 1 |
| wait | 7649 | 7639 | 7643 | 7675 | -21.0 | 26 | 4 |

Jobs of frame 10, in the order of `glmark2-jobs:`.

| run | render | idle | prep | bin | tfu |
|---|---|---|---|---|---|
| off1 | 5048, 6984, 731 | 0, 10, 11 | 775, 9764, 7669 | 1412, 698, 23 | 3315, 0, 0 |
| on1 | 4980, 6947, 732 | 0, 10, 10 | 774, 9711, 8038 | 1412, 1104, 23 | 3328, 0, 0 |
| on2 | 5042, 6935, 736 | 0, 10, 10 | 773, 9755, 7871 | 1411, 949, 24 | 3312, 0, 0 |
| off2 | 5036~, 6995, 734 | 0, 10, 10 | 773, 9740, 7697 | 1407, 717, 23 | 3308, 0, 0 |

### All scenes, frame

| scene | off1 | on1 | on2 | off2 | on - off (means) | larger spread of an arm | picture |
|---|---|---|---|---|---|---|---|
| [build] use-vbo=false | 4248 | 4252 | 4252 | 4250 | +3.0 | 2 | within the off boots |
| [build] use-vbo=true | 3768 | 3768 | 3768 | 3768 | +0.0 | 0 | within the off boots |
| [texture] texture-filter=nearest | 3924 | 3924 | 3924 | 3924 | +0.0 | 0 | within the off boots |
| [texture] texture-filter=linear | 3862 | 3861 | 3861 | 3862 | -1.0 | 0 | outside the off boots: c.r 45,46,46,45; tl.r 25,24,24,25; tl.b 27,26,26,27 |
| [texture] texture-filter=mipmap | 3830 | 3830 | 3830 | 3830 | +0.0 | 0 | within the off boots |
| [shading] shading=gouraud | 3828 | 3828 | 3828 | 3829 | -0.5 | 1 | within the off boots |
| [shading] shading=blinn-phong-inf | 3800 | 3800 | 3800 | 3800 | +0.0 | 0 | within the off boots |
| [shading] shading=phong | 3852 | 3852 | 3852 | 3852 | +0.0 | 0 | within the off boots |
| [shading] shading=cel | 3797 | 3796 | 3796 | 3797 | -1.0 | 0 | within the off boots |
| [bump] bump-render=high-poly | 4056 | 4055 | 4056 | 4056 | -0.5 | 1 | outside the off boots: c.r 161,162,161,161; c.g 161,162,161,161; c.b 161,162,161,161 |
| [bump] bump-render=normals | 3779 | 3778 | 3778 | 3779 | -1.0 | 0 | within the off boots |
| [bump] bump-render=height | 3830 | 3830 | 3830 | 3830 | +0.0 | 0 | within the off boots |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 3850 | 3850 | 3850 | 3850 | +0.0 | 0 | same crc16 in all |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 4357 | 4357 | 4357 | 4357 | +0.0 | 0 | same crc16 in all |
| [pulsar] light=false:quads=5:texture=false | 3846 | 3846 | 3846 | 3846 | +0.0 | 0 | within the off boots |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 10562 | 10562 | 10562 | 10562 | +0.0 | 0 | outside the off boots: mean.r 205,205,204,205 |
| [desktop] effect=shadow:windows=4 | 5496 | 5495 | 5495 | 5496 | -1.0 | 0 | outside the off boots: mean.r 199,198,198,199; mean.g 204,203,203,204; mean.b 184,183,183,184 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 6693 | 6694 | 6694 | 6693 | +1.0 | 0 | outside the off boots: mean.g 56,57,57,56 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 7267 | 7275 | 7275 | 7270 | +6.5 | 3 | within the off boots |
| [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 6207 | 6194 | 6194 | 6207 | -13.0 | 0 | outside the off boots: mean.g 57,56,56,57 |
| [ideas] speed=duration | 5738 | 5851 | 5853 | 5737 | +114.5 | 2 | outside the off boots: c.r 42,42,189,42; c.g 34,34,189,34; c.b 59,59,147,59; tl.r 0,0,187,0; tl.g 0,0,187,0; tl.b 0,0,187,0; tr.r 0,0,199,0; tr.g 0,0,199,0; tr.b 0,0,199,0; bl.r 0,0,183,0; bl.g 0,0,183,0; bl.b 0,0,183,0; br.r 0,0,191,0; br.g 0,0,191,0; br.b 0,0,191,0; mean.r 4,4,170,4; mean.g 3,3,169,3; mean.b 6,6,164,6 |
| [jellyfish] <default> | 3826 | 3826 | 3826 | 3826 | +0.0 | 0 | within the off boots |
| [terrain] <default> | 31106 | 30977 | 30977 | 31106 | -129.0 | 0 | outside the off boots: c.r 83,87,87,83; c.g 89,92,92,89; c.b 14,15,15,14; tl.r 88,90,90,88; tl.g 91,92,92,91; tr.r 120,121,121,120; bl.r 82,93,93,82; bl.g 94,107,107,93; bl.b 19,24,24,19; br.r 112,117,116,113; br.g 139,147,147,140; br.b 34,36,36,34; mean.g 129,128,128,129 |
| [shadow] <default> | 6410 | 6404 | 6404 | 6409 | -5.5 | 1 | within the off boots |
| [refract] <default> | 17354 | 17357 | 17367 | 17366 | +2.0 | 12 | outside the off boots: c.r 84,111,83,83; c.g 50,65,51,51; c.b 77,121,75,75; mean.b 33,32,33,33 |
| [conditionals] fragment-steps=0:vertex-steps=0 | 3724 | 3723 | 3723 | 3724 | -1.0 | 0 | within the off boots |
| [conditionals] fragment-steps=5:vertex-steps=0 | 3724 | 3724 | 3724 | 3724 | +0.0 | 0 | within the off boots |
| [conditionals] fragment-steps=0:vertex-steps=5 | 3723 | 3723 | 3723 | 3723 | +0.0 | 0 | within the off boots |
| [function] fragment-complexity=low:fragment-steps=5 | 3724 | 3724 | 3724 | 3724 | +0.0 | 0 | outside the off boots: mean.r 55,55,54,55; mean.g 55,55,54,55; mean.b 55,55,54,55 |
| [function] fragment-complexity=medium:fragment-steps=5 | 3723 | 3723 | 3723 | 3723 | +0.0 | 0 | within the off boots |
| [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 3724 | 3724 | 3724 | 3724 | +0.0 | 0 | outside the off boots: mean.r 55,54,54,55; mean.g 55,54,54,55; mean.b 55,54,54,55 |
| [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 3724 | 3724 | 3724 | 3724 | +0.0 | 0 | within the off boots |
| [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 3723 | 3723 | 3723 | 3723 | +0.0 | 0 | within the off boots |

## What it says

Measured. Terrain's draw, the fifth job of frame 10 (`bin` 3670), renders in 8623 and
8609 us with the option off and in 8452 and 8450 us with it on: 171 us less in the first
pair (off1, on1) and 159 us less in the second (off2, on2). The item's rule was 0.1 ms or
more in both pairs, so by it the option should become the default. The program keeps its
140 words and only its tail is shorter (83 to 13 words, `tests/v3d_tail_order.rs`). The
frame agrees: 31106 to 30977 us in both pairs, 129 us or 0.4 %, with equal boots at the
same value. The other jobs of the frame keep their times within
15 us, except the first, whose end is seen late (`~`) in every boot.

refract does not gain. Its second job, the heavy draw, renders in 6984 and 6995 us off,
6947 and 6935 us on (48 us less on average), but the frame is 2 us longer on average
with equal boots 12 us apart. That job's `bin` reads 698 and 717 us off, 1104 and 949 on;
the slices at `f2a4882c` have such values (718 to 1104) without this option.
shadow is 5.5 us faster and desktop shadow 1 us.

Slower by more than the spread of equal boots: ideas by 114.5 us (2.0 %), `[buffer]`
subdata by 6.5 us, `[build] use-vbo=false` by 3 us and `[buffer]` map without interleave
by 1 us. ideas loses it on the CPU: `gl` grows by 111.5 us, in `glmark2-steps:` mostly
`program` (162 to 197), `back rest` (278 to 322) and `uniforms` (48 to 58), while the
render of its job does not grow (last job 1839 and 1842 us off, 1842 and 1814 on). One of
its shaders has a texture look-up, so few of its draws can have a changed program.
Inferred, not shown: the two images place their code differently in memory. In
refract `program` grows too (93 to 121 us).

Pictures. Two scenes, both of `[effect2d]`, have the same crc16 in all four boots. Ten
scenes, these two among them, have one crc16 in both boots with the option off and ten in
both with it on. The other scenes differ between equal boots: they animate by elapsed
time, so an equal or unequal crc16 does not show whether the two images draw the same.
Probes and means outside the two boots with the option off are in the last table.

- ideas in on2 ended on a fully lit table instead of a dark one. This is the
  application's: the scene dims its lamp only while its time is over 10.0 and under 12.0
  (`ideas-table.vert`), and its cycle ends at 12.0. The shader's formula at exactly 12.0
  gives 187, 199, 183 and 191 at the four outer probes, the values read here, and
  0 just before it. The AM62P recorded the same four values in
  `2026-12-30-am62p-glmark2-2f22c322`. The centre probe differs between the two boards
  (189,189,147 here, 124,99,174 there); that is not explained.
- terrain ends on frame 323 with the option on and 322 with it off. Four values lie
  outside the range of this board's 15 earlier consoles by 1 or 2 levels (tl.r, bl.b,
  br.g, mean.g); none of those ended on frame 323. on1 and on2 agree within 1 level.
- Every other value outside the two boots with the option off lies inside the range of
  those 15 consoles.

No wrong picture was found. The pictures were not looked at by eye.

`/boot/firmware` has the same listing (sizes, modes, times) and the same sha256 sums
after the session as before it.
