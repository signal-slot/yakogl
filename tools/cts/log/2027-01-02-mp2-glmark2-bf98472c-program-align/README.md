<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: shader programs on a 256-byte boundary, and refract's slow level

Plan #629 item align-run, issue #1281. Measured on the STM32MP257F-DK, GPU core
800 MHz, HDMI at 1920x1080. The build has `067b7815e` (every program the draw
path uploads starts on a 256-byte boundary). The scene lists are those of three
earlier slices, which are the "before" here:
`2027-01-01-mp2-glmark2-7ea663fb-refract-place` ("the place slice"),
`2027-01-02-mp2-glmark2-c5ed0118-stream-merge` and
`2027-01-01-mp2-glmark2-68afa407-terrain-knobs`.

## Result

- **Refract's slow level is gone, and the cause was the boundary, not the
  adjacency.** All five arms are fast in all three boots. Arms 2, 3 and 5 still
  have their two programs far apart, and are fast.
- **The interleaved bunny's extra reads are gone.** Mode 0 less mode 4 fell from
  7300 to about 270 KiB a frame, near the other bunny forms.
- **Terrain's slow first kicks remain**, in the same frames and at nearly the
  same cost, although its programs are on the boundary now. Their place is not
  the cause.

KiB are real KiB (`count 16 B` in the log). The place slice counted 8 B a unit;
its figures are doubled here.

## What ran

- Commit: origin/main `bf98472c1` (in full in `slice.txt`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the build's modules, glmark2
  `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099` and:
  - place: the place slice's options and arguments, unchanged (800x600,
    `FRAME_SERIES`, `KICK_SERIES`, `SET_SH0`, 256 kicks). sha256
    `53163f86734c8ffcbae27ae7fd2fda3fc3d22d07f80a76a47275ba45f850f7f0`;
  - bunny: the stream-merge slice's refract image, unchanged (400x300,
    `GC_LANE_Z_MODE_AB`, mode 4, `KICK_SERIES`). sha256
    `7c99e525e7aa4cccd1b70352421506613dc316374b797d41f24e1f2b94d03bd4`;
  - look: the same without `KICK_SERIES` and `:nframes=48`, for viewing. sha256
    `d96bc4845f52bb4ddcf0d9d5aa85e0299e6ab8a115090fef7502cc945d84e4ec`;
  - terrain: the options of the terrain-knobs slice's base image, no experiment
    option. sha256
    `186d9b0f40d406f9718a3346c86bf1a46f390b322a6b59a5d5ef1d07c68c7c87`.
- Runs, from the board's own microSD: `BOARD_CONSOLE_LOG=<file>
  tools/mp2s_session.sh --count <3, 2, 2, 1> --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <zephyr.bin>`
  (`BOARD_HOST` from the lease, `MP2_SUDO` empty).

The record check's verdict and the driver's last line, per session:

```
place:   VERDICT: PASS 3 image boot(s) then Linux, 4 boot(s) in the record
place:   mp2s-session: PASS
bunny:   VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
bunny:   mp2s-session: PASS
terrain: VERDICT: FAIL boot 3: Linux userspace line not reached
terrain: mp2s-session: FAIL record
look:    VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
look:    mp2s-session: PASS
```

**Terrain's FAIL is a fault of the console reader, not of the board.** The last
part of the console was handed to the driver before Linux had printed its login
line. Both image boots are complete. With the missing part added, the same
check says `VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record`.
The driver took the hook away after the failure but did not run its last two
steps (environment, `/boot` manifest). The look session, run next, covers them:
its records from before the install are equal to those of the first session.

Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0; no
kick shared a reading. The date is the host's (UTC). At the end the board was in
OpenSTLinux, its U-Boot environment and `/boot` as before, `/boot/yakogl` absent.

## The predictions, written before the runs

```
written 2027-01-02, on the host, before any image of this session ran
Refract, arms 1-5, kick 3 into the window. By the model arms 1 and 4 have their two
programs adjacent, arms 2, 3 and 5 not; every scene program is on a 256-byte boundary.
  the boundary is the cause: F F F F F.   adjacency (or an overlap modulo 2 KiB) is the cause: F S S F S.
Interleaved bunny, 400x300: its window vertex program moves from 192 mod 256 to 0.
  its place is the cause of the extra reads: mode 0 less mode 4 falls to that of the two-buffer bunny.
  else: it stays as in c5ed0118.
Terrain: its programs' place is the cause: no slow first kick in any scene.
  else: slow in frames 1,3,... (tilt-shift off) and 2,6,... (both off).
```

## Refract: the addresses, then the levels

A frame is three kicks: 1 the model into the 1600x1200 target, 2 its mip levels,
3 the model into the window. T is the target from frame 1 on, vsN/fsN the
programs of kick N. The host harness gave every address below before the run,
and the log agrees in every arm and boot. T and the other targets are where
they were in the place slice; only the programs moved.

| arm | T | vs1 | fs1 | vs3 | fs3 | vs3 and fs3 |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `b20f4040` | `b1231300` | `b1231400` | `b1231500` | `b1231800` | adjacent |
| 2, 3 | `b2c0a000` | `b1d4a900` | `b1d4aa00` | `b1d4ab00` | `b0a0a100` | apart |
| 4 | `b2e6e000` | `b1faee00` | `b1faef00` | `b0a0a100` | `b0a0a400` | adjacent |
| 5 | `b3347000` | `b2487900` | `b2487a00` | `b2487b00` | `b0a0a100` | apart |

In each of the three measured images one program is off the boundary: the back
end's own mipmap fragment program (`b0a0a080`, `b074b080` in the bunny image),
4 instructions, which `067b7815e` leaves alone. No scene program is.

Kick 3, means over frames 2 to 73, boots 1 / 2 / 3, and the place slice's range:

| arm | busy Mcycles | place slice | KiB read | place slice, x2 | level |
| --- | --- | --- | --- | --- | --- |
| 1 | 15.155 / 15.156 / 15.156 | 15.08 | 59820 / 59840 / 59836 | 59542 to 59546 | fast |
| 2 | 15.218 / 15.223 / 15.222 | **16.34** | 60165 / 60169 / 60150 | **64836 to 64850** | fast |
| 3 | 15.199 / 15.201 / 15.202 | **16.32** | 60151 / 60153 / 60150 | **64854 to 64872** | fast |
| 4 | 15.216 / 15.214 / 15.215 | 15.20 | 60115 / 60115 / 60108 | 60080 to 60082 | fast |
| 5 | 15.201 / 15.204 / 15.205 | **16.35** | 59656 / 59659 / 59663 | **64452 to 64474** | fast |

- Arm 1 is the first scene of a boot and is not used as an arm. Arm 4, whose
  vs3 was on the boundary before too, moves by less than 0.02 Mcycles between
  the two commits. So the 1.1 Mcycles that arms 2, 3 and 5 lose are not
  something the commits between did to every arm.
- **An overlap of vs3 and fs3 modulo 2 KiB is refuted too**: in arms 2, 3 and 5
  they still overlap (vs3 at 0x300 and fs3 at 0x100, 752 and 1216 bytes).
- What is shown is the boundary of vs3, 47 instructions: fs3 was on it in all
  arms before.
- Kick 1 is 11.13 to 11.20 Mcycles in all arms (13.72 to 13.82 before). That is
  the clears' layout (`416ccb401`, slice
  `2027-01-02-mp2-glmark2-d42f164f-clear-form`), not the boundary. Kick 2 is as
  before, 2.09 in arm 1 and 1.94 to 1.95 in the others.

## Refract's models at lane-z mode 0 and 4

Programs of the pass into the window; c5ed0118 is the stream-merge slice. The
bunny's buffer forms have their programs in the same place.

| scene | vs, mode 0, c5ed0118 | vs, mode 0 | fs, mode 0 | vs, mode 4 | fs, mode 4 |
| --- | --- | --- | --- | --- | --- |
| bunny, two buffers | `b0df6400` | `b0df6500` | `b0df6800` | `b0df6500` | `b0df6700` |
| bunny, interleaved | **`b0df63c0`** | `b0df6500` | `b0df6800` | `b0df6500` | `b0df6700` |
| cat, both forms | `b074b100` | `b074b100` | `b074b400` | `b074b100` | `b074b300` |
| bunny, client arrays | `b092da00` | `b092db00` | `b074b100` | `b092db00` | `b074b100` |

Mode 0 less mode 4 at the same angle, KiB read a frame, boots 1 / 2:

| scene | c5ed0118 | here |
| --- | --- | --- |
| bunny, two buffers | +155 / +147 | +173 / +163 |
| bunny, interleaved | **+7300 / +7304** | +279 / +264 |
| cat, two buffers | +196 / +213 | +210 / +209 |
| cat, interleaved | +190 / +203 | +196 / +207 |
| bunny, interleaved, client arrays | +279 / +278 | +271 / +271 |

Pass into the window, busy kcycles, boots 1 / 2:

| scene | mode 0, c5ed0118 | mode 0 | mode 4, c5ed0118 | mode 4 |
| --- | --- | --- | --- | --- |
| bunny, two buffers | 8519 / 8518 | 8538 / 8539 | 6349 / 6351 | 6345 / 6344 |
| bunny, interleaved | **9564 / 9563** | 8521 / 8520 | 6243 / 6246 | 6247 / 6248 |
| cat, two buffers | 3319 / 3318 | 3319 / 3319 | 2838 / 2840 | 2841 / 2841 |
| cat, interleaved | 3312 / 3312 | 3314 / 3313 | 2831 / 2831 | 2833 / 2834 |
| bunny, client arrays | 8830 / 8827 | 8810 / 8809 | 6622 / 6617 | 6604 / 6602 |

- Only the interleaved bunny at mode 0 changes, by about 1040 kcycles, and it
  was the only one at mode 0 whose programs were off the boundary: both were,
  at 192 mod 256 (fs `b0df66c0`). In refract's arms above it was vs3 alone.
- **The split's own cost stays**: about 2200 kcycles of the window's pass for
  every bunny form and 480 for the cat.
- The short vertex program of mode 4 (21 instructions) was off the boundary in
  c5ed0118 in every scene, and cost nothing there. The effect belongs to the
  long program.

## Terrain

K0 is a frame's first kick; "slow" is over 250 Mcycles busy (cyc - idle). K0's
programs, before (terrain-knobs, base) and now:

| scene | vs, 68afa407 | fs, 68afa407 | vs | fs |
| --- | --- | --- | --- | --- |
| tilt-shift off | `b0a0a7c0` | `b234b6c0` | `b234b800` | `b234be00` |
| both off | `b0a0a5c0` | `b22a04c0` | `b0a0a900` | `b22a0600` |
| default | `b0a0a840` | `b234b6c0` | `b234b800` | `b234be00` |

| scene | boot | slow K0 | in frames | slow: busy M, MB read | fast: busy M, MB read |
| --- | --- | --- | --- | --- | --- |
| tilt-shift off | 1 | 16 of 32 | 1, 3, ... 31 | 382.6, 2949 | 93.4, 215 |
| tilt-shift off | 2 | 16 of 32 | 1, 3, ... 31 | 383.3, 2952 | 93.0, 212 |
| both off | 1 | 12 of 49 | 2, 6, ... 46 | 388.2, 2976 | 96.8, 231 |
| both off | 2 | 12 of 49 | 2, 6, ... 46 | 387.3, 2967 | 97.3, 233 |
| default | 1 | 0 of 62 | none | - | 93.0, 212 |
| default | 2 | 0 of 62 | none | - | 92.2, 213 |

- The base image of 68afa407 had the same slow frames: 389 and 396 Mcycles for a
  slow K0, 98 to 104 for a fast one.
- Every K0 costs 5 to 9 Mcycles less than there, slow or fast. The commits
  between also changed the clears, so this run does not say how much of that is
  the boundary.

## By eye (NanoKVM, HDMI)

The NanoKVM gives the frame of the request before, so shots were taken in pairs
and the second one counts.

| image | scene | seen |
| --- | --- | --- |
| look | refract, bunny, two buffers | whole at mode 4; at mode 0 whole in the bunny image's boot 1 |
| look | refract, bunny, interleaved | whole at mode 0 and 4 |
| look | refract, cat, two buffers | whole at mode 0 and 4 |
| look | refract, cat, interleaved | whole at mode 0 and 4 |
| look | refract, bunny, client arrays | whole at mode 4; **not seen at mode 0** (the pair still showed the cat) |
| place | refract, bunny, 800x600 | whole (boot 1, most likely arm 2) |
| place | shadow | whole (boot 1) |
| terrain | tilt-shift off, default | whole (boot 1); both off not seen |

No speckle and no missing triangle in any of them.

## What this leaves

- Why a 47-instruction vertex program off the boundary reads more, when the
  21-instruction one does not, is not explained.
- The code is shared with the GC7000 of the i.MX8MP, where nobody has measured
  the boundary.
- The cause of terrain's slow first kicks is open.
