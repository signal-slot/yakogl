<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): mediump fragment-shader uniform shapes not covered by deqp_fsunif5

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: partly lowered** (plan #402, items `ref-fsunif6`, then
`lower-fsunif6`; issue #20). References: `tools/mali/testdata/deqp_fsunif6_*`,
pinned by `tests/mali_deqp_c/mali_deqp_fsunif6.rs`. Five of the eight are byte-equal
(section 4; the two M1 ones since `lower-fsunif-old`, section 5), three stay
refused. Everything is HOST-ONLY, measured at the tip
`45cc999e7` (section 1) and `c9cd9fdd2` (section 4); nothing ran on the
NanoPC-T6.

## 1. Measure

`tools/mali/deqp-host-measure.sh --jobs 4 --chunk 100` over the slices
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (5,838 cases; VK-GL-CTS
`93bca01`): 2,792 refuse on the host. **146** refuse first with "a mediump
fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or
int read in its own fp16 lane pairs or as one lane, or one declared highp"
(measure families: fs_struct_uniform 53, fs_mat_uniform 36, fs_other 34,
fs_int_uniform 23).

Coverage rule: a case is covered when its refusing fragment source (from the
measure's `src/`, trailing blanks trimmed) equals the `.frag` of an existing
`tools/mali/testdata/deqp_*` reference. 74 cases are covered
(`deqp_fsunif5_*` 31, `deqp_unif2_fs_struct_uniform` 7, `deqp_fsunif4_*`,
`deqp_fsunires_*`, `deqp_fsunif_*`, `deqp_unif2_fs_other`). **72** cases
(about 50 programs) are not. The site inside the compiler (file:line) was not
instrumented here, so shapes below are by program class, not by site.

## 2. Shapes and references (HOST-ONLY)

| Reference | Class | Example case | Cases with this program |
|---|---|---|--:|
| `initial_struct_in_array_fs` | `initial` bool/bvec4 struct_in_array, every compare `false` | `uniform_api.value.initial.render.struct_in_array.bool_bvec4_fragment` | 4 (also `_both`, `get_uniform`) (byte-equal since `lower-fsunif6`) |
| `initial_nested_fs` | same, `nested_structs_arrays` | `uniform_api.value.initial.render.nested_structs_arrays.bool_bvec4_fragment` | 4 (byte-equal since `lower-fsunif6`) |
| `mat2_add_float_lowp` | lowp mat2 + float | `shaders.matrix.add.uniform_lowp_mat2_float_fragment` | 1 |
| `mat2_sub_float` | mediump mat2 - float | `shaders.matrix.sub.uniform_mediump_mat2_float_fragment` | 1 |
| `mat4_mul_float` | mediump mat4 * float | `shaders.matrix.mul.uniform_mediump_mat4_float_fragment` | 1 |
| `mat2_div_float_lowp` | lowp mat2 / float | `shaders.matrix.div.uniform_lowp_mat2_float_fragment` | 1 (byte-equal at the tip, the test is not ignored) |
| `mat4_div_mat4_lowp` | lowp mat4 / mat4 | `shaders.matrix.div.uniform_lowp_mat4_mat4_fragment` | 1 (tip refusal: a fragment operand no reference draws, not the FS uniform one) |
| `rsg_basic_expr14` | random expression, uniform half beside a constant | `shaders.random.basic_expression.fragment.14` | 2 (`combined.14`) |

Each reference is the dEQP program verbatim (`.license` names the case),
drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`
(Mesa 26.2.1 drm-shim in `$CONNECTED_DEPS_DIR/mesa-shim`); `.nir.sha` from
`tools/mali/nir_refs.sh 'deqp_fsunif6_*'` (8 written, 0 errors). At
`45cc999e7` seven refused with the exact text pinned in `refusals_pinned`;
section 4 gives the state after `lower-fsunif6`.

## 3. Left uncovered (for a later item)

Up to eight shapes were taken. Still without a reference (same classes, other
operands): matrix `mul` of `vec2/vec3/vec4` by matrix (lowp/mediump), `mat2`
`mul`/`mul_assign` dynamic and uniform forms, `matrixcompmult` dynamic lowp,
`mul_assign.dynamic_highp_mat3`, `shaders.struct.uniform.dynamic_loop_struct_array`,
`uniform_api.random.23`, and about 25 `shaders.random.{basic_expression,
scalar_conversion,conditionals,swizzle,texture}` programs.

## 4. Lowering (plan #402 item `lower-fsunif6`)

From `proto-fsunif6`'s diff, on top of `lower-fsunif5`. All in `nir_fs.rs`
`Fs::bool_product` (the rounds that pair a `result *= compare(..)` chain's
32-bit masks):

- **De Morgan pairs.** When both leaves of a pair are 32-bit `inot`s
  (`Fs::inot32`: every member compared with `false`), the pair is
  `inot(ior(p, q))`, not `iand(inot p, inot q)` (nir_opt_algebraic.py:1783),
  so the whole product is one `LSHIFT_OR.i32` tree of the words. The operand
  that reads more words (`Fs::mask_words`) is first, the later leaf on a tie
  (`initial_nested_fs`: `LSHIFT_OR.i32 r1, r1^, 0x0.b00, r2^`, five words
  then two).
- **`iand` beside a De Morgan pair.** A later leaf that is the `inot` of an
  `ior` goes second when the earlier leaf reads more words
  (`deqp_unif2_fs_struct_uniform`: `LSHIFT_AND.i32 r1, r1^, 0x0.b00, r2^`).
  A general "more words first" rule for `iand` pairs breaks
  `deqp_fsunif5_nested_fs` (word `[25]`), so it is not used.
- **The colour.** `b2f(inot(m))` is `bcsel(m, 0.0, 1.0)`, the select's arms
  swapped (`initial_nested_fs`: `MUX.v2i16 r0, 0x3C000000.h11, 0x0,
  r0^.h00`).

These order rules are fitted to the references; where Mesa's order comes
from is not traced (`nir_opt_reassociate` is asahi's only, not panfrost's).

| Reference | State at `c9cd9fdd2` + `lower-fsunif6` | Refusal site / cause |
|---|---|---|
| `initial_struct_in_array_fs` | **byte-equal** (FAU words against the member values, `differences_members`) | |
| `initial_nested_fs` | **byte-equal** (same) | |
| `mat2_div_float_lowp` | byte-equal (since before; expect.json equals `deqp_fsunif5_mat2_div_float`) | |
| `mat2_add_float_lowp` | refused, FS uniform; **byte-equal** since `lower-fsunif-old` (section 5) | the "halves of two words of one matrix" guard: Mesa adds whole columns (`FADD.v2f16 r1, u2.w0, r0.h00`); expect.json equals `deqp_fsunires_mat2_add_float` |
| `mat2_sub_float` | refused, FS uniform; **byte-equal** since `lower-fsunif-old` (section 5) | same (`FADD.v2f16 r1, u2.w0, r0.neg.h00`) |
| `mat4_mul_float` | refused, FS uniform | same, FR4 (column sums, then `FMA.v2f16` by the varying) |
| `mat4_div_mat4_lowp` | refused, fragment operand | the `prods & !admitted` check; expect.json equals `deqp_fsunires_mat4_div_mat4`; FR4 |
| `rsg_basic_expr14` | refused, FS uniform | a constant-then-uniform-half operand in a product whose other operand is a constant plus a lane pair; Mesa also builds `MOV.i32 r2, u2.w0; MKVEC.v2i16 r2, u3.w1.h0, r2^.h0`, which no reference draws |

The same change makes `deqp_fsunif5_array_in_struct_initial` and
`deqp_unif2_fs_struct_uniform` byte-equal (their pins moved in
`tests/mali_deqp_c/mali_deqp_fsunif5.rs` and `tests/mali_deqp_e/mali_deqp_unif2.rs`). No glmark2
verdict moved (`mali_glmark2_corpus`: 27 of 33 scenes compile-clean).
`word_not_order`'s refusal of an `iand` of two `inot`s (lower-fsunif5) is
no longer reached from `bool_product`; whether `mix_product`'s `_both` path
still reaches it is not checked, so it stays.

## 5. lower-fsunif-old: the M1 shapes (plan #402)

HOST-ONLY, from proto-fsunif-old's diff. `nir_fs.rs` `column_lanes` takes a
column of a uniform `mat2` as it took a column of a varying `mat2`: an
operand that is an fp32-free uniform word (`Fs::uniform_dword`) counts as a
matrix leaf, so each column is one `FADD.v2f16 r, u2.wN, r0.h00` read in
place and the colour's `res[0][1] + res[1][1]` a `.h11` sum, as Mesa draws.
`mat2_add_float_lowp` and `mat2_sub_float` are byte-equal; their pins and
`#[ignore]`s are gone. `mat4_mul_float` (Mesa's factored sum before the
product), `mat4_div_mat4_lowp` and `rsg_basic_expr14` stay refused with
their texts.
