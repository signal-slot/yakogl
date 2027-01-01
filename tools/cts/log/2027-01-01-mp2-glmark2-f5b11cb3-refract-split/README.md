<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2 refract, the vertex split alone (lane-z mode 11 against 4)

Plan #629 item refract-split-run. Measured on the STM32MP257F-DK, GPU core
800 MHz, HDMI at 1920x1080, window 800x600 scanned in place.

## What ran

- Commit: origin/main `f5b11cb3` (`f5b11cb32c25c27358f0bb2f24b0842fe6ee262f`),
  clean tree; Zephyr `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2
  `22c527cb`.
- Lane-z modes (`src/core/gpu/vivante/knobs_lane_z.rs`, Kconfig help): mode 0
  is the ST profile's compile (fragment and vertex mul/mad splits, wide-mask
  integer literals as s20 immediates); mode 4 has no vertex split and those
  literals in the constant file; mode 11 is mode 4 plus the vertex split. So
  11 against 4 differs in the vertex split alone.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus
  `'-DCONFIG_GLMARK2_SIZE="800x600"' -DCONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y
  -DCONFIG_GLMARK2_GC_LANE_Z_MODE=<11 or 4>
  -DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  '-DCONFIG_GLMARK2_ARGS="-b refract -b refract:interleave=true -b refract:model=cat -b refract:model=cat:interleave=true"'`.
  `zephyr.bin` sha256, mode 11
  `ff00ca01de026b23f08bf3e902e2dc1447cfc904fe1446cc323d07d56b744ff5`, mode 4
  `b9c8be53d5d6833a106f849efa4e163293299b93882d54a479a86e24ddd70315`.
- Run: one session for each image, two boots each from the board's own
  microSD: `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2
  --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <build>/zephyr/zephyr.bin` (`BOARD_HOST` from the lease). Within a boot the
  four scenes run at mode 0, then the four at the image's mode.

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
The date is the host's (UTC).

Pictures: on NanoKVM frames of the HDMI output, the four mode 4 scenes of the
mode 4 image's boot 1 were seen right (whole models, no speckle, no missing
triangles). The mode 0 and mode 11 arms were not looked at in the recorded
boots. They were seen right, all eight, in an earlier run of the byte-identical
mode 11 image whose session was cut off on the host and left no record.

## Readings

Busy kcycles a frame (total - idle), boots 1 / 2. "11 - 4" is the difference
of the two images' means.

| scene | mode 0 (mode 11 image) | mode 0 (mode 4 image) | mode 11 | mode 4 | 11 - 4 |
| --- | --- | --- | --- | --- | --- |
| bunny | 30317 / 30317 | 30316 / 30316 | 30417 / 30414 | 28589 / 28544 | +1849 |
| bunny, interleave=true | 32221 / 32225 | 32222 / 32222 | 32237 / 32238 | 28292 / 28287 | +3948 |
| cat | 18834 / 18803 | 18803 / 18822 | 18895 / 18895 | 18482 / 18482 | +413 |
| cat, interleave=true | 18746 / 18746 | 18747 / 18746 | 18836 / 18836 | 18427 / 18426 | +410 |

KiB read a frame, boots 1 / 2:

| scene | mode 0 (mode 11 image) | mode 0 (mode 4 image) | mode 11 | mode 4 | 11 - 4 |
| --- | --- | --- | --- | --- | --- |
| bunny | 45408 / 45408 | 45405 / 45405 | 45655 / 45656 | 45133 / 45095 | +542 |
| bunny, interleave=true | 49920 / 49926 | 49929 / 49929 | 49941 / 49944 | 44442 / 44441 | +5501 |
| cat | 21153 / 21123 | 21125 / 21136 | 21104 / 21105 | 20988 / 20991 | +115 |
| cat, interleave=true | 21002 / 21003 | 21003 / 21002 | 20991 / 20994 | 20898 / 20897 | +95 |

- One level: mode 0, which both images run, differs by at most 31 kcycles and
  30 KiB a scene over the four boots.
- The split alone makes the interleaved bunny read 5501 KiB more; with two
  streams it costs 542 KiB. At mode 4 the interleaved bunny reads less than
  the two-stream one, at modes 0 and 11 about 4300 to 4500 KiB more.
- Mode 11 against mode 0 (the literals' place alone) moves the interleaved
  bunny by 21 KiB and the two-stream bunny by 248 KiB at most.
- The interleaved cat's 95 KiB is not above the two-stream cat's 115 KiB. The
  host estimates of plan #629 are 208998 (bunny) and 43044 (cat) vertices and
  947k and 788k pixels a pass. An extra in proportion to the vertices would be
  about 1100 KiB on the cat, one in proportion to the pixels about 4600 KiB.
  Neither is there. Why the bunny has it and the cat does not is open.
