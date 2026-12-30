<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-mp2-glmark2-75c96f25-terrain-series: terrain frame by frame, five boots of one image

What ran: glmark2 from origin/main 75c96f25 (75c96f25e6b7eba2d1c982443ff420fc776f7c09),
board STM32MP257F-DK, plan #629 item terrain-series-run, issue #1281. Image sha256
`e210e7ffe06a7fb4e39a893090e645a396729b17811fc2a2778e3cd322be27b8`.

Build: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
(`-DYAKOGL_WERROR=ON`), plus

```
'-DCONFIG_GLMARK2_SIZE="800x600"' -DCONFIG_GLMARK2_FRAME_SERIES=y
-DCONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y -DCONFIG_GLMARK2_GC_LANE_Z_MODE=2
-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
-DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0xc0000000
-DCONFIG_YAKOGL_RAMLOG_SIZE=0x40000 -DCONFIG_YAKOGL_STM32MP2_SDLOG=y
'-DCONFIG_GLMARK2_ARGS="-b terrain -b terrain:bloom=false -b terrain:tilt-shift=false -b terrain:bloom=false:tilt-shift=false"'
```

Run: `tools/board-stm32mp2.sh install`, then for each boot
`MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=330 tools/board-stm32mp2.sh run <image> <logdir> series<n>`
(`BOARD_HOST` from the lease), then `uninstall`. The verdict lines:

```
board-stm32mp2.sh stm32mp257f-dk series1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:PERF back_after=151s resets=absent record=594b0c03,0062ffff,291effff,00000320 console=sdlog
board-stm32mp2.sh stm32mp257f-dk series2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:PERF back_after=149s resets=absent record=594b0c03,0066ffff,2901ffff,00000320 console=sdlog
board-stm32mp2.sh stm32mp257f-dk series3 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:PERF back_after=153s resets=absent record=594b0c03,0057ffff,290dffff,00000320 console=sdlog
board-stm32mp2.sh stm32mp257f-dk series4 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:PERF back_after=149s resets=absent record=594b0c03,0062ffff,28f3ffff,00000320 console=sdlog
board-stm32mp2.sh stm32mp257f-dk series5 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:PERF back_after=138s resets=absent record=594b0c03,006bffff,28e3ffff,00000320 console=sdlog
```

`cases.tsv` puts a frame on the slow side when its busy time is 250 ms or more
(arm=off) or 220 ms or more (arm=on). The first series entry of a scene is left
out: no kick of the scene has finished in it. A kick's busy time is counted
when it finishes, so it can stand in the neighbouring entry. PERF page 3's
values are means over a scene, not values of one frame.

Pictures: each variant of each arm was looked at once, in boot 1, on NanoKVM
frames of the HDMI output (1920x1080, the window its top left 800x600). A
request returns the frame captured at the request before it; each frame was
assigned to its scene by that and by its look (blurred near and far ground:
tilt-shift; the brighter sky: bloom). All eight are right: whole hills, no
speckle, no tears.
