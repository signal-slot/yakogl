<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-mp2-glmark2-08ae0984-shadow

The glmark2 shadow scene on the STM32MP257F-DK (GCNANOULTRA31_VIP2), alone in
its image, two boots (plan #629, item shadow-scene-check, issue #1281).

- Commit: `08ae0984` (`08ae09841559145e72fae90cbd026cc87edb5bc8`), the commit of the vssplit slices, where the speckles were first seen.
- **By eye, both boots, dump and KVM alike: wrong: the horse smooth, the floor covered with dark tile-shaped blocks, no horse shadow.**
- Image: `zephyr.bin` sha256 `a058247104a6c3cdbd8e247e8dc30a7898bfdf0884425b8ab15ecb231e478449`, built from that commit with
  `-DYAKOGL_WERROR=ON`, `CONFIG_GLMARK2_SIZE="800x600"`,
  `CONFIG_GLMARK2_ARGS="-b shadow"`, `CONFIG_GLMARK2_FRAME_DUMP=y`, the lane-z
  profile at its default. For the console: `CONFIG_YAKOGL_RAMLOG=y` (0x240000
  bytes at 0xc0000000, outside the GPU's carve-out) and
  `CONFIG_YAKOGL_STM32MP2_SDLOG=y`.
- Run: `tools/board-stm32mp2.sh run` with `MP2_NO_CONSOLE=1 MP2_SDLOG=1
  RUN_BOUND=330 RETURN_BOUND=180`. The console text came back through the card.
- Dump: `tools/cts/glmark2-fb.py` found 600 of 600 rows good in each boot, and
  the frame crc32 and the picture value agree. The rows are left out of the
  console files here.
- KVM: the second of two NanoKVM screenshots (1920x1080, the window its top
  left 800x600), taken while the image sent its dump and held its last frame.

The floor, measured in the dump. Grey 76 is the lit floor and 38 the shadowed
one. Islands are 4-connected areas darker than 60 % of the floor's grey that
touch it and do not reach the picture's edge:

| boot | lit px | shadowed px | islands | largest | frame crc32 |
| --- | --- | --- | --- | --- | --- |
| 1 | 122279 | 23151 | 353 | 2205 | `22c88789` |
| 2 | 122279 | 23151 | 353 | 2205 | `22c88789` |

Verdict lines, as the runner printed them:

```
board-stm32mp2.sh stm32mp257f-dk 08ae0984-b1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:GLMARK2 back_after=243s resets=absent record=594b1201,fc3f0003,6104003f,00258320 console=sdlog
board-stm32mp2.sh stm32mp257f-dk 08ae0984-b2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:GLMARK2 back_after=227s resets=absent record=594b1201,fc3f0003,6104003f,00258320 console=sdlog
```

Session (UTC): 2026-12-30 19:34:53 to 2026-12-30 19:39:41 for boot 1, 2026-12-30 20:22:43 to 2026-12-30 20:27:07 for boot 2. GPU resets 0, GL
errors 0, refused draws 0 in both.
