<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): the eleven `deqp_vsuniarr3_*` references (partly read plain matrix arrays)

**Status: study** (plan #402, item `ref-vsuniarr3`; issue #20). HOST-ONLY: no
compiler change, nothing ran on the NanoPC-T6. Test: `tests/mali_deqp_vsuniarr3.rs`.
Earlier notes of this refusal: `mali-deqp-vsuniarr.md`, `mali-deqp-vsuniarr2.md`.

Two sets of references share the prefix. Six are hand-made in dEQP's
`uniform_api` style (`mat4_part`, `mat4_highp`, `mat4_col`, `mat2_part`,
`mat4_first`, `mat4_mul`; section 4). Five are dEQP-GLES2's own shaders from
a HOST-ONLY dEQP run (`r71_mat`, `r75_mat`, `r99_mat`, `r75_mix`, `r99`;
sections 1 to 3). Section 5 gives every reference's verdict at the tip.

## 1. The measurement (HOST-ONLY, at 7183f671)

The case list is every case whose `refusals.tsv` text in the slices
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` holds "a uniform
array" (193 cases, all with the `Valhall: ` prefix on the board). They were
run through `tools/mali/deqp-host-measure.sh --cases <those 193> --slice
<the four slices>`. deqp-gles2 was built for the host from VK-GL-CTS 93bca01,
which the script fetched shallow and sparse into the dependency cache. The
Mali pair was built at 7183f671 (osal-linux, gpu-mali, shaderc-online,
no-shader-table, report-es2). Host refusal texts were matched with and
without the `Valhall: ` prefix. Only the compile and link outcomes count
here; the host draws nothing.

The machine that landed this note had no deqp-gles2 build, and a build takes
hours, so the run was not repeated at the current tip. The five dEQP
references were recompiled at b89554513 and again at 65aabad17 with the
same verdicts instead (section 5). Four keep
their 7183f671 verdicts. `r75_mix` moved: it is no longer refused, and its
words now differ from Mesa's only in the vertex FAU words (section 3).

| Host outcome (HOST-ONLY, 7183f671) | Cases |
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

So since 8ff01055, 162 of the 193 cases get past this refusal on the host:
every plain (non-struct) float, int, bool and matrix array of the list.

## 2. The 31 cases still refused, by shape

All 31 are struct-member matrix arrays (and `random.74`'s bool array beside
a struct array). Each vertex shader was compared byte for byte with the
committed references. "Up to constants" means equal once every decimal
constant is replaced by one token: the `_both` variants use other random
values than the `_vertex` ones.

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

Existing references already cover every shape of the still-refused cases:
the struct-member arrays are what `lower-vsuniarr` takes from those
references. The fragment shaders of the `_both` variants match the
`_fragment` ones of `deqp_fsunif2_struct_mat_array` and `_mat_nested` up to
constants, with one exception: `unused_uniforms.mat4_mat2_both` reads part
of a struct array, and no `.frag` reference holds that verbatim. That is a
fragment-shader uniform shape, not this refusal, so it is left to the FS
uniform items.

## 3. The uncovered dEQP shape: partly read plain mat4 arrays

Three cases of the list declare a plain `mediump mat4` array and read only
some of its elements:

- `uniform_api.random.71`: `u_var0[5]` at 0, 2 and 4.
- `random.75`: `u_var3[3]` at 1, beside a mat4 and a partly read vec4 array.
- `random.99`: `u_var2[3]` at 0 and 2, compared to zeros.

The board refused them as uniform arrays. At 7183f671 they compile past that
refusal and stop at others: 71 and 75 at "an integer or boolean value", 99
at the IrIndex defect.

Existing references either read plain mat4 arrays whole
(`deqp_vsuniarr_mat4`, `deqp_vsuniarr2_mat4_mixed`,
`deqp_unif2_arr_mat_array`, `deqp_vsuarr_init_mat4`) or read part of a mat3
array (`deqp_vsuniarr2_mat3_part`). None of those dEQP-derived references
reads part of a mat4 array. Host probes split the three cases. Each probe
uses random.99's fragment shader, which reads no uniform.

| Probe (from) | Host compile at 7183f671 |
|---|---|
| random.71 without the `compare_bool(u_var2, true)` line | compiles |
| random.75: only `u_var3[1]`, or only the `u_var4` lines, or any two of {`u_var2`, `u_var3[1]`, `u_var4[*]`}, or all with only `u_var4[0]` or `[0]`, `[2]` | compiles |
| random.75: `u_var2`, `u_var3[1]` and `u_var4[0]`, `[2]`, `[4]` together | refused: an integer or boolean value |
| random.99 without the bool compare | compiles |
| random.99 with the bool compare and only `u_var2[0]` (or only `[2]`) | refused: IrIndex |
| the same with `bool u_var0` (not an array), or with a plain `mat4 u_var2` | refused: IrIndex |
| random.99's bool compare alone (no mat4 compare) | compiles |

So the partly read plain mediump mat4 array itself is lowered: the three
cut references `r71_mat`, `r75_mat` and `r99_mat` are byte-equal to Mesa.
The two references left belong to other items, not this one:

- `r75_mix`: at 7183f671, "an integer or boolean value" in a float-only
  vertex shader. It appeared only with all three reads together: a mat4, an
  array element and three vec4 elements, 44 `compare_float` products. This
  looked like a length or count limit of the `compare ? 1.0 : 0.0` product
  chain, not a uniform-array shape. At b89554513 it is no longer refused. It
  compiles with Mesa's instructions, but FAU words 11-18 of both vertex
  variants are zero. Mesa's words hold sixteen fp16 halves (0x5200.. =
  48.0 to 63.0, a mediump mat4's probe values). The test keeps it in
  `DIFFERS` (`differences_pinned`).
- `r99`: the IrIndex defect, raised by a bool compare beside a mat4
  compared to zero constants. The minimal pair is random.99 with and
  without its `compare_bool(u_var0[0], false)` line. It does not depend on
  the array: a plain `bool` or a plain `mat4` still refuses. No
  `deqp_irindex*` reference has a bool compare beside a uniform mat4, so
  this is new input for `fix-irindex`.

The five references were made with `tools/mali/deqp_ref.sh <vert> <frag>
<prefix> --instrument shim` (`--uniform-values`), and their `.nir.sha` with
`tools/mali/nir_refs.sh 'deqp_vsuniarr3_r*'`. Each shader's `.license` file
names its dEQP case and the lines removed.

## 4. The hand-made shapes

Existing references read a mat4 array whole (`vsuniarr_mat4`,
`vsuniarr2_mat4_mixed`, `unif2_arr_mat_array`), read a single element of a
mat3 array (`vsuniarr2_mat3_part`), or hold mat2/mat4 arrays as struct
members (`vsuniarr_unused_mat2`, `vsuniarr2_struct_*`, `mat2_struct`). None
of them covers:

- a highp matrix array,
- a partly read mat2 array,
- a matrix array beside a scalar,
- an array element used in a matrix product.

The six hand-made shaders cover those variants, plus a partly read mat4
array (`mat4_part`) and a single column (`mat4_col`). Mesa 26.2.1 (G610
drm-shim, `deqp_ref.sh --instrument shim`) made them, without `.nir.sha`.
They are not taken from a dEQP run, and their `.license` files say so.

The refusal is `MaliError::UniformArray` from `uniform_of`. The item's
triage said that `array_element` (nir.rs, near line 1185) reads matrix
elements as fp16 for plain arrays and as fp32 for struct members. It also
said that the `shrink` caller (near nir.rs:8432) picked `Prod::UniformVec4`
for any `array_len > 1` before it checked for a matrix. At 7183f671 that
caller (then near nir.rs:9557) checked `matrix_cols` before `array_len > 1`,
so a matrix array element became a `Prod::UniformMat4Column`. Neither line
number was re-checked at the current tip.

In Mesa, unread elements and columns take no FAU word. `mat4_highp` is the
plain fp32 (non-fp16) case, which is still refused. `mat4_mul` is the
matrix-product consumer.

## 5. Every reference at the tip (HOST-ONLY, `compile_pair`)

| Reference | Source | Arrays read by the vertex shader | Verdict at the tip |
|---|---|---|---|
| `mat4_part` | hand-made | `mediump mat4 u_var[4]` at `[1]`, `[3]` | byte-equal (MATCHED) |
| `mat4_highp` | hand-made | `highp mat4 u_var[3]` at `[1]` | refused: a uniform array is not lowered yet (`#[ignore]`d, pinned) |
| `mat4_col` | hand-made | `mediump mat4 u_var[3]`, column `u_var[2][1]` only | byte-equal (MATCHED) |
| `mat2_part` | hand-made | `mediump mat2 u_var[4]` at `[3]` | byte-equal (MATCHED) |
| `mat4_first` | hand-made | `mediump mat4 u_var[3]` at `[0]`, beside a `mediump float` | byte-equal (MATCHED) since lower-uniarray-rest (the `fmax` tree model of `mali/andtree.rs` orders the FADD_IMM/FMAX words as Mesa does); before it, words 0-2, 5-7, 10-12 of the vertex varying were ordered differently |
| `mat4_mul` | hand-made | `mediump mat4 u_var[2]`, `gl_Position = u_var[1] * a_position` | refused: a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet (`#[ignore]`d, pinned) |
| `r71_mat` | `random.71`, bool compare removed | `mediump mat4 u_var0[5]` at `[0]`, `[2]`, `[4]` | byte-equal (MATCHED) |
| `r75_mat` | `random.75`, five compares removed | `mediump mat4 u_var3[3]` at `[1]` | byte-equal (MATCHED) |
| `r99_mat` | `random.99`, bool compare removed | `mediump mat4 u_var2[3]` at `[0]`, `[2]` (zero constants) | byte-equal (MATCHED) |
| `r75_mix` | `random.75`, struct compare removed | `mat4 u_var2`, `mat4 u_var3[3]` at `[1]`, `vec4 u_var4[5]` at `[0]`, `[2]`, `[4]` | differs at b89554513: FAU words 11-18 of both vertex variants are zero, Mesa's hold sixteen fp16 halves 48.0 to 63.0, a mediump mat4's probe values (`#[ignore]`d, `differences_pinned`); refused as "an integer or boolean value" at 7183f671 |
| `r99` | `random.99`, verbatim | `bool u_var0[1]` at `[0]`, `mediump mat4 u_var2[3]` at `[0]`, `[2]` | refused: back-end defect IrIndex (`#[ignore]`d, pinned) |

## 6. Caveats

- HOST-ONLY. The board's refusal list is 8ff01055's. The counts in section 1
  come from the host compile and link at 7183f671, not from a board run, and
  were not repeated at the current tip.
- The reductions (the lines removed, and random.99's fragment shader as the
  partner) were made for this item. Only `r99` is dEQP's own pair, verbatim.
- The six hand-made shapes are not dEQP's programs. A later `remeasure-402`
  should check whether dEQP cases of those shapes exist.
- The 31 still-refused cases need no new reference. Whether
  `lower-vsuniarr` takes all of them is for that item to check against
  `deqp_vsuniarr_*`, `deqp_vsuniarr2_*` and `deqp_vsuarr_init_*`.
