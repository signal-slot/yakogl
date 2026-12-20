<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: packed varying rows

How the Vivante back end puts several varyings in one vec4 row, and why
(issue #30241, found under issue #30237). Host work; what it does to the
frame time is the board's to measure.

## 1. The cause

The GC7000 moves varyings in vec4 rows. A row is one vertex shader output
register, one slot the primitive assembly stores per vertex
(`VS_OUTPUT_COUNT`, `PA_VS_OUTPUT_COUNT`, `VS_HALTI5_OUTPUT_COUNT`) and one
fragment shader input register (`PS_INPUT_COUNT`). Our compiler gave every
varying a row of its own, however narrow. A map line program of 14
varyings (widths 4, 4, 1, 1, 1, 1, 1, 2, 4, 2, 1, 2, 1, 2: 27 components)
took 14 rows, where 7 hold them.

Board facts from issue #30237: making the lines 20 times thinner did not
make the pass faster; with every vertex off screen the pass was as slow as
the real run; with the vertex shader writing constants to every varying it
was as slow too; a fragment shader with no varyings was two to four times
faster. So the cost goes with the vertices and primitives, and with the
varying rows each of them carries, not with the pixels or the fragment
shader's temporaries. The gain to expect from this change is **fewer
varying rows per vertex and per primitive** (14 to 7 here). The fragment
shader's temporaries also fall (15 to 9), but the board facts say that is
not where the time goes.

Mesa never has the problem: its GL linker packs varyings before etnaviv
sees them. Mesa 26.2.1:

- `src/compiler/glsl/gl_nir_link_varyings.c:2654`
  `varying_matches_compute_packing_class`: varyings share a row only within
  one class (interpolation, centroid, sample, ...); integers count as flat.
- `gl_nir_link_varyings.c:2386` (`PACKING_ORDER_*`) and `:2696`
  `varying_matches_compute_packing_order`: within a class, vec4 first, then
  vec2, scalar, vec3.
- `gl_nir_link_varyings.c:2829` `varying_matches_assign_locations`: the
  components are given out in that order; a new class starts a new row.
- `src/compiler/glsl/gl_nir_lower_packed_varyings.c`: the packed varyings
  become reads and writes of whole rows.
- `src/gallium/drivers/etnaviv/etnaviv_shader.c:161-238` then programs the
  rows: `PA_ATTRIBUTE_ELEMENT_COUNT = num_varyings`,
  `VS_OUTPUT_COUNT = 1 + num_varyings`, `PS_INPUT_COUNT = num_varyings + 1`,
  `PS_TEMP_REGISTER_CONTROL = max(temps, num_varyings + 1)`, one
  `GL_HALTI5_SHADER_ATTRIBUTES` nibble per component.
- `etnaviv_emit.c:139-153`: `VS_HALTI5_OUTPUT_COUNT = n | (n * 0x10) << 8`,
  `VS_HALTI5_UNK008A0 = 0x0001000e | (0x110 / n) << 20`,
  `PA_VS_OUTPUT_COUNT = n`, for `n` the output count with the point size.
- `etnaviv_compiler_nir.c:1178-1189`: `VS_LOAD_BALANCING` from the vertex
  shader's own output register count (`outfile.num_reg`).

## 2. The design

Our two stages are compiled apart and joined by register at the link
(`src/shaderc/link.rs` `by_register`). So:

- **The vertex shader decides.** At its own compile it packs every varying
  it writes (`src/shaderc/online/select/varying_rows.rs` `pack_outputs`):
  rows per class (interpolation, and integer or not); vec4s, arrays and
  matrix columns take a row each; then the vec3s, vec2s and scalars, first
  fit. A varying never straddles two rows (Mesa lets it; here each varying
  stays one register and lanes). A shader with nothing to share keeps the
  layout it had before.
- **The record says where each varying is** without a change to the C ABI
  (`ShcVivIo`): entries with the same register that follow each other form
  one row, and each takes the lanes after the ones before it
  (`shaderc::viv_rows`, `shaderc::viv_lane`). A padding entry (empty name,
  slot `SHC_VIV_PAD_SLOT`) stands for lanes or rows the fragment shader does
  not read.
- **A fragment shader compiled alone** packs the varyings it reads by the
  same rule. In the usual program both stages declare the same varyings in
  the same order, so the two layouts are the same and the link keeps the
  record. Otherwise `VivRows::of_link` (`src/shaderc/viv_rows.rs`) maps
  each of its varyings to the vertex shader's row and lane, and the
  fragment shader is compiled again with that plan (the existing
  `link_substituted` recompile), with padding entries for the lanes it
  does not read. The plan is part of the record key
  (`record_key::chain_viv_rows`), and a record carries it back
  (`VivRows::of_fragment`), so variants and the precompiled table find the
  same record.
- **The driver counts rows**, not entries: `src/vivante/shader.rs`
  `emit_shader_state` (`VS_OUTPUT`, the counts, per-row
  `*_VARYING_NUM_COMPONENTS`, per-component interpolation) and
  `src/vivante/backend.rs` (`PA_ATTRIBUTE_ELEMENT_COUNT`, `RA_CONTROL`'s
  last-row width).
- `VS_LOAD_BALANCING` is computed from the vertex shader's row count, as
  Mesa computes it from its output register count.

Transform feedback is captured on the CPU from the source
(`src/gl/tf_capture.rs`), so the packing does not touch it.
`gl_PointCoord`, `gl_FragCoord` and `gl_FrontFacing` keep their own
registers. `GL_MAX_VARYING_VECTORS` is unchanged.

## 3. Host numbers

The map line program of issue #30237, compiled by the online compiler for
the GC7000UL (`tests/gc_varying_rows.rs` pins these):

| | before | after |
|---|---:|---:|
| varying rows (`PA_ATTRIBUTE_ELEMENT_COUNT`) | 14 | 7 |
| `VS_OUTPUT_COUNT`, `PA_VS_OUTPUT_COUNT`, `VS_HALTI5_OUTPUT_COUNT` count | 15 | 8 |
| `PS_INPUT_COUNT` | 15 | 8 |
| vertex shader temporaries | 16 | 12 |
| vertex shader instructions | 76 | 82 |
| `VS_LOAD_BALANCING` | `0x0f3f0309` | `0x0f3f0311` |
| fragment shader temporaries (all 14 read) | 16 | 9 |
| `GL_VARYING_TOTAL_COMPONENTS` | 28 | 28 |

The six more vertex instructions are the masked moves that put a
varying into its lanes. The interpreter result of every varying component
and of the pixel is the same bits packed and unpacked
(`packed_rows_draw_what_unpacked_rows_draw_bit_for_bit`).

The two dEQP-GLES3 transform feedback vertex shaders of
`tests/gc_xfb_varying_packing.rs` go from 14 rows to 13 and from 15 to 11.
The second needs 17 temporaries instead of 16: its rows' lanes are written
in source order, so one copy cannot take its attribute's register. Its
band (10 or 11 outputs) allows 18.

## 4. Compared with Mesa

Every row word we program is Mesa's formula for the row count we program
(section 1). The Mesa streams recorded in `tools/vivante/testdata/`
(`depth-view.golden`, `tiled-ez.golden`, `ts-clear.golden`) carry these
words for no varying and for one varying row (`VS_HALTI5_OUTPUT_COUNT`
`0x00001001` and `0x00002002`, `VS_HALTI5_UNK008A0` `0x1101000e` and
`0x0881000e`, `VS_LOAD_BALANCING` `0x0f3f0241`), and they agree with
the formulas; none of them has more rows. One difference stays, older than this change:
`VS_LOAD_BALANCING` comes from the rows the vertex shader writes, while the
counts come from the rows the fragment shader reads. Mesa's linker removes
the outputs no stage reads before etnaviv compiles, so in Mesa the two are
the same number; here a vertex shader compiled alone can write rows the
fragment shader does not read, and then the word is the one for more rows
than the hardware is told. For the map line program the two are equal (7).

## 5. Limits

- A stage's list holds at most `SHC_VIV_MAX_IO` (16) entries, one per
  varying, so a vertex shader that writes more than 16 varyings is still
  refused even when they would fit in 16 rows (as before this change). The
  padding entries of a fragment shader never pass the limit: a padding
  entry stands for one or more of the vertex shader's entries that the
  fragment shader does not read, so a fragment list is never longer than
  its vertex shader's.
- Integers do not share a row with flat floats (Mesa allows it).
