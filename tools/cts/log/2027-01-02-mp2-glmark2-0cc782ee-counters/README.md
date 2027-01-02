<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: SH1's module counters stay at 0 with the GPU's clock gating off

Plan #629 item counters-run, issues #7 and #1281. Measured on the
STM32MP257F-DK, GPU core 800 MHz, HDMI at 1920x1080, window 800x600.

**Result: clock gating is refuted as the reason why `mc`, `sh` and `tx` of
signal set SH1 read 0.** They are 0 in all 144 kicks with the gating as the
driver leaves it, with module clock gating off, and with the pulse eater off
too. `sh` and `tx` must count in refract's mipmap kick, so they do not work on
this GPU as the image reads them. The item stops there by its own rule: its
part 2, terrain with each of the four sets ungated, was not run, and the client
that reads the extra bytes of a slow terrain kick is not named.

## What ran

- Commit: origin/main `0cc782ee` (full sha in `slice.txt`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the build's modules, glmark2
  `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`) plus `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_KICK_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES_SET_SH1=y
  '-DCONFIG_GLMARK2_ARGS="-b refract:nframes=48"'` and one choice each. The
  last two columns are the registers read back at the scene's start.

| image | choice | `zephyr.bin` sha256 | 0x100 | 0x10C |
| --- | --- | --- | --- | --- |
| sh1-gated | `CONFIG_GLMARK2_KICK_SERIES_GATED=y` | `b4f53ce8eae9eb7233fd2969272aa841902873afe8424a4ee40d7c4eede76c80` | not logged | not logged |
| sh1-mod | `CONFIG_GLMARK2_KICK_SERIES_MODULE_GATING_OFF=y` | `9ce7be55233fdcf25b0d67ba05a2759f2b86c9419827cc381d882e9ff20f1801` | `0x00140020` | `0x015d0880` |
| sh1-pulse | `CONFIG_GLMARK2_KICK_SERIES_PULSE_EATER_OFF=y` | `3c858ceb9d5dd20dce85136d0db957027fc27aa6b3638e6f60d439f3383a00b2` | `0x00140020` | `0x015c0880` |

- After the scene both ungated images log `perf ungate: mode 0:
  100=0x00140021 10c=0x015d0880`: bit 0 of 0x100 is the module gating and bit
  16 of 0x10C the pulse eater, so each was off in the scene as intended.
- Run, one session an image from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 1 --image-name glmark2
  --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <image>/zephyr/zephyr.bin` (`BOARD_HOST` from the lease, `MP2_SUDO` empty).
  Each of the three printed `verdict: ok (2 cycle(s))`, `VERDICT: PASS 1 image
  boot(s) then Linux, 2 boot(s) in the record` and `mp2s-session: PASS`.
  `sessions.txt` has these lines, the steps, and the environment and `/boot`
  found as they were before.

Each boot: `glmark2: PASS`, GPU resets 0, GL errors 0. Each scene stored its
144 kicks, left none out, and no kick shared a reading. No KVM picture was
taken. The date is the host's (UTC).

## Refract's mipmap kick against what it must do

The second kick of a frame (`n=1`) draws levels 1 to 10 of a 1600x1200 RGBA8
texture, each from the level before. By arithmetic it covers 639939 pixels and
reads levels 0 to 9, 2559938 texels or 10.24 MB. Medians over frames 1 to 47:

| | must be | sh1-gated | sh1-mod | sh1-pulse |
| --- | --- | --- | --- | --- |
| `ra`, quads after early depth | 160 thousand | 160615 | 160611 | 160612 |
| four times `ra` | 640 thousand | 642460 | 642444 | 642448 |
| `sh`, rendered pixels | 640 thousand | **0** | **0** | **0** |
| `tx`, texture reads in 8 bytes | 1.28 million if the name is right | **0** | **0** | **0** |
| `mc`, SH1 read bandwidth | not known: one client's part of `rd` | **0** | **0** | **0** |
| `rd`, bytes at 16 a count | at least 10.24 MB | 10622912 | 10622912 | 10622912 |
| `rb`, read bursts (0x58) | - | not read | 664200 | 664188 |
| `rl`, read lasts (0x60) | - | not read | 166055 | 166055 |

`sh` and `tx` decide it: this kick cannot draw without rendering pixels and
reading texels. `mc` alone would not, because this client may read nothing
here. All three are 0 in the other two kicks of every frame as well.

## The units

Ratios are over frames 1 to 47 of the two ungated images.

- **`rd` (0x40): 16 bytes a count.** At 8 the kick would have read 5.31 MB, half
  of what its texels need; at 16 it is 1.04 times that.
- **`rb` (0x58, "read bursts"): 16 bytes a count, the same as `rd`'s.** `rd / rb`
  is 15.99 to 16.00 in every kick of both images. It follows the data, not a
  number of bursts, and adds nothing to `rd`. So 0x58 alone does not give the
  size of a count; the texels above do.
- **`rl` (0x60, "read lasts"): by its name one a burst, which has no fixed
  size.** `rd / rl` is 64.0 bytes in the mipmap kick, 86.0 to 87.5 in the first
  and 71.3 to 71.9 in the third: four beats a burst when mostly textures are
  read, longer ones besides in the others.
- **`ra`: one a quad of four pixels** after early depth.
- **`sh`, `tx` and SH1's `mc`: no unit can be given**, they never counted.

## Cycles with the gating off

Median of `cyc - idle` in thousands, and the change against sh1-gated, frame by
frame (47 pairs a kick):

| kick | sh1-gated | sh1-mod | change: median (range) | sh1-pulse | change: median (range) |
| --- | --- | --- | --- | --- | --- |
| `n=0`, model into 1600x1200 | 14550 | 14566 | +0.07 % (-0.27 to +0.69) | 14562 | +0.11 % (-0.21 to +0.72) |
| `n=1`, mipmap levels | 2090 | 2090 | -0.03 % (-0.79 to +0.74) | 2089 | -0.02 % (-1.08 to +0.55) |
| `n=2`, model into the window | 15266 | 15282 | +0.11 % (-0.10 to +0.37) | 15293 | +0.11 % (-0.14 to +0.40) |

`cyc` itself changes by the same amounts: the GPU is hardly ever idle in these
kicks. The model turns with the clock, so a frame's angle is not quite the same
in two boots. Ungating does not change the timing by more than that. Each
kick's slot, stream, arena, programs, target and draws are the same in all
three images.

## What is left for the zeros

- Not the gating of 0x100 bit 0 or 0x10C bit 16, for SH1's signals (this
  slice).
- Not the debug registers being off: 0x000 is logged as `0x00070100` after the
  reset, with DISABLE_DEBUG_REGISTERS (bit 11) clear. It was not read again in
  the scene.
- For `tx`, not a select register that is never written: `tx` and `ra` are both
  chosen in 0x474, and `ra` counts what it was asked to.
- Open: whether this GPU has these counters at the addresses of the older
  parts at all, and whether they need a shader core or pixel pipe to be chosen
  first (bits 20 to 23 of 0x000 are 0 here). Nothing in this record says which.
- Not run: SH0, MMU and FE with the gating off. What they read with it on is in
  `2027-01-01-mp2-glmark2-b691634a-refract-kicks`: `sh` and `tx` are 0 in all
  of them, and `mc` is 0 in MMU and FE. SH0's `mc` is **not** 0: 272 of the 432
  kicks of each of its two boots have a value, 12 to 17 in a frame's third kick
  and -17 to -12 in its first. A reading that goes down again is no sum of
  reads, and it is far too small for the megabytes those kicks read, so it
  names no client either; but something at 0x468 does move with that set.
