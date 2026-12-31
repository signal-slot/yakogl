<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): intvalvs, the vertex integer/boolean residue after train 3c, a lowering design

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `d5c762215`, `ae2fe717c`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387, item `intvalvs-refs`. **HOST-ONLY**: design and Mesa references only.
No change to the compiler, and nothing was run on a board. The host measure after
train 3c (`mali-deqp-families.md` section 21) found "an integer or boolean value"
(`MaliError::IntValue`) as the first refusal of 214 must-pass dEQP-GLES2 cases,
193 of them in the vertex shader, and named no design step for the 193. This note
lists them by shape and by refusal site, draws 20 Mesa 26.2.1 references
(`tools/mali/testdata/deqp_intvalvs_*`, pinned by `tests/mali_deqp_c/mali_deqp_intvalvs.rs`)
and orders the steps that lift them.

Citations: ours is `<file>:<line>` under `src/shaderc/online/mali/` at the tip
`fbdede7b5`. Mesa's words are quoted from the `text` of the references' own
`.expect.json` (Mesa 26.2.1's disassembler).

## 0. Summary

1. **193 vertex cases, one site.** Re-measured at `fbdede7b5`: 221 cases have
   this text as their first refusal, 193 in the vertex shader (28 in the
   fragment shader, `mali-fsintres-lowering.md`). All 193 are
   `dEQP-GLES2.functional.uniform_api.*`, all Fail on the board, and **all 193
   are refused at `nir.rs:5295`**: the end of `vs_chain_step`
   (`nir.rs:5156`), where a product of compare results
   `v_vtxOut *= compare_T(u, expected)` has a join order that none of the
   function's models holds.
2. **The measure's four shape names are one mechanism.** `float_compare` 88,
   `bvec_relational` 58, `ivec_operator` 18, `int_uniform` 18 and `bool_uniform`
   11 (the "int/bool uniform 29") are the measure's source-text classes. What
   the site tests is the chain's make-up, and it gives four conditions
   (section 2): **MX** scalar compares and products mixed, at the fourth factor
   (64 cases); **NP** products only, at the fifth (41); **OV** a scalar
   `bool == false` beside a vector's `==` (58); **MV** a vector's `==` in a
   chain of mixed kinds (30).
3. **Inflow from train 3b, confirmed case by case** (section 1.3). 188 of the
   193 first met this text at `00ec223e2` (vsuarr VA1, the commit that
   introduced `vs_chain_step`), 4 at `c31320197` (VA2) and 1 at `d7741d6e6`.
   Just before VA1 they stood at: arithmetic 99, vertex uniform precision 14,
   uniform array 5, vertex texture look-up 2, and **73 whose vertex shader
   compiled** (36 whole programs, 37 stopped by the fragment shader). VA1
   refuses those 73 because the pairwise words they compiled to have no
   reference.
4. **20 references.** They cover the four conditions and the five source
   classes (section 3). Five existing references pin the same vertex sources or
   the same conditions (`deqp_uniarray_struct`, four `deqp_vsuniarr2_*`; section
   3.3). All 20 are refused with exactly "Valhall: an integer or boolean value
   is not lowered yet". G310 words equal G610 words for all 20.
5. **Three steps** (section 5). IVS1 makes the struct-member and texel compares
   fp16 leaves, so that the worklist model of train 3b
   (`andtree.rs`, `vs_model_tree`) takes the float chains: up to 87 first
   refusals. IVS2 teaches that model 32-bit boolean leaves (`inot`, De Morgan,
   a vector's `==`): 58. IVS3 joins fp16 and 32-bit groups in one chain: 48.
   Of the 193, 89 have a fragment shader that compiles alone; the other 104 move
   to a fragment text (`gl_FragColor` lane 77, texture coordinate 26, fragment
   too large 1).

## 1. What was measured

### 1.1 The run

- **Cases.** The 10,597 cases of the board slices
  `tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608`, as section 21 of the
  families note.
- **Command** (VK-GL-CTS `93bca01`, prepared by the script into
  `$CONNECTED_DEPS_DIR/VK-GL-CTS-host`):

```sh
tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" \
    --out "$PWD/build/measure" --jobs 3 --chunk 100
python3 -I tools/mali/host-rank.py build/measure
```

- **Result at `fbdede7b5`.** 10,597 cases began, no chunk process crashed,
  4,243 cases meet a host refusal. "an integer or boolean value" is the first
  refusal of **221** (rank 4): **193 at stage `vs`**, 28 at `fs`. Section 21
  (`f54ef3d5f`) had 214 = 193 + 21. The vertex count is unchanged and the same
  193 cases. The fragment 28 are not this note's.
- The 193 use 74 distinct vertex shaders and one program each
  (`programs.tsv`).

### 1.2 The site

Each of the 193 programs was compiled through `tests/mali_ref`'s `route` in a
scratch worktree with a temporary `eprintln!` on every
`Err(MaliError::IntValue)` and `ok_or(MaliError::IntValue)` under
`src/shaderc/online/mali/` (32 lines in `nir.rs`, `nir_fs.rs`, `andtree.rs`),
and a second print of the chain's state at `nir.rs:5290`. Neither print is
committed. Result:

| Site | What it is | Cases |
|---|---|--:|
| `nir.rs:5295` | `vs_chain_step`: no model for the chain (`model` is `None`, `nir.rs:5279-5286`) and it has more than three factors or a vector's `==` | **193** |
| every other `IntValue` site | | 0 |

`vs_chain_step` holds a product of compare results as a `MaskChain`
(`nir.rs:4782`) and builds Mesa's `iand` tree for it when one of these holds
(`nir.rs:5279-5286`):

- a statement chain of fp16 compares and products of them: the worklist model
  (`vs_model_ok` `nir.rs:5376`, `vs_model_tree` `nir.rs:5399`, `andtree.rs`);
- a statement chain whose factors are all a compare's own select
  (`simple`): `vs_mask_tree` (`nir.rs:5069`);
- a chain of up to four factors that are all selects or all products, or two
  factors with the second a product.

Any other chain is "poisoned" (`pairwise`): it keeps the walk's pairwise
products while it has at most three factors and no vector `==`, and is refused
at `:5295` beyond that.

### 1.3 Where the cases stood before train 3b

The 193 programs were compiled with `compile_pair` at seven commits between
`9dd0be67` (section 20's tip, after train 3a) and the tip:

| Commit | "integer or boolean" | Other first refusals of the 193 |
|---|--:|---|
| `7283204d3` (before VA1; same as `9dd0be67`) | 0 | arithmetic 99, **compiles 36**, texture coordinate (fs) 21, `gl_FragColor` lane (fs) 16, vertex uniform precision 14, uniform array 5, vertex texture look-up 2 |
| `00ec223e2` (vsuarr VA1: `vs_chain_step`) | 188 | uniform array 5 |
| `c31320197` (vsuarr VA2 with unif2 U8) | 192 | uniform array 1 |
| `5a24fedbb` (vsunif V3 part), `8ec15154a` | 192 | uniform array 1 |
| `d7741d6e6` (lower-uniarray-rest), `a263c846b`, tip | 193 | none |

By the measure's shape, the text each case had before VA1:

| Shape | Cases | Before VA1 |
|---|--:|---|
| `float_compare` | 88 | compiles 36, texture coordinate (fs) 21, `gl_FragColor` lane (fs) 16, vertex uniform precision 14, uniform array 1 |
| `bvec_relational` | 58 | arithmetic 57, uniform array 1 |
| `ivec_operator` | 18 | arithmetic 18 |
| `int_uniform` | 18 | arithmetic 16, uniform array 2 |
| `bool_uniform` | 11 | arithmetic 8, vertex texture look-up 2, uniform array 1 |

So the families note's inference holds, with one correction. The inflow is
train 3b's, but it is VA1's compare chain, not the uniform rows: 120 cases came
from a vertex refusal that VA1, VA2 or `d7741d6e6` lifted, and **73 cases
(the 36 that compiled and the 37 that stopped in the fragment shader) had a
vertex shader that compiled before VA1**. VA1 refuses them on purpose: the chain
was built pairwise, and `tests/mali_deqp_e/mali_deqp_uniarray.rs` records for
`deqp_uniarray_struct` that those words were not Mesa's. This note did not
compare the other 72 pre-VA1 vertex programs with Mesa.

## 2. The 193 cases, by shape and by condition

"Condition" is the state of the `MaskChain` at `:5295` (the temporary print):
`odd` (a scalar `bool == false`, whose `inot` Mesa has before the product is a
select), `vector` (a factor is a vector's `==`), and which factors are a
compare's own select (`simple`) or a product (`nested`).

| Condition | Chain state at `:5295` | Cases |
|---|---|--:|
| **MX** | no `odd`, no `vector`; selects and products mixed; refused at the 4th factor (`n > 3`), or later for a `random` case | **64** |
| **NP** | no `odd`, no `vector`; every factor a product; refused at the 5th (`n <= 4` fails) | **41** |
| **OV** | `odd` and `vector`; refused at the 2nd or 3rd factor (`random.74`: the 4th) | **58** |
| **MV** | `vector`, no `odd`; selects, products and zero tests mixed; refused at the 2nd to 8th factor | **30** |
| | **total** | **193** |

The measure's shapes against the conditions. Every shape has its cases in a
condition, and every condition has a step (section 5):

| Shape (measure) | Cases | MX | NP | OV | MV | Owning step |
|---|--:|--:|--:|--:|--:|---|
| `float_compare` | 88 | 47 | 41 | | | IVS1 (87), IVS3 (1: `random.51`) |
| `bvec_relational` | 58 | | | 57 | 1 | IVS2 (57), IVS3 (1: `random.17`) |
| `ivec_operator` | 18 | 14 | | | 4 | IVS3 |
| `int_uniform` | 18 | 2 | | | 16 | IVS3 |
| `bool_uniform` | 11 | 1 | | 1 | 9 | IVS3 (10: `random.49` and the nine MV), IVS2 (1: `random.74`) |
| **total** | **193** | **64** | **41** | **58** | **30** | |

The cases by dEQP group and the chain dEQP writes. `F` is `compare_float`,
`V4` `compare_vec4` (a product of four `compare_float`), `B(f)` / `B(t)`
`compare_bool(.., false / true)`, `BV4` `compare_bvec4`, `TX` a `compare_vec4`
of a vertex texture look-up. All groups are under
`dEQP-GLES2.functional.uniform_api.`; a group's cases are its `_vertex` and
`_both` variants under `info_query`, `value.initial.{get_uniform,render}`,
`value.assigned.{by_pointer,by_value}.{get_uniform,render}` and, for
`array_in_struct`, `value.assigned.basic_array_assign_{full,partial}`.

| Cond. | dEQP group (`*.<group>.<types>_{vertex,both}`) | Chain | Cases | Reference |
|---|---|---|--:|---|
| MX | `struct_in_array.float_vec4` | `F V4 F V4 F V4` | 14 | `fv_sia6` |
| MX | `array_in_struct.float_vec4` | `F V4 F F F V4 V4 V4` | 18 | `fv_ais8`; `deqp_uniarray_struct` (the `_both` source) |
| MX | `nested_structs_arrays.float_vec4` | `F V4 F F F V4 F V4 V4` | 14 | `fv_nsa9` |
| MX | `multiple_nested_structs_arrays` | the nine float factors, then nine of `int`/`ivec4`, then nine of `bool`/`bvec4` (27) | 14 | `multi_nsa27` |
| MX | `random.{49,51,53,71}` | fp16 products then a scalar (`random.71`: three `compare_mat4`, `B(t)`) | 4 | `rnd71`; `deqp_vsuniarr2_mat4_mixed` (`random.53`) |
| NP | `struct_in_array.sampler2D_samplerCube` | `TX` x 6 | 12 | `tex_sia6` |
| NP | `array_in_struct.sampler2D_samplerCube` | `TX` x 8 | 16 | `tex_ais8` |
| NP | `nested_structs_arrays.sampler2D_samplerCube` | `TX` x 9 | 12 | `tex_nsa9` |
| NP | `random.75` | `compare_vec3`, two `compare_mat4`, three `compare_vec4` | 1 | `rnd75` |
| OV | `basic_struct.bool_bvec4` (9), `unused_uniforms.bool_bvec4` (2) | `B(f) BV4` | 11 | `bb_struct2` |
| OV | `struct_in_array.bool_bvec4` | `B BV4` x 3, the bools `(t,f,f)`, `(f,t,t)` or `(f,f,f)` | 14 | `bb_sia6_tff`, `bb_sia6_fff` |
| OV | `array_in_struct.bool_bvec4` | `B BV4 B B B BV4 BV4 BV4` | 18 | `bb_ais8` |
| OV | `nested_structs_arrays.bool_bvec4` | `B BV4 B B B BV4 B BV4 BV4` | 14 | `bb_nsa9` |
| OV | `random.74` | `F B(f) compare_mat3 compare_ivec3` | 1 | `deqp_vsuniarr2_struct_nested` (same source) |
| MV | `multiple_basic` | `F compare_ivec3 compare_mat3 compare_bvec2` | 10 | `multi_basic` |
| MV | `random.{2,8,17,21,25,29,37,41,61,64,65,67,72,76,78,82,83,87,90,94}` | a vector's `==` among floats, products, ints and look-ups | 20 | `rnd64`, `rnd76`, `rnd82`, `rnd90`, `rnd94`; `deqp_vsuniarr2_{mat2_struct,bvec3_part}` (`random.17`, `.67`) |
| | | **total** | **193** | |

`multiple_nested_structs_arrays` is counted under MX because its chain is
refused at the fourth factor (the float part, the chain of
`nested_structs_arrays.float_vec4`). Its other 23 factors are OV's and MV's, so
it needs all three steps.

Every case in the table is a must-pass case of `tools/cts/gles2-mustpass.txt`
and Fail on the NanoPC-T6 at `37305608`.

## 3. The references

### 3.1 The twenty `deqp_intvalvs_*`

Each pair is the program dEQP-GLES2 writes for the case, verbatim from the
measure's `programs/<hash>.vert|.frag` (the `.license` files name the case).
Each was drawn with `tools/mali/deqp_ref.sh <pair> <prefix> --instrument shim`:
`tools/mali/drm_shim_ref.sh run` on Mesa 26.2.1's G610 drm-shim, then
`pan_ref_diff.py extract --draw`. The `.nir.sha` siblings come from
`tools/mali/nir_refs.sh`. "vs words" is the word count of `vs.varying`, the
varying program that holds the chain (`VARYING_WORDS` in the test); `vs.position`
is 24 words in all of them. "fs" says whether the fragment shader carries a
chain of its own.

| Ref (`deqp_intvalvs_*`) | dEQP case (`uniform_api.`) | Cond. | vs words | fs |
|---|---|---|--:|---|
| `fv_sia6` | `info_query.struct_in_array.float_vec4_vertex` | MX | 48 | pass-through |
| `fv_ais8` | `info_query.array_in_struct.float_vec4_vertex` | MX | 58 | pass-through |
| `fv_nsa9` | `info_query.nested_structs_arrays.float_vec4_vertex` | MX | 65 | pass-through |
| `multi_nsa27` | `info_query.multiple_nested_structs_arrays.vertex` | MX (then OV, MV) | 152 | pass-through |
| `rnd71` | `random.71` | MX | 80 | chain (88 words) |
| `tex_sia6` | `info_query.struct_in_array.sampler2D_samplerCube_vertex` | NP | 79 | pass-through |
| `tex_ais8` | `info_query.array_in_struct.sampler2D_samplerCube_vertex` | NP | 101 | pass-through |
| `tex_nsa9` | `info_query.nested_structs_arrays.sampler2D_samplerCube_vertex` | NP | 110 | pass-through |
| `rnd75` | `random.75` | NP | 79 | chain (84) |
| `bb_struct2` | `value.initial.render.basic_struct.bool_bvec4_vertex` | OV | 9 | pass-through |
| `bb_sia6_tff` | `info_query.struct_in_array.bool_bvec4_vertex` | OV | 28 | pass-through |
| `bb_sia6_fff` | `value.initial.get_uniform.struct_in_array.bool_bvec4_vertex` | OV | 21 | pass-through |
| `bb_ais8` | `info_query.array_in_struct.bool_bvec4_vertex` | OV | 35 | pass-through |
| `bb_nsa9` | `info_query.nested_structs_arrays.bool_bvec4_vertex` | OV | 36 | pass-through |
| `multi_basic` | `info_query.multiple_basic.vertex` | MV | 39 | pass-through |
| `rnd64` | `random.64` | MV | 32 | pass-through |
| `rnd76` | `random.76` | MV | 22 | pass-through |
| `rnd82` | `random.82` | MV | 38 | chain (42) |
| `rnd90` | `random.90` | MV | 30 | chain (33) |
| `rnd94` | `random.94` | MV | 74 | chain (67) |

At `fbdede7b5` every one was refused by the vertex compile with exactly
"Valhall: an integer or boolean value is not lowered yet". Section 5.1 has what
each step lifted since (`LOWERED` and `REFUSED` in
`tests/mali_deqp_c/mali_deqp_intvalvs.rs`).

### 3.2 How three kinds of pair were drawn

- **Seventeen pairs** drew with the in-tree `deqp_ref.sh --instrument shim`
  (`--uniform-values`).
- **`rnd82`** has a `samplerCube` array inside a struct, which
  `gl_ref.py --uniform-values` does not set (the run stops). It was drawn with
  the in-tree `deqp_ref.sh --instrument shim --zero-uniforms`: every uniform
  word is 0.
- **`tex_sia6`, `tex_ais8`, `tex_nsa9`** have a `sampler2D` and a
  `samplerCube` as struct members. The in-tree `gl_ref.py` cannot bind them:
  `--uniform-values` stops, and `--zero-uniforms` leaves both kinds on unit 0,
  which GL rejects at the draw (`GL_INVALID_OPERATION in glDrawArrays`). They
  were drawn the way `mali-texcoord-lowering.md` section 6 drew its five
  `uapi_*` pairs: with a scratch copy of `tools/mali` whose `gl_ref.py` lists
  sampler leaves through `uniform_leaves()` (each leaf gets the next texture
  unit) and skips them in `uniform_settings()`. Nothing else differs:
  `drm_shim_ref.sh`, the shim and `pan_ref_diff.py` are the tree's. Drawn again
  with the unit order reversed, each `expect.json` is byte-identical, so the
  words do not depend on the units. Their `.nir.sha` files come from the same
  scratch copy. With the tree's tools `nir_refs.sh` reports them `NO-DRAW` and
  `g310_check.sh` `NO-OPTION-SET`.
- No `expect.json`, `.vert` or `.frag` was edited by hand.
- The shim was built anew for this item (`drm_shim_ref.sh build` from the
  26.2.1 tarball of `third_party/mesa-26.2.1/UPSTREAM`). It redraws
  `gm2_cf_ifelse_vs`, `deqp_fsintres_fn_arr_bool` and
  `deqp_vs16ref_uapi_ivec3` byte-identical to the committed files.
- G310: `tools/mali/g310_check.sh 'deqp_intvalvs_*'` gives 17 identical, 0
  differ, 3 skipped. The three `tex_*`, checked with the scratch copy, are
  identical too.

### 3.3 Existing references of the same cases

| Existing reference | Case | Condition | Pinned in |
|---|---|---|---|
| `deqp_uniarray_struct` | `array_in_struct.float_vec4_both` (the vertex source of seven of the 18 cases) | MX | `tests/mali_deqp_e/mali_deqp_uniarray.rs`, refused with this text; drawn with every uniform 0 |
| `deqp_vsuniarr2_mat4_mixed` | `random.53` | MX | `tests/mali_deqp_e/mali_deqp_vsuniarr2.rs`, refused with this text |
| `deqp_vsuniarr2_mat2_struct` | `random.17` | MV | same |
| `deqp_vsuniarr2_bvec3_part` | `random.67` | MV | same |
| `deqp_vsuniarr2_struct_nested` | `random.74` | OV | same |

`fv_ais8` is the `_vertex` variant of `deqp_uniarray_struct`'s group: other
expected constants and the struct members set. The four `random` cases above
were not drawn again.

## 4. Mesa's words

All chains end the same way: one boolean, `CSEL.u32.eq r0, r0^, 0x0, 0x0,
0x3F800000` (`b2f`), `FMA.f32 r0, r0^, 0x0, r0^`, then the varying store. The
forms below are how the boolean is made.

### 4.1 MX and NP with float leaves: one `fmax` tree and one compare

`fv_sia6` (`F V4 F V4 F V4` of struct members), the first element:

```
MOV.i32 r0, u6.w0
V2F32_TO_V2F16 r0, u5.w1, r0^              members m0 and m1.x: fp32 words, narrowed as a pair
FADD.v2f16 r1, r0.h00, u13.w0              m0 - expected (the constant from the FAU)
MOV.i32 r2, u7.w0
V2F32_TO_V2F16 r2, u6.w1, r2^              m1.y, m1.z
MOV.i32 r3, u8.w0
V2F32_TO_V2F16 r3, u7.w1, r3^              m1.w and the next element's m0
MKVEC.v2i16 r0, r0^.h1, r2.h0              (m1.x, m1.y) as one pair
FADD_IMM.v2f16 r0, r0^, #0xBA143D66        minus the two expected halves
MKVEC.v2i16 r2, r2^.h1, r3.h0              (m1.z, m1.w)
FADD_IMM.v2f16 r2, r2^, #0x45EC4897
FMAX.v2f16 r0, r0^.abs.h00, r0^.abs.h11    max(|dx|, |dy|)
FMAX.v2f16 r2, r2^.abs.h11, r2^.abs.h00    max(|dw|, |dz|)
FMAX.v2f16 r0, r2^.h00, r0^.h00
...
FMAX.v2f16 r0, r1^.h00, r0^.h00            the last join
FCMP_OR.v2f16.lt.m1 r0, r0^.h00, u14.w1, 0x0   one compare against 0.05 (fp16, FAU)
S16_TO_S32 r0, r0^.h0
CSEL.u32.eq r0, r0^, 0x0, 0x0, 0x3F800000
```

- Every `compare_float` of every factor, scalar or inside a `compare_vec4`, is
  one leaf of **one** `fmax` tree, and there is a single
  `FCMP_OR.v2f16.lt.m1`: `iand(flt(a, c), flt(b, c))` is `flt(fmax(a, b), c)`
  all the way up. `fv_sia6` has 14 `FMAX.v2f16` for 15 leaves, `fv_ais8` 19 for
  20, `fv_nsa9` 20 for 21 (one `FCMP_OR` each).
- A struct's `mediump float` and `vec4` members are fp32 FAU words in
  declaration order, narrowed in pairs across member borders
  (`V2F32_TO_V2F16 r0, u5.w1, u6.w0` is `m0` with `m1.x`), then put back into
  the pairs the compares want with `MKVEC.v2i16`. An odd last word narrows alone
  (`FADD.f32 r4.h0, u12.w1, 0x0.neg`). This is the narrowing of
  `mali-vsuarr-lowering.md` VA3 for `float`/`vec4` members.
- The texel chains are the same tree over look-up results. `tex_sia6`:
  `TEX_SINGLE..16.2d.zero` (or `.cube`, after one `CUBEFACE1`/`CUBEFACE2_V9`
  sequence shared by all cube look-ups) writes two fp16 pairs, each takes
  `FADD_IMM.v2f16 rN, rN^, #<expected pair>` directly, then 23 `FMAX.v2f16` and
  one `FCMP_OR.v2f16.lt.m1`. Six look-ups in `tex_sia6`, eight in `tex_ais8`,
  nine in `tex_nsa9`.
- `rnd75` (plain uniforms: `vec3`, a `mat4` array, `vec4`s) is 46 `FMAX.v2f16`
  and one `FCMP_OR`.

### 4.2 OV: 32-bit bool words, `.not`, and De Morgan

A bool uniform is one 32-bit word, `0` or `~0`. `b == true` is the word,
`b == false` its `inot`, a `bvec4 == bvec4(..)` the `iand` of its four lanes'
terms. Two negations join as the negation of an `ior`.

`bb_struct2` (`compare_bool(m0, false)`, `compare_bvec4(m1, bvec4(false))`):
all five terms are negations, so the whole chain is one `ior` and the final
select has its arms swapped:

```
MOV.i32 r0, u5.w1
LSHIFT_OR.i32 r0, u6.w0, 0x0.b00, r0^
LSHIFT_OR.i32 r0, r0^, 0x0.b00, u7.w1
LSHIFT_OR.i32 r0, r0^, 0x0.b00, u7.w0
LSHIFT_OR.i32 r0, r0^, 0x0.b00, u6.w1
CSEL.u32.eq r0, r0^, 0x0, 0x3F800000, 0x0      1.0 where the ior is 0
```

`bb_sia6_fff` is the same with 14 `LSHIFT_OR.i32` in three groups (one per
struct), still one swapped `CSEL`. `bb_sia6_tff` mixes true and false terms:

```
LSHIFT_OR.i32 r0, 0x0, 0x0.b00, u8.w0.not      inot of a false-expected lane
LSHIFT_AND.i32 r0, u8.w1, 0x0.b00, r0^         iand with a true-expected lane
LSHIFT_OR.i32 r1, 0x0, 0x0.b00, u7.w1.not
LSHIFT_AND.i32 r0, r0^, 0x0.b00, r1^
LSHIFT_AND.i32 r0, r0^, 0x0.b00, u7.w0
...
CSEL.u32.eq r0, r0^, 0x0, 0x0, 0x3F800000
```

- `inot` is `LSHIFT_OR.i32 r, 0x0, 0x0.b00, x.not`; `iand` and `ior` are
  `LSHIFT_AND.i32` / `LSHIFT_OR.i32` with shift `0x0.b00`. These are the mask
  words of `mali-intval-rest-lowering.md` 4.2 and 4.4 and
  `mali-fsintres-lowering.md` 4.1.
- Two adjacent negations that Mesa meets as a pair become
  `inot(ior(a, b))`: `bb_ais8` has `LSHIFT_OR.i32 r1, u6.w0, 0x0.b00, r1^` then
  `LSHIFT_OR.i32 r1, 0x0, 0x0.b00, r1^.not`. Which pairs meet is the worklist's
  order (section 5, IVS2), not the source order: `bb_sia6_tff` has nine `.not`
  and no `ior`, `bb_ais8` eight `.not`, two of them over an `ior` pair.
- The select's arms swap only when the root itself is a negation
  (`bb_struct2`, `bb_sia6_fff`).

### 4.3 MV: ints, zero tests and the two mask widths

`multi_basic` (`F`, `compare_ivec3`, `compare_mat3`, `compare_bvec2`):

```
... three FMAX groups of the mat3's columns ...
MOV.i32 r2, 0x0
ICMP_OR.u32.eq.m1 r2, u7.w1, 0x7060504.b2, r2^     ivec3 lane against a small constant (a byte of a constant word)
MOV.i32 r3, u12.w0
ICMP_AND.u32.eq.m1 r2, u8.w0, r3^, r2^             the next lane's ieq fused with the first (ICMP_AND)
...
ICMP_OR.u32.eq.m1 r3, u7.w0, r3^, 0x0
LSHIFT_AND.i32 r2, r2^, 0x0.b00, r3^               the third lane
...
FCMP_OR.v2f16.lt.m1 r1, r1^.abs.h00, u13.w0, 0x0   the scalar compare_float, alone
S16_TO_S32 r1, r1^.h0
LSHIFT_AND.i32 r1, r2^, 0x0.b00, r1^               (ivec3 mask) & (float mask)
FCMP_OR.v2f16.lt.m1 r0, r0^.h00, u13.w0, 0x0       the mat3's fmax tree
S16_TO_S32 r0, r0^.h0
LSHIFT_AND.i32 r0, r1^, 0x0.b00, r0^
MOV.i32 r1, u5.w1
LSHIFT_AND.i32 r1, u6.w0, 0x0.b00, r1^             bvec2(true, true): the two words
LSHIFT_AND.i32 r0, r1^, 0x0.b00, r0^
```

- An `ivecN == ivecN(..)` is `ICMP_OR.u32.eq.m1` per lane, the second lane
  fused as `ICMP_AND.u32.eq.m1 .., r_prev`, further lanes joined with
  `LSHIFT_AND.i32`. A constant in -128..127 is a byte lane of a constant word
  (`0x7060504.b2`); another comes from the FAU.
- fp16 compares of one constant still merge by `fmax`, but **only inside a run
  that no 32-bit term splits**: `multi_basic`, `rnd90` and `rnd71` have two
  `FCMP_OR.v2f16.lt.m1` each, `rnd94` four.
- A 16-bit mask meets a 32-bit one in two ways. In `multi_basic`, `rnd90`,
  `rnd71` the 16-bit mask is widened first (`S16_TO_S32 r, r^.h0`) and the join
  is `LSHIFT_AND.i32 r, m32, 0x0.b00, m16as32`: the 32-bit mask is the first
  source. In `rnd76`, `rnd64`, `rnd94` the join is **`LSHIFT_AND.v2i16 r0,
  m16.h00, 0x0.b00, m32`**: the 16-bit mask is the first source, the `iand` is
  16 bits wide and reads the 32-bit mask's low half, and one `S16_TO_S32`
  follows later. This is `pan_nir_lower_bool_to_bitsize` taking the `iand`'s
  size from its first source, the rule `mali-fsintres-lowering.md` 4.4 reads in
  the fragment walk. It is read here from six references and is not proven
  beyond them.
- Two zero tests join as a `umax`: `rnd76` (`compare_ivec2(u, ivec2(0, 0))`)
  has `CSEL.u32.gt r2, u7.w0, r2^, u7.w0, r2^` then `ICMP_OR.u32.eq.m1 r2, r2^,
  0x0, 0x0`. `Mask::Zero` and `vs_mask_join` (`nir.rs:4998`) already make this
  pair.
- A `bvecN == bvecN(false, ..)` in a mixed chain is the OV form:
  `rnd76` starts `LSHIFT_OR.i32 r0, u6.w0, 0x0.b00, r0^`, `LSHIFT_OR.i32 r0,
  0x0, 0x0.b00, r0^.not`.

`multi_nsa27` (152 words) has all of the above in one chain: 19 `FMAX.v2f16`
and two `FCMP_OR`, 16 `ICMP_OR.u32.eq.m1` and five `ICMP_AND`, 39
`LSHIFT_AND.i32`, eight `.not` and two `ior` pairs.

## 5. Steps

A step is one commit of a train pull request. Each moves its references from
`REFUSED` to `LOWERED` in `tests/mali_deqp_c/mali_deqp_intvalvs.rs` (or in the existing test
that holds them) in the same commit, and re-runs `tests/mali_deqp_e/mali_deqp_vsuarr.rs`,
`mali_deqp_vsuniarr*.rs`, `mali_deqp_uniarray.rs` and `mali_deqp_vs16ref.rs`,
whose chains the same code builds. "Forecast" is the number of first refusals
that go away, an upper bound: 89 of the 193 cases have a fragment shader that
compiles alone (the link was not measured), and the other 104 move to the
fragment shader's text.

| Step | Lifts | Code site | References | First refusals | of which fs compiles alone | then fs text |
|---|---|---|---|--:|--:|---|
| **IVS1** | MX float chains of struct members, NP texel chains | `vs_cmp_side` (`nir.rs:4612`), the struct-member narrowing, `vs_model_ok` (`nir.rs:5376`) | `fv_sia6`, `fv_ais8`, `fv_nsa9`, `tex_sia6`, `tex_ais8`, `tex_nsa9`, `rnd75`, `deqp_uniarray_struct` | 87 (46 + 40 + `random.75`) | 43 | `gl_FragColor` lane 24, texture coordinate 20 |
| **IVS2** | OV | `andtree.rs` (leaf kinds and two rules), `vs_model_ok`, `vs_model_tree` (`nir.rs:5399`), `vs_mask_value` (`nir.rs:5035`) | `bb_struct2`, `bb_sia6_tff`, `bb_sia6_fff`, `bb_ais8`, `bb_nsa9`, `deqp_vsuniarr2_struct_nested` | 58 | 25 | `gl_FragColor` lane 33 |
| **IVS3** | MV, and MX's mixed chains | `andtree.rs` (the `flt` merge per run), `vs_model_tree`, `vs_mask_join` (`nir.rs:4998`), `vs_mask32` (`nir.rs:4911`) | `multi_basic`, `multi_nsa27`, `rnd64`, `rnd71`, `rnd76`, `rnd82`, `rnd90`, `rnd94`, `deqp_vsuniarr2_{mat4_mixed,mat2_struct,bvec3_part}` | 48 (MV 30, `multiple_nested_structs_arrays` 14, `random.{49,51,53,71}`) | 21 | `gl_FragColor` lane 20, texture coordinate 6, fragment too large 1 |
| | | | **sum** | **193** | **89** | **104** |

The last two columns are counted per case: the fragment shader's own compile
at the tip (`route`'s `fs`), for the cases of each step.

1. **IVS1, fp16 leaves for struct members and texels.** The chain of
   `fv_sia6` reaches `:5295` with four leaves that are all `Mask::Pos`: the
   walk built each `compare_float` of a struct member as a 32-bit
   `flt(fabs(fadd(..)), 0.05)` (the temporary print: `Alu(Fcmp(Lt)) bits=32`
   over `Alu(Fabs) bits=32`), so `vs_cmp_side` does not see an fp16 compare and
   `vs_model_ok` rejects the chain. Mesa narrows the members and compares at
   fp16 (4.1). The step: (a) narrow a struct's `mediump float`/`vecN` member
   words as Mesa does (pairs across member borders, `MKVEC.v2i16` to regroup, a
   lone last word by `FADD.f32 r.h0`), which is VA3's narrowing for
   non-matrix members; (b) let `vs_cmp_side` take the compare of such a lane,
   and of a vertex look-up's fp16 result lane, as `Mask::Cmp16`. The chain is
   then a statement chain of fp16 compares and products of them, and the
   existing worklist model builds its `fmax` tree. Check `rnd75` first: its
   leaves are plain uniforms, and it shows whether anything beyond the leaf
   kind stops an all-products chain of six. Why the texel chains' leaves are
   `Mask::Pos` was not traced to a line. dEQP groups:
   `uniform_api.*.{struct_in_array,array_in_struct,nested_structs_arrays}.{float_vec4,sampler2D_samplerCube}_{vertex,both}`.
2. **IVS2, 32-bit boolean leaves in the worklist model.** `andtree.rs` models
   Mesa's `nir_opt_algebraic` worklist for leaves that are all `flt(x, c)` of
   one constant. Give it two more leaf kinds, a 32-bit boolean and its
   negation, and the rules 4.2 shows: `ieq(b, false)` is `inot(b)`,
   `iand(inot(a), inot(b))` is `inot(ior(a, b))`, and a `bvecN == const` enters
   as the `iand` of its lanes' terms. `vs_model_ok` then admits a chain with
   `Mask::Pos`/`Mask::Neg` leaves, `vs_model_tree` emits `Alu::Iand`,
   `Alu::Ior` and `Alu::Inot` nodes in the model's order, and `vs_mask_value`
   already swaps the select's arms for a `Mask::Neg` root. The five `bb_*`
   differ only in which terms are negated and how many structs there are, so
   they fix the model's pairing: `bb_struct2` and `bb_sia6_fff` (all negations,
   one `ior`), `bb_sia6_tff` (no pair of negations meets), `bb_ais8` and
   `bb_nsa9` (two pairs meet). The `.nir.sha` files and `NIR_DEBUG=print_vs`
   on the shim give the order when the words alone do not. dEQP groups:
   `uniform_api.*.{basic_struct,struct_in_array,array_in_struct,nested_structs_arrays,unused_uniforms}.bool_bvec4_{vertex,both}`.
3. **IVS3, fp16 and 32-bit groups in one chain.** With both leaf kinds in the
   model: merge `flt`s by `fmax` only inside a run that the model's order keeps
   together (4.3: two to four `FCMP_OR` per chain); add `ieq` leaves of an
   `ivecN ==` (`ICMP_OR`, the fused `ICMP_AND` for the second lane) and keep
   `Mask::Zero`'s `umax` pair; and choose the width of each mixed `iand` from
   its first source (`LSHIFT_AND.v2i16 m16.h00, 0x0.b00, m32` against
   `S16_TO_S32` + `LSHIFT_AND.i32`). `vs_mask_join`'s last arm always widens to
   32 bits today (`vs_mask32`). Start with `rnd90` (two factors) and
   `multi_basic` (four), then `rnd76` and `rnd64` for the 16-bit join, and
   `multi_nsa27` last: it passes only when IVS1, IVS2 and IVS3 all hold. dEQP
   groups: `uniform_api.*.multiple_basic.{vertex,both}`,
   `uniform_api.*.multiple_nested_structs_arrays.{vertex,both}`,
   `uniform_api.random.*` (24 cases).

### 5.1 What landed (train `mali-train-ivs`)

The outcome of each step is the test's: `LOWERED` and `REFUSED` in
`tests/mali_deqp_c/mali_deqp_intvalvs.rs`.

**IVS1, the float chains of struct members: landed.** `fv_sia6`, `fv_ais8` and
`fv_nsa9` are byte-equal (`LOWERED`). The vertex shaders of `rnd75` and
`deqp_uniarray_struct` are byte-equal too (their varying programs compared
with a pass-through fragment shader, not a committed test); both pairs stop at
their fragment shader's own chain ("a `gl_FragColor` lane other than the
varying's own lane or a constant"), which `REFUSED` and
`tests/mali_deqp_e/mali_deqp_uniarray.rs` now pin. What it took, each read from Mesa's NIR
after every pass (`NIR_DEBUG=print_vs` on the drm-shim):

- **The leaf.** `compare_float(u_var[0].m0, -4.60)` gives the walk the member's
  load itself as the operand of `a - b`, and the front end classes that load
  High, so the difference was built at 32 bits. A member the struct declares
  mediump is now narrowed whatever class the read has (`vs_is_member32`,
  `Nir::member_f16`). Inside `compare_vec4` the class was Medium already.
  A member compared with 0.0 (`compare_float(u_var.m0, 0.00)`,
  `deqp_unitype_vsapi_struct`, on main since plan 402's lower-vsunif-prec)
  keeps its `abs` at the narrowing: the narrowed word less 0.0 is the word
  (`vs_alu16u`), so the narrowing keeps its place before the other
  members' and pairs as `(m0, m1.x)`.
- **The pairs of one member.** Mesa's first `nir_opt_vectorize` sees the four
  `fadd`s of one `f2fmp(m1)` and joins x with y and z with w; the loads are
  cut into 16-byte rows only later, so the pair is `vec2(m1.x, m1.y)` of two
  narrowings (`MKVEC.v2i16 r0, r0^.h1, r2.h0`) unless the two words are one
  aligned pair. `vs_vectorize16` builds that `vec2` at the join of the two
  leaves, after the member's last narrowing, and `pair_narrowings` drops it
  when it is a narrowed pair whole.
- **Two scalars of one narrowed pair.** The second `nir_opt_vectorize` (after
  `pan_nir_lower_bool_to_bitsize`) joins two scalar `fadd`s that read the two
  lanes of one `f2f16` pair, whatever their statements: `fv_ais8`'s
  `m2[1]` and `m2[2]` (`FADD_IMM.v2f16 r2, r2^, #0x48C9C7F6`). `pair_narrowings`
  does it once the pairs are known.
- **A load of its own.** The last three words of the last struct are one load
  that nothing joined; its first two words narrow as a pair all the same.
- **The worklist model** (`andtree.rs`) was wrong for a chain that starts with a
  scalar compare, in three places, and is now nir_search.c's own:
  1. the chain starts at `fmul(f2fmp(1.0), ..)`: the 1.0 is no constant to the
     first run (`fmul(b2f(a), b)` gives `bcsel(a, fcanonicalize(f2fmp(1.0)),
     0.0)`), and `nir_opt_constant_folding` makes it one after it
     (`bcsel(a, 1.0, 0.0)` is `b2f(a)` in the second run);
  2. a 0.0 a replacement makes is its own `load_const` until `nir_opt_cse`, so
     `bcsel(a, bcsel(b, c, d), d)` does not take a select made in the same run;
  3. a user of a replaced instruction is visited again only when its automaton
     state changes. The classes were computed from nir_opt_algebraic.py with
     nir_algebraic.py's `TreeAutomaton` (5,100 states; 169 reachable with the
     model's operations): `fcanonicalize` tells only a select of two constants
     apart, `b2f` only a compare with a constant, `fmul` a constant, a `b2f`, a
     product and a select by its constant arms, `bcsel` and `iand` each
     operation.
  With these the model's program after each run is Mesa's (`fv_sia6`: six
  runs), and every reference that passed before still passes
  (`mali_deqp_vsuarr`, `mali_deqp_vsuniarr*`, `mali_deqp_uniarray`).

**IVS1, the texel chains: not landed.** `tex_sia6`, `tex_ais8` and `tex_nsa9`
are still refused with the same text. Their leaves are 32-bit because the
look-up is built at fp32: the struct's `mediump sampler2D` member is classed
High like the float member, and the texels reach the `fadd` through
`compare_vec4`'s parameter, which `vs_tex_read16` does not follow. The same
program with plain `mediump` samplers is refused by name as a vertex texture
look-up ("its fp16 texels read by a mediump operation other than a product or
sum"), so the lowering is the fp16 look-up's (`mali-texmiscres-lowering.md`),
not the chain's: Mesa's words for it are `TEX_SINGLE..16`, a
`FADD_IMM.v2f16 rN, rN^, #<pair>` per register and the `fmax` tree the model
already gives. 40 of IVS1's 87 first refusals stay for that step.

**IVS2, the chains of bool and bvec4 compares: landed.** `bb_struct2`,
`bb_sia6_tff`, `bb_sia6_fff`, `bb_ais8` and `bb_nsa9` are byte-equal
(`LOWERED`). `deqp_vsuniarr2_struct_nested` (`random.74`) is not IVS2's after
all: its chain has a float, a `mat3` and an `ivec3` beside the bool, which is
IVS3's mix, and it is still refused. So 57 of the 58 first refusals.

- **The model's boolean leaves** (`andtree.rs`, `Op::BoolLeaf`, `Op::Inot`,
  `Op::Ior`; main's `Model::bool_neg` of plan 402 has the same leaf). In the optimisation loop `ieq(a, true)` is `a`, `ieq(a, false)`
  `inot(a)`, and a vector's `==` stays one boolean (`ball_iequal4`) that no rule
  looks into. The rules added, by their line in nir_opt_algebraic.py:
  `bcsel(inot(a), b, c)` is `bcsel(a, c, b)` (:971); the selects of booleans
  (:927-:929, :978-:983); `bcsel(a, 0.0, 1.0)` is `b2f(inot(a))` (:2068);
  `bcsel(a, bcsel(b, d, c), d)` is `bcsel(iand(a, inot(b)), c, d)` and the two
  forms with the inner select in the else arm (:2487-:2489); De Morgan (:1783,
  :1784); `inot(inot(a))`. The automaton's classes for `inot` and `ior` are in
  `Model::state_of`.
- **`nir_opt_constant_folding` between the runs** folds an operation of a
  select of two constants into the select of the folded constants
  (nir_opt_constant_folding.c `nir_try_constant_fold_alu`): the
  `fcanonicalize(bcsel(a, 1.0, 0.0))` that stands between the chain's first
  factor and the second's select is a second `bcsel(a, 1.0, 0.0)`, so the
  second run joins the first two factors as `bcsel(iand(b, a), 1.0, 0.0)`.
  Without it `bb_sia6_tff` joins its three structs in another order.
- **After the loop** (`vs_model_bool`). The vector's `==` is lowered to the
  chain of its lanes, last lane first, where the walk made it (`vs_reduce`),
  and the later runs apply De Morgan up the tree: an `iand` whose two sides
  are both negated is the `inot` of their `ior`. That is `bb_struct2`'s and
  `bb_sia6_fff`'s one `ior` chain under a select with swapped arms, and the two
  `ior` pairs of `bb_ais8` (one from the loop: `m2[0]` and `m2[1]` compared with
  false in adjacent statements; one from the lowering: `m3[0]`'s w and z). An
  `inot` that stays is made where its reader stands. The joins stand among the
  vectors' own nodes in the model's order.
- The model's program at the end of the loop is Mesa's for each of the five
  (`bb_ais8`: `iand(iand(iand(V8, V7), iand(V6, inot(b5))), iand(iand(V2, b1),
  inot(ior(b4, b3))))`).
- **unif2 U6** (`deqp_unif2_vs_bool_uniform`) differs in its fragment shader
  only, as before; nothing of it is vertex chain work.

**IVS3, fp16 and 32-bit groups in one chain: landed, but for the chains
with a vertex look-up or a struct's matrix member.** `multi_basic`,
`multi_nsa27`, `rnd64` and `rnd76` are byte-equal (`LOWERED`), and so is
`deqp_vsuniarr2_mat4_mixed` (`random.53`). The vertex shaders of `rnd71`,
`rnd90`, `deqp_vsuniarr2_mat2_struct` (`random.17`) and
`deqp_vsuniarr2_bvec3_part` (`random.67`) are byte-equal (compared with a
pass-through fragment shader); those pairs stop at their fragment shader's
chain. `deqp_vsuniarr3_r99` (`random.99`) was byte-equal on main already
(plan 402 lower-vsuniarr3, `vs_model_mask`) and stays so: its chain keeps
that path.

- **One model for every kind of leaf** (`vs_model_mixed`, which took over
  IVS2's emitter). A statement chain no older model holds goes to the worklist
  model with fp16 compares and their products, bool words, scalar `== false`
  (`inot`), scalar `int == 0` (`Op::Ieq0`, with `iand(ieq(a, 0), ieq(b, 0))` =
  `ieq(umax(a, b), 0)`, :1383) and a vector's `==` as one boolean. Nothing more
  was needed for the two to four `FCMP_OR` of section 4.3: `iand(flt, flt)`
  merges only where one `iand` holds two compares, and the model's tree has
  the 32-bit terms between the others (`rnd90` at the end of the loop:
  `iand(iand(V, flt(c2)), flt(fmax(c0, c1)))`).
- **The width rule is the one section 4.3 read.** An `iand` has the size of
  its first source: a 16-bit compare first makes a 16-bit `iand` that reads
  the low half of a 32-bit second source (`LSHIFT_AND.v2i16 r0, m16.h00,
  0x0.b00, m32`), a 32-bit first source widens a 16-bit second
  (`S16_TO_S32`). It held for all nine chains above. The same rule is
  `mali-fsintres-lowering.md` 4.4's for the fragment walk, and
  `mali-bool-and.md` states it.
- **Where an `inot` and a compare stand.** The `inot` stands where the model
  has it; a compare is made where its reader stands (`nir_opt_move`). A 32-bit
  `inot` read by a 16-bit `iand` stays before that `iand`'s compare: its reader
  is the `i2i16` of `pan_nir_lower_bool_to_bitsize`, and the second
  `nir_opt_move` moves the compare past that conversion (`deqp_vsuniarr3_r99`'s
  final NIR: `inot`, `i2i16`, `flt_pan`, `iand`). The walk's last
  `move_before_users_by` leaves such an `inot` where it is (main's rule of
  plan 402, which serves both paths).
- **What the mixed path does not take**, each still refused with this text:
  - a chain beside a struct's mediump matrix member (`rnd94`,
    `deqp_vsuniarr2_struct_nested` = `random.74`): its columns are narrowed a
    column at a time here, Mesa pairs the words by the block's rows (`random.74`
    with the guard off: the chain's tree is Mesa's, the narrowing of `mat3
    m3[2]` is not). That is `mali-vsuarr-lowering.md` VA3's;
  - a chain with a look-up's compare (`rnd82`; `rnd94` too): the texel leaves
    of IVS1;
  - a boolean leaf that is not a bool word, an integer compare or a vector's
    `==` of those (a 32-bit float compare would merge by `fmax` in Mesa).
- 48 first refusals were forecast for IVS3. The references that stay are three
  of the 24 `random` cases (`.74`, `.82`, `.94`); the other `random` cases were
  not compiled one by one here, so the host measure after the train says how
  many of the 48 went.

**The three steps together.** `multi_nsa27` (152 words) passes with all three,
as section 5 said it would. Of the 20 `deqp_intvalvs_*` references 12 are
`LOWERED`, three stop at the fragment shader with a byte-equal vertex shader
(`rnd71`, `rnd75`, `rnd90`) and five are still refused in the vertex shader
(`tex_sia6`, `tex_ais8`, `tex_nsa9`, `rnd82`, `rnd94`).

## 6. Order and dependencies

- **Order: IVS1, IVS2, IVS3.** IVS1 and IVS2 are independent of each other
  (leaf recognition against model rules) and could be swapped; IVS1 is first
  because it is the larger and changes no model. IVS3 needs both.
- **Train 3b's steps are the base.** VA1 (`vs_chain_step`, `vs_mask_tree`),
  VA2 and `d7741d6e6` (`andtree.rs`, `vs_model_tree`, struct-member matrix
  arrays narrowed) have landed. IVS1's member narrowing is the non-matrix half
  of `mali-vsuarr-lowering.md` VA3 and of unif2's U5 (struct leaf rows); if
  VA3's rest is taken in the same train, do it first and reuse its pair
  narrowing.
- **unif2 U6** (`mali-unif2-lowering.md`: the vertex bvec/bool compare chain,
  `.not` first lane, reference `deqp_unif2_vs_bool_uniform`, no item in the
  schedule's 4b) is the one-factor case of IVS2. IVS2 should make that
  reference byte-equal too, and U6 needs no item of its own after it.
- **The vs16 steps** (`mali-intval-vs16-lowering.md` M1-M6, landed in train 2)
  give the leaves: mediump compares at fp16, int uniforms as their words, the
  bool-word gate. Nothing of them is open here.
- **fsintres** (`mali-fsintres-lowering.md`) is the fragment walk and shares no
  function with these steps. Its FR3 has the same width rule as IVS3 (a 16-bit
  `iand` reading a 32-bit mask's low half): whichever lands first should state
  the rule once in `docs/notes/mali-bool-and.md` for the other.
- **What the cases meet next.** 104 of the 193 are `_both` and `random` cases
  whose fragment shader has its own chain and is refused today:
  `gl_FragColor` lane 77 (`mali-fclres-lowering.md`, the harness over several
  compares), texture coordinate 26 (`mali-texcoord-lowering.md` TC2), fragment
  too large 1 (`mali-newtext-lowering.md`). Those steps decide how many of the
  193 compile; these three decide only the vertex half.
- **Pending work.** `lower-vsuniarr` (plan #402, `d5c762215`) and
  `lower-train-3` (plan #367, `ae2fe717c`) have not landed. Their diffs against
  their merge base do not touch `vs_chain_step`, `MaskChain` or `andtree.rs`
  (read, not run: both conflict with the tip when merged). `lower-vsuniarr`
  adds 96 lines to `nir.rs` for vertex uniform arrays; if it changes a leaf of
  one of these chains, `refusals_pinned` will say so when it lands.
- **Train placement.** These steps edit `nir.rs`'s chain functions and
  `andtree.rs` only. Train 4 (`mali-train-4`) does not write those functions,
  so the three steps can go at its end or be a train of their own. They are 193
  first refusals and bring the text under the 100-case line (the 28 fragment
  cases are left).

## 7. For the lowering item

- `tests/mali_ref` compares a struct uniform's member words with the values
  they were drawn with, except for the references in `tests/mali_ref/mod.rs`'s
  `DRAWN_WITHOUT_MEMBERS` (the former `STRUCT_VALUES`, meaning reversed).
  All references here with a struct were drawn with the members set (`rnd82`
  excepted), so they need no entry:
  `fv_sia6`, `fv_ais8`, `fv_nsa9`, `bb_struct2`, `bb_sia6_tff`, `bb_sia6_fff`,
  `bb_ais8`, `bb_nsa9`, `multi_nsa27`, `rnd64`, `tex_sia6`, `tex_ais8`,
  `tex_nsa9`. `rnd82` was drawn with every uniform 0 and is in the list.
- The three `tex_*` references carry a texture descriptor per sampler leaf, in
  unit order 0, 1, 2, .. by declaration (depth first).
- Making `gl_ref.py` bind struct-member samplers in the tree is the small tool
  item `mali-texcoord-lowering.md` section 6 already asks for. Until then
  `nir_refs.sh` and `g310_check.sh` skip eight references (its five and these
  three).

## 8. Reproducing

```sh
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c -- mali_deqp_intvalvs::
# a reference again (shim built with drm_shim_ref.sh build):
tools/mali/deqp_ref.sh tools/mali/testdata/deqp_intvalvs_<shape>.vert \
    tools/mali/testdata/deqp_intvalvs_<shape>.frag "$TMPDIR/deqp_intvalvs_<shape>" --instrument shim
# rnd82: add --zero-uniforms; tex_*: section 3.2
tools/mali/g310_check.sh 'deqp_intvalvs_*'
# the vertex cases of the measure (section 1.1):
awk -F'\t' '$8 ~ /integer or boolean/ && $5 == "vs"' build/measure/measure.tsv
```

## 9. Caveats

- Every count is a host compile outcome with the board's refused cases of
  `37305608` as the case set. Nothing here is a pass count.
- The conditions of section 2 are the chain's state where the compile stops. A
  chain refused at its fourth factor may hold another condition further on;
  only `multiple_nested_structs_arrays` was checked for that (by its source).
  The 26 `random` cases were assigned by the first condition met.
- The forecast's "fs compiles alone" is the fragment shader's own
  `glCompileShader`. The link, and the vertex shader rebuilt for the fragment
  shader (`compile_vs_linked`), were not reached.
- Section 4's rules are read from the 20 references. The model's order for
  boolean leaves (IVS2) and the width rule (IVS3) are to be fixed against
  `NIR_DEBUG=print_vs` dumps before they are coded.
- The pre-VA1 words of the 73 cases whose vertex shader compiled then were not
  compared with Mesa, except `deqp_uniarray_struct` (recorded in
  `tests/mali_deqp_e/mali_deqp_uniarray.rs` as not Mesa's).
