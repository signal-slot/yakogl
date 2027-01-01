<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2 terrain, GPU kick by GPU kick, five boots

Plan #629 item terrain-kick-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600. It follows
`2026-12-30-mp2-glmark2-75c96f25-terrain-series` ("the earlier slice").

## What ran

- Commit: origin/main `4bacbf3c` (`4bacbf3cc664bca9429d5e750a919bfc089e9150`), clean tree;
  Zephyr `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Image: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=1024
  '-DCONFIG_GLMARK2_ARGS="-b terrain:tilt-shift=false -b
  terrain:bloom=false:tilt-shift=false -b terrain"'`. 800x600 and the lane-z
  lowerings are the defaults. `zephyr.bin` sha256
  `fb47d3ba5f6a9b88d817c53a3995dfa001336eec672093dde7c4782342e92d63`.
- Run, one session from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 5 --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin`:
  `verdict: ok (6 cycle(s))`,
  `VERDICT: PASS 5 image boot(s) then Linux, 6 boot(s) in the record`,
  `mp2s-session: PASS`.

Each boot: `glmark2: PASS`, GPU resets 0, GL errors 0. Every scene stored all
its kicks, and no kick shared a reading. The date is the host's (UTC).
Pictures: tilt-shift off and default were looked at on NanoKVM frames of boot
1: whole hills, no speckle. Both off was not captured.

## The slow kick

It is always K0, the first kick of a frame: the terrain's own pass (3 draws, 3
clears, 393228 vertices, 4872 stream bytes, 5088 in a scene's first frame,
2048 arena bytes). No other kick is slow in any frame: the longest is 16.6
Mcycles, the same in slow and in fast frames. "Slow" is over 250 Mcycles busy;
no K0 lies between 131 and 382.

| scene | boots | frames | first K0's slot | slow K0 |
| --- | --- | --- | --- | --- |
| tilt-shift off | 1-5 | 32 | 3 | every 2nd frame: all in slots 0 and 2, none in 1 and 3 |
| both off | 1-5 | 48, 49, 48, 47, 48 | 2 | every 4th frame: all in slot 0, none in 1, 2, 3 |
| default | 1, 3, 5 | 59 | 1 | none, in any slot |
| default | 2 | 59 | 2 | none, in any slot |
| default | 4 | 19 | 0 | **every frame, in all four slots** |

Medians of K0 without a scene's first frame (busy is cyc - idle; MB are the
log's bytes, which look like half the real ones):

| boot | scene | K0 | n | cyc M | idle M | busy M | rd MB | wr MB | ra k |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | tilt-shift off | slow | 16 | 389.9 | 0.0 | 388.7 | 1493 | 6.43 | 207.7 |
| 1 | tilt-shift off | fast | 15 | 101.8 | 2.0 | 100.0 | 135 | 6.42 | 207.7 |
| 1 | both off | slow | 12 | 396.5 | 0.0 | 396.5 | 1509 | 10.88 | 207.4 |
| 1 | both off | fast | 35 | 103.8 | 0.0 | 103.8 | 131 | 10.94 | 207.6 |
| 1 | default | fast | 58 | 98.3 | 0.0 | 98.3 | 119 | 6.42 | 207.8 |
| 2 | tilt-shift off | slow | 16 | 389.0 | 0.0 | 388.3 | 1485 | 6.41 | 207.8 |
| 2 | tilt-shift off | fast | 15 | 101.8 | 2.5 | 99.2 | 118 | 6.43 | 207.7 |
| 2 | both off | slow | 12 | 394.4 | 0.0 | 394.4 | 1517 | 10.88 | 207.5 |
| 2 | both off | fast | 36 | 103.0 | 0.0 | 103.0 | 142 | 10.89 | 207.5 |
| 2 | default | fast | 58 | 98.4 | 0.0 | 98.4 | 119 | 6.42 | 207.8 |
| 3 | tilt-shift off | slow | 16 | 389.2 | 0.0 | 388.8 | 1487 | 6.41 | 207.7 |
| 3 | tilt-shift off | fast | 15 | 101.2 | 3.0 | 99.0 | 118 | 6.44 | 207.8 |
| 3 | both off | slow | 12 | 394.7 | 0.0 | 394.7 | 1517 | 10.88 | 207.4 |
| 3 | both off | fast | 35 | 103.3 | 0.0 | 103.3 | 143 | 10.95 | 207.6 |
| 3 | default | fast | 58 | 98.5 | 0.0 | 98.5 | 124 | 6.42 | 207.7 |
| 4 | tilt-shift off | slow | 16 | 388.5 | 0.1 | 388.3 | 1482 | 6.42 | 207.7 |
| 4 | tilt-shift off | fast | 15 | 102.3 | 3.6 | 98.7 | 117 | 6.43 | 207.7 |
| 4 | both off | slow | 12 | 396.0 | 0.0 | 396.0 | 1505 | 10.90 | 207.6 |
| 4 | both off | fast | 34 | 105.4 | 0.0 | 105.4 | 137 | 10.94 | 207.6 |
| 4 | default | slow | 18 | 390.6 | 0.0 | 390.6 | 1492 | 6.42 | 207.8 |
| 5 | tilt-shift off | slow | 16 | 389.7 | 0.0 | 389.5 | 1492 | 6.42 | 207.7 |
| 5 | tilt-shift off | fast | 15 | 102.5 | 2.1 | 99.0 | 123 | 6.43 | 207.7 |
| 5 | both off | slow | 12 | 395.7 | 0.0 | 395.7 | 1505 | 10.90 | 207.4 |
| 5 | both off | fast | 35 | 104.3 | 0.0 | 104.3 | 133 | 10.94 | 207.6 |
| 5 | default | fast | 58 | 98.7 | 0.0 | 98.7 | 119 | 6.42 | 207.8 |

A slow K0 writes as much and has as many quads after early depth as a fast
one; it only reads about eleven times as much. The fast K0s alone (482 kicks)
give busy = 73.9 Mcycles + 0.210 cycles a byte read; that line puts a slow K0
at 388 and its mean is 391. So the extra reads account for the extra time.
Fast K0s with up to twice the usual reads (to 131 Mcycles) lie on that line
too, in any slot: a smaller amount of the same.

## Boot 4's default scene

The logged addresses of each slot's stream and arena, of the shaders and of
K0's target are the same in all five boots, and so is every `glmark2-mem` line.
Boot 4 differs from boot 1 in one thing before its default scene: the scene
before ran 47 frames, not 48, so default began one kick earlier in the
rotation (slot, ring position and the window buffer of its last kick move with
it). Every K0 of it was slow; in the other four boots none was.

So the slow slots are not a property of the slots. What the record supports is
a phase: it is set by how much work ran before, every frame of a scene moves it
by a fixed step, and K0 is slow at one value of it. In quarters of its
period, the step is 1 for both off (every 4th frame), 2 for tilt-shift off
(every 2nd) and 0 for default (all or none). The step is not the number of
kicks (1, 9, 11 a frame: 1, 1, 3 modulo 4), draws (3, 41, 51) or draws and
clears together (6, 47, 58), each modulo 4. What carries the phase is not
in the log. The earlier slice agrees: its boot 4 ran one more bloom-off frame
before tilt-shift off than the other boots, and there tilt-shift off had no
slow frame and both off had its slow frames one later.

## The five candidates

- **A bad slot memory: refuted** (boots 1-5). Slots 0 and 2 are fast in
  default in boots 1, 2, 3 and 5 at the addresses where they are slow in
  tilt-shift off; slot 2 is fast in both off; slots 1 and 3, never slow before,
  are slow in boot 4's default.
- **An address conflict: refuted for the logged addresses** (boot 4 against
  1, 2, 3, 5: default, same stream, arena, shader and target addresses, all
  slow against none). The target is out in both off as well: slot 0 is slow
  with each of the three window buffers. Open for the vertex-buffer and
  texture addresses, which the log does not have; the pool lines are the same.
- **Leftover bytes behind the stream: refuted** for tilt-shift off and default
  (boots 1-5). The two streams before K0 in its slot are of the same kicks and
  sizes for slow and fast K0s (6800 and 7584 bytes; default 7584 and 6800).
  Equal writes and equal quads say that nothing extra was drawn. In both off
  the earlier scene's tail is not logged for every slot.
- **State the GPU keeps per slot: a fixed one is refuted, one set anew at a
  scene's start is open** (boot 4: all four slots slow; boots 1, 2, 3, 5: none).
  Within a scene the slot and the frame number modulo 4 cannot be told apart.
  A state that follows the work done, not the slot, fits with fewer
  assumptions.
- **A CPU/GPU/display phase lock: refuted** (boots 1-5). In the two
  scenes that have both, from the fourth frame on, slow and fast K0s are
  submitted at the same point of a 60 Hz period, within 0.1 ms in each scene
  run. In both off the GPU never idles and
  the fast frames take 117 to 167 ms while every 4th K0 stays slow. In tilt-shift off slow
  K0s start behind a running kick (busy=1, 46) and on an idle GPU (34) alike.

`ring=` moves by 24 words a kick, so it follows the slot and tells nothing more.

## What would settle the rest

One image, no new option: pairs of `-b terrain:bloom=false:tilt-shift=false:nframes=N`
and `-b terrain:nframes=12` with N = 45, 46, 47, 48. The phase predicts that
one N in four makes default slow throughout, in every slot, and repeats in
each boot. The same with other scenes before default gives their steps. An
invalidation of each GPU cache at K0, and a slot count of 3 or 5, then tell
what carries the phase: a state per slot changes its period with the slot
count, one that follows the work does not.
