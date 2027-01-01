<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2 refract, the vertex split alone (lane-z mode 11 against 4)

Plan #629 item refract-split-run. Measured on the STM32MP257F-DK, GPU core
800 MHz, HDMI at 1920x1080, window 800x600 scanned in place.

## What ran

- Commit: origin/main `46cebc48`
  (`46cebc489c7d80826ae0582ced554f130672186f`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Lane-z modes (`src/core/gpu/vivante/knobs_lane_z.rs`, Kconfig help of
  `GLMARK2_GC_LANE_Z_MODE`): mode 0 is the ST profile's compile (fragment and
  vertex mul/mad splits, wide-mask integer literals as s20 immediates); mode 4
  has the fragment split, no vertex split, and those literals in the constant
  file; mode 11 is mode 4 plus the vertex split. So 11 against 4 differs in
  the vertex split alone.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus
  `'-DCONFIG_GLMARK2_SIZE="800x600"' -DCONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y
  -DCONFIG_GLMARK2_GC_LANE_Z_MODE=<11 or 4>
  -DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  '-DCONFIG_GLMARK2_ARGS="-b refract -b refract:interleave=true -b refract:model=cat -b refract:model=cat:interleave=true"'`.
  `zephyr.bin` sha256, mode 11
  `ab4c6bb80ea53b079e7ea8528843493d0819b003721b7752c1e8d4485ececae3`, mode 4
  `7d8abe9671c41676113e0433c042d6eea73b16a304520a8916fd7a1c22aa4c29`.
- Run: one session for each image, two boots each from the board's own
  microSD: `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2
  --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <build>/zephyr/zephyr.bin` (`BOARD_HOST` from the lease, `MP2_SUDO` empty).
  Within a boot the four scenes run at mode 0, then the four at the image's
  mode.

Each of the two sessions (mode 11 image, then mode 4 image) gave these lines:

```
boot 1: boots left 1, image yes, end yes, linux no
boot 2: boots left 0, image yes, end yes, linux no
boot 3: boots left -, image no, end no, linux yes
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0.
The date is the host's (UTC); the board's clock read 2026-12-31. After the
sessions the board was in OpenSTLinux and `/boot/yakogl` did not exist.

## Pictures

NanoKVM frames of the HDMI output. Every frame showed a whole model, without
speckle or missing triangles.

- Mode 4 image, boot 1: the last frame of each of the eight scenes, four at
  mode 0 and four at mode 4, was seen.
- Mode 11 image, boot 2: each of the eight scenes, four at mode 0 and four at
  mode 11, was seen (during the scene or at its last frame).
- Mode 11 image, boot 1: frames were seen but not given to single scenes.

## Readings

Busy kcycles a frame (total - idle), boots 1 / 2. "11 - 4" is the difference
of the two images' means.

| scene | mode 0 (mode 11 image) | mode 0 (mode 4 image) | mode 11 | mode 4 | 11 - 4 |
| --- | --- | --- | --- | --- | --- |
| bunny | 30317 / 30317 | 30316 / 30316 | 30433 / 30433 | 28552 / 28557 | +1879 |
| bunny, interleave=true | 32217 / 32242 | 32238 / 32241 | 32212 / 32209 | 28272 / 28273 | +3938 |
| cat | 18895 / 18804 | 18804 / 18804 | 18805 / 18895 | 18482 / 18482 | +368 |
| cat, interleave=true | 18837 / 18746 | 18746 / 18746 | 18746 / 18836 | 18407 / 18407 | +384 |

KiB read a frame, boots 1 / 2:

| scene | mode 0 (mode 11 image) | mode 0 (mode 4 image) | mode 11 | mode 4 | 11 - 4 |
| --- | --- | --- | --- | --- | --- |
| bunny | 45407 / 45403 | 45402 / 45401 | 45682 / 45679 | 45094 / 45099 | +584 |
| bunny, interleave=true | 49937 / 49950 | 49940 / 49954 | 49916 / 49912 | 44435 / 44438 | +5478 |
| cat | 21105 / 21125 | 21124 / 21125 | 21124 / 21104 | 20986 / 20985 | +129 |
| cat, interleave=true | 20992 / 21002 | 21002 / 21003 | 21002 / 20994 | 20869 / 20870 | +129 |

- Levels: mode 0, which both images run, differs over the four boots by at
  most 25 kcycles for the bunny and 91 for the cat, and by at most 20 KiB. The
  cat's two busy levels also show between the arms of one boot (mode 11 image:
  mode 0 high and mode 11 low in boot 1, the reverse in boot 2), so the mode 0
  arm of a boot does not give the level of its other arm. The differences
  read above are larger than these steps.
- The split alone makes the interleaved bunny read 5478 KiB more (5474 to
  5481, boot for boot); with two streams it costs 584 KiB. At mode 4 the
  interleaved bunny reads about 660 KiB less than the two-stream one, at modes
  0 and 11 about 4200 to 4600 KiB more.
- Mode 11 against mode 0 (the literals' place alone) moves the interleaved
  bunny by at most 38 KiB and the two-stream bunny by about 275 KiB.
- The interleaved cat's extra is the two-stream cat's, 129 KiB. The host
  estimates of plan #629 are 208998 (bunny) and 43044 (cat) vertices and 947k
  and 788k pixels a pass. The interleaved bunny's 5478 KiB scaled by the
  vertices would be about 1100 KiB on the cat, by the pixels about 4600 KiB.
  Neither is there. Why the bunny has it and the cat does not is open.
