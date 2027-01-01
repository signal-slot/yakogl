<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2 refract with three models, with and without the vertex split

Plan #629 item refract-model-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080, window 800x600 scanned in place.

## What ran

- Commit: origin/main `63870f77` (`63870f774316e9d96e9ead31196ebc4218cd2cbd`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Image: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus
  `'-DCONFIG_GLMARK2_SIZE="800x600"' -DCONFIG_GLMARK2_GC_LANE_Z_MODE_AB=y
  -DCONFIG_GLMARK2_GC_LANE_Z_MODE=4 -DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  '-DCONFIG_GLMARK2_ARGS="-b refract -b refract:interleave=true -b refract:model=cat -b refract:model=cube"'`;
  `zephyr.bin` sha256 `89afe9169e9f2d5e7f7b156bed6864afff55e212045eeccac8c226556e0b0687`.
- Run: one session, three boots of that image from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 3 --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin`
  (`BOARD_HOST` from the lease). Within a boot the order is always the four
  scenes at mode 0, then the four at mode 4.

The driver gives one verdict for the session; its console watch has a line for
each boot:

```
boot 1: boots left 2, image yes, end yes, linux no
boot 2: boots left 1, image yes, end yes, linux no
boot 3: boots left 0, image yes, end yes, linux no
boot 4: boots left -, image no, end no, linux yes
verdict: ok (4 cycle(s))
VERDICT: PASS 3 image boot(s) then Linux, 4 boot(s) in the record
mp2s-session: PASS
```

Each boot: `glmark2: PASS`, GPU resets 0, GL errors 0, draws refused 0.
The date is the host's (UTC); the board's clock read 2026-12-30.

Pictures: every scene of both arms was looked at in boot 1 on NanoKVM frames of
the HDMI output. A request returns the frame captured at the request before
it, and each frame was given to its scene by that. All eight are right: whole
models, no speckle, no missing triangles.

## Readings

Busy kcycles a frame (total - idle) and KiB read a frame, boots 1 / 2 / 3:

| scene | mode 0 busy | mode 4 busy | mode 0 read | mode 4 read |
| --- | --- | --- | --- | --- |
| bunny | 30316 / 30317 / 30317 | 28592 / 28587 / 28551 | 45406 / 45404 / 45407 | 45130 / 45136 / 45099 |
| bunny, interleave=true | 32209 / 32207 / 32212 | 28300 / 28299 / 28300 | 49908 / 49913 / 49911 | 44463 / 44461 / 44452 |
| cat | 18803 / 18803 / 18803 | 18482 / 18482 / 18482 | 21122 / 21124 / 21124 | 20985 / 20990 / 20985 |
| cube | 19986 / 19986 / 19986 | 20037 / 20037 / 20037 | 14864 / 14864 / 14865 | 14887 / 14886 / 14886 |

- Mode 4, bunny minus cat is 35 % of the bunny in every boot, and the cat costs
  65 % of the bunny with a fifth of its vertices. The cube, with 36 vertices,
  costs 70 %. If all of bunny minus cat were vertex and triangle work, it
  would be at most 45 % of the bunny (linear in the vertices).
- busy = fixed + a * vertices + b * pixels, solved for the three models (three
  unknowns, three readings: nothing is left over to check it) with the host
  estimates of 208998, 43044 and 36 vertices a pass and 947k, 788k and 2096k
  pixels: at mode 4 about 58 cycles a vertex, 3.1 cycles a pixel and
  13.5 Mcycles fixed, so 42 %, 10 % and 47 % of the bunny.
- Mode 0 minus mode 4, busy: bunny 1724 / 1730 / 1766, cat 321 in each boot,
  cube -51 in each boot, about 8 cycles a vertex. Interleaved bunny: 3909 /
  3908 / 3912.
- Mode 0 minus mode 4, read: bunny 276 / 268 / 308, cat 137 / 134 / 139, cube
  -23 / -22 / -21. Interleaved bunny: 5445 / 5452 / 5459.
- interleave=true at mode 4: 292 / 288 / 251 kcycles and 667 / 675 / 647 KiB
  less than two streams. At mode 0: 1893 / 1890 / 1895 kcycles and 4502 /
  4509 / 4504 KiB more.
- One level: no scene and arm moves by more than 41 kcycles between the boots.

Mode 0 here is not the mode 0 of the slices at `60ad6e9c` and `08ae0984`:
`1a28d2f91` took the dot-product lowering and the vertex output split out of
the ST profile. Mode 4 differs from mode 0 in the place of the wide-mask
integer literals as well as in the vertex split.
