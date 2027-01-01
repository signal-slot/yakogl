<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: terrain's slow frames with the scene list that showed them, the control at 4bacbf3c

Plan #629 item terrain-list-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600. This is image B,
the control at the earlier commit. Image A, current main, is
`2027-01-01-mp2-glmark2-ad981bff-terrain-list`. "The recorded slice" is
`2027-01-01-mp2-glmark2-4bacbf3c-terrain-kicks`, "the phase slice"
`2027-01-01-mp2-glmark2-fa7426f5-terrain-phase`. K0 is a frame's first kick;
"slow" is over 250 Mcycles busy (cyc - idle); "both off" is terrain without
bloom and tilt-shift.

**Result: the slow frames repeat at their own commit**, in the same frames and
slots as in the recorded slice, and image A has them on current main too. So
the code between the two commits is not what removed them in the phase slice:
the scene list with its memory layout, or the options, is.

## What ran

- Commit: `4bacbf3c` (`4bacbf3cc664bca9429d5e750a919bfc089e9150`, on
  origin/main), a clean worktree of its own; the session's tools are those of
  ad981bff; Zephyr `af17c0c8`, SDK 1.0.1, no hal_stm32 among
  the build's modules, glmark2 `22c527cb`.
- Image: the options and the scene list of the recorded slice, unchanged: the
  command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=1024
  '-DCONFIG_GLMARK2_ARGS="-b terrain:tilt-shift=false -b
  terrain:bloom=false:tilt-shift=false -b terrain"'`. `zephyr.bin` sha256
  `fb47d3ba5f6a9b88d817c53a3995dfa001336eec672093dde7c4782342e92d63`: the
  same as the recorded slice's, so this is the same image again.
- Run, one session from the board's own microSD: `BOARD_CONSOLE_LOG=<file>
  tools/mp2s_session.sh --count 3 --image-line 'mp2: board: run over: PSCI
  SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin` (`BOARD_HOST` from the
  lease, `MP2_SUDO` empty):

```
boot 1: boots left 2, image yes, end yes, linux no
boot 2: boots left 1, image yes, end yes, linux no
boot 3: boots left 0, image yes, end yes, linux no
boot 4: boots left -, image no, end no, linux yes
verdict: ok (4 cycle(s))
VERDICT: PASS 3 image boot(s) then Linux, 4 boot(s) in the record
mp2s-session: PASS
```

Each boot: `glmark2: PASS`, GPU resets 0, GL errors 0. Every scene stored all
its kicks and no kick shared a reading. The date is the host's (UTC).
Pictures on NanoKVM frames: both off and default (boot 1) and tilt-shift off
(boot 2): whole hills, no speckle. That KVM gave, at each request, the
frame that followed the request before it, so the pictures are assigned by the
earlier request's time.

## The reading, written before the run

```
written 2027-01-01T19:18:31Z, before either image ran
A slow K0 has over 250 Mcycles busy (cyc - idle). Judged by busy cycles and bytes read, not by frame time.
- A and B both slow: the code is not what removed the slow frames; the scene
  list with its layout, or the options, is.
- A has none, B is slow: a code change or the addresses it moved removed them.
- B has none: the slow frames do not repeat even at their own commit.
```

The first one applies.

## Slow K0 per scene and boot

| boot | scene | frames | first K0's slot | slow K0 | in frames |
| --- | --- | --- | --- | --- | --- |
| 1 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) |
| 1 | both off | 48 | 2 | 12 | 2, 6, ... 46 (every 4th) |
| 1 | default | 59 | 1 | 0 | none |
| 2 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) |
| 2 | both off | 48 | 2 | 12 | 2, 6, ... 46 (every 4th) |
| 2 | default | 59 | 1 | 0 | none |
| 3 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) |
| 3 | both off | 49 | 2 | 12 | 2, 6, ... 46 (every 4th) |
| 3 | default | 59 | 2 | 0 | none |

Medians of K0 without a scene's first frame (MB are the log's bytes, in the
recorded slice's unit: both images print the same, undoubled one):

| boot | scene | K0 | n | busy M | rd MB | wr MB | ra k |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | tilt-shift off | slow | 16 | 389.1 | 1496 | 6.41 | 207.8 |
| 1 | tilt-shift off | fast | 15 | 99.0 | 124 | 6.44 | 207.8 |
| 1 | both off | slow | 12 | 396.2 | 1507 | 10.89 | 207.4 |
| 1 | both off | fast | 35 | 104.7 | 134 | 10.94 | 207.6 |
| 1 | default | fast | 58 | 98.5 | 117 | 6.42 | 207.9 |
| 2 | tilt-shift off | slow | 16 | 388.3 | 1488 | 6.42 | 207.7 |
| 2 | tilt-shift off | fast | 15 | 100.1 | 122 | 6.43 | 207.7 |
| 2 | both off | slow | 12 | 395.6 | 1507 | 10.89 | 207.4 |
| 2 | both off | fast | 35 | 104.3 | 133 | 10.94 | 207.6 |
| 2 | default | fast | 58 | 99.0 | 118 | 6.42 | 207.9 |
| 3 | tilt-shift off | slow | 16 | 389.0 | 1487 | 6.42 | 207.7 |
| 3 | tilt-shift off | fast | 15 | 99.0 | 117 | 6.43 | 207.8 |
| 3 | both off | slow | 12 | 395.9 | 1522 | 10.88 | 207.6 |
| 3 | both off | fast | 36 | 103.2 | 143 | 10.89 | 207.6 |
| 3 | default | fast | 58 | 98.5 | 118 | 6.42 | 207.8 |

No other kick is slow: the longest is 16.6 Mcycles.

## Addresses: image A, image B and the recorded slice

Compared kick by kick over the eleven boots (three each of A and B, five
recorded): slot, stream and arena address and size, ring word, target, vertex
and fragment program address and length, draws, clears and vertices.

- **No difference between the commits.** Boots whose both off scene ran the
  same number of frames have the same kick log in every one of these fields,
  whichever image they ran. K0 has the streams `0xb040a000`, `0xb058a000`,
  `0xb070a000`, `0xb088a000` and the arenas `0xb048a000`, `0xb060a000`,
  `0xb078a000`, `0xb090a000` (slots 0 to 3); its target is `0xb2672000` in
  tilt-shift off and default, and the window buffers `0xb0060000`,
  `0xb28e6a00`, `0xb2abb600` in both off; its programs are
  `0xb0a0a7c0`/`0xb234b6c0` (tilt-shift off), `0xb0a0a5c0`/`0xb22a04c0` (both
  off) and `0xb0a0a840`/`0xb234b6c0` (default). The `glmark2-mem` lines are the
  same too.
- **Default follows the frame count of both off before it, in this list.**

| frames of both off | boots | slow K0 in default |
| --- | --- | --- |
| 47 | A 1, A 3, recorded 4 | every frame |
| 48 | A 2, B 1, B 2, recorded 1, 3, 5 | none |
| 49 | B 3, recorded 2 | none |

  So A's two slow default scenes and B's none are no difference between the
  commits: no boot of B ran 47 frames there. The phase slice
  had 45 and 48 frames before default and no slow K0, so the count alone does
  not decide.
- **K0's logged addresses do not decide it either.** Both off in the window
  buffer `0xb0060000`, slot 0, has the same stream, arena, target and programs
  here and in the phase slice. It was slow in all 24 such K0s of images A and
  B and in none of the 168 there.

What differs from the phase slice and stays open: the other targets, two of
the three window buffers, the pool's high-water mark (46334464 bytes here,
39769216 there), the scene that runs first, and the options `nframes`,
`duration` and the size of the kick store. Vertex-buffer and texture addresses
are not in the log. The phase slice ran a third commit, fa7426f5, which this
run did not build; it lies between the two commits of this run.
