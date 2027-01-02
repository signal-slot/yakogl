<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: GL_USC_CONTROL from the start of the boot, and the same list twice

Plan #629 item terrain-start-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600. It separates the two
readings `2027-01-02-mp2-glmark2-6c04d9ea-terrain-usc` left open, with that
slice's scene list. K0 is a frame's first kick; "slow" is over 250 Mcycles busy
(cyc - idle); "both off" is terrain without bloom and tilt-shift. Image C is
`startC` in the files here, image D is `startD`.

**Result: the word does not remove the slow K0s, and the later place in the
boot is enough for them to be absent.**

- **The word does not reach the cause.** With GL_USC_CONTROL (0x3884 = 0x20000)
  set before the first frame, tilt-shift off is slow in every 2nd frame and both
  off in every 4th, in both boots, as in image D without the word.
- **The later place is enough.** Image D changes no state word. Its second pass
  through the list has no slow K0 in any scene, in either boot. So the second
  arms of the earlier slice were clean because of where they stood.
- **The word costs.** Against D's first pass a fast K0 takes 9 to 16 % more busy
  cycles, though it reads 24 to 30 % less; a slow one takes 2 to 4 % more.
  Refract's third kick takes 5 % more and its frame 0.8 to 0.9 ms more.

What in the later place removes the slow frames is not known.

## What ran

- Commit: main `a6430a51` (full sha in `slice.txt`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the build's modules, glmark2
  `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=1024`,
  the mode, and `CONFIG_GLMARK2_ARGS` with the list
  `-b terrain:tilt-shift=false -b terrain:bloom=false:tilt-shift=false -b
  terrain -b refract`:

| image | option | list | `zephyr.bin` sha256 |
| --- | --- | --- | --- |
| C | `-DCONFIG_GLMARK2_GC_LANE_Z_MODE_START=9` | once | `7de207c44f3a305ad205ee1c1f85e63de701cd03cf1c2122e156cac01db8ac15` |
| D | `-DCONFIG_GLMARK2_GC_LANE_Z_MODE_START=0` | twice | `97eab7225477ab863af7a28a43ccbf05cdc0106d7f6510218ef7221b8ba323d0` |

- D was built in C's build directory with only the mode and the list changed.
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

Each counted boot: `Reset reason: System reset (SYSRST)`, `glmark2: PASS`, GPU
resets 0, GL errors 0, every kick stored and printed. Both boots of C, and
neither of D, say `gc_debug_set_lane_z_literals(9) from the start of the run`.
The consoles here have their escape sequences removed and stop before the boot
of Linux. The date is the host's (UTC).

## The predictions, written before the first boot

```
written 2027-01-02T10:29:43Z, before any boot of this session
A slow K0 (a frame's first kick in terrain) has over 250 Mcycles busy (cyc - idle).
Judged by tilt-shift off and both off (terrain without bloom and tilt-shift), never by default.
Image D (mode 0), first pass: slow K0s in both scenes, in both boots (every 2nd and every 4th frame, as in every first pass of the slice 6c04d9ea-terrain-usc). It is the baseline of image C.
Image C (GL_USC_CONTROL 0x20000 from the start of the boot), against D's first pass:
  no slow K0 in the two scenes in either boot: the word removes them.
  slow K0s: the word does not reach the cause.
Image D, second pass (no state word changed in the boot):
  no slow K0 in the two scenes: the later place in the boot is enough.
  slow K0s: changing a state word in the middle of a boot matters.
If D's first pass has no slow K0 in some boot, that boot's comparison says nothing about the word.
The price of the word: fast K0s and refract's kicks in C against D's first pass; the earlier slice's second arms gave K0 9 to 15 % more busy and refract's K2 5 % more.
```

D's first pass had slow K0s in both judged scenes in both boots, so it is a
valid baseline. For C the second reading came true, for D's second pass the
first.

## Slow K0 per image, boot, pass and scene

| image | boot | pass | scene | first K0's slot | slow K0 | in frames | frame ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| C | 1 | 1 | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 | 322.442 |
| C | 1 | 1 | both off | 2 | 11 of 45 | 2, 6, ... 42 | 223.060 |
| C | 1 | 1 | default | 2 | 0 of 57 | none | 178.390 |
| C | 2 | 1 | tilt-shift off | 3 | 15 of 31 | 1, 3, ... 29 | 325.319 |
| C | 2 | 1 | both off | 1 | 12 of 45 | 0, 4, ... 44 | 223.988 |
| C | 2 | 1 | default | 1 | 19 of 19 | every frame | 541.375 |
| D | 1 | 1 | tilt-shift off | 3 | 16 of 33 | 1, 3, ... 31 | 307.270 |
| D | 1 | 1 | both off | 3 | 13 of 49 | 0, 4, ... 48 | 205.392 |
| D | 1 | 1 | default | 3 | 20 of 20 | every frame | 523.836 |
| D | 1 | 2 | tilt-shift off | 2 | 0 of 75 | none | 134.004 |
| D | 1 | 2 | both off | 0 | 0 of 85 | none | 118.564 |
| D | 1 | 2 | default | 0 | 0 of 62 | none | 162.862 |
| D | 2 | 1 | tilt-shift off | 3 | 16 of 32 | 1, 3, ... 31 | 313.234 |
| D | 2 | 1 | both off | 2 | 12 of 49 | 2, 6, ... 46 | 206.064 |
| D | 2 | 1 | default | 2 | 0 of 62 | none | 162.041 |
| D | 2 | 2 | tilt-shift off | 2 | 0 of 75 | none | 134.149 |
| D | 2 | 2 | both off | 0 | 0 of 84 | none | 120.126 |
| D | 2 | 2 | default | 3 | 0 of 62 | none | 162.167 |

Default is not used to judge: it is slow throughout or not at all, in C and in
D's first pass alike.

Medians of K0 without a scene's first frame (MB are the log's bytes):

| image | boot | pass | scene | K0 | n | busy M | cyc M | rd MB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| C | 1 | 1 | tilt-shift off | slow | 16 | 391.3 | 395.4 | 2892 |
| C | 1 | 1 | tilt-shift off | fast | 15 | 102.1 | 103.0 | 155 |
| C | 1 | 1 | both off | slow | 11 | 402.7 | 402.7 | 2921 |
| C | 1 | 1 | both off | fast | 33 | 111.3 | 111.3 | 169 |
| C | 1 | 1 | default | fast | 56 | 106.2 | 106.2 | 152 |
| C | 2 | 1 | tilt-shift off | slow | 15 | 397.3 | 401.7 | 2899 |
| C | 2 | 1 | tilt-shift off | fast | 15 | 106.7 | 113.2 | 149 |
| C | 2 | 1 | both off | slow | 11 | 402.5 | 402.5 | 2920 |
| C | 2 | 1 | both off | fast | 33 | 112.7 | 112.7 | 175 |
| C | 2 | 1 | default | slow | 18 | 396.8 | 396.8 | 2890 |
| D | 1 | 1 | tilt-shift off | slow | 16 | 382.7 | 385.5 | 2946 |
| D | 1 | 1 | tilt-shift off | fast | 16 | 93.9 | 97.7 | 220 |
| D | 1 | 1 | both off | slow | 12 | 386.9 | 386.9 | 2981 |
| D | 1 | 1 | both off | fast | 36 | 96.5 | 96.5 | 237 |
| D | 1 | 1 | default | slow | 19 | 383.6 | 383.6 | 2961 |
| D | 1 | 2 | tilt-shift off | fast | 74 | 93.0 | 98.6 | 214 |
| D | 1 | 2 | both off | fast | 84 | 96.4 | 96.4 | 235 |
| D | 1 | 2 | default | fast | 61 | 92.8 | 92.8 | 210 |
| D | 2 | 1 | tilt-shift off | slow | 16 | 382.9 | 387.9 | 2951 |
| D | 2 | 1 | tilt-shift off | fast | 15 | 92.4 | 97.8 | 210 |
| D | 2 | 1 | both off | slow | 12 | 387.5 | 387.5 | 2971 |
| D | 2 | 1 | both off | fast | 36 | 96.9 | 96.9 | 231 |
| D | 2 | 1 | default | fast | 61 | 92.8 | 92.8 | 207 |
| D | 2 | 2 | tilt-shift off | fast | 74 | 92.7 | 98.6 | 209 |
| D | 2 | 2 | both off | fast | 83 | 97.0 | 97.0 | 229 |
| D | 2 | 2 | default | fast | 61 | 92.6 | 92.6 | 211 |

A fast K0 costs the same in D's two passes; only the slow ones are gone.

## Refract, the price of the word

Medians without frame 0, busy in Mcycles, rd in MB:

| image | boot | pass | K0 busy | K0 rd | K1 busy | K1 rd | K2 busy | K2 rd | frame ms |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| C | 1 | 1 | 10.750 | 20.67 | 1.943 | 10.63 | 15.751 | 61.88 | 35.702 |
| C | 2 | 1 | 10.749 | 20.66 | 1.945 | 10.63 | 15.743 | 61.89 | 35.705 |
| D | 1 | 1 | 10.858 | 21.05 | 1.942 | 10.63 | 15.003 | 61.52 | 34.848 |
| D | 1 | 2 | 10.846 | 21.04 | 1.943 | 10.63 | 14.954 | 61.49 | 34.851 |
| D | 2 | 1 | 10.849 | 21.06 | 1.942 | 10.63 | 15.003 | 61.51 | 34.897 |
| D | 2 | 2 | 10.851 | 21.07 | 1.949 | 10.63 | 14.978 | 61.50 | 34.832 |

## What the log says about D's two passes

- Every set of render target, command buffer, arena and shader program addresses
  that a slow K0 of the two judged scenes has in pass 1 (frame 0 left out) also
  occurs in pass 2, where no K0 is slow. Those places alone do not decide. Vertex
  buffer and texture addresses are not logged.
- The pool's live bytes before a scene's setup are 12263680 before the boot's
  first scene, 16103680 before pass 2's first and 16119616 before every other.
  Both off has the same figure in both passes, and is slow only in the first.

## By eye

NanoKVM, at 1920x1080. It returns the frame of the request before, so two were
taken and the second counts.

- C: tilt-shift off, default and refract (boot 1), default (boot 2).
- D: both off, default and refract (boot 1, pass 1), default (boot 1, pass 2),
  refract (boot 2, pass 1), tilt-shift off (boot 2, pass 2).

All whole: the hills and the bunny complete, no speckle, block or missing
triangle; the two images look alike. Both off was not captured in image C.
