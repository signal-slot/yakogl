<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: terrain's slow frames with another slot count and with every cache invalidated at a kick's start

Plan #629 item terrain-knob-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600. It follows
`2027-01-01-mp2-glmark2-ad981bff-terrain-list` ("the list slice"), whose scene
list and options it repeats. K0 is a frame's first kick; "slow" is over 250
Mcycles busy (cyc - idle); "both off" is terrain without bloom and tilt-shift.

**Result: no option changes which frames are slow, or by how much.**

- **Slot count: refuted as the cause.** With 3 slots instead of 4 the same
  frames are slow, in both boots.
- **Stale contents of a cache the mask names: refuted as the cause.** With all
  invalidations but the MMU's (0x7ff) and with all twelve (0xfff) at the start
  of every kick, the same frames are slow, in both boots each. So no image per
  cache was run.
- The slow frames are there with all options off, at this commit.

## What ran

- Commit: origin/main `68afa407` (`68afa407405f`, full sha in `slice.txt`),
  clean tree; Zephyr `af17c0c8`, SDK 1.0.1, no hal_stm32 among the build's
  modules, glmark2 `22c527cb`.
- Images, all from that commit: the command of
  `docs/notes/stm32mp257f-dk-glmark2.md` section 2 (`-DYAKOGL_WERROR=ON`) plus
  the list slice's options, unchanged: `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=1024
  '-DCONFIG_GLMARK2_ARGS="-b terrain:tilt-shift=false -b
  terrain:bloom=false:tilt-shift=false -b terrain"'`, and one option each:

| image | option | `zephyr.bin` sha256 |
| --- | --- | --- |
| base | none | `349c244b0f2b8ed209d8ef5734494c60521310030656cfffa0cbccf13b11f32e` |
| slots3 | `-DCONFIG_GLMARK2_GC_STREAM_SLOTS=3` | `313faa25b776c43f2c22d83918424ee76d3b7c8322b818cc4bc7c1c8c503d8f4` |
| inv7ff | `-DCONFIG_GLMARK2_GC_KICK_INVALIDATE=0x7ff` | `3c3541f4b5e625a66f5a8feba4ac2cfff467772487f6c2d920c7356ceb1b8d72` |
| invfff | `-DCONFIG_GLMARK2_GC_KICK_INVALIDATE=0xfff` | `7fb19fa4715ff76e7cb497bab80101a21a07d88c9e70bb56a18a9a736bd31b77` |

- invfff was built in inv7ff's build directory with only the mask changed; the
  two `zephyr.bin` differ in 2 bytes.
- Run, one session an image from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2 --image-name glmark2
  --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <image>/zephyr.bin` (`BOARD_HOST` from the lease, `MP2_SUDO` empty). Each of
  the four sessions printed:

```
boot 1: boots left 1, image yes, end yes, linux no
boot 2: boots left 0, image yes, end yes, linux no
boot 3: boots left -, image no, end no, linux yes
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

Each boot: `glmark2: PASS`, GPU resets 0, GL errors 0. Every scene stored all
its kicks and no kick shared a reading. The date is the host's (UTC).
Pictures, one NanoKVM frame of boot 1's first scene (tilt-shift off) for each
image: whole hills, no speckle. That KVM gives, at each request, the frame that
followed the request before it, so two were taken and the second one counts.

## The predictions, written before the runs

```
written 2027-01-01T22:43:29Z, before any image of this session ran
A slow K0 has over 250 Mcycles busy (cyc - idle). Judged by busy cycles and bytes read.
"Frames" are counted from 0 in a scene. All images: the same commit and scene list.
base (4 slots, mask 0): as on ad981bff. tilt-shift off slow in frames 1,3,...,31;
  both off in 2,6,...; default in every frame after 47 both-off frames, in none after 48 or 49.
slots3: slot = (id-1) mod 3, every buffer at its base address.
  A state kept per slot: tilt-shift off has 9 kicks a frame, so K0 stays in one slot:
  slow in every frame or in none. Both off (1 kick a frame): slow every 3rd frame.
  A state that follows the work: the frames of base, every 2nd and every 4th. EXPECTED.
inv7ff (mask 0x7ff, every cache but the MMU's translations):
  A cache of the mask holds the state: no slow K0, or the same busy in every frame.
  None of them holds it: the frames of base stay slow. EXPECTED.
inv800 (mask 0x800, the MMU's translations; the rest of "all"): same two readings. EXPECTED: stays.
Single caches or halves of 0x7ff run only if inv7ff removes the slow frames.
amended 2027-01-01T23:13:26Z, after inv7ff's first boot (its slow frames stayed), before the next image ran
invfff (mask 0xfff, all 12 bits) runs in the place of inv800: the same two readings, and it also
  covers the MMU bit together with the others. EXPECTED: the frames of base stay slow.
  A hang or a fault would be the MMU bit's, since 0x7ff ran clean.
```

What was marked EXPECTED happened in all four images. Not run: 5 slots (it also
moves later buffers, and 3 slots already decides), the mask 0x800 alone
(invfff holds that bit), and the single caches or halves of the mask (nothing
went away that they could name).

## Slow K0 per scene and boot

| image | boot | scene | frames | first K0's slot | slow K0 | in frames | slots of the slow K0 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| base | 1 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) | 0, 2 |
| base | 1 | both off | 48 | 2 | 12 | 2, 6, ... 46 (every 4th) | 0 |
| base | 1 | default | 59 | 1 | 0 | none | - |
| base | 2 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) | 0, 2 |
| base | 2 | both off | 48 | 2 | 12 | 2, 6, ... 46 (every 4th) | 0 |
| base | 2 | default | 59 | 1 | 0 | none | - |
| slots3 | 1 | tilt-shift off | 32 | 2 | 16 | 1, 3, ... 31 (every 2nd) | 2 |
| slots3 | 1 | both off | 48 | 0 | 12 | 2, 6, ... 46 (every 4th) | 0, 1, 2 |
| slots3 | 1 | default | 59 | 2 | 0 | none | - |
| slots3 | 2 | tilt-shift off | 32 | 2 | 16 | 1, 3, ... 31 (every 2nd) | 2 |
| slots3 | 2 | both off | 48 | 0 | 12 | 2, 6, ... 46 (every 4th) | 0, 1, 2 |
| slots3 | 2 | default | 59 | 2 | 0 | none | - |
| inv7ff | 1 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) | 0, 2 |
| inv7ff | 1 | both off | 48 | 2 | 12 | 2, 6, ... 46 (every 4th) | 0 |
| inv7ff | 1 | default | 59 | 1 | 0 | none | - |
| inv7ff | 2 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) | 0, 2 |
| inv7ff | 2 | both off | 48 | 2 | 12 | 2, 6, ... 46 (every 4th) | 0 |
| inv7ff | 2 | default | 59 | 1 | 0 | none | - |
| invfff | 1 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) | 0, 2 |
| invfff | 1 | both off | 47 | 2 | 12 | 2, 6, ... 46 (every 4th) | 0 |
| invfff | 1 | default | 19 | 0 | 19 | every frame | 0, 1, 2, 3 |
| invfff | 2 | tilt-shift off | 32 | 3 | 16 | 1, 3, ... 31 (every 2nd) | 0, 2 |
| invfff | 2 | both off | 48 | 2 | 12 | 2, 6, ... 46 (every 4th) | 0 |
| invfff | 2 | default | 59 | 1 | 0 | none | - |

Default keeps the list slice's rule: slow in every frame when both off before
it drew 47 frames, in none when it drew 48. The one boot with 47 is invfff's
boot 1: all 19 default frames are slow in all four slots, with every cache of
the mask invalidated before each kick. The other images had 48 in both boots,
so for them the verdict rests on the other two scenes.

Medians of K0 without a scene's first frame (MB are the log's bytes at 16 B a
count; the list slice's image used 8, so its figures are half of these):

| image | boot | scene | K0 | n | busy M | rd MB | wr MB | ra k |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| base | 1 | tilt-shift off | slow | 16 | 389.1 | 2973 | 12.81 | 207.9 |
| base | 1 | tilt-shift off | fast | 15 | 99.2 | 239 | 12.85 | 207.8 |
| base | 1 | both off | slow | 12 | 396.0 | 3016 | 21.76 | 207.4 |
| base | 1 | both off | fast | 35 | 104.4 | 264 | 21.90 | 207.6 |
| base | 1 | default | fast | 58 | 98.4 | 242 | 12.84 | 207.8 |
| base | 2 | tilt-shift off | slow | 16 | 388.5 | 2972 | 12.84 | 207.9 |
| base | 2 | tilt-shift off | fast | 15 | 99.0 | 237 | 12.83 | 207.7 |
| base | 2 | both off | slow | 12 | 395.6 | 3010 | 21.78 | 207.5 |
| base | 2 | both off | fast | 35 | 104.4 | 268 | 21.90 | 207.6 |
| base | 2 | default | fast | 58 | 98.8 | 237 | 12.84 | 207.8 |
| slots3 | 1 | tilt-shift off | slow | 16 | 388.2 | 2968 | 12.84 | 207.8 |
| slots3 | 1 | tilt-shift off | fast | 15 | 98.8 | 234 | 12.82 | 207.8 |
| slots3 | 1 | both off | slow | 12 | 395.2 | 3008 | 21.78 | 207.5 |
| slots3 | 1 | both off | fast | 35 | 104.4 | 265 | 21.90 | 207.5 |
| slots3 | 1 | default | fast | 58 | 98.3 | 245 | 12.84 | 207.8 |
| slots3 | 2 | tilt-shift off | slow | 16 | 389.3 | 2979 | 12.85 | 207.8 |
| slots3 | 2 | tilt-shift off | fast | 15 | 99.1 | 236 | 12.84 | 207.8 |
| slots3 | 2 | both off | slow | 12 | 393.8 | 3026 | 21.78 | 207.6 |
| slots3 | 2 | both off | fast | 35 | 103.2 | 286 | 21.90 | 207.6 |
| slots3 | 2 | default | fast | 58 | 98.7 | 237 | 12.83 | 207.8 |
| inv7ff | 1 | tilt-shift off | slow | 16 | 389.7 | 2990 | 12.83 | 207.9 |
| inv7ff | 1 | tilt-shift off | fast | 15 | 98.5 | 246 | 12.84 | 207.6 |
| inv7ff | 1 | both off | slow | 12 | 396.6 | 3022 | 21.77 | 207.4 |
| inv7ff | 1 | both off | fast | 35 | 104.0 | 263 | 21.88 | 207.5 |
| inv7ff | 1 | default | fast | 58 | 98.8 | 239 | 12.84 | 207.7 |
| inv7ff | 2 | tilt-shift off | slow | 16 | 388.8 | 2978 | 12.82 | 207.8 |
| inv7ff | 2 | tilt-shift off | fast | 15 | 100.1 | 243 | 12.84 | 207.6 |
| inv7ff | 2 | both off | slow | 12 | 395.6 | 3009 | 21.75 | 207.5 |
| inv7ff | 2 | both off | fast | 35 | 103.9 | 263 | 21.90 | 207.6 |
| inv7ff | 2 | default | fast | 58 | 98.5 | 245 | 12.84 | 207.7 |
| invfff | 1 | tilt-shift off | slow | 16 | 389.2 | 2973 | 12.85 | 207.7 |
| invfff | 1 | tilt-shift off | fast | 15 | 98.9 | 235 | 12.83 | 207.7 |
| invfff | 1 | both off | slow | 12 | 394.2 | 3000 | 21.80 | 207.6 |
| invfff | 1 | both off | fast | 34 | 105.4 | 273 | 21.87 | 207.7 |
| invfff | 1 | default | slow | 18 | 390.2 | 2992 | 12.83 | 207.7 |
| invfff | 2 | tilt-shift off | slow | 16 | 389.3 | 2971 | 12.85 | 207.9 |
| invfff | 2 | tilt-shift off | fast | 15 | 99.4 | 238 | 12.84 | 207.7 |
| invfff | 2 | both off | slow | 12 | 394.3 | 3001 | 21.78 | 207.5 |
| invfff | 2 | both off | fast | 35 | 104.9 | 270 | 21.88 | 207.7 |
| invfff | 2 | default | fast | 58 | 98.5 | 240 | 12.83 | 207.7 |

No other kick is slow in any image: the longest is 16.6 Mcycles.

## Addresses against the base image

Compared kick by kick with base's boot 1, in all three scenes: frame, kick and
kick id, slot, stream and arena address and size, ring word, target, vertex and
fragment program address and length, draws, clears, vertices, and the
`glmark2-mem` lines.

- base, boot 2: no difference.
- slots3: a kick has another slot, and with it that slot's stream and arena.
  The three slots in use have their addresses of the base image; nothing else
  differs.
- inv7ff, invfff: each kick's stream is longer by the added words, 112 and 120
  bytes. Nothing else differs, but for the default scene of invfff's boot 1: it
  starts one kick earlier (47 frames before it, not 48), so its slots and its
  last kick's window buffer are shifted. Against the list slice's boot 1, which
  also had 47, it differs in the 120 bytes alone.

So no option moved a buffer that the log shows. Vertex-buffer and texture
addresses are not in it; the pool lines are the same.

## What it says about the cause

- **A state per slot is out.** With 9 kicks a frame and 3 slots, every K0 of
  tilt-shift off is in slot 2, and slow and fast ones still alternate. Both off
  keeps its period of 4 frames and goes through all three slots.
- **K0's logged addresses are out, within one scene of one boot.** Those K0s in
  slot 2 have the same stream, arena, target, programs, draws and (after frame 0) size,
  and every second one reads about twelve times as much.
- **The period follows the work done**: 2 frames in tilt-shift off, 4 in both
  off, whatever the slot count, and default is all slow or all fast by the
  frames drawn before it.
- **Old contents of the depth, colour, texture, vertex-texture, shader L1 and
  L2, tile status, texture descriptor and instruction caches, and the MMU's
  translations, are not what a slow K0 depends on** (UNK10 and UNK11 too, as far
  as those bits do anything).
- What the mask does not rule out: a cache that misses throughout the kick
  (emptying it once at the start does not help then), a position or replacement
  state that an invalidation keeps, and the front end's vertex cache, for which
  the registers name no invalidation.

The cause is open. What a slow K0 reads is not known either: the log's module
counters (mc, sh, tx) read nothing on this part. The next step is to know that
client, with counters that count, on this same scene list.
