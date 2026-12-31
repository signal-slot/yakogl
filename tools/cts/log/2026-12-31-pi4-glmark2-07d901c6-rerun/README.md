<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi4-glmark2-07d901c6-rerun: glmark2 at 07d901c6 again, two boots, to tell the board's share of a slowdown from the code's

commit: 07d901c6157861e1b6f8b847923a4c64433641ee

Plan #278 item pi4-terrain-old-images, issue #1209. Run on the Raspberry Pi 4
(BCM2711, V3D 4.2) on 2026-12-31 (UTC). The three slices of the session are
`2026-12-31-pi4-glmark2-{07d901c6,8316b958,e3261504}-rerun`; the boots were, in
order, 07d901c6, 8316b958, e3261504, e3261504, 8316b958, 07d901c6.

## What ran

- `07d901c6` alone, from a worktree of it: `west build -p always -b rpi_4b
  <checkout>/driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC> -DCONFIG_YAKOGL_RAMLOG=y
  -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000 -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`.
  rustc 1.101.0-nightly (5d8fec066 2026-10-16), Zephyr `af17c0c8aa2a`, SDK 1.0.1,
  glmark2 `22c527cb`; the same for the three commits.
- Image sha256 `192637fb544cd786caa4ab98402ac151c9645ddda6f2f958a564f93ee0e03e86`.
- The image of the same tree and tools without the three RAMLOG options has
  sha256 `77f4d29fe5ab7e3361684c0307013e9129c02c9e73c55eafae3cfb9d2a9b0bb0`:
  the image `2026-12-13-pi4-glmark2-07d901c6` ran, byte for byte. The two
  `.config`s differ in the RAMLOG lines only.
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
board.sh pi4 RG1-07d901c6 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=442s
board.sh pi4 RG6-07d901c6 rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=430s
```

As `tools/board.sh pi4 tally` gives them on a copy of the records with the ring's
text as `console.txt`:

```
board.sh pi4 RG1-07d901c6 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00ae,6184003f,00258320 back_after=442s unsupported=0
board.sh pi4 RG6-07d901c6 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00ae,6184003f,00258320 back_after=430s unsupported=0
```

Both consoles: 33 scenes ran, 0 failed, 0 unsupported, GPU resets 0, GL errors 0,
draws refused 0, `glmark2: PASS`.

## Clocks and throttling

The image prints no ARM clock (that line came with 5944528d6).
V3D clock 250000000 -> 500000000 Hz in both boots. From Linux before each run and
after the last: throttled=0x0, 66.7 to 69.6 C, arm 1.80 GHz, core and v3d 500 MHz.
Firmware cd866525 (2025-08-20), boot loader 2025-12-08.

## Times

Microseconds. `old` is `2026-12-13-pi4-glmark2-07d901c6`. `frame`, `gl` and `swap` are
fields of `glmark2-frame:`, `wait` is `wait.ns / frames` of `glmark2-counters:`,
the job times are `glmark2-jobs:`. `frame` is a few hundredths of a ms below the
`FrameTime` of the older slices' `cases.tsv`, which the ring does not hold.

### terrain

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| old | 30980 | 22725 | 8252 | 24710 | 4438, 5207, 191, 8588, 459, 287, 1766, 2800 | 23736 | 2634 |
| boot 1 | 32156 | 23168 | 8986 | 25062 | 5112, 5208, 192, 8650, 459, 292, 1797, 2816 | 24526 | 2727 |
| boot 2 | 32156 | 23169 | 8985 | 25061 | 5073, 5208, 192, 8629, 463, 290, 1796, 2817 | 24468 | 2735 |

### refract

| run | frame | gl | swap | wait | job render times of frame 10 | their sum | TFU sum |
|---|---|---|---|---|---|---|---|
| old | 17358 | 1944 | 15412 | 8885 | 6341, 710, 4180 | 11231 | 3219 |
| boot 1 | 18579 | 2162 | 16415 | 9140 | 7330, 736, 4250 | 12316 | 3327 |
| boot 2 | 18578 | 2162 | 16415 | 9140 | 7252, 739, 4249 | 12240 | 3328 |

### All scenes, frame

| scene | old | boot 1 | boot 2 | boot 1 - old |
|---|---|---|---|---|
| [build] use-vbo=false | 4748 | 4936 | 4936 | +188 |
| [build] use-vbo=true | 3641 | 3766 | 3766 | +125 |
| [texture] texture-filter=nearest | 3789 | 3918 | 3918 | +129 |
| [texture] texture-filter=linear | 3729 | 3856 | 3856 | +127 |
| [texture] texture-filter=mipmap | 3699 | 3825 | 3825 | +126 |
| [shading] shading=gouraud | 3709 | 3836 | 3836 | +127 |
| [shading] shading=blinn-phong-inf | 4438 | 5127 | 5128 | +689 |
| [shading] shading=phong | 4502 | 5200 | 5200 | +698 |
| [shading] shading=cel | 4438 | 5126 | 5125 | +688 |
| [bump] bump-render=high-poly | 4668 | 5370 | 5370 | +702 |
| [bump] bump-render=normals | 4433 | 5127 | 5127 | +694 |
| [bump] bump-render=height | 4498 | 5201 | 5201 | +703 |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | 4474 | 5160 | 5159 | +686 |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | 4479 | 5161 | 5162 | +682 |
| [pulsar] light=false:quads=5:texture=false | 4573 | 5275 | 5275 | +702 |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | 11171 | 11962 | 11961 | +791 |
| [desktop] effect=shadow:windows=4 | 6762 | 7490 | 7492 | +728 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map | 10110 | 11475 | 11473 | +1365 |
| [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata | 9065 | 10276 | 10276 | +1211 |
| [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map | 8823 | 10165 | 10165 | +1342 |
| [ideas] speed=duration | 13335 | 14072 | 14082 | +737 |
| [jellyfish] <default> | 4518 | 5205 | 5205 | +687 |
| [terrain] <default> | 30980 | 32156 | 32156 | +1176 |
| [shadow] <default> | 7366 | 8172 | 8172 | +806 |
| [refract] <default> | 17358 | 18579 | 18578 | +1221 |
| [conditionals] fragment-steps=0:vertex-steps=0 | 4373 | 5064 | 5064 | +691 |
| [conditionals] fragment-steps=5:vertex-steps=0 | 4374 | 5064 | 5064 | +690 |
| [conditionals] fragment-steps=0:vertex-steps=5 | 4376 | 5065 | 5065 | +689 |
| [function] fragment-complexity=low:fragment-steps=5 | 4374 | 5064 | 5064 | +690 |
| [function] fragment-complexity=medium:fragment-steps=5 | 4375 | 5065 | 5065 | +690 |
| [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5 | 4375 | 5066 | 5066 | +691 |
| [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5 | 4375 | 5066 | 5066 | +691 |
| [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5 | 4375 | 5066 | 5065 | +691 |
