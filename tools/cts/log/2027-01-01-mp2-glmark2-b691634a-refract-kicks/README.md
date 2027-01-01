<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2 refract, GPU kick by GPU kick, with three models

Plan #629 item refract-kick-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600 scanned in place. It
follows `2027-01-01-mp2-glmark2-63870f77-refract-models` ("the earlier slice").

## What ran

- Commit: origin/main `b691634a` (`b691634ad5915252486e02a913bda4f9c8443a15`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `'-DCONFIG_GLMARK2_SIZE="800x600"'
  -DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099 -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_<SET>=y '-DCONFIG_GLMARK2_ARGS="-b
  refract:nframes=48 -b refract:model=cat:nframes=48 -b
  refract:model=cube:nframes=48"'`. The control has neither KICK_SERIES option.
- Run, one session an image, from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count <n> --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin`.

| image | boots | console | `zephyr.bin` sha256 | session's verdict lines |
| --- | --- | --- | --- | --- |
| SH0 | 2 | `console-sh0-boot1.txt`, `-boot2.txt` | `37f26c69f824935911071cebf3356fec4a4194648edb44868986982c2b9fac1f` | `verdict: ok (3 cycle(s))`, `VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record`, `mp2s-session: PASS` |
| SH1 | 1 | `console-sh1.txt` | `6e51f668b2b347737ae60a83776c0304d905a9cf8f22bf6682925da2ca3af2cd` | `verdict: ok (2 cycle(s))`, `VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record`, `mp2s-session: PASS` |
| MMU | 1 | `console-mmu.txt` | `d47dd13b4e62023ca4d78969136519281b8f4c95b770d8cabafca579075b8b09` | the same three lines as SH1 |
| FE | 1 | `console-fe.txt` | `2f565c374cd485de7e73bc3c3f8bef82f7fabe6215b36d3bf52ae305140b20ac` | the same three lines as SH1 |
| log off | 1 | `console-nolog.txt` | `4fa8b784493a32d3b35b47bebfc7030f0b188cd6ed8765687c352af95214f810` | the same three lines as SH1 |

Each boot: `glmark2: PASS`, GPU resets 0, GL errors 0. The date is the host's
(UTC). Each scene stored its 144 kicks, left none out, and no kick shared a
reading with another.

Pictures: the last frame of each scene was looked at in SH0's first boot on
NanoKVM frames of the HDMI output: bunny, cat and cube are whole, with no
speckle and no missing triangles.

## The log does not change the scene

Page 3, busy kcycles / KiB read / KiB written a frame:

| scene | log off | log on, five boots |
| --- | --- | --- |
| bunny | 31234 / 46494 / 29197 | 31232-31234 / 46486-46497 / 29196-29203 |
| cat | 19437 / 22688 / 20624 | 19301-19445 / 22466-22700 / 20430-20627 |
| cube | 19610 / 15234 / 19891 | 19645-19746 / 15235-15271 / 19955-20140 |

Against the earlier slice's mode 0 the same scenes are 3.0 %, 3.4 % and -1.2 %
in busy cycles. The control has the same difference, so it is not the log: 48
frames cover only the start of the rotation, the earlier slice 10 s of it.
The model turns with the clock, so the cat's and the cube's frames are not the
same angles in every boot; that is the spread of the last two rows.

## The three kicks

A frame is always the same three kicks. Kick 1: two clears (the window's and
the 1600x1200 target's, each colour and depth), then the model into the
1600x1200 target. Kick 2: levels 1 to 10 of that texture, ten draws. Kick 3:
the model into the window. Means over frames 2 to 46, SH0 boot 1 / SH0 boot 2
/ SH1 / MMU / FE. Busy is cyc - idle; KiB are the log's bytes (see the unit
below).

| | model | kick 1 | kick 2 | kick 3 | sum |
| --- | --- | --- | --- | --- | --- |
| busy kcycles | bunny | 14392 / 14391 / 14389 / 14393 / 14391 | 2088 / 2088 / 2089 / 2089 / 2089 | 15286 / 15282 / 15285 / 15285 / 15284 | 31766 / 31762 / 31762 / 31767 / 31764 |
| | cat | 9591 / 9588 / 9587 / 9588 / 9588 | 2087 / 2087 / 2087 / 2087 / 2087 | 7889 / 7890 / 7890 / 7891 / 7893 | 19568 / 19564 / 19564 / 19566 / 19567 |
| | cube | 9285 / 9284 / 9287 / 9287 / 9288 | 2087 / 2088 / 2088 / 2088 / 2087 | 8629 / 8619 / 8624 / 8627 / 8628 | 20001 / 19991 / 19999 / 20002 / 20003 |
| KiB read | bunny | 11929 / 11930 / 11929 / 11928 / 11929 | 5187 in each | 30161 / 30155 / 30159 / 30159 / 30166 | 47277 / 47271 / 47276 / 47274 / 47281 |
| | cat | 5192 / 5192 / 5191 / 5192 / 5191 | 5187 in each | 12567 / 12564 / 12565 / 12569 / 12563 | 22945 / 22943 / 22943 / 22948 / 22941 |
| | cube | 4084 / 4084 / 4085 / 4085 / 4084 | 5187 in each | 6348 / 6338 / 6341 / 6340 / 6342 | 15619 / 15609 / 15612 / 15612 / 15613 |
| KiB written | bunny | 21692 in each | 1672 in each | 6326 / 6326 / 6327 / 6326 / 6326 | 29690 / 29689 / 29690 / 29689 / 29689 |
| | cat | 16481 / 16481 / 16478 / 16479 / 16479 | 1672 in each | 2496 / 2496 / 2497 / 2497 / 2497 | 20649 / 20649 / 20646 / 20647 / 20647 |
| | cube | 16843 / 16843 / 16844 / 16844 / 16844 | 1672 in each | 1767 / 1761 / 1763 / 1764 / 1764 | 20281 / 20276 / 20278 / 20280 / 20280 |

Quads after early depth (ra), mean a frame, kicks 1 / 2 / 3: bunny 333640 /
160624 / 58793, cat 261932 / 160636 / 40837, cube 391502 / 160626 / 54954.

- Least squares per kick, busy = fixed + a * vertices + b * quads over the
  three models' frames, the same in all five boots: kick 1 6.57 Mcycles + 26
  a vertex + 7 a quad (worst residual 5 %), kick 3 0.70 Mcycles + 29 a vertex
  + 145 a quad (3 %). Kick 2 is 2.09 Mcycles whatever the model.
- So the part that follows neither the vertices nor the pixels is about 9.4
  Mcycles a frame, and kick 1 holds 6.6 of them. Kick 3 costs nearly as much
  as kick 1 for the cube, but that is the window's pixels.

## How much of kick 1 is the clears

- Measured: frame 0 of every scene has one more clear in kick 1, the window's
  colour and depth from `canvas.reset()`. With the model's own change taken
  out by kick 1's slope per quad it costs 1.06 to 1.24 Mcycles and 1.93 to
  1.98 MB written as the log counts (three models, five boots).
- Estimated from it: a frame's two clears fill five times that surface
  (19.2 MB against 3.84 MB, padding left out), so 5.3 to 6.2 Mcycles if the
  cost is linear in the size: 57 to 67 % of the cube's kick 1, 55 to 65 % of
  the cat's, 37 to 43 % of the bunny's. The 1600x1200 target has four fifths
  of it, 4.2 to 5.0 Mcycles.
- A second way agrees: the cube's kick 1, extrapolated from its frames to no
  quads, is 6.0 to 6.3 Mcycles and 9.9 to 10.0 MB written; five times the
  measured clear is 9.7 to 9.9 MB.

## The counters

- rd and wr look like about half the real bytes. Kick 2 has to read 10.24 MB
  (levels 0 to 9) and the log says 5.31 MB; an 800x600 colour and depth clear
  is 3.84 MB and the log says 1.93 to 1.98. Kick 2's writes are 1.71 MB for
  2.56 MB. A count of 16-byte beats taken as 8 would explain the first two; the
  cause is not shown. Comparisons between kicks hold, absolute bytes do not.
- mc is not usable in any set. SH0: 0 in kick 2, 0 or -17 to -12 in kick 1
  and 0 or 12 to 17 in kick 3, against millions of bytes read. SH1, MMU and FE: 0 in every
  kick. sh and tx are 0 in every kick of every set too. ra works: kick 2's
  160.6 thousand quads are the 640 thousand texels of levels 1 to 10.
- So no client can be named from the log.
