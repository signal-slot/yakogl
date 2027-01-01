<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: does the frame count before terrain make its default form slow?

Plan #629 item terrain-phase-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600. It tests the phase model
of `2027-01-01-mp2-glmark2-4bacbf3c-terrain-kicks` ("the earlier slice").
"Both off" is terrain with bloom and tilt-shift off; K0 is a frame's first
kick, "slow" when it is over 250 Mcycles busy, as there.

**Result: the model fails.** No K0 was slow in any scene of any boot, in both
off as little as in default. The frame count before default terrain changed
nothing here.

## What ran

- Commit: main `fa7426f5` (`fa7426f51f1462b30a0bf4a7ac080e0c447c2198`), clean
  tree; Zephyr `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Image: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=64`
  and `CONFIG_GLMARK2_ARGS` of 16 pairs, eight with N = 45, then eight with
  N = 48: `-b terrain:bloom=false:tilt-shift=false:nframes=N:duration=30
  -b terrain:nframes=12:duration=30`. `zephyr.bin` sha256
  `37d68c36411b3c585cdd36e751204fb24cad0c16ec1e69ca2330d96597c8e81b`.
- `duration=30` is there because 48 frames took about 10 s in the earlier
  slice, glmark2's default limit: a scene could have ended before frame N.
  Every scene drew exactly its N or 12 frames.
- 64 kicks hold all of both off (1 a frame) and default's first 6 frames (11 a
  frame). Default's other frames are in the frame series only.
- Run, from the board's own microSD: `BOARD_CONSOLE_LOG=<file>
  tools/mp2s_session.sh --count 3 --image-line 'mp2: board: run over: PSCI
  SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin`:

```
boot 1: boots left 2, image yes, end yes, linux no
boot 2: boots left 1, image yes, end yes, linux no
boot 3: boots left 0, image yes, end yes, linux no
boot 4: boots left -, image no, end no, linux yes
verdict: ok (4 cycle(s))
VERDICT: PASS 3 image boot(s) then Linux, 4 boot(s) in the record
mp2s-session: PASS
```

Each boot: `glmark2: PASS`, 32 scenes, GPU resets 0, GL errors 0. Both off was
looked at on three NanoKVM frames of boot 1: whole hills, no speckle. The
default form was not captured. The date is the host's (UTC).

## The prediction, written before the run

```
written 2027-01-01T18:25:39Z
MAIN prediction (boot starts at phase 2, set-up of both-off 0):
pair N  both-off first slow f  default
   1 45          2              fast
   2 45          2              fast
   3 45          2              fast
   4 45          2              fast
   5 45          2              fast
   6 45          2              fast
   7 45          2              fast
   8 45          2              fast
   9 48          2              fast
  10 48          3              slow
  11 48          0              fast
  12 48          1              fast
  13 48          2              fast
  14 48          3              slow
  15 48          0              fast
  16 48          1              fast

LOCAL rule, whatever the start and the set-up of both-off: with f1 = first
slow frame of the both-off scene before it (modulo 4), default is slow in
every frame when f1 = (N+3)%4, that is 0 for N=45 and 3 for N=48; else in none.

All starts p0 and both-off set-ups sb (S slow, . fast; pairs 1-8 | 9-16):
  sb=0 p0=0: SSSSSSSS | ...S...S
  sb=0 p0=1: ........ | S...S...
  sb=0 p0=2: ........ | .S...S..
  sb=0 p0=3: ........ | ..S...S.
  sb=1 p0=0: S...S... | ........
  sb=1 p0=1: ...S...S | SSSSSSSS
  sb=1 p0=2: ..S...S. | ........
  sb=1 p0=3: .S...S.. | ........
  sb=2 p0=0: S.S.S.S. | .S...S..
  sb=2 p0=1: ........ | S...S...
  sb=2 p0=2: .S.S.S.S | ...S...S
  sb=2 p0=3: ........ | ..S...S.
  sb=3 p0=0: S...S... | ........
  sb=3 p0=1: .S...S.. | S.S.S.S.
  sb=3 p0=2: ..S...S. | ........
  sb=3 p0=3: ...S...S | .S.S.S.S
```

## Prediction and measurement, every default scene

N is the frame count of the both off scene before; "f1" its first slow frame;
"by the scene before" the local rule, which needs an f1; "ms" a frame.

| boot | pair | N | f1 | by the scene before | predicted | measured | K0 busy M | ms |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 1 | 45 | none | - | fast | fast | 98-119 | 171 |
| 1 | 2 | 45 | none | - | fast | fast | 98-104 | 170 |
| 1 | 3 | 45 | none | - | fast | fast | 98-102 | 171 |
| 1 | 4 | 45 | none | - | fast | fast | 97-121 | 171 |
| 1 | 5 | 45 | none | - | fast | fast | 98-112 | 171 |
| 1 | 6 | 45 | none | - | fast | fast | 98-113 | 171 |
| 1 | 7 | 45 | none | - | fast | fast | 97-99 | 168 |
| 1 | 8 | 45 | none | - | fast | fast | 98-111 | 169 |
| 1 | 9 | 48 | none | - | fast | fast | 98-100 | 168 |
| 1 | 10 | 48 | none | - | slow | fast | 98-121 | 170 |
| 1 | 11 | 48 | none | - | fast | fast | 99-107 | 174 |
| 1 | 12 | 48 | none | - | fast | fast | 98-101 | 168 |
| 1 | 13 | 48 | none | - | fast | fast | 98-103 | 170 |
| 1 | 14 | 48 | none | - | slow | fast | 98-101 | 169 |
| 1 | 15 | 48 | none | - | fast | fast | 98-105 | 169 |
| 1 | 16 | 48 | none | - | fast | fast | 98-126 | 172 |
| 2 | 1 | 45 | none | - | fast | fast | 98-109 | 171 |
| 2 | 2 | 45 | none | - | fast | fast | 98-114 | 171 |
| 2 | 3 | 45 | none | - | fast | fast | 98-99 | 169 |
| 2 | 4 | 45 | none | - | fast | fast | 98-104 | 169 |
| 2 | 5 | 45 | none | - | fast | fast | 98-99 | 172 |
| 2 | 6 | 45 | none | - | fast | fast | 98-99 | 167 |
| 2 | 7 | 45 | none | - | fast | fast | 98-106 | 170 |
| 2 | 8 | 45 | none | - | fast | fast | 98-99 | 171 |
| 2 | 9 | 48 | none | - | fast | fast | 98-109 | 170 |
| 2 | 10 | 48 | none | - | slow | fast | 98-120 | 173 |
| 2 | 11 | 48 | none | - | fast | fast | 98-103 | 168 |
| 2 | 12 | 48 | none | - | fast | fast | 98-109 | 170 |
| 2 | 13 | 48 | none | - | fast | fast | 98-102 | 169 |
| 2 | 14 | 48 | none | - | slow | fast | 98-109 | 170 |
| 2 | 15 | 48 | none | - | fast | fast | 98-104 | 170 |
| 2 | 16 | 48 | none | - | fast | fast | 98-99 | 169 |
| 3 | 1 | 45 | none | - | fast | fast | 98-117 | 171 |
| 3 | 2 | 45 | none | - | fast | fast | 97-99 | 169 |
| 3 | 3 | 45 | none | - | fast | fast | 98-99 | 168 |
| 3 | 4 | 45 | none | - | fast | fast | 98-107 | 169 |
| 3 | 5 | 45 | none | - | fast | fast | 99-117 | 171 |
| 3 | 6 | 45 | none | - | fast | fast | 97-100 | 168 |
| 3 | 7 | 45 | none | - | fast | fast | 98-116 | 171 |
| 3 | 8 | 45 | none | - | fast | fast | 98-110 | 169 |
| 3 | 9 | 48 | none | - | fast | fast | 98-100 | 167 |
| 3 | 10 | 48 | none | - | slow | fast | 98-106 | 170 |
| 3 | 11 | 48 | none | - | fast | fast | 98-111 | 172 |
| 3 | 12 | 48 | none | - | fast | fast | 98-105 | 169 |
| 3 | 13 | 48 | none | - | fast | fast | 98-101 | 169 |
| 3 | 14 | 48 | none | - | slow | fast | 98-103 | 168 |
| 3 | 15 | 48 | none | - | fast | fast | 98-100 | 170 |
| 3 | 16 | 48 | none | - | fast | fast | 98-101 | 168 |

The main prediction asks for pairs 10 and 14 slow in every boot. They were
fast. The local rule could not be applied: no both off scene had a slow frame.

## All K0s

| boot | scene | K0s | busy M min / median / max | slow |
| --- | --- | --- | --- | --- |
| 1 | both off | 744 | 101 / 104 / 137 | 0 |
| 2 | both off | 744 | 102 / 104 / 141 | 0 |
| 3 | both off | 744 | 101 / 104 / 135 | 0 |
| 1 | default | 96 | 97 / 99 / 126 | 0 |
| 2 | default | 96 | 98 / 99 / 120 | 0 |
| 3 | default | 96 | 97 / 99 / 117 | 0 |

The longest frame interval of any default scene is 200 ms, its frames without
a stored kick included; the earlier slice's slow default ran at 533 ms.

## What it says about the model

- **Refuted: a phase that the work alone sets and moves.** The model moves the
  phase by one quarter a frame in both off, so every run of four frames has a
  slow one, whatever the start and whatever a scene's set-up adds. 48 scenes
  of 45 or 48 frames had none. The earlier slice had one in every four, in
  every boot. No table of starts and set-up steps above fits all-fast halves
  for both N either.
- **No step can be given for N**: 45 and 48 frames look the same.
- **The repeat**: the all-fast pattern is the same in all three boots.
- **Open: what has to hold for slow frames to come at all.** The regular
  spacing of the earlier slice stands as a record; here its condition was
  missing. This run differs from that one in three ways it cannot separate:
  - the scene list: there tilt-shift off ran first. The logged addresses
    differ with it. K0's target is `0xb2a2b000` in default (there
    `0xb2672000`), the window buffers of both off are `0xb0060000`,
    `0xb22a3c80`, `0xb2478880` (there `0xb0060000`, `0xb28e6a00`,
    `0xb2abb600`), and default's fragment program is at `0xb22a04c0` (there
    `0xb234b6c0`). Both off's two programs and the slots' stream and arena
    buffers are where they were. Vertex-buffer and texture addresses are not
    in the log;
  - the code: 4bacbf3c to fa7426f5, with 4d7805c5e (every depth image is its
    GL object's own resource) among the changes to the Vivante back end;
  - the options: `nframes`, `duration` and the smaller kick store.

The run that separates the first two is the earlier slice's scene list, with
`nframes`, on an image of the current commit: slow frames there would leave the
scene list, none would leave the code.
