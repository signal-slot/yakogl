<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: does a long vertex program refetch its instructions, and do two cache words change it

Plan #629 item vsfs-ab-run, issue #1281. Measured on the STM32MP257F-DK
(GCNANOULTRA31_VIP2, GPU core 800 MHz). gl_test case 262 `vsfscost` under the
arms of the lane-z knob, two boots. It follows
`2026-12-30-mp2-gltest-1a28d2f9-vsout`, which found the cost and did not look
for its cause.

| candidate | verdict |
| --- | --- |
| 1. the program is read from memory again and again | **confirmed, but not on covered lines only** |
| 2. `GL_USC_CONTROL` (0x3884) = 0x20000 | **changes it much**, removes only part, makes some lines slower |
| 3. 0x008B8 = 0x330 | **no effect seen** |

0x3884 was set with 0x008B8 already at 0x330: `GL_USC_CONTROL` alone still
needs a boot of its own.

## What ran

- Commit: origin/main `b4363be9` (`b4363be9a8af...`, in full in `slice.txt`),
  clean tree; mode 8 writes 0x330 there; Zephyr `af17c0c8`, SDK 1.0.1, no
  hal_stm32 among the modules.
- Image: `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35
  driver/samples/zephyr/gl_test -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh>
  -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON
  '-DCONFIG_GL_TEST_MP2_CASES="262,182,189"' -DCONFIG_GL_TEST_MP2_LANE_Z_AB=y
  -DCONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`; `zephyr.bin` sha256
  `46bac55d628c86e1ceb1a24d308d2ca0e6eaab1a6ee21fc80f92594a99c47f15`.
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

**The image's own last word is not a pass.** Each boot ends with `gl_test:
FAIL the GPU was reset 134 time(s): a recovered hang, not a clean run`. All
134 are in the second arm (mode 5, the dual16 `SH_CONFIG`): every draw of case
262 with a covered pixel and no varyings hangs there (the five lines with 7
varyings ran), and case 182 fails. No other arm
has a reset. The lines that hung hold no measurement (`busy 0`); its
`Pass` for case 262 only says that no GL error was raised.

Afterwards the board was in OpenSTLinux, its U-Boot environment and `/boot` as
before, no `/boot/yakogl` (none was there before either). The date is the
host's (UTC).

## Reading the arms

Every boot runs 16 arms. Below, "arm 7 (9)" is the seventh arm, knob mode 9.

| arm | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| mode | 0 | 5 | 6 | 0 | 8 | 0 | 9 | 0 | 10 | 0 | 11 | 0 | 13 | 0 | 7 | 0 |

- The GPU keeps both words and mode 0 writes neither. 0x008B8 is 0x330 from arm
  5 on, both words hold the vendor's values from arm 7 on. Only arm 1 is clean:
  arm 4 follows mode 6's `PS_MSAA_CONFIG` and the GPU resets.
- Arms 1, 3 to 8, 10, 12, 14, 15 and 16 compile the same shaders.
- Some lines move between arms with no word written (`L` zero, `C40 r0` zero,
  `C40 r7 k0` zero). So a word has an effect here only where all arms after it
  are clear of all arms before it, in both boots.
- `rd` is the counter times 16; that unit is still under study. Ratios are safe.
- `zero` covers no pixel; `thin1` and `wide2` do. C10, C20, C40 are longer and
  longer vertex programs without uniform blocks, `L` is a long one with them,
  T a very short one. K is the length of the fragment program.

Every cell is boot 1 / boot 2. MB = 10^6 bytes.

## Candidate 1: the program is read again (arm 1, both boots)

| line | us | MB read |
| --- | ---: | ---: |
| C10 r0 k0 zero | 3088 / 3088 | 2.9 / 2.9 |
| C10 r0 k0 wide2 | 3360 / 3364 | 11.9 / 11.9 |
| C20 r0 k0 zero | 5755 / 5747 | 5.0 / 5.0 |
| C20 r0 k0 wide2 | 9251 / 8900 | 50.7 / 48.2 |
| C40 r0 k0 zero | 22609 / 14666 | 107.6 / 40.4 |
| C40 r0 k10 zero | 11080 / 11072 | 9.2 / 9.2 |
| C40 r0 k20 zero | 21475 / 11077 | 98.6 / 9.2 |
| C40 r0 k0 wide2 | 44992 / 45316 | 298.7 / 299.9 |
| C40 r0 k20 wide2 | 151582 / 151970 | 1008.9 / 1011.3 |
| L r0 k0 zero | 33888 / 34746 | 226.0 / 232.9 |
| L r0 k0 wide2 | 80195 / 79854 | 564.4 / 562.8 |
| T r0 k3 wide2 | 5331 / 5331 | 0.5 / 0.5 |
| T r0 k10 wide2 | 16534 / 16533 | 39.3 / 42.2 |
| T r0 k20 wide2 | 36491 / 36483 | 167.1 / 167.1 |

- The vertices and indices are 0.49 MB, and T with K 3 reads just that
  with pixels covered: the target is not read. The C programs read no texture
  and no uniform block. What is left to grow with their length is the program.
- With pixels covered and the one-instruction fragment program, C10, C20 and
  C40 read about 4, 10 and 32 times their uncovered lines (those of K 10).
  The time follows the bytes.
- **Not on covered lines only.** C40 without a pixel reads 9.2 MB on most
  lines and 40 to 260 MB on others, which change from arm to arm and boot to
  boot. `L` without varyings reads over 200 MB without a pixel in every arm that
  compiles the same shaders. T, a handful of vertex instructions, reads 167 MB with
  a long fragment program. Two programs that take turns make it worse, but
  one long program is enough.
- The covered lines of C40 and `L` with no fragment work read at 6 to 7 GB/s,
  though they compute different things: they seem to wait for memory.
- The counter does not name the GPU client, so "instructions" is by exclusion.

## Candidates 2 and 3: the two words

GPU busy us:

| line | arm 1 (0), clean | arm 4 (0) | arm 5 (8) | arm 6 (0) | arm 7 (9) | arm 8 (0) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| T r0 k20 wide2 | 36491 / 36483 | 36478 / 36499 | 36476 / 36452 | 36441 / 36460 | 36882 / 37031 | 38208 / 38297 |
| L r0 k0 zero | 33888 / 34746 | 91671 / 87734 | 33932 / 31754 | 90018 / 90893 | 63754 / 72689 | 90016 / 90330 |
| L r0 k0 thin1 | 79820 / 77029 | 92235 / 91155 | 79716 / 80581 | 91905 / 91938 | 9022 / 9389 | 9266 / 9884 |
| L r0 k0 wide2 | 80195 / 79854 | 92125 / 90892 | 82245 / 83819 | 91965 / 91831 | 9169 / 9198 | 9445 / 9668 |
| L r0 k20 wide2 | 146715 / 147127 | 150275 / 150298 | 146382 / 146991 | 149417 / 150777 | 117736 / 117121 | 117442 / 117467 |
| L r3 k0 zero | 37083 / 38678 | 91771 / 93866 | 37520 / 38402 | 92747 / 93507 | 8936 / 8939 | 9032 / 9034 |
| L r7 k0 wide2 | 122149 / 122315 | 121397 / 121182 | 121270 / 121229 | 121558 / 121311 | 13963 / 13959 | 13955 / 13947 |
| L r7 k10 wide2 | 176616 / 176505 | 181288 / 181395 | 181087 / 182520 | 181683 / 180703 | 104236 / 104027 | 134725 / 141795 |
| C10 r0 k20 wide2 | 53650 / 53228 | 54952 / 55076 | 53847 / 53994 | 54492 / 54814 | 49947 / 50088 | 52193 / 52166 |
| C20 r0 k20 wide2 | 83689 / 83781 | 86660 / 86212 | 84408 / 85036 | 85403 / 85135 | 73611 / 73775 | 76975 / 77519 |
| C40 r0 k0 zero | 22609 / 14666 | 11079 / 18875 | 11071 / 36856 | 30836 / 34692 | 31788 / 11069 | 24458 / 11074 |
| C40 r0 k0 wide2 | 44992 / 45316 | 46032 / 46018 | 46740 / 46330 | 43931 / 44710 | 45060 / 45327 | 45637 / 45581 |
| C40 r0 k10 wide2 | 98793 / 96673 | 102547 / 102088 | 99402 / 100686 | 101353 / 101966 | 80078 / 81172 | 83961 / 83275 |
| C40 r0 k20 wide2 | 151582 / 151970 | 157302 / 157817 | 152599 / 152982 | 156332 / 154796 | 132078 / 133352 | 137600 / 136811 |
| C40 r7 k10 wide2 | 226530 / 226985 | 235231 / 232359 | 231773 / 231847 | 234466 / 232475 | 97569 / 94693 | 126862 / 125977 |
| T r7 k0 zero | 1007 / 1007 | 1003 / 1003 | 1004 / 1005 | 1004 / 1003 | 1712 / 1712 | 1713 / 1713 |
| T r3 k0 zero | 668 / 669 | 669 / 668 | 669 / 669 | 669 / 669 | 761 / 762 | 799 / 800 |

MB read:

| line | arm 6 (0), MB | arm 7 (9), MB | arm 8 (0), MB |
| --- | ---: | ---: | ---: |
| L r0 k0 zero | 645.2 / 651.9 | 448.0 / 514.4 | 644.3 / 648.0 |
| L r0 k0 thin1 | 654.7 / 654.6 | 6.1 / 9.2 | 7.7 / 12.7 |
| L r0 k0 wide2 | 654.5 / 653.6 | 5.8 / 6.1 | 7.9 / 10.0 |
| L r0 k20 wide2 | 997.7 / 1004.4 | 747.5 / 742.2 | 746.1 / 746.7 |
| L r3 k0 zero | 663.8 / 669.2 | 6.3 / 6.3 | 5.5 / 5.2 |
| L r7 k0 wide2 | 861.6 / 860.2 | 10.6 / 10.6 | 10.6 / 10.6 |
| L r7 k10 wide2 | 1246.4 / 1239.3 | 648.3 / 646.8 | 877.9 / 931.6 |
| C10 r0 k20 wide2 | 316.3 / 318.5 | 273.3 / 274.8 | 290.3 / 290.0 |
| C20 r0 k20 wide2 | 540.5 / 538.3 | 445.7 / 448.2 | 469.7 / 474.2 |
| C40 r0 k0 zero | 179.8 / 212.5 | 186.9 / 9.2 | 123.9 / 9.2 |
| C40 r0 k0 wide2 | 290.3 / 295.2 | 299.2 / 299.9 | 302.2 / 301.8 |
| C40 r0 k10 wide2 | 676.6 / 683.1 | 522.5 / 532.0 | 552.2 / 546.3 |
| C40 r0 k20 wide2 | 1039.7 / 1028.0 | 858.4 / 870.5 | 898.4 / 895.8 |
| C40 r7 k10 wide2 | 1630.4 / 1611.4 | 583.0 / 561.5 | 806.2 / 800.4 |

**0x008B8 = 0x330 (arm 5 against arm 4, and arm 6, which keeps it): no effect
seen.** No covered line
leaves the range of arms 1, 3 and 4 by more than 5 %, but for `L r0 k0 big`, a
draw of 0.2 ms. `L` zero
drops to a third in arm 5, but it is as low in arms 1 and 3 without the word and high again in
arm 6 with it. `C40 r0 k0` zero scatters in every arm.

**`GL_USC_CONTROL` = 0x20000 (arm 7 against arm 6): a large effect**, the same
in both boots and kept in arms 8, 10, 12, 14, 15 and 16:

- `L` with pixels and no fragment work is about 10 times faster and its reads
  nearly vanish; `L r7 k0 wide2` is 9 times faster; C and `L` with
  a longer fragment program are 1.03 to 1.55 times as fast without varyings
  and 1.7 to 2.5 times with 7, and read less.
- `C40 r0 k0 wide2`, the line that showed the distance to the GC7000UL, does
  not move. So the unset word is not the whole cause.
- **It costs something:** zero-area T with 7 varyings takes 1.7 times as long
  (3 varyings: 1.1 to 1.2) with no more bytes read.
- `L` zero without varyings still reads hundreds of MB.

## Cases 182 and 189

They run after 262, so with the arm's words already set. Both pass in
arms 5 to 16 in both boots: no sign that 0x330 or 0x20000 makes shaders
read wrong uniforms. Case 182 fails in arm 2 (mode 5) alone, where its draws hang;
the pixels it reads are case 189's from the arm before.

## Seen, not explained

- Lines that jump between equal arms, the same way in both boots: `C40 r7 k0`
  zero takes 12 ms in arms 1 and 3 and 158 to 159 ms in arms 4 to 6. Where a program lies
  in memory is a possible cause; the image does not print it.
- In arms 12 and 14 (mode 0 after modes 11 and 13) `T r7 k0` zero takes 2.5 ms,
  not 1.7, until arm 15 (mode 7, the flop reset in every frame). So the mode 0
  arms after arm 7 are not all alike; the ones to compare are 8, 10 and 16.

## Consoles

`console-boot1.txt`, `console-boot2.txt`; `cases.tsv` has each case, boot and arm.
