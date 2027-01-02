<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: the module counters stay at 0 with the GPU's clock gating off

Plan #629 item counters-run, issues #7 and #1281. Measured on the
STM32MP257F-DK, GPU core 800 MHz, HDMI at 1920x1080, window 800x600.

**Result: clock gating is refuted as the reason why `mc`, `sh` and `tx` read
0.** They are 0 in all 144 kicks with the gating as the driver leaves it, with
module clock gating off, and with the pulse eater off too. So the client that
reads the extra bytes of a slow terrain kick cannot be named with these
counters, and the terrain images (part 2 of the item) were not run.

## What ran

- Commit: origin/main `fb9ef4ff` (full sha in `slice.txt`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the build's modules, glmark2
  `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_KICK_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES_SET_SH1=y
  '-DCONFIG_GLMARK2_ARGS="-b refract:nframes=48"'` and one choice each. The
  last two columns are the registers read back at the scene's start.

| image | choice | `zephyr.bin` sha256 | 0x100 | 0x10C |
| --- | --- | --- | --- | --- |
| sh1-gated | `CONFIG_GLMARK2_KICK_SERIES_GATED=y` | `a31b7a356f2bdc56bf1520ceb90f37829fd39a3aa5c295865a251241aa0f67ae` | not logged | not logged |
| sh1-mod | `CONFIG_GLMARK2_KICK_SERIES_MODULE_GATING_OFF=y` | `fe2bbf7d9dee08975bd387330654fbdb7495cd3fb0aa8032867852aa61f1ca0c` | `0x00140020` | `0x015d0880` |
| sh1-pulse | `CONFIG_GLMARK2_KICK_SERIES_PULSE_EATER_OFF=y` | `9b72f39ee4cb1bb32d309709c92ef8381ae9b8c9fd1255911e12c9a954b26348` | `0x00140020` | `0x015c0880` |

- After the scene both ungated images log `perf ungate: mode 0:
  100=0x00140021 10c=0x015d0880`: bit 0 of 0x100 is the module gating and bit
  16 of 0x10C the pulse eater, so each was off in the scene as intended.
- Run, one session an image from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 1 --image-name glmark2
  --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <image>/zephyr/zephyr.bin` (`BOARD_HOST` from the lease, `MP2_SUDO` empty).
  Each of the three sessions printed:

```
boot 1: boots left 0, image yes, end yes, linux no
boot 2: boots left -, image no, end no, linux yes
verdict: ok (2 cycle(s))
VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
mp2s-session: PASS
```

Each boot: `glmark2: PASS`, GPU resets 0, GL errors 0. Each scene stored its
144 kicks, left none out, and no kick shared a reading. No KVM picture was
taken. The date is the host's (UTC).

## Refract's mipmap kick against what it must do

The second kick of a frame (`n=1`) draws levels 1 to 10 of a 1600x1200 RGBA8
texture, each from the level before. By arithmetic it covers 639939 pixels and
reads levels 0 to 9, 2559938 texels or 10.24 MB. Medians over frames 1 to 47:

| | must be | sh1-gated | sh1-mod | sh1-pulse |
| --- | --- | --- | --- | --- |
| `ra`, quads after early depth | 160 thousand | 160621 | 160607 | 160606 |
| four times `ra` | 640 thousand | 642484 | 642428 | 642424 |
| `sh`, rendered pixels | 640 thousand | **0** | **0** | **0** |
| `tx`, texture reads in 8 bytes | 1.28 million if the name is right | **0** | **0** | **0** |
| `mc`, SH1 read bandwidth | not known: one client's part of `rd` | **0** | **0** | **0** |
| `rd`, bytes at 16 a count | at least 10.24 MB | 10622912 | 10622976 | 10622912 |
| `rb`, read bursts (0x58) | - | not read | 664195 | 664188 |
| `rl`, read lasts (0x60) | - | not read | 166055 | 166056 |

`sh` and `tx` decide it: this kick cannot draw without rendering pixels and
reading texels. `mc` alone would not, because this client may read nothing
here. All three are 0 in the other two kicks of every frame as well.

## The units

Ratios are over frames 1 to 47 of the two ungated images.

- **`rd` (0x40): 16 bytes a count.** At 8 the kick would have read 5.31 MB, half
  of what its texels need; at 16 it is 1.04 times that.
- **`rb` (0x58, "read bursts"): 16 bytes a count, the same as `rd`'s.** `rd / rb`
  is 15.99 to 16.00 in every kick of both images. It follows the data, not a
  number of bursts, and adds nothing to `rd`.
- **`rl` (0x60, "read lasts"): by its name one a burst, which has no fixed
  size.** `rd / rl` is
  64.0 bytes in the mipmap kick, 86.0 to 87.5 in the first and 71.3 to 71.9 in the
  third: four beats a burst when only textures are read, longer ones besides in
  the others.
- **`ra`: one a quad of four pixels** after early depth.
- **`sh`, `tx`, `mc`: no unit can be given**, they never counted.

## Busy cycles with the gating off

Median of `cyc - idle` in thousands, and the change against sh1-gated, frame by
frame (47 pairs a kick):

| kick | sh1-gated | sh1-mod | change: median (range) | sh1-pulse | change: median (range) |
| --- | --- | --- | --- | --- | --- |
| `n=0`, model into 1600x1200 | 14537 | 14568 | +0.07 % (-0.35 to +0.61) | 14561 | +0.07 % (-0.36 to +0.58) |
| `n=1`, mipmap levels | 2088 | 2088 | +0.01 % (-0.93 to +0.68) | 2088 | -0.06 % (-1.23 to +0.80) |
| `n=2`, model into the window | 15261 | 15273 | +0.13 % (-0.19 to +0.49) | 15276 | +0.10 % (-0.17 to +0.44) |

The model turns with the clock, so a frame's angle is not quite the same in
two boots. Ungating does not change the timing by more than that. Each kick's
slot, stream, arena, programs, target and draws are the same in all three
images.

## What is left for the zeros

- Not the gating of 0x100 bit 0 or 0x10C bit 16 (this slice).
- Not the debug registers being off: 0x000 is logged as `0x00070100` after the
  reset, with DISABLE_DEBUG_REGISTERS (bit 11) clear. It was not read again in
  the scene.
- For `tx`, not a select word that never arrives: `tx` and `ra` are chosen by
  one write to 0x474, and `ra` counts what it was asked to.
- Open: whether this GPU has these counters at the addresses of the older
  parts at all, and whether they need a shader core or pixel pipe to be chosen
  first (bits 20 to 23 of 0x000 are 0 here). Nothing in this record says
  which. Only signal set SH1 ran; SH0, MMU and FE read nothing either with the
  gating on (`2027-01-01-mp2-glmark2-b691634a-refract-kicks`).
