<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: does refract's slow level follow its target's place or its programs' place

Plan #629 item refract-place-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600 scanned in place. It follows
`2027-01-01-mp2-glmark2-a74637cb-refract-levels` ("the levels slice").

## Result

Arms 1 to 5 are **fast, slow, slow, fast, slow** in all three boots. Of the six
explanations tested, five are refuted and one fits every arm: kick 3's vertex
and fragment program do not lie next to each other. This run does not show that
this is the cause. Another property of the same programs fits it equally well
(the vertex program does not start on a 256-byte boundary), and an older slice
favours that one. See "What is not separated".

## What ran

- Commit: origin/main `7ea663fb` (`7ea663fb0377`, in full in `slice.txt`), clean
  tree; Zephyr `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Image: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus
  `'-DCONFIG_GLMARK2_SIZE="800x600"' -DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=256
  '-DCONFIG_GLMARK2_ARGS="-b refract:nframes=240 -b shadow:nframes=240
  -b refract:nframes=240 -b refract:model=cat:use-vbo=false:nframes=1
  -b refract:nframes=240 -b build:model=asteroid-high:use-vbo=false:nframes=1
  -b refract:nframes=240 -b build:model=bunny:use-vbo=false:nframes=1
  -b refract:nframes=240"'`. `zephyr.bin` sha256
  `1750931dd46773272cf5a5f06c53819696b31b0d3ba105ba2de4eabd31430e9e`.
- The arms are the five plain `refract:nframes=240` runs. Each ran all 240 frames
  (720 kicks); the log holds the first 256 kicks, 85 frames.
- Run: `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 3 --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin`
  (`BOARD_HOST` from the lease, `MP2_SUDO` empty), from the board's own microSD.

```
boot 1: boots left 2, image yes, end yes, linux no
boot 2: boots left 1, image yes, end yes, linux no
boot 3: boots left 0, image yes, end yes, linux no
boot 4: boots left -, image no, end no, linux yes
verdict: ok (4 cycle(s))
VERDICT: PASS 3 image boot(s) then Linux, 4 boot(s) in the record
mp2s-session: PASS
```

Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0; no
kick shared a reading. The date is the host's (UTC). After the session the board
was in OpenSTLinux, its U-Boot environment was restored, `/boot` was as before
and `/boot/yakogl` did not exist.

Pictures: two NanoKVM frames of refract, one in boot 1 (two seconds after a frame
of shadow, so most likely arm 2) and one in boot 2 (arm not known): a whole
bunny, no speckle, no missing triangle. Shadow in boot 1 was whole too.

## The addresses

A frame is three kicks: 1 the model into the 1600x1200 target, 2 its mip levels,
3 the model into the window. T0 is the target in frame 0, T from frame 1 on, mL
the last mip level, vsN/fsN the programs of kick N. The refract-place host study
modelled them before the run. **All logged addresses are the modelled ones, in
every arm and every boot; no shift.**

| arm | T0 | T | mL | vs1 | fs1 | vs3 | fs3 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | `b199e000` | `b20f4040` | `b2abb940` | `b1231300` | `b12313c0` | `b1231400` | `b1231700` |
| 2, 3 | `b24b7000` | `b2c0a000` | `b35d1900` | `b1d4a840` | `b1d4a900` | `b1d4a940` | `b0a0a100` |
| 4 | `b271b000` | `b2e6e000` | `b3835900` | `b1faed40` | `b1faee00` | `b0a0a100` | `b0a0a400` |
| 5 | `b2bf4000` | `b3347000` | `b3d0e900` | `b2487880` | `b2487940` | `b2487980` | `b0a0a100` |

Arms 2 and 3 differ, by the model, in the two vertex buffers alone. The log
does not print vertex buffers, depth buffers or the image texture, so what is
said about them below rests on the model.

## The levels

Kick 3, means over frames 2 to 73 (six address periods), boots 1 / 2 / 3. The
levels slice has 15.08 (set A) and 15.17 (B) Mcycles for the fast level, 16.34
for the slow one (C), and 29782, 30086 and 32428 KiB read.

| arm | busy Mcycles | KiB read | quads after early depth | level |
| --- | --- | --- | --- | --- |
| 1 | 15.082 / 15.081 / 15.080 | 29771 / 29771 / 29773 | 57841 / 57841 / 57842 | fast |
| 2 | 16.340 / 16.336 / 16.338 | 32425 / 32418 / 32424 | 58039 / 58047 / 58045 | slow |
| 3 | 16.321 / 16.319 / 16.318 | 32432 / 32427 / 32436 | 58049 / 58045 / 58044 | slow |
| 4 | 15.197 / 15.200 / 15.197 | 30040 / 30041 / 30041 | 58082 / 58091 / 58086 | fast |
| 5 | 16.350 / 16.355 / 16.353 | 32235 / 32237 / 32226 | 58042 / 58047 / 58045 | slow |

- No arm lies between the levels. The controls, arms 1 and 2, repeat sets A
  and C of the levels slice; the byte counter has the same unit as there.
- Kicks 1 and 2 do not follow the level: kick 1 is 13.72 to 13.82 Mcycles in all
  arms, kick 2 is 2.09 in arm 1 and 1.94 to 1.95 in arms 2 to 5, arm 4 included.

## The six explanations

| slow when | predicted, arms 1-5 | seen | verdict |
| --- | --- | --- | --- |
| vs3 at 64 mod 128 | F S S F F | F S S F S | refuted by arm 5: vs3 is on a 128-byte boundary and it is slow |
| vs3 and fs3 not adjacent | F S S F S | F S S F S | fits all five arms; not shown to be the cause |
| target on a page | F S S S S | F S S F S | refuted by arm 4: on a page and fast |
| normal buffer on a page | F S F F F | F S S F S | refuted by arms 3 and 5 (address by the model) |
| position buffer at 64 mod 128 | F S F S S | F S S F S | refuted by arms 3 and 4 (address by the model) |
| image texture or vs1 at 64 mod 128 | F S S S F | F S S F S | refuted by arms 4 and 5 (vs1 logged, the texture by the model) |

Arm 4 also refutes a lasting state that shadow leaves behind: it runs after
shadow, and after two slow arms, and is fast.

## What is not separated

The pattern was compared with other simple properties of the logged addresses.

- **vs3 does not start on a 256-byte boundary** gives F S S F S too: vs3 is at 0,
  64, 64, 0 and 128 mod 256. The program is 47 instructions, 752 bytes: on a
  boundary it touches three 256-byte blocks, in the slow arms four.
- **vs3 and fs3 overlap modulo 2 KiB** gives it too. Together they span 1984
  bytes when adjacent, so they never overlap there; in arms 2, 3 and 5
  they do.
- No single power-of-two alignment of another logged address divides the arms
  into aligned and fast, not aligned and slow.

`2027-01-01-mp2-glmark2-c3d1894e-refract-streams` has two arms in which these
part (mode 0, the same two programs, 400x300; kick into the window, boot 1, the
mean of frames 2 to 47):

| arm there | vs / fs | adjacent | overlap mod 2 KiB | vs mod 256 | KiB read |
| --- | --- | --- | --- | --- | --- |
| bunny, two buffers | `b0df6400` / `b0df6700` | yes | no | 0 | 14235 |
| bunny, interleaved, two streams | `b0df63c0` / `b0df66c0` | yes | no | 192 | 17890 |
| bunny, interleaved, client arrays | `b092da00` / `b074b100` | no | yes | 0 | 13892 |

Only the 256-byte boundary goes with the reads in all three. These arms differ in
their vertex streams as well, so this is a lead and not a proof. It also means
that the extra reads which that slice gives to two streams over one buffer may
come from the vertex program's place instead: its two-stream arm is the only one
of the three whose vertex program is off the boundary.

What would decide it: the plain bunny with the vertex program moved alone, in
steps of 64 bytes over 256, once with the fragment program behind it and once
far away. That takes a default-off option in the program upload, not a scene list.
