<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: what ends terrain's slow first kicks

Plan #629 item terrain-lists-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600. K0 is a frame's first
kick; "slow" is over 250 Mcycles busy (cyc - idle); TS is
`terrain:tilt-shift=false`. Only the scene list changes between the images.

**Result: what ends the slow K0s is an earlier run of the same scene in the
boot.** The first TS of every boot has them in every 2nd frame, to its end;
every later TS has none.

- **Elapsed work or time: excluded.** In L1 they go on to the end of a 90 s
  scene, 2,600 kicks, at the same cost in its last quarter as in its first. In
  L4 they start after 1,722 kicks of refract, 79 s after the start.
- **Refract itself: excluded, both ways.** L2 has no refract and they end all
  the same; in L4 two refracts before the first TS do not prevent them.
- **A scene's setup: only for the same scene again.** The second TS has none
  (L2, L3, L4), but the first TS after refract is a new scene as well, and is
  slow (L4). In `2027-01-02-mp2-glmark2-b1f8ef91-terrain-cause` terrain without
  both passes was slow right after TS. So a scene change by itself is not
  enough.

What the first run leaves behind is not known. This session does not separate
the end of the first run from the setup of the second.

## What ran

- Commit: main `baef796e` (full sha in `slice.txt`), tracked sources clean;
  Zephyr `af17c0c8`, SDK 1.0.1, glmark2 `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y`, the store size and
  `CONFIG_GLMARK2_ARGS`:

| image | list | `KICK_SERIES_KICKS` | `zephyr.bin` sha256 |
| --- | --- | --- | --- |
| L1 | TS with `duration=90` | 8192 | `7aa4dc345a8bdb3288dbe4bbaea764ac55ad969af46d40a9a295ca0064bf791e` |
| L2 | TS four times | 1024 | `f60118c3b46738f3e2296e701e5844356d5a2eda5e230bb4e164fd606a3185cc` |
| L3 | TS, refract, TS, refract, TS | 1024 | `7355a3642935a7a4d1c4c8a018ac4ca4b7f557c535352308360713c324e9ef0d` |
| L4 | refract twice, TS twice | 1024 | `0ea2b46d1eced2d9c07b0470c6466c9e70fbb38468f12e101552a050b53dc0d6` |

- Each image was built in a build directory of its own; the `.config` files
  differ in these two options only. The lifetime is the default 900 s, more
  than any list needed (the longest boot ran 172 s).
- One session an image, in the order L1 to L4, from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2 --image-name
  glmark2 --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <image>.bin`. All four printed (`sessions.txt` has the rest):

```
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

Each counted boot: `Reset reason: System reset (SYSRST)`, `glmark2: PASS`, GPU
resets 0, GL errors 0, every kick stored and printed, L1's included. The
consoles here are put together from the serial server's replies by byte offset,
with no byte missing; their escape sequences are removed and they stop before
the boot of Linux. The date is the host's (UTC).

## Slow K0 per scene instance

The time is since the image's start, when the kick retired. The image prints
its uptime only at the end, so it is counted back from there: the bytes printed
at 115200 baud, the scenes' lengths, and the rest (0.8 to 1.6 s a scene)
shared equally between the scenes. Take it as good to about 2 s.

| image | boot | scene | frames | ms a frame | slow K0 | in frames | first slow K0 | last slow K0 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| L1 | 1 | 1 TS | 289 | 311.493 | 144 of 289 | 1, 3, ... 287 | frame 1, id 21, 4.8 s | frame 287, id 2595, 94.0 s |
| L1 | 2 | 1 TS | 290 | 311.225 | 145 of 290 | 1, 3, ... 289 | frame 1, id 21, 4.8 s | frame 289, id 2613, 94.4 s |
| L2 | 1 | 1 TS | 32 | 315.544 | 16 of 32 | 1, 3, ... 31 | frame 1, id 21, 4.6 s | frame 31, id 291, 14.1 s |
| L2 | 1 | 2 TS | 75 | 134.020 | 0 of 75 | none | - | - |
| L2 | 1 | 3 TS | 75 | 133.445 | 0 of 75 | none | - | - |
| L2 | 1 | 4 TS | 75 | 133.679 | 0 of 75 | none | - | - |
| L2 | 2 | 1 TS | 32 | 313.540 | 16 of 32 | 1, 3, ... 31 | frame 1, id 21, 4.6 s | frame 31, id 291, 14.0 s |
| L2 | 2 | 2 TS | 75 | 133.807 | 0 of 75 | none | - | - |
| L2 | 2 | 3 TS | 76 | 133.279 | 0 of 76 | none | - | - |
| L2 | 2 | 4 TS | 75 | 133.954 | 0 of 75 | none | - | - |
| L3 | 1 | 1 TS | 32 | 314.093 | 16 of 32 | 1, 3, ... 31 | frame 1, id 21, 5.4 s | frame 31, id 291, 14.8 s |
| L3 | 1 | 2 refract | 288 | 34.870 | - | - | - | - |
| L3 | 1 | 3 TS | 75 | 134.122 | 0 of 75 | none | - | - |
| L3 | 1 | 4 refract | 288 | 34.809 | - | - | - | - |
| L3 | 1 | 5 TS | 76 | 133.374 | 0 of 76 | none | - | - |
| L3 | 2 | 1 TS | 32 | 313.470 | 16 of 32 | 1, 3, ... 31 | frame 1, id 21, 5.4 s | frame 31, id 291, 14.8 s |
| L3 | 2 | 2 refract | 287 | 34.856 | - | - | - | - |
| L3 | 2 | 3 TS | 75 | 133.850 | 0 of 75 | none | - | - |
| L3 | 2 | 4 refract | 288 | 34.820 | - | - | - | - |
| L3 | 2 | 5 TS | 76 | 133.383 | 0 of 76 | none | - | - |
| L4 | 1 | 1 refract | 287 | 34.948 | - | - | - | - |
| L4 | 1 | 2 refract | 287 | 34.951 | - | - | - | - |
| L4 | 1 | 3 TS | 32 | 313.036 | 16 of 32 | 1, 3, ... 31 | frame 1, id 1743, 79.1 s | frame 31, id 2013, 88.5 s |
| L4 | 1 | 4 TS | 75 | 133.455 | 0 of 75 | none | - | - |
| L4 | 2 | 1 refract | 287 | 34.947 | - | - | - | - |
| L4 | 2 | 2 refract | 287 | 34.979 | - | - | - | - |
| L4 | 2 | 3 TS | 32 | 314.586 | 16 of 32 | 1, 3, ... 31 | frame 1, id 1743, 79.1 s | frame 31, id 2013, 88.5 s |
| L4 | 2 | 4 TS | 75 | 133.517 | 0 of 75 | none | - | - |

L1's last slow frame is the scene's last odd one: the last frame in boot 2, the
last but one in boot 1.

Medians of TS's K0s without frame 0 (MB are the log's bytes):

| image | boot | scene | slow: n | busy M | rd MB | fast: n | busy M | rd MB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| L1 | 1 | 1 | 144 | 382.4 | 2948 | 144 | 92.4 | 209 |
| L1 | 1 | 1, quarter 1 | 36 | 382.8 | 2956 | 36 | 92.0 | 208 |
| L1 | 1 | 1, quarter 2 | 36 | 382.0 | 2943 | 36 | 91.5 | 198 |
| L1 | 1 | 1, quarter 3 | 36 | 383.7 | 2947 | 36 | 93.7 | 209 |
| L1 | 1 | 1, quarter 4 | 36 | 382.3 | 2955 | 36 | 92.4 | 215 |
| L1 | 2 | 1 | 145 | 382.6 | 2947 | 144 | 92.2 | 208 |
| L1 | 2 | 1, quarter 1 | 36 | 382.7 | 2951 | 36 | 91.7 | 203 |
| L1 | 2 | 1, quarter 2 | 36 | 381.3 | 2942 | 36 | 91.3 | 201 |
| L1 | 2 | 1, quarter 3 | 36 | 383.1 | 2948 | 36 | 93.0 | 209 |
| L1 | 2 | 1, quarter 4 | 37 | 382.7 | 2948 | 36 | 92.5 | 212 |
| L2 | 1 | 1 | 16 | 383.7 | 2962 | 15 | 92.3 | 213 |
| L2 | 1 | 2 | 0 | - | - | 74 | 92.4 | 210 |
| L2 | 1 | 3 | 0 | - | - | 74 | 92.2 | 207 |
| L2 | 1 | 4 | 0 | - | - | 74 | 92.9 | 211 |
| L2 | 2 | 1 | 16 | 382.8 | 2949 | 15 | 92.5 | 210 |
| L2 | 2 | 2 | 0 | - | - | 74 | 93.0 | 212 |
| L2 | 2 | 3 | 0 | - | - | 75 | 92.8 | 218 |
| L2 | 2 | 4 | 0 | - | - | 74 | 92.5 | 208 |
| L3 | 1 | 1 | 16 | 383.4 | 2954 | 15 | 93.1 | 215 |
| L3 | 1 | 3 | 0 | - | - | 74 | 92.8 | 218 |
| L3 | 1 | 5 | 0 | - | - | 75 | 92.7 | 210 |
| L3 | 2 | 1 | 16 | 383.5 | 2957 | 15 | 93.0 | 217 |
| L3 | 2 | 3 | 0 | - | - | 74 | 92.7 | 207 |
| L3 | 2 | 5 | 0 | - | - | 75 | 92.5 | 208 |
| L4 | 1 | 3 | 16 | 383.5 | 2950 | 15 | 93.3 | 214 |
| L4 | 1 | 4 | 0 | - | - | 74 | 92.7 | 211 |
| L4 | 2 | 3 | 16 | 384.4 | 2960 | 15 | 93.0 | 209 |
| L4 | 2 | 4 | 0 | - | - | 74 | 92.2 | 209 |

## What is the same in a first run and its repeat

- **The addresses.** The vertex streams, textures, depth and colour targets and
  programs of K0 are the same in all TS scenes of a boot, slow or not. L4's
  differ from L2's and L3's, and its first TS is slow all the same.
- **The work.** From frame 1 on, a first run and its repeats log the same kicks:
  targets, draws, stream sizes, programs (all boots; which of the window's
  buffers a frame goes to is left out).
- **The stream slots.** In L2 the slow K0s are in slots 0 and 2; the repeats use
  those slots too and are fast there.
- **Memory never used before is not needed.** In L4 the pool's high-water mark
  does not move in the first TS, so that run took only memory the pool had
  handed out before.

## The predictions

`predictions.txt`, written at 2027-01-02T17:08:51Z, before the first boot. They favoured refract,
and that was wrong in L2 (only the first TS is slow, not all four) and in L4
(the first TS is slow, not none). L1 and L3 came out as written.

## By eye

NanoKVM, at 1920x1080. It returns the frame of the request before, so the
second of two counts. TS in L1, L2 (boot 1; the end of scene 1 or scene 2), L3
(scene 3) and L4 (scene 3), and refract in L3 (scene 2), all in boot 1: whole,
with no speckle, block or missing triangle.

## Files

`console-<image>-boot<n>.txt`: the console of each counted boot; `python3 -I
tools/cts/gc_kick_table.py --frames <console>` prints its tables.
`cases.tsv`: one line a scene instance, image and boot. `predictions.txt`.
`sessions.txt`: the session tool's verdict lines.
