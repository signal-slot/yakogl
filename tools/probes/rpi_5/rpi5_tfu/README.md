<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# rpi5_tfu

Does the Raspberry Pi 5's V3D 7.1.10 run a TFU (texture formatting unit)
job? Its `HUB_IDENT1` is `0x00081117`, with bit 17 clear, which Linux's
debugfs reads as `TFU: no` (`tools/v3d/pi5/v3d_ident.txt`). The Pi 4's word,
`0x000e1124`, has the bit set, and its TFU works. Nothing in the tree says
whether the bit means "TFU present" on 7.x. `driver/src/v3d/v3d_hw.c`
(`v3d_tfu_run`) and `src/osal/zephyr_v3d.c` refuse a TFU job on it. This
probe runs one 7.1 TFU mip-chain job and reads the result back (case T).
Roadmap P10, ROADMAP stage 5 (issue #7).

The TFU runs. Case T gives it a level 0 that the CPU tiled, so it does not
say whether the TFU can write level 0 itself. Cases A1 to A7 and B1 ask that
(issue #34069): a render target is raster on 7.1, and today the CPU tiles it
before a draw samples it.

```sh
west build -p always -b rpi_5 -d build/rpi5_tfu yakogl/tools/probes/rpi_5/rpi5_tfu -- -DYAKOGL_WERROR=ON
```

Run it with `tools/board.sh pi5 run build/rpi5_tfu/zephyr/zephyr.bin <logs>`.

`src/main.c` has the board's side and case T. `src/tile_core.c` has the other
cases: the job words, the expected bytes, the comparison and the verdicts.
`test/run.sh` runs that file on the host against a model TFU that fails in
different ways.

The configuration and the board overlay are `rpi5_clear`'s: `CMakeLists.txt`
merges `../rpi5_clear/prj.conf` before this directory's `prj.conf` (room for
the larger buffers), and uses `../rpi5_clear/boards/rpi_5.overlay`.

The driver files it compiles are `v3d_hw.c` (power-on, identity, MMU), `v3d_tex.c` with `v3d_tiling_mesa.c`
(Mesa's level layout and texel tiling) and `v3d_tfu71.c` (the 7.1 TFU fill).
It uses them without changing them.

## Case T: the mip chain

- **M1** (as `rpi5_clear`): the mailbox switches the V3D clock, then
  `v3d_power_on` and `v3d_identify` run. The probe prints `HUB_IDENT0..3`,
  `CTL_IDENT0..2` and `MMU_DEBUG_INFO` raw, then `HUB_IDENT1` with its bit 17
  and `HUB_IDENT3`. Before anything is written there, it reads the 7.1 TFU
  block's `CS` (0x700) and `SU` (0x704).
- **M2** (as `rpi5_clear`): one page table over the probe's statics, then
  `v3d_mmu_init`.
- **T1**: a 64x64 RGBA8 raster source holds a pattern in which every channel
  moves with x or y: R = 4x+2, G = 4y+1, B = 4(x^y), A = 255-2(x+y). The
  texture is laid out with `v3d_tex_layout(64, 64, 7, 4)`, which is Mesa's
  `v3d_setup_slices` for a sampled 64x64 RGBA8 texture with 7 levels:

  | Level | Offset | Tiling |
  |---|---|---|
  | 0 | 0x2000 | UIF_NO_XOR, padded height 64 |
  | 1 | 0x1000 | UIF_NO_XOR |
  | 2 | 0xc00 | UBLINEAR_2 |
  | 3 | 0xb00 | UBLINEAR_1 |
  | 4 to 6 | 0xac0, 0xa80, 0xa40 | LINEARTILE |

  The whole image is 24 KiB, in a 32 KiB buffer. The CPU fills the buffer
  with the sentinel `0xa5` and then tiles level 0 into it, as
  `glTexImage2D` does before `glGenerateMipmap`.
- **T2**: one TFU job, packed by `v3d_tfu71_pack` (Mesa's `v3dX(tfu)` for
  7.1):
  - In: the raster source (`ICFG` input format raster, data type RGBA8, `IIS`
    64 texels).
  - Out: the texture's level 0 (`IOA`), with `IOC` = DIMTW, NUMMM 6, output
    format UIF_NO_XOR and stride 8 UIF blocks. That is `0x00086061`, the
    value of Mesa's own job in `tools/v3d/pi5/gl_mipgen.stdout`. Mesa's
    source is the UIF level 0 in place, so its `ICFG` and `IIS` differ from
    ours.

  The registers are written in the order of
  `driver/docs/rpi5-v3d71-facts.md` section 7 (Linux's `v3d_tfu_job_run`):
  `IIA`, `IIS`, `ICA`, `IUA`, `IOA`, `IOC`, `IOS`, `COEF0..3`, and `ICFG`
  last, with its IOC bit (bit 0). The `ICFG` write starts the job.

  The probe then polls the hub's `INT_STS` and `TFU_CS` without a pause, for
  200 ms at most, and takes the time from the CPU's 54 MHz counter. The job is
  done on `TFUC` (hub bit 1), or when `CS`'s conversion counter has moved and
  `BUSY` is clear. A hub MMU bit ends the wait as a fault.
- **T3**: the texture is invalidated in the CPU's cache, then each level is
  untiled with the same layout (`v3d_tex_load_box`) and checked:
  - Level 0 must equal the pattern. DIMTW tells the TFU not to write the
    base level; if it writes it anyway, the texels must be the same.
  - Levels 1 to 6 must be within **2 per channel** of a 2x2 box filter,
    `(a+b+c+d+2)/4`, computed on the CPU from its own previous level (a side
    of 1 repeats its texel). The tolerance of 2 covers the TFU's rounding,
    or its building each level from its own previous one.
  - The bytes outside the levels (below level 6's offset, and past level
    0's end up to 32 KiB) must still be the sentinel.

  Each level's line also counts the pixels that still hold the sentinel,
  which shows a level the TFU did not write at all.

## Cases A1 to A7: level 0 from a raster image

Each case fills the whole destination buffer with a sentinel, runs one TFU job
from a raster source with no mip levels (`NUMMM` 0, `DIMTW` clear), and checks
every word of the buffer. It does this twice: with the data type R32F, which
Mesa uses to copy any 4-byte texel, and with RGBA8.

| Case | Size | What it adds |
|---|---|---|
| A1 | 64x64 | the plain case, UIF_NO_XOR |
| A2 | 256x256 | UIF_XOR |
| A3 | 800x600 | the time at a screen's size |
| A4 | 95x211 | sides that are no multiple of a block, and a padded height |
| A5 | 33x32, rows 34 texels apart | a pitch larger than the width |
| A6 | 16x4 | LINEARTILE |
| A7 | 64x64, source 4 bytes past a page | a source that is not aligned |

- **Expected bytes.** Mesa's `v3d_store_tiled_image` writes the same source
  into a second buffer with the same sentinel. Every texel must be equal.
- **Padding.** The slice also has words that hold no texel (A4 and A5). A
  TFU that writes whole blocks may change them. They belong to the texture and
  are never sampled, so they are counted and printed but are not a failure.
- **Outside the slice** nothing may change. 64 KiB before the image and at
  least 64 KiB after it are watched.
- **Pattern.** A texel's R, G and low B bits are its position. A and the high
  B bits make R32F's special values: signalling and quiet NaNs (among them
  alpha 255 with blue 128 or more) and denormals, in every case. The result
  line counts how many of the wrong texels are of these kinds.
- **Time.** Each case is timed. `CPU` is `v3d_tex_store_level`, which the
  driver uses; Mesa's tiler is beside it. Both read and write a Normal
  non-cacheable mapping, as the driver's images have (`src/osal/zephyr_v3d71.c`).
  The TFU's time runs from the `ICFG` write to the end of the job.

## Case B1: level 0 and the mips in one job

RGBA8, 64x64 and 800x600, with the whole mip chain. A reference job runs
first, in the form of case T: the CPU tiles level 0 and a `DIMTW` job makes the
levels after it. Then one job from the same raster source has `DIMTW` clear,
so it should write level 0 too. `v3d_tfu71_pack` always sets `DIMTW` when there
are mips, so the probe clears the bit in the packed `IOC`.

Level 0 must equal the CPU tiler's, every texel of the other levels must equal
the reference's, and nothing outside the levels may change. The two runs start
from different sentinels, so a level that neither job writes counts as wrong.

## What the answers mean

- **A1 to A7 pass as R32F:** the driver can copy level 0 as R32F, whatever the
  texel's format.
- **They pass as RGBA8 only:** the driver must use RGBA8.
- **A case from A4 to A7 fails:** that shape stays on the CPU.
- **A case from A1 to A3 fails in both types:** the TFU is not usable for
  this copy.
- **B1 passes:** a render target can get its level 0 and its mips from one job.
  If it fails, that takes two jobs.

The last line draws the first four conclusions itself (`level 0 copy: ...`).

Not covered: the UBLINEAR layouts, texels that are not 4 bytes, and sizes
above 800x600 (the page table maps 16 MiB).

## The caches and the resets

The caches are handled as in `rpi5_clear`. `CONFIG_CACHE_MANAGEMENT` is on,
the source and the destination are cleaned before a job, and the destination
is invalidated before the CPU reads it back.

A failed case does not stop the next one. After a timeout or an MMU fault the
job's registers are printed and `v3d_reset` turns the GPU off and on. If that
reset fails, no more jobs are started, and each case left says so.

## The console

First come the raw values of each step: `M1 ...`, `M2 ...`, `T1 ...` to
`T3 ...`, then for each job of the other cases a line `A1/R32F job: ...` with
its registers and a line with its counts. Each case has one verdict line. These
show the form; the numbers are made up:

```
v3d_tfu: T PASS (levels 0-6 checked, 0 px wrong: ...)
v3d_tfu: A1 64x64 pitch 64 source +0 UIF_NO_XOR: R32F PASS 1.000 us, RGBA8 PASS 1.000 us; CPU 1.000 us (Mesa's tiler 1.000 us)
v3d_tfu: A4 95x211 pitch 95 source +0 UIF_XOR: R32F FAIL (texels wrong), RGBA8 FAIL (timeout); CPU 1.000 us (Mesa's tiler 1.000 us)
v3d_tfu: B1 RGBA8 level 0 and mips in one job: 64x64 PASS 1.000 us, 800x600 FAIL (mips differ)
```

A case fails with `texels wrong`, `wrote outside`, `timeout`, `MMU fault`,
`level 0 wrong`, `mips differ` or `no reference chain`, or with the step that
went wrong (`layout`, `job refused`, `cache clean`, `cache invalidate`,
`the CPU tilers differ`, `not run: ...`).

The last line ends the run of `tools/board.sh pi5`, and is printed once:

```
v3d_tfu: PASS|FAIL (T PASS; A as R32F 6 of 7, as RGBA8 6 of 7; B1 1 of 2; level 0 copy: R32F, on the CPU: A4; HUB_IDENT1 0x00081117 bit 17 0)
```

It says PASS only when every case passed in every form. A FAIL may still be a
usable answer: read `level 0 copy`. When a step before the cases fails (`M1`,
`M2`), every case says `not run`, and the last line names the step.

Nothing runs afterwards. The board layer's PM watchdog
(`CONFIG_YAKOGL_RPI5_WDOG`, armed in the first `PRE_KERNEL_1` hook) resets
the SoC, and tryboot brings Linux back. A hang ends the same way, with the
last step line on the console.

## On the board (2026-11-21, case T only)

Built from origin/main `5857cc88` (image sha256 `0e963ee6`), run once with
`tools/board.sh pi5 run`: `rc=0 verdict=done boot_verdict=complete
result=legacy:v3d_tfu_pass resets=0 back_after=222s`; `get_throttled`
`0x0` before and after; the stock boot files were restored (cleanup line in
`meta.txt`).

```
v3d_tfu: PASS (levels 0-6 checked, 0 px wrong: level 0 exact, levels 1-6 (1365 px) within 2 of the 2x2 box (max 0); done by TFUC in 10 us; IOC 0x00086061; HUB_IDENT1 0x00081117 bit 17 0)
```

Raw identity words: `HUB_IDENT0..3 0x42554856 0x00081117 0x00001900
0x00020a10`, `CTL_IDENT0..2 0x07443356 0x81001431 0xc0078101`,
`MMU_DEBUG_INFO 0x20804664`. Job: `ICFG 0x00040000 IIA 0x00100000 IIS
0x00000040 IOC 0x00086061 IOA 0x00106000 IOS 0x00400040`, `TFUC` set
(`CVTCT 0 -> 1`). So the TFU works on 7.1.10 although its identity says
"TFU: no"; levels 1-6 matched the box filter exactly (max 0). Level 0
exact, 0 of 10816 bytes outside the levels changed.

## Limits

- Mesa's in-place UIF source (`ICFG` input format 6) is not tried.
- `ICA`, `IUA` and `COEF0..3` are 0, as Mesa's 7.1 fill leaves them.
- `get_throttled` is recorded by `tools/board.sh` in `meta.txt`.
