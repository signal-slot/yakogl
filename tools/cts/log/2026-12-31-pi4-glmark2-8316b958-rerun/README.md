<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi4-glmark2-8316b958-rerun: glmark2 at 8316b958 again, two boots, to tell the board's share of a slowdown from the code's

commit: 8316b958570587de15a2890a737cca610a886443

Plan #278 item pi4-terrain-old-images, issue #1209. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2026-12-31 (UTC). The three slices of the session are
`2026-12-31-pi4-glmark2-{07d901c6,8316b958,e3261504}-rerun`; the boots were, in
order, 07d901c6, 8316b958, e3261504, e3261504, 8316b958, 07d901c6.

## What ran

- `8316b958` alone, from a worktree of it: `west build -p always -b rpi_4b
  <checkout>/driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC> -DCONFIG_YAKOGL_RAMLOG=y
  -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000 -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`.
  rustc 1.101.0-nightly (5d8fec066 2026-10-16), Zephyr `af17c0c8aa2a`, SDK 1.0.1,
  glmark2 `22c527cb`; the same for the three commits.
- Image sha256 `cfc9e06aa03799fa60ce40e8e3f86226cd2160bb753d317082af79fe4576c829`.
- The image of the same tree and tools without the three RAMLOG options has
  sha256 `07b0ebed38e4b36abadbc35eefe19159c2bc9e05483933f0afa04709edb5888b`:
  the image `2026-12-22-pi4-glmark2-8316b958` ran, by the first 8 digits its record
  names. The two `.config`s differ in the RAMLOG lines only.
- Run: `BOARD_UART=file:<empty file> tools/board.sh pi4 run <image> <logdir>
  <name>` with the lab's `BOARD_HDMI_TIMINGS`, tryboot, the runner of `78237fad7`.
  Before each run the ring's magic word was cleared from Linux; after it Linux
  read the ring (`tools/cts/pi4-ramlog/README.md`). No byte was lost.

The ring was used because the serial bridge of the board's console could not be
reached: a first boot of the 07d901c6 image without the ring
(`GM1-07d901c6 rc=4 verdict=no_end_line ... back_after=433s`) gave an empty
console and is not a result.

The ring does not change the times: at e3261504 terrain's frame is 32660 and
32659 us with it, 32659 us without it on the serial console 15 h before.

## Verdicts

As `tools/board.sh` printed them (it saw no console, so no end line):

```
board.sh pi4 RG2-8316b958 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=429s
board.sh pi4 RG5-8316b958 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=430s
```

As `tools/board.sh pi4 tally` gives them on a copy of the records with the ring's
text as `console.txt`:

```
board.sh pi4 RG2-8316b958 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00ae,6184003f,00258320 back_after=429s unsupported=0
board.sh pi4 RG5-8316b958 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00ae,6184003f,00258320 back_after=430s unsupported=0
```

Both consoles: 33 scenes ran, 0 failed, 0 unsupported, GPU resets 0, GL errors 0,
draws refused 0, `glmark2: PASS`.

## Clocks and throttling

ARM clock measured by the firmware at the image's boot: 1800404352, 1800457088 Hz.
V3D clock 250000000 -> 500000000 Hz in both boots. From Linux before each run and
after the last: throttled=0x0, 66.7 to 69.6 C, arm 1.80 GHz, core and v3d 500 MHz.
Firmware cd866525 (2025-08-20), boot loader 2025-12-08.

## Times

Microseconds. `old` is `2026-12-22-pi4-glmark2-8316b958`. `frame`, `gl` and `swap` are
fields of `glmark2-frame:`, `wait` is `wait.ns / frames` of `glmark2-counters:`,
the job times are `glmark2-jobs:`. `frame` is a few hundredths of a ms below the
`FrameTime` of the older slices' `cases.tsv`, which the ring does not hold.

### terrain

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| old | 32805 | 27716 | 5088 | 25136 | 4859, 4092, 5207, 191, 8583, 459, 288, 1765 | 25444 | 2636 |
| boot 1 | 33386 | 28114 | 5271 | 25462 | 5095, 4116, 5207, 193, 8722, 462, 287, 1774 | 25856 | 2729 |
| boot 2 | 33386 | 28114 | 5271 | 25461 | 5080, 4119, 5207, 193, 8711, 464, 289, 1796 | 25859 | 2731 |

### refract

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| old | 17326 | 10399 | 6925 | 5883 | 5763, 4413, 716 | 10892 | 3218 |
| boot 1 | 17895 | 10688 | 7206 | 6001 | 5992, 4528, 736 | 11256 | 3332 |
| boot 2 | 17903 | 10701 | 7200 | 6017 | 5946, 4536, 734 | 11216 | 3334 |

### All scenes, frame

| scene | old | boot 1 | boot 2 | boot 1 - old |
|---|---|---|---|---|
| [build] use-vbo=false | 4754 | 4940 | 4940 | +186 |
| [build] use-vbo=true | 3627 | 3768 | 3768 | +141 |
| [texture] texture-filter=nearest | 3773 | 3920 | 3920 | +147 |
| [texture] texture-filter=linear | 3712 | 3858 | 3858 | +146 |
| [texture] texture-filter=mipmap | 3683 | 3827 | 3827 | +144 |
| [shading] shading=gouraud | 3691 | 3835 | 3835 | +144 |
| [shading] shading=blinn-phong-inf | 4949 | 5131 | 5131 | +182 |
| [shading] shading=phong | 5019 | 5203 | 5203 | +184 |
| [shading] shading=cel | 4949 | 5129 | 5129 | +180 |
| [bump] bump-render=high-poly | 5184 | 5374 | 5374 | +190 |
| [bump] bump-render=normals | 4951 | 5130 | 5130 | +179 |
| [bump] bump-render=height | 5022 | 5204 | 5204 | +182 |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 4989 | 5168 | 5168 | +179 |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 4988 | 5167 | 5167 | +179 |
| [pulsar] light=false:quads=5:texture=false | 5109 | 5292 | 5291 | +183 |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 11736 | 11982 | 11982 | +246 |
| [desktop] effect=shadow:windows=4 | 7299 | 7499 | 7498 | +200 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 11094 | 11497 | 11498 | +403 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 9948 | 10273 | 10273 | +325 |
| [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 9823 | 10194 | 10188 | +371 |
| [ideas] speed=duration | 14332 | 14344 | 14321 | +12 |
| [jellyfish] <default> | 5032 | 5209 | 5209 | +177 |
| [terrain] <default> | 32805 | 33386 | 33386 | +581 |
| [shadow] <default> | 7502 | 7739 | 7739 | +237 |
| [refract] <default> | 17326 | 17895 | 17903 | +569 |
| [conditionals] fragment-steps=0:vertex-steps=0 | 4888 | 5067 | 5067 | +179 |
| [conditionals] fragment-steps=5:vertex-steps=0 | 4888 | 5067 | 5067 | +179 |
| [conditionals] fragment-steps=0:vertex-steps=5 | 4889 | 5068 | 5067 | +179 |
| [function] fragment-complexity=low:fragment-steps=5 | 4889 | 5067 | 5067 | +178 |
| [function] fragment-complexity=medium:fragment-steps=5 | 4889 | 5067 | 5068 | +178 |
| [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 4889 | 5069 | 5069 | +180 |
| [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 4889 | 5069 | 5069 | +180 |
| [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 4889 | 5068 | 5068 | +179 |
