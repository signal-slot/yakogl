<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: case 262 draw by draw, no slow draw in any arm of terrain's shape

Plan #629 item gltest-defaults-run, part 2, issue #1281. Measured on the
STM32MP257F-DK (GCNANOULTRA31_VIP2, GPU core 800 MHz). gl_test case 262
`vsfscost`, only its three arms of terrain's shape, with a line for every draw.

**Result.**

- **No arm has slow and fast draws.** In 512 draws an arm the largest busy time
  is 1.20 (`terrain`), 1.12 (`terraintex`) and 1.04 times (`terrainvtf`) the
  smallest. Terrain's slow first kick (K0) takes about four times a fast one and
  reads about twelve times as much.
- **No period.** See "Period" below.
- **So case 262 does not reproduce terrain's slow K0s**, not even in
  `terrainvtf`, which has terrain's vertex count, no indices, vertex textures, a
  depth buffer and nearly the same number of executed instructions.
- **Bytes an executed instruction**, net of other reads, median (smallest to
  largest draw): `terrain` 8.9 (7.4 to 11.4), `terraintex` 6.2 (5.1 to 7.3),
  `terrainvtf` 11.2 (10.8 to 11.5). Terrain's own K0 in the same unit: 4.1 to
  4.8 fast, 52 slow, all traffic included.

## What ran

- Commit: origin/main `2c503749` (in full in `slice.txt`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1. It contains 30d815c7a (every draw printed, the new
  arm), d4e1a783f (two MMU setup words by default) and bb5086502 (the back end's
  own programs on 256 bytes).
- Image: `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35
  driver/samples/zephyr/gl_test -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh>
  -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON
  '-DCONFIG_GL_TEST_MP2_CASES="262,262,...,262"' (16 times)
  -DCONFIG_GL_TEST_MP2_VSFS_TERRAIN=y -DCONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`;
  `zephyr.bin` sha256
  `81cf32dc0e07ef8279fcd79aabee84d01ee4a7495779ec6042094fe4fb8a2477`.
- Run, one session of two counted boots from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2 --image-line 'mp2:
  board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin`
  (`BOARD_HOST` from the lease, `MP2_SUDO` empty).

```
boot 1: boots left 1, image yes, end yes, linux no
boot 2: boots left 0, image yes, end yes, linux no
boot 3: boots left -, image no, end no, linux yes
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

Both boots end with `gl_test: PASS`, 0 of 16 cases failed, no draw refused.
A case run links its programs anew, draws each arm once to warm up (that draw is
not printed), then 16 times in a row: 16 runs x 16 draws x 2 boots = 512 draws
an arm.

## Every draw

| arm | boot | busy us, min / median / max | MB read, min / median / max |
| --- | --- | --- | --- |
| terrain | 1 | 7213 / 7692.5 / 8577 | 25.3 / 29.6 / 37.6 |
| terrain | 2 | 7138 / 7693 / 8386 | 24.6 / 29.7 / 35.7 |
| terraintex | 1 | 6570 / 6904.5 / 7307 | 17.3 / 20.4 / 24.1 |
| terraintex | 2 | 6521 / 6900.5 / 7297 | 16.8 / 20.4 / 24.0 |
| terrainvtf | 1 | 133287 / 135854.5 / 137742 | 622.6 / 642.8 / 658.1 |
| terrainvtf | 2 | 133414 / 135915.5 / 138163 | 623.8 / 643.3 / 662.1 |

MB = 10^6 bytes. Sorted, neighbouring draws never differ by more than 3.3 % in
busy time or 5.3 % in bytes, so there is one group. Time follows the bytes:
3.67 Mcycles + 0.084 cycles a byte (`terrain`), 3.76 + 0.086 (`terraintex`),
47.6 + 0.095 (`terrainvtf`), r 0.99 in each.

**Period.** Within a run of 16 draws the correlation of a draw with the one 1 to
8 places later lies between -0.22 and +0.10 for busy time and bytes, in every
arm and boot. A slow draw every 2nd or 4th time would give a value near +1 at
that distance. The medians by draw number (0 to 15) show no position that is
slow in both boots either.

**Against the earlier slice** (`../2027-01-02-mp2-gltest-a752f7f3-vsfs-terrain/`),
which printed the fastest of three draws: the fastest of draws 0 to 2 here
reads 28.6 MB (`terrain`) and 19.5 MB (`terraintex`), medians, against 28.4 and
19.4 MB there. The defaults that changed between the two do not change this
draw.

## Executed instructions, now counted

The setup words make the shader counters count: `sh_*` read 0 in the earlier
slice. Their values are the same in all 32 lines of an arm:

| counter | terrain | terraintex | terrainvtf |
| --- | ---: | ---: | ---: |
| `ra_quads` | 16384 | 16384 | 196608 |
| `ra_px`, `sh_px` | 16384 | 16384 | 393216 |
| `sh_ps_inst` | 3866624 | 3833856 | 46006272 |
| `sh_vs_inst` | 676992 | 676992 | 16908288 |
| program sizes, vertex / fragment | 82 / 118 | 82 / 117 | 86 / 117 |

- `sh_ps_inst` is exactly 2 x quads x fragment instructions in all three arms,
  with one covered pixel a quad or two: it counts 2 a quad.
- `terrainvtf` has no indices, so each of its 393216 vertices runs once, and
  `sh_vs_inst` is exactly half of 393216 x 86: one count is two vertices. This
  unit is read from the numbers, not from a document.
- With it the two grid arms run their vertex program 2 x 676992 / 82 = **16512**
  times: 64 rows of cells x 2 x 129 vertices, so a vertex is reused along a row
  of cells but not in the next. The earlier slice could only bound this by 8385
  and 49152.

## The arithmetic

The unit is the earlier slice's: one instruction of one vertex run, or of one
2x2 fragment quad.

| instructions | terrain | terraintex | terrainvtf |
| --- | ---: | ---: | ---: |
| vertex | 16512 x 82 = 1353984 | 1353984 | 393216 x 86 = 33816576 |
| fragment | 16384 x 118 = 1933312 | 16384 x 117 = 1916928 | 196608 x 117 = 23003136 |
| sum | 3287296 | 3270912 | 56819712 |

| other reads, bytes, estimated | terrain | terraintex | terrainvtf |
| --- | ---: | ---: | ---: |
| vertices, 12 each, read once | 100620 | 100620 | 4718592 |
| indices | 98304 | 98304 | 0 |
| colour, 4 a pixel, if read at all | 65536 | 65536 | 1572864 |
| depth, 2 a pixel | 0 | 0 | 786432 |
| textures, each texel once | 0 | 21844 | 546132 |
| sum | 264460 | 286304 | 7624020 |

| bytes an instruction | terrain | terraintex | terrainvtf |
| --- | ---: | ---: | ---: |
| all traffic, median draw | 9.02 | 6.25 | 11.32 |
| **net, median draw** | **8.94** | **6.16** | **11.18** |
| net, smallest / largest draw | 7.39 / 11.36 | 5.06 / 7.27 | 10.82 / 11.52 |
| a draw at 52 bytes would read | 171 MB | 170 MB | 2955 MB |

Terrain's K0 executes 57.15 M instructions in this unit, `terrainvtf` 56.82 M.
Yet `terrainvtf` reads 643 MB a draw, K0 234 to 275 MB when fast and 2969 to
3009 MB when slow: it lies between the two, about 2.5 times the one and a fifth
of the other, and stays there.

## What this cannot say

- **Who reads the bytes.** That it is mostly the program is by exclusion and
  holds for `terrain` only (the earlier slice's bound). In `terrainvtf` a
  texture cache that missed on most reads could supply much of it.
- **Why terrain has slow K0s.** Not met here: glmark2's own programs, buffers
  and textures, the post-processing passes between two K0s, and the number of
  frames before them. Here one draw is repeated with nothing
  between, or only a clear (`terrainvtf`).
- The warm-up draw is not printed, so a slow first draw of an arm would not be
  seen.
- The `pe_*` counters still give no usable number.

## Consoles

`console-boot1.txt`, `console-boot2.txt`; `cases.tsv` has each boot and
repetition. Afterwards the board was in OpenSTLinux, its U-Boot environment and
`/boot` as before. The date is the host's (UTC).
