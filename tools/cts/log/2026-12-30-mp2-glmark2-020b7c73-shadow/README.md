<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-mp2-glmark2-020b7c73-shadow

The glmark2 shadow scene on the STM32MP257F-DK (GCNANOULTRA31_VIP2), alone in
its image, two boots (plan #629, item shadow-scene-check, issue #1281).

- Commit: `020b7c73` (`020b7c735dee6e13ca6c1780bc9b54a1457fdfb8`), the commit that breaks the picture (owned tiled storage on by default).
- **By eye, both boots, dump and KVM alike: wrong: the horse smooth, the floor covered with dark tile-shaped blocks, no horse shadow.**
- Image: `zephyr.bin` sha256 `b8314a96b46d6458926e4e645226184b53506da75c71089dad11833073e108b9`, built from that commit with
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
| 1 | 122275 | 23147 | 352 | 2205 | `e7749236` |
| 2 | 122275 | 23147 | 352 | 2205 | `e7749236` |

Verdict lines, as the runner printed them:

```
board-stm32mp2.sh stm32mp257f-dk 020b7c73-b1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:GLMARK2 back_after=239s resets=absent record=594b1201,fc3f0003,6104003f,00258320 console=sdlog
board-stm32mp2.sh stm32mp257f-dk 020b7c73-b2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:GLMARK2 back_after=230s resets=absent record=594b1201,fc3f0003,6104003f,00258320 console=sdlog
```

Session (UTC): 2026-12-30 19:50:41 to 2026-12-30 19:55:18 for boot 1, 2026-12-30 20:13:35 to 2026-12-30 20:18:02 for boot 2. GPU resets 0, GL
errors 0, refused draws 0 in both.
