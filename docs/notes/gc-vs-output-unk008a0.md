<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: VS_HALTI5_UNK008A0 and the cost of vertex outputs

How `src/vivante/shader.rs` `vs_halti5_unk008a0` sets field C of
`VS_HALTI5_UNK008A0` (0x008A0), and why on the GC7000UL it is not Mesa's
word for two outputs or more (the STM32MP257F keeps Mesa's, section 3).
Measured with gl_test case 262 `vsfscost` on the Armadillo-X2 (i.MX 8M
Plus, GC7000UL), record slice `tools/cts/log/2026-12-21-x2-gltest-1bf2360a-vsfscost/`.

## 1. The word

Mesa etnaviv 26.2.1 `etnaviv_emit.c:140`, on every HALTI5 core:

```text
VS_HALTI5_UNK008A0 = 0x0001000e | ((0x110 / vs_output_count) << 20)
```

The rnndb header splits it into A (bits 0-5, 0xe), B (bits 12-18, 0x10)
and C (bits 20-28, `0x110 / count`). No source says what the fields
mean; Mesa took the value from the vendor driver's streams.
`vs_output_count` is the position, the varyings and the point size.

## 2. What C does on the GC7000UL

Case 262 draws 8192 quads with the same vertex shader written with 0, 1,
3 or 7 vec4 varyings (`vs_output_count` 1, 2, 4, 8). With Mesa's word, a
vertex shader with 7 varyings took more than twice as long as the same
shader with none, in every arm: the map line stand-in (L, 409 to 437
instructions), a long maths chain (C40, 449 to 477 instructions), a
one-matrix shader (T, 9 to 37 instructions), with zero-area triangles and
with 8x2-pixel quads. The extra instructions of the varyings do not explain
it: without varyings the vertex stage runs at about half a cycle per
instruction and vertex, and with 7 it ran at more than one.

Scratch images, one value each, the rest unchanged (zero-area triangles,
so the vertex stage alone; the slice has every arm):

- VS_LOAD_BALANCING set to the one-output word (0x0f3f0241) for every
  shader: no change.
- C at half of Mesa's (`0x88 / count`): the 7-varying arms took half the
  time.
- C at a quarter (`0x44 / count`): faster again (L with 7 varyings
  within 5 % of the ALU-bound time of its instruction count); 3 varyings
  also faster, 1 varying as with half.
- C at an eighth (`0x22 / count`): the same as a quarter.

With one output (no varyings) a smaller C changed nothing in the vertex
stage and cost the fragment-heavy arms 1 to 2 %. So the rule is: one
output keeps Mesa's `0x110`; two or more take `0x44 / count`, at least 1.
C at twice Mesa's was not run: the trend made it slower, and it would
have moved C away from every value seen to work.

## 3. Which part gets which word

- The GC7000UL (the i.MX8MP; the default build): the rule of section 2,
  Mesa's word for one output and `0x44 / count` from two outputs on.
- The STM32MP257F (the `vivante-st` build): Mesa's word,
  `0x110 / count`, for every count. What field C means is not known and the
  rule was measured on the GC7000UL only, so this part keeps Mesa's word
  until someone measures the rule on it (case 262 runs there unchanged).
- The C bring-up path (`driver/src/vivante/gc_draw.c`) writes Mesa's word
  for its one triangle; it is not a measure of shader speed.

## 4. What this is not

- Not a vertex-fragment interaction. Without varyings the vertex time and
  the fragment time add up within 0.5 % in every arm of the grid (vertex
  shader length x fragment chain x quad size). Neither stage hides behind
  the other, and neither slows the other down.
- Not per fragment. The fragment cost follows the 2x2 quads the RA
  counts (`RA_TOTAL_QUAD_COUNT`), at about 2 cycles per instruction and
  quad for the uniform chain. A triangle that covers part of a quad pays
  for all of it, and two triangles that share a quad each pay for it. So
  a line 1/8 px wide costs what a 1 px line costs (both cover one row of
  quads along their length), and an 8x2 strip of two triangles shades 6
  quads where 4 would cover it.

## 5. Checks

- `shader.rs` `unk008a0_tests`: the word for every output count 1..17
  of the part the build is for (the GC7000UL's table by default, Mesa's
  table under `vivante-st`), and fields A and B as Mesa's.
- On the X2 with C at a quarter for every count, gl_test case 97
  (`varyings15`, 16 outputs, C 4) and the default gl_test list were run;
  their results are in the slice.
