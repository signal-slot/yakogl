<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-21-x2-gltest-9a0f677b-vsfscost

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
The question: map line layers on the X2 cost much more with a long vertex
shader and a fragment shader that does real work than with either alone,
and thinner lines did not help. Is that per vertex, per primitive or per
fragment, is it superadditive, and does the driver program something worse
than Mesa etnaviv 26.2.1 or than the hardware allows?

## What ran, against what

- Base: main `9a0f677b` (9a0f677bcd20a8ba62da217aaeac59667345333c; the
  images were built from `1bf2360a`, the same tree, which main's history
  rewrite replaced with `9a0f677b`: author fixes only), with
  gl_test case 262 `vsfscost` (driver/tools/pvrlab/gl_test_vsfscost.inc)
  added, uncommitted when images A to H were built. Images I and K are
  built from the commit of the UNK008A0 change (`vs_halti5_unk008a0`,
  src/vivante/shader.rs) on top of main and case 262; image J from the same
  tree with shader.rs as on main. The change as it lands also keeps Mesa's
  word in a `vivante-st` build; the GC7000UL's words are the ones measured
  here.
- Case 262 draws 8192 quads (16384 triangles, quad indices 0,1,2,1,3,2,
  32768 vertices) into a 512x512 RGBA8 texture, one draw an arm, one
  warm-up and three timed runs, each between two glFinish calls. Per arm
  it prints the minimum GPU busy time (gc_render_perf: the kick's submit
  to retire) and HI busy cycles (core clock 800 MHz). Arm `<vs> r<rows>
  k<K> <quad>`:
  - vs: T (one matrix; 9 instructions, temps 3 with no varyings), L (a
    stand-in of the map line shader's shape, tests/pvr_line_vs_cost.rs;
    409 instructions, temps 9), C10/C20/C40 (a maths chain on a uniform;
    119/229/449 instructions, temps 4). With 7 varyings: T 37, L 437, C40
    477 instructions, temps 10 (our online compiler, host count).
  - K: the fragment chain `a = sqrt(abs(a * a.yzwx + a.zwxy)) + 1.0 /
    (abs(a) + 1.5)` K times on a uniform: 1, 34, 111, 221 instructions for
    K 0, 3, 10, 20 (temps 4); with 7 varyings 6 more.
  - rows: vec4 varyings written by the vertex shader and read by the
    fragment shader (VS_OUTPUT_COUNT rows + 1).
  - quad: zero (no area), thin0 (1/8 px tall between pixel centres: no
    pixel), thin1 (1/8 px over the centres: 8 pixels a quad), wide2 (8x2
    px), big (32 quads of 64x64 px: wide2's 131072 pixels).
  The RA counters, printed once per quad kind: thin1 65536 pixels in 32768
  2x2 quads, wide2 131072 pixels in 49152 quads, big 131072 pixels in 33792
  quads, zero and thin0 none; RA primitives 16384 (big 64). The PE and SH
  counters do not count on this part (constant or 0).
- Images (`IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> 262`,
  the sweep configuration, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, every image
  printed `gc_wdog_arm: armed` to board.sh's check), Zephyr v4.4.0
  af17c0c8aa2a:
  - A, base, the first 66 arms: sha256
    `05786df52fb986ac22be0cb0cd2295ffd7f08392ec86a783e21fca16799738d7`
  - B, base, case 262 as committed (72 arms): sha256
    `3a27560ce58c10e5e8fe51a6c5b5658259e9f9d47843db3dec1854b9ef0ad2f0`
  - C, B plus VS_LOAD_BALANCING 0x0f3f0241 (the one-output word) for every
    shader: sha256
    `a390118970a007698d3023e110b1555b25b70dddceea80b531e7c213df95a8e2`
  - D, B plus VS_HALTI5_UNK008A0 C = 0x88 / count: sha256
    `90588d00e4a0fc2eb93cc10e0e9305ff619c4b5a5dfc522e2852b4332f628f9c`
  - E, B plus C = 0x44 / count (at least 1): sha256
    `bb14861b4e0262b0045f664cfbbfca27d60f0e533151afad63bec603cc2178a7`
  - F, B plus C = 0x22 / count (at least 1): sha256
    `f01d59da3a7bb6614751f1dab61559a1b1b8d3367b3b8007a5192f2ea09c03ab`
  - G, E's change, gl_test case 97 `varyings15`
    (`imx8mp-gltest-build.sh <name> 97`): sha256
    `aa3b848c3b1505350ae2b5f74e0b5a6623dc325a43b441c6031ea429a88cc50d`
  - H, E's change, the default gl_test case list (`west build -p always -b
    armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/gl_test --
    -DZEPHYR_MODULES=<the gate's list> -DYAKOGL_DIR=<checkout>
    -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`): sha256
    `46a8b8bc935915240aa5ec9af233ad79e9bbd51949d1901e9d4896c4b0995676`
  - I, the UNK008A0 change, case 262: sha256
    `920445086ebca5fd5500636c9ea168dc7d7b817247025e7913d922ca253ff60e`
  - J, glmark2 with Mesa's UNK008A0 (`west build -p always -b
    armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2 --
    -DZEPHYR_MODULES=<the gate's list> -DYAKOGL_DIR=<checkout>
    -DGLMARK2_SRC=<glmark2 source> -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`,
    the default scene list): sha256
    `9d202480a2f549a395619d27fd17f819dacf2214cbd3fcf60a73f3a76ba5e53b`
  - K, glmark2 with the UNK008A0 change, the same build: sha256
    `30d97e4566cf53f01a3f5cfd05631884e4c5e1da97a2a603cc6aafec38d29b76`
  The one-line change of C to F is in `scratch-arms.diff.txt`.
- Run, each: `SEL=0 X2_KEEP_KEY=1 tools/board.sh x2 run <image> <logdir>`
  (J and K without SEL)
  (kexec-dev, a development run; BOARD_HOST from the environment,
  BOARD_UART not set). No container ran on the board. The console (UART2)
  was read through the farm's console lease, read only; each
  `<label>.console.txt` keeps the image's lines of the case (A and B every
  arm; C to F and I the arms read back; G the case's checks; H the
  summary; J and K are read from their GLMARK2 records).
  E's first run was not captured by the console tool (verdict done,
  back_after=28s) and was run again; the lines are the second run's.

## Verdict lines (verbatim)

- A: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=34s (kexec-dev: a development run, never a row)`
- B: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=33s (kexec-dev: a development run, never a row)`
- C: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=28s (kexec-dev: a development run, never a row)`
- D: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=33s (kexec-dev: a development run, never a row)`
- E: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=29s (kexec-dev: a development run, never a row)`
- F: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=26s (kexec-dev: a development run, never a row)`
- G: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0061ff01,00000004 back_after=27s (kexec-dev: a development run, never a row)`
- H: `board.sh x2 zephyr rc=4 verdict=bad_record boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,ffff0107,ffff0031 back_after=34s (kexec-dev: a development run, never a row)`
  (the default list's end record, the same verdict and record as
  `2026-12-19-x2-gltest-e630b07b`'s gl_test runs; the console's summary
  line is `h-quarter-gltest.console.txt`).
- I: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=27s (kexec-dev: a development run, never a row)`
- J: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=unread record=594b120e,fc3f002f,6184003f back_after=388s unsupported=0 (kexec-dev: a development run, never a row)`,
  record `GLMARK2 (18) seq 14: score 47 status 1 scenes ran 33 failed 0 unsupported 0`
- K: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=unread record=594b120e,fc3f002f,6184003f back_after=383s unsupported=0 (kexec-dev: a development run, never a row)`,
  record `GLMARK2 (18) seq 14: score 47 status 1 scenes ran 33 failed 0 unsupported 0`

Every case 262 run printed `gl_test: case 262 vsfscost: PASS` and
`I: gc_gl_test: PASS`; every run ended with the image's own reset and came
back on ssh by itself. A and B agree to within 1 % in every arm.

## Result

GPU busy time of one draw, us (image B; T and L without varyings):

| vs | K | zero | thin0 | thin1 | wide2 | big |
|---|---:|---:|---:|---:|---:|---:|
| T | 0 | 196 | 204 | 274 | 362 | 179 |
| T | 3 | 207 | 206 | 2986 | 4369 | 2878 |
| T | 10 | 200 | 207 | 9307 | 13832 | 9385 |
| T | 20 | 202 | 208 | 18322 | 27362 | 18695 |
| L | 0 | 8384 | 8386 | 8486 | 8528 | 224 |
| L | 3 | 8382 | 8387 | 11175 | 12564 | 2927 |
| L | 10 | 8381 | 8384 | 17511 | 22038 | 9423 |
| L | 20 | 8385 | 8382 | 26510 | 35578 | 18716 |
| C10 | 0 / 10 / 20 | 2453 | | | 2576 / 16082 / 29612 | |
| C20 | 0 / 10 / 20 | 4695 | | | 4819 / 18359 / 31858 | |
| C40 | 0 / 10 / 20 | 9211 | | | 9339 / 22859 / 36388 | |

- Per vertex: the vertex stage costs half a cycle per instruction and
  vertex (C40: 9211 us = 7.37 M cycles for 32768 vertices of 449
  instructions); T's 200 us are the front end's.
- Per quad, not per pixel or per primitive: T K20 costs 553 ns a 2x2 quad
  in thin1 (32768 quads, 65536 px) and in wide2 (49152 quads, 131072 px),
  548 in big (33792 quads, 131072 px): 2 cycles per instruction and quad.
  A 1/8 px line costs what a 1 px line costs; two triangles of an 8x2 strip
  shade 6 quads (the 2 on their shared diagonal twice). thin0 (rasterised,
  no pixel) costs what zero costs.
- Not superadditive: without varyings, vertex and fragment time add up
  (L K20 wide2 35578 against 8384 + 27362 - 202 = 35544; L K10 thin1 17511
  against 17491; C40 K20 wide2 36388 against 36371).

Varyings, zero-area triangles (the vertex stage alone), us:

| image | T r0 | T r1 | T r3 | T r7 | L r0 | L r1 | L r3 | L r7 | C40 r0 | C40 r7 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| B, Mesa's UNK008A0 | 196 | 294 | 702 | 2130 | 8384 | 8982 | 10002 | 21040 | 9211 | 20830 |
| C, VS_LOAD_BALANCING | 195 | 278 | 725 | 2131 | | 8850 | 10009 | 21050 | 9214 | 20829 |
| D, C = 0x88 / count | | 297 | 443 | 1090 | 8387 | 8464 | 9075 | 10571 | | 10448 |
| E, C = 0x44 / count | | 289 | 449 | 785 | 8387 | 8464 | 8662 | 9389 | | 10092 |
| F, C = 0x22 / count | | 272 | 448 | 784 | | 8465 | 8629 | 9391 | | 10135 |

With fragments (8x2 quads), us:

| image | T r7 K10 | L r7 K0 | L r7 K10 | C40 r7 K10 | L r0 K10 | L r0 K20 | L r0 K20 thin1 |
|---|---:|---:|---:|---:|---:|---:|---:|
| B | 15145 | 21346 | 26628 | 27066 | 22038 | 35578 | 26510 |
| D | 15168 | 10872 | 23369 | 24179 | 22068 | 37367 | 27058 |
| E | 15161 | 9897 | 23391 | 24175 | 22180 | 35883 | 26982 |
| F | 15162 | 9930 | 23389 | 24172 | | | 26645 |

- With Mesa's word (`0x0001000e | ((0x110 / count) << 20)`), 7 varyings
  (count 8, C 34) make every vertex shader more than twice as slow, far
  beyond its extra instructions; the stalled vertex stage leaves the ALUs
  to the fragments (L r7 K10 26628 against 20797 + 13012).
- VS_LOAD_BALANCING is not it (C).
- A smaller C is (D, E): at a quarter, L r7 is within 5 % of its ALU-bound
  time; an eighth gains nothing more (F).
- Without varyings (count 1) a smaller C gains nothing in the vertex stage
  and costs the fragment-heavy arms 1 to 2 % (L r0 K20).

Checks of E's word (every count at a quarter): G, `gl_test: case 97
varyings15: PASS`, all fifteen varyings arrive at the four probes (C 4);
H, the default list as in `2026-12-19-x2-gltest-e630b07b` (summary line in
the console file).

The change itself (image I, from its commit): the arms without varyings
as on main (L r0 K20 wide2 35598 us, thin1 26527, against B's 35578 and
26510), the arms with varyings as E (L r7 zero 9391, C40 r7 zero 10091,
T r7 zero 779, L r3 zero 8662, L r7 K10 wide2 23393). glmark2 (J, K): the
same score and no scene failed, before and after; most of its scenes run at
the display's 60 frames a second.
