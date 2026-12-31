<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi4-glmark2-e3261504-rerun: glmark2 at e3261504 again, two boots, to tell the board's share of a slowdown from the code's

commit: e3261504f8457848513943c2077cb91ccf227bf9

Plan #278 item pi4-terrain-old-images, issue #1209. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2026-12-31 (UTC). The three slices of the session are
`2026-12-31-pi4-glmark2-{07d901c6,8316b958,e3261504}-rerun`; the boots were, in
order, 07d901c6, 8316b958, e3261504, e3261504, 8316b958, 07d901c6.

## What ran

- `e3261504` alone, from a worktree of it: `west build -p always -b rpi_4b
  <checkout>/driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC> -DCONFIG_YAKOGL_RAMLOG=y
  -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000 -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`.
  rustc 1.101.0-nightly (5d8fec066 2026-10-16), Zephyr `af17c0c8aa2a`, SDK 1.0.1,
  glmark2 `22c527cb`; the same for the three commits.
- Image sha256 `0006a1721db567f6123d8869d351b0f32a3f0818e6a15f3768b75edcf798da6c`.
- The image of the same tree and tools without the three RAMLOG options has
  sha256 `78ee838ac6d196e319e4a56d9b5ebdad3eddb3964487c54549cc709984d069bf`:
  the image `2026-12-31-pi4-glmark2-e3261504` ran, by the first 8 digits its record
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
board.sh pi4 RG3-e3261504 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=430s
board.sh pi4 RG4-e3261504 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=441s
```

As `tools/board.sh pi4 tally` gives them on a copy of the records with the ring's
text as `console.txt`:

```
board.sh pi4 RG3-e3261504 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00b1,6184003f,00258320 back_after=430s unsupported=0
board.sh pi4 RG4-e3261504 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00b1,6184003f,00258320 back_after=441s unsupported=0
```

Both consoles: 33 scenes ran, 0 failed, 0 unsupported, GPU resets 0, GL errors 0,
draws refused 0, `glmark2: PASS`.

## Clocks and throttling

ARM clock measured by the firmware at the image's boot: 1800404352, 1800404352 Hz.
V3D clock 250000000 -> 500000000 Hz in both boots. From Linux before each run and
after the last: throttled=0x0, 66.7 to 69.6 C, arm 1.80 GHz, core and v3d 500 MHz.
Firmware cd866525 (2025-08-20), boot loader 2025-12-08.

## Times

Microseconds. `old` is `2026-12-31-pi4-glmark2-e3261504`. `frame`, `gl` and `swap` are
fields of `glmark2-frame:`, `wait` is `wait.ns / frames` of `glmark2-counters:`,
the job times are `glmark2-jobs:`. `frame` is a few hundredths of a ms below the
`FrameTime` of the older slices' `cases.tsv`, which the ring does not hold.

### terrain

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| old | 32659 | 27393 | 5265 | 25419 | 5079, 4118, 5208, 192, 8627, 464, 287, 1769 | 25744 | 2723 |
| boot 1 | 32660 | 27393 | 5266 | 25419 | 5082, 4113, 5208, 192, 8656, 462, 287, 1750 | 25750 | 2733 |
| boot 2 | 32659 | 27392 | 5266 | 25418 | 5050, 4113, 5208, 192, 8646, 463, 288, 1771 | 25731 | 2736 |

### refract

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| old | 18708 | 11496 | 7211 | 7373 | 5961, 6665, 736 | 13362 | 3329 |
| boot 1 | 18713 | 11500 | 7212 | 7378 | 5978, 6651, 728 | 13357 | 3327 |
| boot 2 | 18708 | 11495 | 7212 | 7373 | 5979, 6659, 736 | 13374 | 3324 |

### All scenes, frame

| scene | old | boot 1 | boot 2 | boot 1 - old |
|---|---|---|---|---|
| [build] use-vbo=false | 4248 | 4239 | 4240 | -9 |
| [build] use-vbo=true | 3764 | 3765 | 3765 | +1 |
| [texture] texture-filter=nearest | 3919 | 3919 | 3919 | +0 |
| [texture] texture-filter=linear | 3856 | 3857 | 3857 | +1 |
| [texture] texture-filter=mipmap | 3825 | 3826 | 3826 | +1 |
| [shading] shading=gouraud | 3835 | 3835 | 3836 | +0 |
| [shading] shading=blinn-phong-inf | 5128 | 5128 | 5128 | +0 |
| [shading] shading=phong | 5200 | 5200 | 5201 | +0 |
| [shading] shading=cel | 5126 | 5126 | 5126 | +0 |
| [bump] bump-render=high-poly | 5374 | 5374 | 5374 | +0 |
| [bump] bump-render=normals | 5131 | 5131 | 5130 | +0 |
| [bump] bump-render=height | 5204 | 5204 | 5204 | +0 |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 5167 | 5166 | 5166 | -1 |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 5161 | 5160 | 5160 | -1 |
| [pulsar] light=false:quads=5:texture=false | 5279 | 5279 | 5280 | +0 |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 11945 | 11947 | 11946 | +2 |
| [desktop] effect=shadow:windows=4 | 7404 | 7412 | 7413 | +8 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 9172 | 9187 | 9190 | +15 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 9993 | 10005 | 10008 | +12 |
| [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 8141 | 8170 | 8170 | +29 |
| [ideas] speed=duration | 13844 | 13839 | 13840 | -5 |
| [jellyfish] <default> | 5206 | 5206 | 5206 | +0 |
| [terrain] <default> | 32659 | 32660 | 32659 | +1 |
| [shadow] <default> | 7739 | 7740 | 7740 | +1 |
| [refract] <default> | 18708 | 18713 | 18708 | +5 |
| [conditionals] fragment-steps=0:vertex-steps=0 | 5064 | 5065 | 5065 | +1 |
| [conditionals] fragment-steps=5:vertex-steps=0 | 5064 | 5065 | 5065 | +1 |
| [conditionals] fragment-steps=0:vertex-steps=5 | 5066 | 5065 | 5065 | -1 |
| [function] fragment-complexity=low:fragment-steps=5 | 5064 | 5065 | 5065 | +1 |
| [function] fragment-complexity=medium:fragment-steps=5 | 5065 | 5065 | 5065 | +0 |
| [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 5067 | 5066 | 5067 | -1 |
| [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 5067 | 5066 | 5066 | -1 |
| [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 5066 | 5067 | 5067 | +1 |
