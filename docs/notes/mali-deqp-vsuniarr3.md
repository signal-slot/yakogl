<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): the five `deqp_vsuniarr3_*` references (partly read plain mat4 arrays)

**Status: study** (plan #402, item `ref-vsuniarr3`; issue #20). HOST-ONLY: no
compiler change, nothing ran on the NanoPC-T6. Test:
`tests/mali_deqp_vsuniarr3.rs`. Earlier notes of this refusal:
`mali-deqp-vsuniarr.md`, `mali-deqp-vsuniarr2.md`.

## 1. The measurement (HOST-ONLY, tip 7183f671)

The case list is every case whose `refusals.tsv` text in the slices
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` holds "a uniform
array" (193 cases, all with the `Valhall: ` prefix on the board). They were
run through `tools/mali/deqp-host-measure.sh --cases <those 193> --slice
<the four slices>` with deqp-gles2 built for the host from VK-GL-CTS
93bca01 (fetched shallow and sparse into the dependency cache by the script)
and the Mali pair at the tip (osal-linux, gpu-mali, shaderc-online,
no-shader-table, report-es2). Host refusal texts were matched with and
without the `Valhall: ` prefix. Only the compile and link outcomes count
here; the host draws nothing.

| Host outcome (HOST-ONLY) | Cases |
|---|--:|
| still refused: a uniform array (all in the vertex shader) | 31 |
| refused first by another refusal | 88 |
| - fs: a gl_FragColor lane other than the varying's own lane or a constant (plan #367) | 63 |
| - vs: an integer or boolean value | 13 |
| - vs: arithmetic other than +, -, * and a dot or matrix product (plan #367) | 10 |
| - vs: a vertex shader texture look-up other than 2D or cube ... (`random.6`) | 1 |
| - vs: back-end defect IrIndex (`random.99`) | 1 |
| no refusal: dEQP Pass | 57 |
| no refusal: dEQP Fail (a host render verdict, meaningless) | 17 |
| total | 193 |

So since 8ff01055 the tip takes 162 of the 193 past this refusal: every
plain (non-struct) float, int, bool and matrix array of the list.

## 2. The 31 cases still refused, by shape

All 31 are struct-member matrix arrays (and `random.74`'s bool array beside
a struct array). Each vertex shader was compared byte for byte with the
committed references; "up to constants" means equal once every decimal
constant is replaced by one token (the `_both` variants compare with other
random values than the `_vertex` ones).

| Shape (measure) | Covering reference | Cases (exact) | Cases (up to constants) |
|---|---|--:|--:|
| array_in_struct `mat4_mat2` (assigned) | `deqp_vsuniarr_struct_mat` | 5 | 5 |
| array_in_struct `mat4_mat2` (initial, zeros) | `deqp_vsuarr_init_struct_mat` | 4 | - |
| nested_structs_arrays `mat4_mat2` (assigned) | `deqp_vsuniarr_nested_mat` | 3 | 3 |
| nested_structs_arrays `mat4_mat2` (initial, zeros) | `deqp_vsuarr_init_nested_mat` | 4 | - |
| unused_uniforms `mat4_mat2` | `deqp_vsuniarr_unused_mat2` | 2 | 2 |
| `random.15` | `deqp_vsuniarr2_struct_mat4_arr` | 1 | - |
| `random.57` | `deqp_vsuniarr2_struct_vec3_mat2` | 1 | - |
| `random.74` (bool_array) | `deqp_vsuniarr2_struct_nested` | 1 | - |
| total | | 21 | 10 |

No shape of the still-refused cases is uncovered: the struct-member arrays
are the lowering that `lower-vsuniarr` (in review) takes from these
references. The fragment shaders of the `_both` variants are the
`_fragment` ones of `deqp_fsunif2_struct_mat_array` and `_mat_nested` up to
constants, except `unused_uniforms.mat4_mat2_both`'s partly read struct
array, which no `.frag` reference holds verbatim. That one is a
fragment-shader uniform shape, not this refusal; it is left to the FS
uniform items.

## 3. The uncovered shape: partly read plain mat4 arrays

Three cases of the list declare a plain `mediump mat4` array and read only
some of its elements: `uniform_api.random.71` (`u_var0[5]` at 0, 2, 4),
`random.75` (`u_var3[3]` at 1, beside a mat4 and a partly read vec4 array)
and `random.99` (`u_var2[3]` at 0 and 2, compared to zeros). The board
refused them as uniform arrays. At the tip they compile past that refusal
and stop at others: 71 and 75 at "an integer or boolean value", 99 at the
IrIndex defect. Existing references read plain mat4 arrays whole
(`deqp_vsuniarr_mat4`, `deqp_vsuniarr2_mat4_mixed`, `deqp_unif2_arr_mat_array`,
`deqp_vsuarr_init_mat4`) or read part of a mat3 array (`deqp_vsuniarr2_mat3_part`).
None reads part of a mat4 array. Probes on the host, each with random.99's
fragment shader (which reads no uniform), split the three:

| Probe (from) | Host compile at the tip |
|---|---|
| random.71 without the `compare_bool(u_var2, true)` line | compiles |
| random.75: only `u_var3[1]`, or only the `u_var4` lines, or any two of {`u_var2`, `u_var3[1]`, `u_var4[*]`}, or all with only `u_var4[0]` or `[0]`, `[2]` | compiles |
| random.75: `u_var2`, `u_var3[1]` and `u_var4[0]`, `[2]`, `[4]` together | refused: an integer or boolean value |
| random.99 without the bool compare | compiles |
| random.99 with the bool compare and only `u_var2[0]` (or only `[2]`) | refused: IrIndex |
| the same with `bool u_var0` (not an array), or with a plain `mat4 u_var2` | refused: IrIndex |
| random.99's bool compare alone (no mat4 compare) | compiles |

So the partly read plain mat4 array itself is lowered at the tip: the
`matrix_array` path (`src/shaderc/online/mali/nir.rs`
`uniform_of_stage` near line 1155, the vertex `LoadUniform` near 7346)
takes a fp16 (plain mediump) matrix array, and the `shrink` caller (near nir.rs:9557) now checks
`matrix_cols` before `array_len > 1`, so a matrix array element is a
`Prod::UniformMat4Column`. The three Mesa references below are byte-equal.
What is left is two refusals that are not this one:

- `r75_mix`: "an integer or boolean value" in a float-only vertex shader,
  only with all three reads (a mat4, an array element and three vec4
  elements, 44 `compare_float` products). This looks like a length or count
  limit of the `compare ? 1.0 : 0.0` product chain, not a uniform-array
  shape. It belongs with the FS/VS integer-boolean items.
- `r99`: the IrIndex defect, raised by a bool compare beside a mat4
  compared to zero constants. A minimal pair: random.99 with and without
  its `compare_bool(u_var0[0], false)` line. It does not depend on the
  array (a plain `bool`, a plain `mat4` still refuse). No
  `deqp_irindex*` reference has a bool compare beside a uniform mat4, so
  this is new input for `fix-irindex`.

## 4. The references (Mesa 26.2.1, G610 drm-shim)

Made with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`
(`--uniform-values`). `.nir.sha` made with `tools/mali/nir_refs.sh
'deqp_vsuniarr3_*'`. The `.license` file of each shader names its dEQP case
and the lines removed.

| Reference | dEQP case | Arrays read by the vertex shader | Verdict at the tip |
|---|---|---|---|
| `r71_mat` | `random.71`, bool compare removed | `mediump mat4 u_var0[5]` at `[0]`, `[2]`, `[4]` | byte-equal (MATCHED) |
| `r75_mat` | `random.75`, five compares removed | `mediump mat4 u_var3[3]` at `[1]` | byte-equal (MATCHED) |
| `r99_mat` | `random.99`, bool compare removed | `mediump mat4 u_var2[3]` at `[0]`, `[2]` (zero constants) | byte-equal (MATCHED) |
| `r75_mix` | `random.75`, struct compare removed | `mat4 u_var2`, `mat4 u_var3[3]` at `[1]`, `vec4 u_var4[5]` at `[0]`, `[2]`, `[4]` | refused: an integer or boolean value (`#[ignore]`d, pinned) |
| `r99` | `random.99`, verbatim | `bool u_var0[1]` at `[0]`, `mediump mat4 u_var2[3]` at `[0]`, `[2]` | refused: back-end defect IrIndex (`#[ignore]`d, pinned) |

## 5. Caveats

- HOST-ONLY. The board's refusal list is 8ff01055's; the counts above are
  the tip's host compile and link, not a board run.
- The reductions (lines removed, random.99's fragment shader as the
  partner) are this item's. The verbatim `r99` is dEQP's own pair.
- The 31 still-refused cases need no new reference. Whether
  `lower-vsuniarr` takes all of them is that item's check against
  `deqp_vsuniarr_*`, `deqp_vsuniarr2_*` and `deqp_vsuarr_init_*`.
