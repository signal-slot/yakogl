<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: VS_HALTI5_UNK008A0 and the cost of vertex outputs

Which words a draw writes to `VS_HALTI5_OUTPUT_COUNT` (0x870) and
`VS_HALTI5_UNK008A0` (0x8A0, whose field C is the vertex shader's result
window size): on the i.MX 8M Nano NXP's, which end a GPU hang there; on the
others `src/vivante/shader.rs` `vs_halti5_unk008a0`'s, why that is not Mesa
26.2.1's word for two outputs or more on the i.MX8MP, and how those words
compare with NXP's driver and Mesa 26.3. The speed was measured with gl_test
case 262 `vsfscost` on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), record
slice `tools/cts/log/2026-12-21-x2-gltest-9a0f677b-vsfscost/`.

## 1. The words and their fields

### Mesa 26.2.1, which ours started from

Mesa etnaviv 26.2.1 `etnaviv_emit.c:140`, on every HALTI5 core:

```text
VS_HALTI5_UNK008A0 = 0x0001000e | ((0x110 / vs_output_count) << 20)
```

`vs_output_count` is the position, the varyings and the point size.
"Mesa's word" below means this one.

### The names

Mesa main names the fields since merge request 44701 (September 2026, in
Mesa 26.3): commits `05e6c9622e13` (the two words are derived at shader
link), `40aa77ac5d76` (how the unified shader cache is split) and
`e3be2786ead0` (the chip's values that it needs). The register headers of
the same merge request (commit `a544bebdd3a0`, from rnndb `f632c68435be`)
call 0x8A0 `VS_VERTEX_CACHE_CONFIG`:

| Bits of 0x8A0 | Name in Mesa 26.3 | Name before, and here |
| --- | --- | --- |
| 0-5 | `ATTRIB_CACHE_SIZE` | A |
| 12-18 | `VERTEX_BATCH_SIZE` | B |
| 20-28 | `RESULT_WINDOW_SIZE` | C |

`VS_HALTI5_OUTPUT_COUNT` (0x870) holds the output count from bit 0 and, in
bits 8-18, `SIZE`.

### The values Mesa 26.3 derives

Let `budget` be the KB of the shader cache left for vertex results, `count`
the outputs (as above), `max` the chip's largest result window and `cores`
its shader cores. In integer arithmetic:

- `room = 16 * budget / count`, `wide = 4 * room / 3 - 2`,
  `narrow = 4 * room / 5 - 1`;
- the result window is the smaller of `wide` and `max` if `wide` is over 64,
  otherwise `narrow` held between 3 and the smaller of 31 and `max`;
- the batch size is `4 * min(cores, narrow)`;
- `ATTRIB_CACHE_SIZE` is `budget + 1`, and `SIZE` of 0x870 is `count` times
  the batch size.

NXP's `gc_feature_database.h` (Mesa's copy,
`src/etnaviv/hwdb/nxp/gc_feature_database.h`) gives the revisions 0x6203
(i.MX 8M Nano) and 0x6204 (i.MX 8M Plus) `RESULT_WINDOW_MAX_SIZE` = 0x10,
`USC_MAX_PAGES` = 8, `L1CacheSize` = 8, two shader cores and no
tessellation shaders. Mesa's cache split makes `budget` 4 of these.

### Which parts write which words

- **i.MX 8M Nano** (GC7000UL revision 0x6203): NXP's, which are Mesa 26.3's,
  by default. `src/core/gpu/vivante/vs_window.rs` computes them from the
  chip's cache sizes, and its `DEFAULT_PARTS` names the parts that take them.
- **i.MX8MP** (GC7000UL revision 0x6204): unchanged. `SIZE` of 0x870 is 16 for each
  output, and 0x8A0 is Mesa 26.2.1's with the quarter rule of section 2.
- **STM32MP257F**: unchanged. The same `SIZE`, and Mesa 26.2.1's 0x8A0.

### What NXP's driver and ours write for one output

NXP's driver was captured on the i.MX 8M Nano EVK
(`tools/vivante/galcore-capture/`) for glmark2's `[function]` and `[loop]`
scenes, whose vertex shaders have one output. Its words are the ones the
formula above gives.

| | NXP's driver, Mesa 26.3, and ours on the i.MX 8M Nano | Ours on the i.MX8MP and STM32MP257F (Mesa 26.2.1's), the i.MX 8M Nano's before |
| --- | --- | --- |
| 0x8A0 | `0x01008005` | `0x1101000e` |
| `ATTRIB_CACHE_SIZE` | 5 | 14 |
| `VERTEX_BATCH_SIZE` | 8 | 16 |
| `RESULT_WINDOW_SIZE` | 16 | 272 |
| 0x870 | `0x0801` | `0x1001` |
| output count, `SIZE` | 1, 8 | 1, 16 |

Our old word asked for a result window of 272 for one output on a chip whose
limit is 16, and differed in the other three sizes too. The i.MX8MP, with the
same limit, is still given it.

### The words and the `[loop]` GPU hang on the i.MX 8M Nano

NXP's words end the GPU hang of glmark2's `[loop]` scenes on the i.MX 8M Nano
(issue #36745). One image with the old words and one with NXP's, of one commit
and with one scene list, ran on the board: the first hung and the second did
not. The records are
`tools/cts/log/2027-01-01-imx8mn-glmark2-81136ca8-knob0/` (the old words) and
`tools/cts/log/2027-01-01-imx8mn-glmark2-81136ca8-knob4/` (NXP's, through the
hang knob's mode 4, before they became the default).

Two words with several fields changed together, so which field matters is not
shown. The result window above the chip's limit is the likely cause, not a
proven one. The runs are of forms of one scene on one board, and say nothing
about the i.MX8MP.

### The result window for more outputs

| outputs | Mesa 26.2.1 | ours on the i.MX8MP | Mesa 26.3, and ours on the i.MX 8M Nano |
| --- | --- | --- | --- |
| 1 | 272 | 272 | 16 |
| 2 | 136 | 34 | 16 |
| 4 | 68 | 17 | 11 |
| 8 | 34 | 8 | 5 |

Mesa 26.3 also gives `ATTRIB_CACHE_SIZE` 5 and a batch size of 8 at each of
these counts, as the i.MX 8M Nano's words do, where the i.MX8MP's keep 14
and 16.

## 2. What C does on the GC7000UL

Case 262 draws 8192 quads with the same vertex shader written with 0, 1,
3 or 7 vec4 varyings (`vs_output_count` 1, 2, 4, 8). With Mesa's word, a
vertex shader with 7 varyings took much longer than the same
shader with none, in every arm: the map line stand-in (L, 409 to 437
instructions), a long maths chain (C40, 449 to 477 instructions), a
one-matrix shader (T, 9 to 37 instructions), with zero-area triangles and
with 8x2-pixel quads. The extra instructions of the varyings do not explain
it: with 7 varyings each instruction and vertex cost more cycles than
without varyings. The figures are in the slice's README.

Scratch images, one value each, the rest unchanged (zero-area triangles,
so the vertex stage alone; the slice has every arm):

- VS_LOAD_BALANCING set to the one-output word (0x0f3f0241) for every
  shader: no change.
- C at half of Mesa's (`0x88 / count`): the 7-varying arms were much
  faster.
- C at a quarter (`0x44 / count`): faster again (L with 7 varyings
  close to the ALU-bound time of its instruction count); 3 varyings
  also faster, 1 varying as with half.
- C at an eighth (`0x22 / count`): the same as a quarter.

With one output (no varyings) a smaller C changed nothing in the vertex
stage and cost the fragment-heavy arms a little. So the i.MX8MP's rule (the
i.MX 8M Nano writes NXP's words instead, section 1) is: one output keeps
Mesa's `0x110`; two or more take `0x44 / count`, at least 1.
C at twice Mesa's was not run: the trend made it slower, and it would
have moved C away from every value seen to work.

The rule is the GC7000UL's. The STM32MP257F's GCNANOULTRA31_VIP2
(`vivante-st`) keeps Mesa's word for every count. Case 262 with both words on
that part (`tools/cts/log/2026-12-30-mp2-gltest-1a28d2f9-vsout/`, its long
vertex program with zero-area quads) shows that under Mesa's word 7 varyings
cost only a little more than none, unlike on the GC7000UL, and that the
quarter gains little there.
The C bring-up path (`driver/src/vivante/gc_draw.c`) writes Mesa's word
for its one triangle; it is not a measure of shader speed.

### The quarter value, with the fields named

C is the result window size, so case 262 measured that a smaller window
makes the vertex stage faster, down to a point. The quarter is still only a
measured rule: it was not derived from the chip's cache sizes, and it is not
the word NXP's driver or Mesa 26.3 would write.

- Against the limit of 16: the quarter asks for 34 at two outputs and 17 at
  four, and is within the limit from five outputs on. One output keeps 272,
  and no one-output arm of case 262's runs above wrote a window within the
  limit.
- At eight outputs the quarter (8) and the eighth (4) are both within the
  limit and ran the same. Half (17) and Mesa 26.2.1's (34) are above it and
  were slower, Mesa's by far the most. So the chip does not simply take a
  value above the limit as 16.
- Not known: what the chip does with a window above its limit, and why a
  large one slows the vertex stage. No arm wrote Mesa 26.3's words or
  changed `ATTRIB_CACHE_SIZE`, `VERTEX_BATCH_SIZE` or 0x870.

Mesa's commit `05e6c9622e13` reports that constants taken from one core made
transform feedback drop vertices on others where the result window was too
large.

## 3. What this is not

- Not a vertex-fragment interaction. Without varyings the vertex time and
  the fragment time simply add up in every arm of the grid (vertex
  shader length x fragment chain x quad size). Neither stage hides behind
  the other, and neither slows the other down.
- Not per fragment. The fragment cost follows the 2x2 quads the RA
  counts (`RA_TOTAL_QUAD_COUNT`), at a fixed cost per instruction and
  quad for the uniform chain. A triangle that covers part of a quad pays
  for all of it, and two triangles that share a quad each pay for it. So
  a line 1/8 px wide costs what a 1 px line costs (both cover one row of
  quads along their length), and an 8x2 strip of two triangles shades 6
  quads where 4 would cover it.

## 4. Checks

- `shader.rs` `unk008a0_tests`: the quarter's and Mesa's word for every output
  count 1..17, their fields A and B as Mesa 26.2.1's, and the built part's word
  (NXP's with `vivante-imx8mn`, otherwise the quarter without `vivante-st` and
  Mesa's with it).
- `vs_window.rs`'s tests: NXP's words, and which parts take them by default.
- `tests/gc_varying_rows.rs`: the word a real draw writes, 8 and 15
  outputs, in each of the three parts' builds.
- On the X2 with C at a quarter for every count, gl_test case 97
  (`varyings15`, 16 outputs, C 4) and the default gl_test list were run;
  their results are in the slice.
