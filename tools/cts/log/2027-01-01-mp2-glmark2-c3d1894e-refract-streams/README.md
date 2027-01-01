<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: do two vertex streams over one buffer cause refract's extra reads

Plan #629 item refract-stream-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080. A partial run: refract alone, in a 400x300
window. It follows `2027-01-01-mp2-glmark2-46cebc48-refract-split` ("the split
slice", 800x600).

## The question

At lane-z mode 0 (vertex mul/mad split on) the interleaved bunny reads much
more than at mode 4 (off); the interleaved cat does not. For attributes in a
buffer object the back end programs one stream an attribute, so
`interleave=true` gives two streams over one buffer, 12 bytes apart. With
`use-vbo=false` the same data goes through one stream. Two readings of the
bunny/cat difference were left: (1A) few pixels follow each vertex; (1B) the
draw is long or the buffer large.

## What ran

- Commit: origin/main `c3d1894e` (`c3d1894e93b2aad9f401441901fa63cd58b074ed`),
  clean tree; Zephyr `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2
  `22c527cb`.
- Image: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus
  `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099 '-DCONFIG_GLMARK2_SIZE="400x300"'
  -DCONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y -DCONFIG_GLMARK2_GC_LANE_Z_MODE=4
  -DCONFIG_GLMARK2_KICK_SERIES=y '-DCONFIG_GLMARK2_ARGS="-b refract:nframes=48
  -b refract:interleave=true:nframes=48 -b refract:model=cat:nframes=48
  -b refract:model=cat:interleave=true:nframes=48
  -b refract:interleave=true:use-vbo=false:nframes=48"'`. `zephyr.bin` sha256
  `6ac902423ce80800892699ec4e68b3daf763a674e24acb567c5072b57e19fde8`.
- Run, one session of two boots from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2 --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <build>/zephyr/zephyr.bin` (`BOARD_HOST` from the lease, `MP2_SUDO` empty).
  In each boot the five scenes run at mode 0 (arm=off), then at mode 4 (arm=on).

```
boot 1: boots left 1, image yes, end yes, linux no
boot 2: boots left 0, image yes, end yes, linux no
boot 3: boots left -, image no, end no, linux yes
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0.
Every scene stored all its kicks and no kick shared a reading. The date is the
host's (UTC). After the session the board was in OpenSTLinux, its U-Boot
environment and `/boot` were as before.

Pictures: three NanoKVM frames of the HDMI output, a cat and a bunny in boot 1
and a bunny in boot 2, each whole, without speckle or missing triangles. They
are not given to single scenes.

## The deciding value

KiB read a frame, mode 0 minus mode 4. The counters show about half the real
bytes, so only the ratios mean something. Boots 1 / 2.

- "Page 3": the scene means. The model turns with the clock, so where the two
  modes differ in speed their 48 frames cover different angles (the bunny).
- "Same angle": the sum of a frame's kicks (kick log, without frame 0), mode 4
  interpolated to the time of the mode 0 frame's first submit, over the time
  both have. This is the better value.

| scene | page 3, mode 0 | page 3, mode 4 | 0 - 4, page 3 | 0 - 4, same angle |
| --- | --- | --- | --- | --- |
| bunny, two buffers | 22294 / 22294 | 22635 / 22648 | -341 / -354 | +66 / +55 |
| bunny, interleaved, two streams | 25232 / 25642 | 22208 / 22212 | +3024 / +3430 | +3657 / +3654 |
| cat, two buffers | 8263 / 8264 | 8155 / 8159 | +108 / +105 | +108 / +105 |
| cat, interleaved, two streams | 8190 / 8192 | 8093 / 8088 | +97 / +104 | +98 / +104 |
| bunny, interleaved, client arrays, one stream | 21612 / 21618 | 21505 / 21499 | +107 / +119 | +119 / +132 |

Interleaved less two buffers:

| | page 3 | same angle |
| --- | --- | --- |
| bunny (the control) | +3365 / +3784 | **+3591 / +3599** |
| cat | -11 / -1 | **-9 / -1** |

- The control keeps its extra, so the run decides. It is smaller than at
  800x600 (about 4900 by the split slice's table).
- **The cat has no extra: 1A is wrong, 1B fits.** In the window's pass the cat
  has 0.33 quads a vertex here, the bunny of `...-b691634a-refract-kicks` at
  800x600 0.28, and 1A predicted about 1000 KiB. The bunny has 0.10 here and
  its extra did not grow either.
  Draw length and buffer size are not separated: the bunny has 208998
  vertices, the cat 43044, at 24 bytes each.
- **With one stream the extra is gone** (+119 / +132 KiB, 3 % of the two-stream
  value). The frame totals are compared, because this arm has four kicks a
  frame (the window's clear is a kick of its own), the others three.

## Where the extra is

Mode 0 minus mode 4 at the same angle, KiB read a frame:

| scene | pass into the texture | pass into the window |
| --- | --- | --- |
| bunny, two buffers | -3 / -3 | +68 / +57 |
| bunny, interleaved, two streams | -4 / -2 | +3661 / +3656 |
| bunny, interleaved, one stream | +1 / -1 | +119 / +134 |

- All of it is in the window's pass. Both passes draw the same vertices through
  the same two streams. The vertex programs differ: 11 instructions at mode 0
  and 5 at mode 4 in the texture's pass, 47 and 21 in the window's.
- So it is not one more read of the buffer in each pass. The buffer is 4898
  KiB, about 2450 as the counters show it, and the extra is about one and a
  half of that in one pass.
- Two streams over one buffer are needed for the extra but are not enough: a
  long draw and the long vertex program of mode 0 are needed too.

Busy kcycles of the window's pass at the same angle:

| compared | mode 0 | mode 4 |
| --- | --- | --- |
| bunny, interleaved: two streams less one stream | +516 / +520 | -685 / -684 |
| bunny: interleaved (two streams) less two buffers | +1043 / +1050 | -100 / -100 |

## What this does not show

- The one-stream arm differs in more than the streams: its vertices are copied
  for every draw into the frame's arena. That the same buffer with one stream
  has no extra is shown only by a build that merges the streams.
- At mode 4 the one-stream arm's window pass costs about 0.7 Mcycles more than
  the two-stream one at equal reads. Why is open.
