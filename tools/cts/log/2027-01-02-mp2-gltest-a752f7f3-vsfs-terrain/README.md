<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: bytes read per executed instruction in a draw of terrain's shape

Plan #629 item vsfs-terrain-run, issue #1281. Measured on the STM32MP257F-DK
(GCNANOULTRA31_VIP2, GPU core 800 MHz). gl_test case 262 `vsfscost`, only its
arms `terrain` (no texture) and `terraintex` (five texture reads a pixel), at
the profile's default: no state word is changed.

**Result.** Net of other traffic, a draw reads 4.7 to 10.7 bytes an executed
instruction in `terrain` and 3.2 to 7.4 in `terraintex` (medians; the range is
how often the vertex program runs).

- **Terrain's fast first kick (K0) needs 4.1 to 4.8: refetched programs are
  enough to supply it.**
- **Its slow K0 needs about 52: not seen here.** The largest printed draw has
  11.9 at most. So this shape does not show that refetching can supply the slow
  K0. It does not rule it out either ("What this cannot say").

## What ran

- Commit: origin/main `a752f7f3` (in full in `slice.txt`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the modules.
- Image: `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35
  driver/samples/zephyr/gl_test -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh>
  -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON
  '-DCONFIG_GL_TEST_MP2_CASES="262,262,...,262"' (16 times)
  -DCONFIG_GL_TEST_MP2_VSFS_TERRAIN=y -DCONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`;
  `zephyr.bin` sha256
  `659853fa80a082c457e202a8eeda41b834365bf3cf7690ebd3b15aae905ba0dc`.
- Run, one session of two boots from the board's own microSD:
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
Each boot starts from a system reset and the driver's GPU reset. Afterwards the
board was in OpenSTLinux, its U-Boot environment and `/boot` as before. The
date is the host's (UTC).

A case run links both programs anew, draws once to warm up, then three counted
draws an arm, and prints **the fastest of the three**. That gives 32 printed
draws an arm.

## The unit, and terrain's K0 in it

One instruction of one vertex run, or of one 2x2 fragment quad. K0's figures are
from `2027-01-02-mp2-glmark2-6c04d9ea-terrain-usc` (bytes, the medians of
its first arms, which set no word) and `2027-01-01-mp2-glmark2-4bacbf3c-terrain-kicks`
(quads after early depth):

    393216 vertices x 83 = 32.64 M;  207700 quads x 118 = 24.51 M;  57.15 M in all
    slow K0  2969 to 3009 MB / 57.15 M = 52.0 to 52.7 bytes, all traffic included
    fast K0   234 to  275 MB / 57.15 M =  4.1 to  4.8 bytes, all traffic included

MB = 10^6 bytes. Counted for each of a quad's four pixels, every figure here
would be smaller; such a figure must not be compared with these.

## The arithmetic

Sizes as the image prints them. The vertex program runs between once a vertex
(129 x 65 = 8385) and once an index (8192 x 6 = 49152). The counter `ra_quads`
reads 16384 in every draw: one quad a triangle, one covered pixel in each.

| instructions | terrain (82, 118) | terraintex (82, 117) |
| --- | ---: | ---: |
| vertex, 8385 runs | 687570 | 687570 |
| vertex, 49152 runs | 4030464 | 4030464 |
| fragment, 16384 quads | 1933312 | 1916928 |
| sum, fewest / most | 2620882 / 5963776 | 2604498 / 5947392 |

| other reads, bytes, estimated | terrain | terraintex |
| --- | ---: | ---: |
| vertices, 8385 x 12 | 100620 | 100620 |
| indices, 49152 x 2 | 98304 | 98304 |
| colour, 16384 x 4, if the target is read at all | 65536 | 65536 |
| depth (no depth buffer) | 0 | 0 |
| texture, 5461 texels x 4, read once | 0 | 21844 |
| sum | 264460 | 286304 |

| bytes a draw, both boots | terrain | terraintex |
| --- | ---: | ---: |
| read, median of 32 | 28397056 | 19440896 |
| net, median | 28132596 | 19154592 |
| **net an instruction, most / fewest instructions** | **4.72 / 10.73** | **3.22 / 7.35** |
| read, smallest / largest | 24958720 / 31521536 | 17995360 / 20907392 |
| net an instruction, smallest draw | 4.14 / 9.42 | 2.98 / 6.80 |
| net an instruction, largest draw | 5.24 / 11.93 | 3.47 / 7.92 |
| 50 bytes an instruction would be | 131 to 298 MB | 130 to 297 MB |

- **Most of it must be the program in `terrain`.** Even if every index cost a
  64-byte read for itself and one for its vertex (6.3 MB) and every quad one of
  the target (1.0 MB), 17.6 MB of the smallest draw stay unexplained. The arm
  has no texture and no uniform block. The counter does not name the client, so
  this is by exclusion.
- In `terraintex` the same bound does not hold: a texture cache that missed on
  every read could fetch more than the whole draw reads. That it reads less than
  `terrain` speaks against it.
- An instruction is 16 bytes, so 52 bytes means each is fetched more than three
  times over for every run; here it is less than once.

## The repetitions

One group, not two, in both boots:

| arm | boot | busy us, min / median / max | MB read, min / median / max |
| --- | --- | --- | --- |
| terrain | 1 | 7346 / 7594 / 7820 | 26.4 / 28.9 / 31.5 |
| terrain | 2 | 7212 / 7506.5 / 7710 | 25.0 / 28.1 / 30.3 |
| terraintex | 1 | 6661 / 6805 / 6961 | 18.3 / 19.5 / 20.9 |
| terraintex | 2 | 6631 / 6796 / 6898 | 18.0 / 19.4 / 20.6 |

Time follows the bytes: 3.78 Mcycles + 0.079 cycles a byte (`terrain`, r 0.99),
3.79 + 0.084 (`terraintex`, r 0.99). Between terrain's fast and slow K0 it is
about 0.106.

## The prediction, written before the boots

In short: about 50 bytes an instruction (130 to 300 MB a draw) means refetching
can supply the slow K0; about 4 (10 to 24 MB), only the fast one; two groups,
both; a few hundred KB, neither. `terraintex` came out as the second; `terrain` is a little above
its upper end, and far from the first.

## What this cannot say

- **A slow draw may have been hidden.** Only the fastest of three draws is
  printed. Terrain's slow K0s come every 2nd or 4th frame in some scenes; such a
  pattern would leave a fast draw in every three. What is excluded is three slow
  draws in a row, in all 64 printed lines.
- **The shape is not terrain's own.** Terrain draws without indices (every
  vertex runs), eight times the quads, with two textures read in the vertex
  program, and with a depth buffer.
- The instruction counts assume that no instruction is skipped or run twice.

Seen beside it: the `ra_*` counters read right (16384 pixels, quads and
primitives in all 64 lines); `sh_*` reads 0 and `pe_*` no usable number.

## Consoles

`console-boot1.txt`, `console-boot2.txt`; `cases.tsv` has each boot and
repetition with both arms' figures.
