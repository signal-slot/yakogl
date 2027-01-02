<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: does GL_USC_CONTROL (0x3884 = 0x20000) remove terrain's slow frames?

Plan #629 item terrain-usc-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600. The scene list and options
are those of `2027-01-01-mp2-glmark2-68afa407-terrain-knobs`, plus refract at
the end. K0 is a frame's first kick; "slow" is over 250 Mcycles busy (cyc -
idle); "both off" is terrain without bloom and tilt-shift.

**Result: undecided. The arm with the word has no slow K0, but neither has the
control's second arm, which does not have the word.**

- **Nothing here credits the word.** With GL_USC_CONTROL no K0 is slow in
  either boot. In the control image (lane-z mode 8, 0x008B8 = 0x330) the second
  arm has none either, in either boot. What the two second arms share is enough
  for the slow frames to be absent: the later place in the boot, or some effect
  of changing a state word at all. This run cannot tell those two apart.
- **Nor does it show that the word misses the cause.** That needs slow K0s in
  an arm with the word, or in the control's second arm. There were none.
- **The word does act, and it costs.** Against the control's second arm a K0
  reads 26 to 33 % less and takes 9 to 15 % more busy cycles. Refract's third
  kick takes 5 % more and its frame 0.8 ms more. Mode 8 leaves K0 as it is.
- The off arms, first after each reset, have the slow frames of the earlier
  slices: every 2nd frame with tilt-shift off, every 4th with both off.

## What ran

- Commit: main `6c04d9ea` (full sha in `slice.txt`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the build's modules, glmark2
  `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=1024
  -DCONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y
  '-DCONFIG_GLMARK2_ARGS="-b terrain:tilt-shift=false -b
  terrain:bloom=false:tilt-shift=false -b terrain -b refract"'` and the mode:

| image | option | second arm's word | `zephyr.bin` sha256 |
| --- | --- | --- | --- |
| A, mode9 | `-DCONFIG_GLMARK2_GC_LANE_Z_MODE=9` | GL_USC_CONTROL 0x3884 = 0x20000 | `477c077b760c5202f911bafda693f045422a172ecff5eef451a62c7514296a9f` |
| B, mode8 | `-DCONFIG_GLMARK2_GC_LANE_Z_MODE=8` | 0x008B8 = 0x330 | `4674ee1f311c2de429b5ff66fa128e95a2e609808fdbe1e54d383139d48c0529` |

- B was built in A's build directory with only the mode changed; the two
  `zephyr.bin` differ in 1 byte.
- One boot runs the list at mode 0 (arm=off), then at the image's mode (arm=on).
  The image cannot start with the mode, so the off arm is always first.
- Run, one session an image from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2 --image-name glmark2
  --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <image>.bin`. Both sessions printed:

```
boot 1: boots left 1, image yes, end yes, linux no
boot 2: boots left 0, image yes, end yes, linux no
boot 3: boots left -, image no, end no, linux yes
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

Each counted boot: `Reset reason: System reset (SYSRST)`, `gc_power: rcc gpucfgr
0x00000007 (reset held)` and `I: reset to idle` before the first scene;
`glmark2: PASS`, GPU resets 0, GL errors 0. Every scene stored all its kicks.
The date is the host's (UTC).

**A hole in one console.** In `console-mode8-boot1.txt`, 90 bytes of one
`glmark2-series` line of refract's second arm were not read, by a mistake in the
reader's offset. The file says so at the place, and the session's runner was
given the same text. No kick line and no summary line is touched.

## The predictions, written before the counted boots

```
written 2027-01-02T04:14:38Z, before any counted boot (an attempt at 02:16Z was cut off by a restart of the task machine before its first image boot was read)
A slow K0 (a frame's first kick in terrain) has over 250 Mcycles busy (cyc - idle).
Off arms, both images, from a fresh power-up: tilt-shift off slow in every 2nd frame, both off in every 4th.
Image A, on arm (GL_USC_CONTROL 0x20000):
  refetching that the word governs is the cause: no slow K0, or slow K0s with much less rd and cyc.
  the word does not reach the cause: slow K0s as many and as dear as in image B's on arm.
Image B, on arm (0x008B8 0x330, no effect so far): shows what the later place in the boot does alone.
  A and B are compared on arm with on arm; a phase shift moves which frames are slow, not their cost.
The price: fast K0s, terrain's other kicks and refract's kicks, on less off in A against the same in B.
```

Image A's first line of readings came true ("no slow K0"), but the control came
out the same, which the predictions did not foresee: they took slow K0s in
image B's second arm for granted.

## Slow K0 per image, boot, arm and scene

| image | boot | arm | scene | first K0's slot | slow K0 | in frames |
| --- | --- | --- | --- | --- | --- | --- |
| 9 | 1 | off | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 |
| 9 | 1 | off | both off | 2 | 12 of 48 | 2, 6, ... 46 |
| 9 | 1 | off | default | 1 | 0 of 59 | none |
| 9 | 1 | on | tilt-shift off | 3 | 0 of 66 | none |
| 9 | 1 | on | both off | 0 | 0 of 70 | none |
| 9 | 1 | on | default | 1 | 0 of 54 | none |
| 9 | 2 | off | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 |
| 9 | 2 | off | both off | 2 | 12 of 48 | 2, 6, ... 46 |
| 9 | 2 | off | default | 1 | 0 of 59 | none |
| 9 | 2 | on | tilt-shift off | 3 | 0 of 65 | none |
| 9 | 2 | on | both off | 3 | 0 of 69 | none |
| 9 | 2 | on | default | 3 | 0 of 54 | none |
| 8 | 1 | off | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 |
| 8 | 1 | off | both off | 2 | 12 of 47 | 2, 6, ... 46 |
| 8 | 1 | off | default | 0 | 19 of 19 | every frame |
| 8 | 1 | on | tilt-shift off | 2 | 0 of 74 | none |
| 8 | 1 | on | both off | 3 | 0 of 79 | none |
| 8 | 1 | on | default | 1 | 0 of 59 | none |
| 8 | 2 | off | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 |
| 8 | 2 | off | both off | 2 | 12 of 48 | 2, 6, ... 46 |
| 8 | 2 | off | default | 1 | 0 of 59 | none |
| 8 | 2 | on | tilt-shift off | 3 | 0 of 74 | none |
| 8 | 2 | on | both off | 0 | 0 of 79 | none |
| 8 | 2 | on | default | 2 | 0 of 59 | none |

Default follows the known rule in the off arms: slow in every frame after 47
both-off frames (B, boot 1), in none after 48.

Medians of K0 without a scene's first frame (MB are the log's bytes):

| image | boot | arm | scene | K0 | n | busy M | cyc M | rd MB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 9 | 1 | off | tilt-shift off | slow | 16 | 388.5 | 389.2 | 2994 |
| 9 | 1 | off | tilt-shift off | fast | 15 | 98.5 | 101.7 | 251 |
| 9 | 1 | off | both off | slow | 12 | 395.5 | 395.5 | 3009 |
| 9 | 1 | off | both off | fast | 35 | 104.3 | 104.3 | 266 |
| 9 | 1 | off | default | fast | 58 | 98.4 | 98.4 | 238 |
| 9 | 1 | on | tilt-shift off | fast | 65 | 108.5 | 112.2 | 167 |
| 9 | 1 | on | both off | fast | 69 | 117.8 | 117.8 | 189 |
| 9 | 1 | on | default | fast | 53 | 113.1 | 113.1 | 173 |
| 9 | 2 | off | tilt-shift off | slow | 16 | 389.4 | 390.8 | 2980 |
| 9 | 2 | off | tilt-shift off | fast | 15 | 99.5 | 102.9 | 242 |
| 9 | 2 | off | both off | slow | 12 | 395.0 | 395.0 | 3005 |
| 9 | 2 | off | both off | fast | 35 | 103.8 | 103.8 | 263 |
| 9 | 2 | off | default | fast | 58 | 98.5 | 98.5 | 236 |
| 9 | 2 | on | tilt-shift off | fast | 64 | 112.6 | 113.4 | 170 |
| 9 | 2 | on | both off | fast | 68 | 118.3 | 118.3 | 189 |
| 9 | 2 | on | default | fast | 53 | 112.1 | 112.1 | 174 |
| 8 | 1 | off | tilt-shift off | slow | 16 | 388.6 | 388.9 | 2969 |
| 8 | 1 | off | tilt-shift off | fast | 15 | 99.5 | 101.7 | 238 |
| 8 | 1 | off | both off | slow | 12 | 395.5 | 395.5 | 3008 |
| 8 | 1 | off | both off | fast | 34 | 105.4 | 105.4 | 275 |
| 8 | 1 | off | default | slow | 18 | 389.4 | 389.4 | 2988 |
| 8 | 1 | on | tilt-shift off | fast | 73 | 99.1 | 99.6 | 247 |
| 8 | 1 | on | both off | fast | 78 | 103.7 | 103.7 | 257 |
| 8 | 1 | on | default | fast | 58 | 98.8 | 98.8 | 240 |
| 8 | 2 | off | tilt-shift off | slow | 16 | 389.4 | 390.2 | 2979 |
| 8 | 2 | off | tilt-shift off | fast | 15 | 99.5 | 101.6 | 234 |
| 8 | 2 | off | both off | slow | 12 | 394.6 | 394.6 | 3004 |
| 8 | 2 | off | both off | fast | 35 | 103.9 | 103.9 | 265 |
| 8 | 2 | off | default | fast | 58 | 98.6 | 98.6 | 239 |
| 8 | 2 | on | tilt-shift off | fast | 73 | 99.2 | 99.8 | 235 |
| 8 | 2 | on | both off | fast | 78 | 102.7 | 102.7 | 282 |
| 8 | 2 | on | default | fast | 58 | 98.1 | 98.1 | 241 |

A slow K0 costs about four times a fast one and reads about twelve times as
much, in both images' off arms alike.

## Refract

Medians without frame 0, busy in Mcycles, rd in MB:

| image | boot | arm | K0 busy | K0 rd | K1 busy | K1 rd | K2 busy | K2 rd |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 9 | 1 | off | 13.608 | 22.55 | 1.944 | 10.63 | 15.007 | 61.60 |
| 9 | 1 | on | 13.491 | 22.17 | 1.944 | 10.63 | 15.738 | 61.43 |
| 9 | 2 | off | 13.605 | 22.55 | 1.941 | 10.63 | 15.004 | 61.56 |
| 9 | 2 | on | 13.496 | 22.17 | 1.942 | 10.63 | 15.733 | 61.49 |
| 8 | 1 | off | 13.595 | 22.55 | 1.942 | 10.63 | 15.011 | 61.55 |
| 8 | 1 | on | 13.596 | 22.55 | 1.943 | 10.63 | 14.957 | 61.58 |
| 8 | 2 | off | 13.610 | 22.55 | 1.942 | 10.63 | 15.005 | 61.60 |
| 8 | 2 | on | 13.610 | 22.54 | 1.944 | 10.63 | 14.973 | 61.59 |

With the word K2 takes 0.73 Mcycles more than with it off and K0 0.11 to 0.12
less. A frame goes from 38.47 and 38.45 ms to 39.24 ms in both boots. Mode 8
makes K2 0.03 to 0.05 Mcycles cheaper.

## Why the second arm says nothing about the cause

- Both images' second arms are without slow K0s, and the scenes in them start in
  different stream slots from boot to boot. So it is not one lucky start.
- `2027-01-01-mp2-glmark2-fa7426f5-terrain-phase` had no slow K0 in any scene,
  with no word set and another list. Their absence is thus known without a word.
- What would decide: the word from the first frame after the GPU's reset, where
  tilt-shift off and both off were slow in all four boots here. That needs
  a glmark2 option that sets the mode without an off arm before it. The list run
  twice at mode 0 would tell the later place from mode 8's own effect.

## By eye

NanoKVM, at 1920x1080, image A. It returns the frame of the request before, so
two were taken and the second counts.

- Arm off: tilt-shift off (both boots), default and refract (boot 1).
- Arm on: tilt-shift off, default and refract (boot 1).

All whole: the hills and the bunny complete, no speckle, block or missing
triangle; the two arms look alike. Both off was not captured in either arm.
Image B was not judged.
