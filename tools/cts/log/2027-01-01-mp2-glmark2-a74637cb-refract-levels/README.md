<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: does refract's speed follow its buffers' addresses or its place in the scene list

Plan #629 item refract-levels-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600 scanned in place.

## What ran

- Commit: origin/main `a74637cb` (`a74637cb41fcfa23a0cc69acda9a3f5d8b28ed12`),
  clean tree; Zephyr `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2
  `22c527cb`.
- Image: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus
  `'-DCONFIG_GLMARK2_SIZE="800x600"' -DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_FRAME_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y -DCONFIG_GLMARK2_KICK_SERIES_KICKS=256
  '-DCONFIG_GLMARK2_ARGS="-b refract -b jellyfish -b refract -b terrain -b refract -b shadow -b refract"'`.
  The lane-z lowerings are the default. `zephyr.bin` sha256
  `8969aef43f624f4912a6accdd502bb030abd75c749c1dc26a2a4316104376d60`.
- 256 kicks are refract's first 85 frames. The addresses repeat with a period
  of 12 frames (4 slots, 3 window buffers), so that is seven periods. The
  whole-scene values are page 3's, and the frame series has every frame.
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

Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0.
In the `glmark2-series` lines the last digit
of 6 frame times of 3593x us is masked as `3593?`: the tree's redaction scan
takes that number for a port. `tools/cts/glmark2_series.py` counts those lines
as broken; no reading here uses them. The date is the host's (UTC). After the session the board was in OpenSTLinux,
its U-Boot environment was as before and `/boot/yakogl` did not exist.

Pictures: NanoKVM frames taken during the session showed a whole bunny without
speckle or missing triangles. They are not given to single runs, because the
NanoKVM can return an old frame: one taken about a minute after Linux had booted
still showed the bunny.

## The twelve runs

Page 3, a frame. Busy is total - idle. "Place" is the run's position among the
four refracts. The pool line is the one before the scene (bytes).

| boot | place | after | set | busy kcycles | KiB read | KiB written | pool live | pool high-water |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 1 | (first) | A | 30317 | 45404 | 27841 | 12263680 | 12267520 |
| 1 | 2 | jellyfish | B | 30396 | 45653 | 27873 | 16103680 | 30320704 |
| 1 | 3 | terrain | B | 30397 | 45652 | 27873 | 16119296 | 30320704 |
| 1 | 4 | shadow | C | 31373 | 47903 | 27475 | 16120064 | 30320704 |
| 2 | 1 | (first) | A | 30317 | 45407 | 27836 | 12263680 | 12267520 |
| 2 | 2 | jellyfish | B | 30443 | 45690 | 27943 | 16103680 | 30320704 |
| 2 | 3 | terrain | B | 30398 | 45663 | 27878 | 16119296 | 30320704 |
| 2 | 4 | shadow | C | 31385 | 47903 | 27494 | 16120064 | 30320704 |
| 3 | 1 | (first) | A | 30316 | 45406 | 27836 | 12263680 | 12267520 |
| 3 | 2 | jellyfish | B | 30428 | 45677 | 27924 | 16103680 | 30320704 |
| 3 | 3 | terrain | B | 30399 | 45657 | 27879 | 16119296 | 30320704 |
| 3 | 4 | shadow | C | 31379 | 47903 | 27484 | 16120064 | 30320704 |

The address sets, from the `glmark2-kick` lines. A frame is three kicks: the
model into the 1600x1200 target, that texture's mipmap levels, the model into
the window.

| | A | B | C |
| --- | --- | --- | --- |
| 1600x1200 target, frame 0 | `b199e000` | `b1d4a840` | `b24b7000` |
| 1600x1200 target, from frame 1 | `b20f4040` | `b249d840` | `b2c0a000` |
| last mipmap level | `b2abb940` | `b2e65140` | `b35d1900` |
| kick 1 vertex / fragment code | `b1231300` / `b12313c0` | as A | `b1d4a840` / `b1d4a900` |
| kick 2 vertex / fragment code | `b0a0a000` / `b0a0a080` | as A | as A |
| kick 3 vertex / fragment code | `b1231400` / `b1231700` | as A | `b1d4a940` / `b0a0a100` |
| window buffers | `b0060000`, `b19a1040`, `b1b75c40` | as A | as A |
| streams, slots 0 to 3 | `b040a000`, `b058a000`, `b070a000`, `b088a000` | as A | as A |
| arenas, slots 0 to 3 | `b048a000`, `b060a000`, `b078a000`, `b090a000` | as A | as A |

The log has no address for the vertex buffers or the depth buffers.

## Verdicts

A level change is 1 % or more.

- **Placement: supported.** There are two levels on current main, one for
  each address set, and they repeat in all three boots. C is 3.2 % above B in
  busy cycles and 4.9 % in bytes read. A and B are one level (0.3 % and
  0.6 %). Runs with the same set differ by at most 0.15 % in busy cycles and
  0.08 % in bytes read, so no two runs with the same addresses differ by 1 %.
- **Place in the list: not by itself.** Places 2 and 3 have the same
  addresses, one after jellyfish and one after terrain, and the same speed.
  The order matters through the layout it leaves: after shadow, refract's
  targets and its two scene programs land elsewhere. Place 4 and set C always
  come together here, so this run does not show C's speed at another place, and
  it does not exclude something else that shadow leaves behind.
- The pool line does not name the layout. The high-water is equal for B and C,
  and the live bytes differ between places 2 and 3, which have the same set.

## Where the difference is

Means over frames 2 to 73 (six address periods), the range over the three
boots; for B, over places 2 and 3.

| kick | | B | C | C against B |
| --- | --- | --- | --- | --- |
| 1, model into the target | busy Mcycles | 13.843-13.847 | 13.745-13.747 | -0.7 % |
| | quads after early depth | 305885-305911 | 303671-303699 | -0.7 % |
| 2, mipmap levels | busy Mcycles | 2.086-2.088 | 1.946 | -6.8 % |
| | KiB written | 1672 | 1278 | -24 % |
| 3, model into the window | busy Mcycles | 15.171-15.173 | 16.335-16.339 | +7.7 % |
| | KiB read | 30086-30097 | 32425-32428 | +7.8 % |
| | quads after early depth | 58071-58078 | 58039-58043 | -0.1 % |

- The whole loss is in kick 3, at the same number of quads, and it is the same
  for every slot and window buffer. Kick 2 is cheaper in C.
- Not shown: which address does it. C moves the target with its mipmap chain
  and the two scene programs at once. One visible difference is that the
  target used from frame 1 is 64 bytes past a 128-byte boundary in A and B and
  on a page in C; that is an observation, not a cause.
- The log's bytes look like about half the real ones
  (`2027-01-01-mp2-glmark2-b691634a-refract-kicks`). Comparisons hold.
