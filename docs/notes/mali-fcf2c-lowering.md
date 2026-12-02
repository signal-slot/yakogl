<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): step FC-F2C, the `gl_FragColor` lanes that are the float of a compare: shapes, Mesa references, lowering steps

**HOST-ONLY design.** Plan #387 item `fcf2c-refs` (issue #7, ROADMAP stage 5).
No change under `src/` is part of it. It gives step **FC-F2C** of
[`mali-lowering-schedule.md`](mali-lowering-schedule.md) 5.6a (train 5d, "not
ready: no step text of its own") its step text. FC-F2C is fclane mechanism C
([`mali-fclane-lowering.md`](mali-fclane-lowering.md) 4 and 5.2 step 3): the
shapes S3, S4, S5 and S9 of [`mali-fclres-lowering.md`](mali-fclres-lowering.md)
section 2, which that note left to `fclane-lower-3` (428 cases on the G310
slices at `1e1380b1`; 525 in [`mali-train5-forecast.md`](mali-train5-forecast.md)
2.1 at `d207ede50`). Every count here is a host first-refusal count (compile
and link outcomes of `deqp-gles2` against the Mali C pair), never a render
verdict. The G310 needs no separate work
([`mali-g310-vs-g610.md`](mali-g310-vs-g610.md)): the references are the G610
drm-shim's.

The refusal text is `MaliError::ColourForm`: "Valhall: a gl_FragColor lane
other than the varying's own lane or a constant is not lowered yet".

## 1. What was measured, and how

- **Tip `758a4bb0aa21`** (the integration tip of 2026-12-02). Built as
  committed.
- Host measure: `tools/mali/deqp-host-measure.sh --out <dir> --jobs 3
  --chunk 100` (`--stage build`, `run`, `extract`), the script's default case
  list: the 10,597 board-refused cases of the slices
  `tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608`, CTS `93bca018` (the
  script's own prepared tree). All 10,597 began, 106 chunk processes exited 1
  (dEQP's "not every case passed"), none crashed.
  `tools/mali/host-rank.py` on it: 3,572 cases with a host first refusal;
  `ColourForm` is second with **753** (arithmetic first, 1,087).
- Sites and operands: in a scratch worktree of the tip (in `$TMPDIR`, never
  committed; `git diff src` here is empty) every `Err(MaliError::ColourForm)`
  of `nir_fs.rs` printed `line!()`, and the two sites of this note printed
  their operands as a tree (`alu_of`, `input_lane`, `uniform_dword`, node
  kinds). The 628 distinct programs of the 753 cases (the measure's
  `programs/`) went through `tests/mali_ref::route` in a scratch test: all 628
  reproduce the text, each fires exactly one site.
- Inflow: `route` compiles the fragment shader even when the vertex shader is
  refused. The 918 programs of the 1,102 cases whose first host refusal is a
  vertex one were run the same way; 65 cases have a fragment shader refused
  with this text, **57** of them at this note's shapes (section 2).

| Site (`nir_fs.rs` at `758a4bb0a`) | What it is | `ColourForm` cases | FC-F2C |
|---|---|---:|---:|
| **13205** | `vectorise`, the final `_` arm of `match (input_lane(a), input_lane(b), a, b)` | 442 | **138** (S4) |
| 13083 | `vectorise`, the `else` of two load lanes that are no pair | 213 | 0 |
| **14431** | `lane_tree`'s last arm: a one-lane value the tree has no arm for | 64 | **46** (S3, S5, S9) |
| 15176 | `select`'s `conv_form` | 19 | 0 |
| 14848 | `divided_pair` | 14 | 0 |
| 9250 | a `Val::Undef` operand | 1 | 0 |

The site-to-shape rule (the forecast's, at the new lines): at 13205, a pair
one of whose halves is a `Bcsel`/compare chain of a `uniform_api` case is S4;
at 14431, a `B2f` or `Bcsel` of a 32-bit integer or boolean mask is S3/S5/S9.
The 304 other cases at 13205 and the 18 other cases at 14431 are the other
fclres steps (FC-R1..R6 and the leftovers). Section 6 lists the 14 cases
whose pair has a compare but which are not FC-F2C.

**428 to 184.** The intval and unif trains landed since `1e1380b1` made
the single-compare forms compile: `fclane_bcast_compare_{bool,int}`,
`fclane2_struct_basic_{bool,int}`, all twelve `intval4_uapi_*`/`intval5_c_*`,
`fsunif_arr_{bvec4,ivec4}`, `fsunif_struct_int_ivec4`,
`unif2_{fs,arr}_{bool,int}_*`, `unif2_vs_bool_uniform` and
`fsunif3_random_93` compile at the tip (checked through `route` in the
scratch test). What is left is the compare *chains* and the mixed masks.
Of the 1,267 `uniform_api` cases in the measure, 695 have no host refusal,
182 meet `ColourForm` first and 191 meet "an integer or boolean value" in
the **vertex** shader (`_vertex`, `_both` and `info_query`/`random` cases).
44 of those 191 have an FC-F2C fragment shader behind them.

## 2. The shapes, ranked by cases

`U` is a mediump uniform's fp16 word, `W` a 32-bit uniform word (an int or
bool, or a struct member Mesa keeps fp32), `K` a constant, `L` the varying
`v_vtxOut`. dEQP writes the check as `result = v_vtxOut; result *=
compare_T(u, K); ...; gl_FragColor = vec4(result, result, result, 1.0)` with
`compare_float(a, b) = abs(a - b) < 0.05 ? 1.0 : 0.0` (vectors and matrices:
the product per lane) and `compare_int`/`compare_bool` = `a == b ? 1.0 : 0.0`.
`_fragment` cases write `v_vtxOut = 1.0` in the vertex shader, so after the
link the varying is the constant 1.0; `_both` cases compute it in the vertex
shader too, so the fragment shader keeps the varying.

"Tip" is the first-refusal count at `758a4bb0a`; "inflow" the cases whose
fragment shader has the shape behind a vertex refusal (section 1).

| Shape | Step | Tip | Inflow | dEQP groups (tip) | What our NIR has at the site | References (**new** = `deqp_fcf2c_*`) |
|---|---|--:|--:|---|---|---|
| **S4c** struct members: the chain of S4a over fp32 struct member words, each lane `Fabs(Fadd(F2f16(W), K))` | F2C-3 | 64 | 23 | value 52, info_query 11, random 1 (`float_vec4` 43, `mat4_mat2` 20; `basic_struct`, `struct_in_array`, `array_in_struct`, `nested_structs_arrays`; 2 to 9 links) | `Bcsel(Fcmp(Lt)(Fmax(..F2f16(W)..), 0.05), .., 0)` paired with `1.0` (13205) | **new** `struct_float_vec4_fs`, `struct_mat4_mat2_fs`, `sia_float_vec4_fs`, `nested_float_vec4_fs`; `fclane2_struct_{array,arrmember,basic,nested}_float`, `unif2_vs_mediump_struct`, `uniarray_struct`, `intvalvs_rnd75` |
| **S4a** a chain of fp16 compares of a mediump `float`/`vec4` uniform array, `Bcsel(Fcmp(Lt)(Fabs(Fadd(U, K)) or its `Fmax` tree, 0.05), next, 0)`, innermost `L` | F2C-1 | 46 | 0 | value 40, info_query 4, random 2 (`float` 22, `vec4` 22: 22 `_fragment`, 22 `_both`) | the chain paired with `1.0` (13205) | **new** `arr_float_initial_fs`, `arr_vec4_fs`; `uniarray_api_float`, `unif2_vs_mediump_array`, `fclane_bcast_compare_array` |
| **S5** int and bool word compares in the product: `B2f(Iand(Iand(Icmp(Eq)(W, K), ..)))` (S5b, 23) or one `B2f(Icmp(Eq)(W, K))` among float compares (S5a, 9) | F2C-5 | 32 | 13 | value 26, info_query 4, random 2 (`multiple_basic`, `multiple_basic_array`, `multiple_nested_structs_arrays`) | the `B2f` of the 32-bit mask as a factor of the fp16 product (14431) | **new** `multi_basic_fs`, `random_42`; `fsunif2_multi_basic_array`, `fsunif2_multi_nested`, `fclane_bcast_compare_float`, `unitype_fsmulti`, `fsunif3_random_{31,34}` |
| **S4b** a `mat4` uniform array: S4a over 48 lanes | F2C-2 | 17 | 0 | value 14, info_query 2, random 1 | the chain paired with `1.0` (13205) | **new** `arr_mat4_initial_fs`; `fsunif_arr_mat4`, `fsunif3_random_80` |
| **S9/S3** bool word logic: `Bcsel(Iand/Ior/Inot of W.., L, 0)` (S9b, 8), `B2f(Iand(Inot(W), W))` (S9a, 2), `Bcsel(W, K, K)` / `B2f(W)` of one bool word (S3, 2) | F2C-6 | 12 | 10 | `uniform_api.random` 12 | the select or `B2f` of the 32-bit mask (14431) | **new** `random_19`, `random_47`, `random_50`, `random_89`; `fsunif3_random_{4,9,62}` |
| **S4d** `sampler2D` arrays: S4a over the texels of three look-ups (`texture2D(u_var[i], ..)` compared lane by lane) | F2C-4 | 11 | 11 | value 10, info_query 1 (all `_fragment`; the `_both` 11 are behind TexVertex) | the chain over `Tex` lanes paired with `1.0` (13205) | **new** `arr_sampler2d_fs` |
| **S9c** an integer constant expression compared with an int uniform: `B2f(Icmp(Eq)(K-tree, W))` that Mesa folds to a constant | F2C-7 | 2 | 0 | `shaders.constant_expressions.operators.math_{int,ivec}_fragment` | the `B2f` of an unfolded integer tree (14431) | **new** `const_math_int_fs`; `fclane_bcast_const` |
| | | **184** | **57** | | | 15 new, 26 earlier |

64 + 46 + 32 + 17 + 12 + 11 + 2 = 184; 23 + 0 + 13 + 0 + 10 + 11 + 0 = 57.
The inflow is behind "an integer or boolean value" in the vertex shader (44:
F2C-3 23, F2C-5 13, F2C-6 8) and the vertex texture refusal (13: F2C-4 11,
F2C-6 2).

`tests/mali_deqp_fcf2c.rs` pins the 15 new references as refused with the
text above (`REFUSED`) and their fragment word counts (`FS_WORDS`). The
earlier references stay pinned in their own tests (`mali_deqp_fclane`,
`_fclane2`, `_fsunif`, `_fsunif2`, `_fsunif3`, `_uniarray`, `_unif2`,
`_unitype`, `_intvalvs`).

## 3. Mesa's words per shape

The words are the `text` of each `expect.json`'s `fs.fragment` region. The
common tail: `ATEST` of `0x3F800000`, `BLEND .. @r0:r1`, the
`IADD_IMM`/`BRANCHZI` pair.

### 3.1 S4a/S4b, `_fragment` (`arr_float_initial_fs`, 11 words; `arr_vec4_fs` 26; `arr_mat4_initial_fs` 56)

```
FMAX.v2f16 r0, u2.w1.abs.h00, u2.w0.abs.h00     (|u[1]|, |u[0]|: the initial value 0.0 folds the FADD)
FMAX.v2f16 r0, r0^.h00, u3.w0.abs.h00           (one FMAX tree over every compared lane)
FCMP_OR.v2f16.lt.f1 r0, r0^.h00, u3.w1, 0x0     (one compare against 0.05; .f1 = 1.0h or 0)
IADD.v2u16 r1, r0.h00, 0x0                      (the broadcast word (m, m))
MKVEC.v2i16 r2, r0^.h0, u4.w0.h0                (the word (m, alpha 1.0 from the FAU))
MOV.i32 r0, r1^; MOV.i32 r1, r2^
```

Points: (1) the chain `bcsel(c1, bcsel(c2, bcsel(c3, v, 0), 0), 0)` is
`bcsel(iand(iand(c1, c2), c3), v, 0)` (nir_opt_algebraic.py's `bcsel(a,
bcsel(b, c, d), d)` rule) and `iand(flt(a, k), flt(b, k))` is
`flt(fmax(a, b), k)` (:1159): one compare of one `FMAX` tree; (2) after the
link `v` is 1.0, so the select is the compare's `.f1` result; (3) the colour
is the broadcast frame `fclane_bcast_compare_int` already compiles (`IADD.v2u16
h00`, `MKVEC`, two `MOV.i32`); (4) assigned values give `FADD_IMM.v2f16 r, u,
#K` per uniform word (both halves' constants in one immediate) and the
`FMAX ..abs.h00, ..abs.h11` of the pair (`arr_vec4_fs`); (5) the tree order
is Mesa's: within a vector `fmax(fmax(w, z), fmax(x, y))` (the order
`cmp_product` already draws for `deqp_mixprec_cmpv4`), across the array
`fmax(e0, fmax(e1, e2))`-like with the later elements first, and across the
`mat4` columns pairwise (`arr_mat4_initial_fs`: four columns per element,
`FMAX r0, r0^.h00, r1^.h00` / `FMAX r1, r3^.h00, r2^.h00` / `FMAX r0, r1^.h00,
r0^.h00`); F2C-2 exists only for that column order.

### 3.2 S4a, `_both` (the earlier `uniarray_api_float`, 18 words)

The varying stays: `FCMP_OR.v2f16.lt.m1` (a mask, not `.f1`), `LD_VAR_BUF_IMM.f32`
of `v_vtxOut`, its narrow `FADD.f32 r1.h0`, `MUX.v2i16 r0, 0x0, r1^.h00,
r0^.h00` (the select of the lane and 0.0), then `MKVEC` (lane, alpha) and
`IADD.v2u16 r0, r0^.h00, 0x0`. The `FMAX` tree is the same rule.
`lane_tree`'s `Bcsel` arm of a 16-bit compare (`nir_fs.rs:14277`) draws this
`MUX` for one compare; with the chain folded it draws the whole lane.

### 3.3 S4c, struct members (`struct_float_vec4_fs` 19 words, `struct_mat4_mat2_fs` 48, `sia_float_vec4_fs` 44, `nested_float_vec4_fs` 58)

```
FADD.f32 r0.h0, u4.w0, 0x0.neg                 (a float member: narrowed alone)
V2F32_TO_V2F16 r1, u3.w0, u3.w1                (two member words in one pair convert)
MKVEC.v2i16 r0, r1.h1, r0^.h0                  (re-pair across converted words)
V2F32_TO_V2F16 r2, u2.w0, u2.w1
MKVEC.v2i16 r1, r2.h1, r1^.h0
FADD_IMM.v2f16 r1, r1^, #0xC41A3C52 ...        (then 3.1's FMAX tree and one compare)
```

Mesa keeps a mediump struct member's uniform word fp32 (our NIR:
`F2f16(W)`), converts two at a time and re-pairs halves of two converts with
`MKVEC.v2i16 a.h1, b.h0` (the straddle FC-R2 adds for varyings). The fold is
3.1's.

### 3.4 S4d, sampler arrays (`arr_sampler2d_fs`, 41 words)

Per element `MOV.i32` x4 and `TEX_SINGLE.slotN.skip.reserved.16.2d.computed`
(the sampler index `u2.w0`, `u2.w1`, `u3.w0`), then `FADD_IMM.v2f16` of the
two texel words, the `FMAX` tree, one `FCMP_OR.v2f16.lt.f1`, the broadcast.
The look-ups already compile (the tree at 13205 has the `Tex` lanes); only
the colour is refused.

### 3.5 S5, int and bool compares beside float ones (`multi_basic_fs` 39, `random_42` 31)

```
ICMP_OR.u32.eq.m1 r2, u4.w1, r2^, 0x0           (int == K, 32-bit mask)
CSEL.u32.gt r3, u2.w1, u2.w0, u2.w1, u2.w0      (ivec == 0: umax of the lanes ...)
ICMP_AND.u32.eq.m1 r2, r3^, 0x0, r2^            (... == 0, ANDed into the mask)
FCMP_OR.v2f16.lt.m1 r1, r1^.abs.h00, u9.w0, 0x0 (the float compares' fp16 mask)
S16_TO_S32 r1, r1^.h0                           (widened to 32 bits)
LSHIFT_AND.i32 r1, r2^, 0x0.b00, r1^            (iand of the 32-bit masks)
LSHIFT_AND.i32 r2, u3.w1, r2^.b00, u3.w0        (bool words ANDed: Mesa's ~0 trues)
MUX.v2i16 r0, 0x0, 0x3C000000.h11, r0^.h00      (b2f16 of the final mask)
MKVEC.v2i16 r1, r0.h0, u11.w0.h0; IADD.v2u16 r0, r0^.h00, 0x0
```

The float compares fold as in 3.1 (one `FMAX` tree per run of float
compares, as far as Mesa's `iand` order lets them meet); the int and bool
compares stay 32-bit (`ICMP_OR/AND.u32`, the `ivec == 0` maxima as
`CSEL.u32.gt`); the 16-bit masks widen with `S16_TO_S32` before the 32-bit
`LSHIFT_AND.i32`; the colour is `MUX.v2i16 0, 1.0h, m.h00` then the
broadcast.

### 3.6 S9/S3, bool word logic (`random_19` 15, `random_47` 45, `random_50` 41, `random_89` 48)

`inot` is `LSHIFT_OR.i32 r, 0x0, 0x0.b00, w.not`, `ior` chains
`LSHIFT_OR.i32 r, w1, x.b00, w0`, `iand` `LSHIFT_AND.i32`. Where the other
operand is a 16-bit compare mask Mesa ANDs at 16 bits with `LSHIFT_AND.v2i16
r0, r0^.h00, 0x0.b00, r1^` (`random_19`, `random_50`) instead of widening;
`random_89` widens (`S16_TO_S32` then `LSHIFT_AND.i32`). Which one is Mesa's
choice per operand order is pinned by these four references; the select of
`L` and 0.0 or of two constants is the `MUX.v2i16`.

### 3.7 S9c, a constant integer expression (`const_math_int_fs`, 11 words)

`ICMP_OR.u32.eq.m1 r0, 0x7060504.b3, u2.w0, r0^` (the whole expression is
the constant 7, a byte of the FAU table), `MUX.v2i16`, the broadcast. Our
NIR keeps the integer tree (`Iadd`/`Imul`/`Extract16`/`F2u(Fmul(Frcp(U2f
..)))`: the integer division lowered before it is folded).

## 4. Code sites at the tip (`758a4bb0a`)

| Site | What it does today | Step |
|---|---|---|
| `Fs::op`, `nir_fs.rs:2180-2189` | `fmul(b2f(a), b)` is `bcsel(a, b, 0.0)` (`self.node(Alu::Bcsel, [m, b, 0])`): with `b` itself such a select the chain `Bcsel(m1, Bcsel(m2, .., 0), 0)` is built and never folded | F2C-1 |
| `Fs::and_masks`, `nir_fs.rs:3102` | `iand(flt(a, k), flt(b, k))` is `flt(fmax(a, b), k)` and `iand(flt(a, b), flt(a, c))` is `flt(a, fmin(b, c))`; else `mask_op` | F2C-1, F2C-5 |
| `Fs::cmp_product`, `nir_fs.rs:3171` (the walk's compare-product arm, `nir_fs.rs:8310-8345`) | the product of two compare selects as `b2f(iand(..))` in Mesa's order, with the `cmp_chain` record (`MAX_CMP_CHAIN`) | F2C-1, F2C-2 |
| `Fs::mask16` 3077, `Fs::bool32` 3280, `Fs::mask_op` 3439 | 16-bit compare masks; 32-bit booleans; the mask logic (16-bit with 16-bit only: FS-FR3 of train 5c widens it) | F2C-5, F2C-6 |
| `lone_select` 12165, `lane_tree`'s `B2f`/`Bcsel` arms 14244-14300 | a `B2f` of a 16-bit compare (`FCMP .f1`), a `Bcsel(mask16, lane, 0)` (`MUX.v2i16`), a `B2f` of a varying fp32 compare | F2C-1 (the `_both` form), F2C-5 |
| **`vectorise` final arm, `nir_fs.rs:13205`** | refuses the pair `(chain, 1.0)` (S4) | F2C-1..F2C-4 |
| **`lane_tree` last arm, `nir_fs.rs:14431`** | refuses a `B2f`/`Bcsel` of a 32-bit mask (S3, S5, S9) | F2C-5..F2C-7 |
| `select`, `nir_fs.rs:14892` (the broadcast `IADD.v2u16 r1, r0.h00, 0x0` / `MKVEC` / `MOV.i32` pair, comments at 14928, 15792, 16092) | the colour frame of one bool-float lane in `x`, `y`, `z` and alpha 1.0 | all |

Line numbers drift: `mali-train-5a` (running) edits `vectorise`,
`lane_tree` and `select_highp` in the same file. Re-measure the two sites
(`CF@` instrument of section 1) before starting.

## 5. The lowering steps, in order

Each step names the references whose pin it moves (from `REFUSED` to
`LOWERED`, `#[ignore]` dropped) in `tests/mali_deqp_fcf2c.rs` and, for the
earlier references, in their own test. "Tip" is the forecast of first-refusal
cases the step removes at `758a4bb0a`; "+ inflow" what it would remove once
the vertex refusal in front of them is gone. Both are upper bounds of new
compiles, not passes: a later refusal in the same fragment shader cannot be
seen before the step exists.

| Step | What | Tip | + inflow | Depends on | Pins it moves |
|---|---|--:|--:|---|---|
| **F2C-1** | Fold the select chain in `Fs::op`'s `fmul(b2f(a), b)` arm: `bcsel(a, bcsel(b, c, 0), 0)` is `bcsel(iand(a, b), c, 0)` through `and_masks`, so the chain of S4a is one `Bcsel(flt(fmax tree, 0.05), v, 0)`; extend `cmp_product`'s order past four leaves to the array order of `arr_vec4_fs`. At the shader object the lane is `lane_tree`'s existing `Bcsel` arm (`MUX.v2i16`, 3.2); after the link (`v` = 1.0) it is the `B2f` arm (`FCMP_OR.f1`) and the broadcast of 3.1. The pair `(lane, 1.0)` at 13205 then reaches the existing broadcast | 46 | 0 | none in this note; FC-R1/FC-R2 of train 5a edit `vectorise` (rebase only) | `arr_float_initial_fs`, `arr_vec4_fs`; `uniarray_api_float`, `unif2_vs_mediump_array`, `fclane_bcast_compare_array` |
| **F2C-2** | The `mat4` column order of the `FMAX` tree (3.1 point 5): four columns per element pairwise, then across the elements | 17 | 0 | F2C-1 | `arr_mat4_initial_fs`; `fsunif_arr_mat4`, `fsunif3_random_80` |
| **F2C-3** | Struct members kept fp32: the lanes `F2f16(W)` as pair converts `V2F32_TO_V2F16` of two member words and the `MKVEC.v2i16 a.h1, b.h0` re-pairs of 3.3 (the uniform side of FC-R2's straddle), then F2C-1's fold | 64 | 23 (after IVS) | F2C-1; FC-R2 (train 5a: the `MKVEC` re-pair); the fp32 struct uniform words (`FsUniform` family, `mali-fsunires-lowering.md`) | `struct_float_vec4_fs`, `struct_mat4_mat2_fs`, `sia_float_vec4_fs`, `nested_float_vec4_fs`; `fclane2_struct_{array,arrmember,basic,nested}_float`, `unif2_vs_mediump_struct`, `intvalvs_rnd75` (`uniarray_struct` after IVS) |
| **F2C-4** | The texel lanes as the chain's leaves: `FADD_IMM.v2f16` of a look-up's two words and the `FMAX` tree of 3.4; each look-up placed before its compare as Mesa orders them | 11 | 11 (after the vertex texture step, TM/VT) | F2C-1 | `arr_sampler2d_fs` |
| **F2C-5** | 32-bit int masks in the product: `B2f(Icmp(Eq)(W, K))` and `Iand` chains as `ICMP_OR`/`ICMP_AND.u32.eq.m1`, `ivec == 0` as `CSEL.u32.gt` maxima, the 16-bit float mask widened with `S16_TO_S32` and joined by `LSHIFT_AND.i32`, the final `MUX.v2i16 0, 1.0h, m.h00` and the broadcast (3.5): a `lane_tree` arm at 14431 for a `B2f` of a 32-bit mask and the mixed-width `iand` | 32 | 13 (after IVS) | F2C-1; FS-FR3 of train 5c (`mask_op` with 16- and 32-bit masks) | `multi_basic_fs`, `random_42`; `fsunif2_multi_basic_array`, `fsunif2_multi_nested`, `fclane_bcast_compare_float`, `unitype_fsmulti`, `fsunif3_random_{31,34}` |
| **F2C-6** | Bool word logic: `inot`/`ior`/`iand` of bool words (`LSHIFT_OR.i32 .not`, `LSHIFT_OR.i32` chains), the 16-bit `LSHIFT_AND.v2i16` form beside a compare mask where Mesa keeps it (3.6), `Bcsel(W, K, K)` and `B2f(W)` of one bool word | 12 | 10 (after IVS and the vertex texture step) | F2C-5 (same arm, the widening rule) | `random_19`, `random_47`, `random_50`, `random_89`; `fsunif3_random_{4,9,62}` |
| **F2C-7** | Fold the constant integer expression (Mesa's bits; the integer division lowered to `F2u(Fmul(Frcp(U2f ..)))` folded as Mesa's constant folding does) so the lane is `B2f(Icmp(Eq)(K, W))`, then F2C-5's arm | 2 | 0 | F2C-5; the constant-fold helper `mesa_fold.rs` (K steps of train 4, constres) | `const_math_int_fs`; `fclane_bcast_const` |
| | | **184** | **57** | | |

Sum: 46 + 17 + 64 + 11 + 32 + 12 + 2 = **184** = the FC-F2C cases at the
tip (section 2). With the inflow, 241.

Order. F2C-1 is the mechanism every S4 step stands on and needs nothing but
the rebase on train 5a; F2C-2 is a small order rule on top. F2C-3 is the
largest but needs FC-R2's re-pair (train 5a) and the fp32 struct words; if
train 5a has landed, do it right after F2C-1/2. F2C-5/F2C-6 need train 5c's
FS-FR3 (`mask_op` taking 16-bit with 32-bit masks); F2C-4 and F2C-7 are small
and last. The schedule's train 5d can take F2C-1, F2C-2 and F2C-3 as one
group (`Fs::op`, `cmp_product`, `vectorise`: 127 cases) and F2C-5..7 as a
second (`lane_tree`, `mask_op`: 46 cases) after train 5c.

## 6. Cases with a compare in the colour that are not FC-F2C

At 13205, 14 cases have a compare or select in the pair but are other
fclres steps; they are not counted above:

| Cases | Pair | Step |
|---|---|---|
| `shaders.operator.common_functions.sign.{lowp,mediump}_{vec3,vec4}_fragment` (4) | `(B2f(Fcmp(Lt)(0, L)), B2f(Fcmp(Lt)(0, L)))`: the same one-lane op on both halves | FC-R3 (S8, "`B2f` of a compare") |
| `shaders.operator.common_functions.step.{highp,lowp,mediump}_float_vec2_fragment` (3), `shaders.random.scalar_conversion.{combined,fragment}.61` (2) | `(K, B2f(Fcmp(..)))`: a constant beside a computed lane | FC-R1 (S6) |
| `shaders.operator.geometric.refract.{highp_float_float,mediump_float_float,mediump_vec2_float,mediump_vec3_float}_fragment` (4), `shaders.random.comparison_ops.fragment.33` (1) | a computed `Bcsel` beside a sum, `(I2f(..), B2f(..))` | fclres S11d (left) |

At 14431 the 18 others are `I2f` of an int node (12, S10), `F2f16`/`F2f32`
(6, S12).

## 7. Risks

- **Two compiles per program.** The shader object compiles with the varying
  (`Bcsel(m, v, 0)`, `MUX.v2i16`), the link with `v` = 1.0 (`B2f`, `.f1`);
  both must stay accepted and the linked one byte-equal. The `_both`
  references pin the first form, the `_fragment` ones the second.
- **The `FMAX` order is the whole difference.** Mesa's `iand` order comes
  from the algebraic pass order over the chain; `cmp_product` documents four
  leaves (`MAX_CMP_CHAIN`). Arrays of three `vec4` (12 lanes), `mat4` (48)
  and nested structs (up to 9 links) are pinned by the new references; an
  order that compiles but differs is a `DIFFERS` entry, not a lowering.
- **Uniform values.** The references are drawn with `--uniform-values`
  (`gl_ref.py`'s values, struct members included, `mali-ref-struct`); the
  immediates (`FADD_IMM.v2f16 #K`) are the dEQP constants of the shader, so
  they do not depend on the uploaded values, but the FAU words do.
- **The sampler reference** binds a 2x2 RGBA8 texture at unit 0 for each
  array element (`gl_ref.py`); the words do not read texel values.
- **Inflow forecasts** assume the vertex steps (IVS, vertex texture) land;
  44 of the 57 wait on `mali-train-ivs`.

## 8. Files

- `tools/mali/testdata/deqp_fcf2c_*.{vert,frag}` (+ `.license`),
  `.expect.json`, `.nir.sha` (`tools/mali/nir_refs.sh 'deqp_fcf2c_*'` on the
  same drm-shim build: 15 written, 0 errors): the 15 references.
- `tests/mali_deqp_fcf2c.rs`: `REFUSED` (all 15), `LOWERED`/`DIFFERS`
  (empty), `FS_WORDS`, `references_parse`, `refusals_pinned`. Run:
  `cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fcf2c`.

## Appendix: the cases per step

Case names without `dEQP-GLES2.functional.`. "Behind a vertex refusal": the
case's first host refusal is its vertex shader's (section 1); its fragment
shader has the step's shape.

**F2C-1, first refusal at the tip (46):**

- `uniform_api.info_query.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.random.{60,70}`
- `uniform_api.value.assigned.basic_array_assign_full.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.assigned.basic_array_assign_partial.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_array_first_elem_without_brackets.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.assigned.by_pointer.render.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.assigned.by_value.get_uniform.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.assigned.by_value.get_uniform.basic_array_first_elem_without_brackets.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.assigned.by_value.render.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.initial.get_uniform.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`
- `uniform_api.value.initial.render.basic_array.{float_both,float_fragment,vec4_both,vec4_fragment}`

**F2C-2, first refusal at the tip (17):**

- `uniform_api.info_query.basic_array.{mat4_both,mat4_fragment}`
- `uniform_api.random.{80}`
- `uniform_api.value.assigned.basic_array_assign_full.basic_array.{mat4_both,mat4_fragment}`
- `uniform_api.value.assigned.basic_array_assign_partial.basic_array.{mat4_both,mat4_fragment}`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_array.{mat4_both,mat4_fragment}`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_array_first_elem_without_brackets.{mat4_both,mat4_fragment}`
- `uniform_api.value.assigned.by_pointer.render.basic_array.{mat4_both,mat4_fragment}`
- `uniform_api.value.initial.get_uniform.basic_array.{mat4_both,mat4_fragment}`
- `uniform_api.value.initial.render.basic_array.{mat4_both,mat4_fragment}`

**F2C-3, first refusal at the tip (64):**

- `uniform_api.info_query.array_in_struct.float_vec4_fragment`
- `uniform_api.info_query.basic_struct.{float_vec4_both,float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.info_query.nested_structs_arrays.float_vec4_fragment`
- `uniform_api.info_query.struct_in_array.float_vec4_fragment`
- `uniform_api.info_query.unused_uniforms.{float_vec4_both,float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.random.{75}`
- `uniform_api.value.assigned.basic_array_assign_full.array_in_struct.float_vec4_fragment`
- `uniform_api.value.assigned.basic_array_assign_partial.array_in_struct.float_vec4_fragment`
- `uniform_api.value.assigned.by_pointer.get_uniform.array_in_struct.float_vec4_fragment`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_struct.{float_vec4_both,float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.value.assigned.by_pointer.get_uniform.nested_structs_arrays.float_vec4_fragment`
- `uniform_api.value.assigned.by_pointer.get_uniform.struct_in_array.float_vec4_fragment`
- `uniform_api.value.assigned.by_pointer.render.array_in_struct.float_vec4_fragment`
- `uniform_api.value.assigned.by_pointer.render.basic_struct.{float_vec4_both,float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.value.assigned.by_pointer.render.nested_structs_arrays.float_vec4_fragment`
- `uniform_api.value.assigned.by_pointer.render.struct_in_array.float_vec4_fragment`
- `uniform_api.value.assigned.by_value.get_uniform.array_in_struct.float_vec4_fragment`
- `uniform_api.value.assigned.by_value.get_uniform.basic_struct.{float_vec4_both,float_vec4_fragment}`
- `uniform_api.value.assigned.by_value.get_uniform.nested_structs_arrays.float_vec4_fragment`
- `uniform_api.value.assigned.by_value.get_uniform.struct_in_array.float_vec4_fragment`
- `uniform_api.value.assigned.by_value.render.array_in_struct.float_vec4_fragment`
- `uniform_api.value.assigned.by_value.render.basic_struct.{float_vec4_both,float_vec4_fragment}`
- `uniform_api.value.assigned.by_value.render.nested_structs_arrays.float_vec4_fragment`
- `uniform_api.value.assigned.by_value.render.struct_in_array.float_vec4_fragment`
- `uniform_api.value.assigned.unused_uniforms.{float_vec4_both,float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.value.initial.get_uniform.array_in_struct.{float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.value.initial.get_uniform.basic_struct.{float_vec4_both,float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.value.initial.get_uniform.nested_structs_arrays.float_vec4_fragment`
- `uniform_api.value.initial.get_uniform.struct_in_array.{float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.value.initial.render.array_in_struct.{float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.value.initial.render.basic_struct.{float_vec4_both,float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`
- `uniform_api.value.initial.render.nested_structs_arrays.float_vec4_fragment`
- `uniform_api.value.initial.render.struct_in_array.{float_vec4_fragment,mat4_mat2_both,mat4_mat2_fragment}`

**F2C-3, behind a vertex refusal (23):**

- `uniform_api.info_query.array_in_struct.float_vec4_both`
- `uniform_api.info_query.nested_structs_arrays.float_vec4_both`
- `uniform_api.info_query.struct_in_array.float_vec4_both`
- `uniform_api.value.assigned.basic_array_assign_full.array_in_struct.float_vec4_both`
- `uniform_api.value.assigned.basic_array_assign_partial.array_in_struct.float_vec4_both`
- `uniform_api.value.assigned.by_pointer.get_uniform.array_in_struct.float_vec4_both`
- `uniform_api.value.assigned.by_pointer.get_uniform.nested_structs_arrays.float_vec4_both`
- `uniform_api.value.assigned.by_pointer.get_uniform.struct_in_array.float_vec4_both`
- `uniform_api.value.assigned.by_pointer.render.array_in_struct.float_vec4_both`
- `uniform_api.value.assigned.by_pointer.render.nested_structs_arrays.float_vec4_both`
- `uniform_api.value.assigned.by_pointer.render.struct_in_array.float_vec4_both`
- `uniform_api.value.assigned.by_value.get_uniform.array_in_struct.float_vec4_both`
- `uniform_api.value.assigned.by_value.get_uniform.nested_structs_arrays.float_vec4_both`
- `uniform_api.value.assigned.by_value.get_uniform.struct_in_array.float_vec4_both`
- `uniform_api.value.assigned.by_value.render.array_in_struct.float_vec4_both`
- `uniform_api.value.assigned.by_value.render.nested_structs_arrays.float_vec4_both`
- `uniform_api.value.assigned.by_value.render.struct_in_array.float_vec4_both`
- `uniform_api.value.initial.get_uniform.array_in_struct.float_vec4_both`
- `uniform_api.value.initial.get_uniform.nested_structs_arrays.float_vec4_both`
- `uniform_api.value.initial.get_uniform.struct_in_array.float_vec4_both`
- `uniform_api.value.initial.render.array_in_struct.float_vec4_both`
- `uniform_api.value.initial.render.nested_structs_arrays.float_vec4_both`
- `uniform_api.value.initial.render.struct_in_array.float_vec4_both`

**F2C-4, first refusal at the tip (11):**

- `uniform_api.info_query.basic_array.sampler2D_fragment`
- `uniform_api.value.assigned.basic_array_assign_full.basic_array.sampler2D_fragment`
- `uniform_api.value.assigned.basic_array_assign_partial.basic_array.sampler2D_fragment`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_array.sampler2D_fragment`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_array_first_elem_without_brackets.sampler2D_fragment`
- `uniform_api.value.assigned.by_pointer.render.basic_array.sampler2D_fragment`
- `uniform_api.value.assigned.by_value.get_uniform.basic_array.sampler2D_fragment`
- `uniform_api.value.assigned.by_value.get_uniform.basic_array_first_elem_without_brackets.sampler2D_fragment`
- `uniform_api.value.assigned.by_value.render.basic_array.sampler2D_fragment`
- `uniform_api.value.initial.get_uniform.basic_array.sampler2D_fragment`
- `uniform_api.value.initial.render.basic_array.sampler2D_fragment`

**F2C-4, behind a vertex refusal (11):**

- `uniform_api.info_query.basic_array.sampler2D_both`
- `uniform_api.value.assigned.basic_array_assign_full.basic_array.sampler2D_both`
- `uniform_api.value.assigned.basic_array_assign_partial.basic_array.sampler2D_both`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_array.sampler2D_both`
- `uniform_api.value.assigned.by_pointer.get_uniform.basic_array_first_elem_without_brackets.sampler2D_both`
- `uniform_api.value.assigned.by_pointer.render.basic_array.sampler2D_both`
- `uniform_api.value.assigned.by_value.get_uniform.basic_array.sampler2D_both`
- `uniform_api.value.assigned.by_value.get_uniform.basic_array_first_elem_without_brackets.sampler2D_both`
- `uniform_api.value.assigned.by_value.render.basic_array.sampler2D_both`
- `uniform_api.value.initial.get_uniform.basic_array.sampler2D_both`
- `uniform_api.value.initial.render.basic_array.sampler2D_both`

**F2C-5, first refusal at the tip (32):**

- `uniform_api.info_query.multiple_basic.fragment`
- `uniform_api.info_query.multiple_basic_array.{both,fragment}`
- `uniform_api.info_query.multiple_nested_structs_arrays.fragment`
- `uniform_api.random.{31,34}`
- `uniform_api.value.assigned.basic_array_assign_full.multiple_basic_array.{both,fragment}`
- `uniform_api.value.assigned.basic_array_assign_partial.multiple_basic_array.{both,fragment}`
- `uniform_api.value.assigned.by_pointer.get_uniform.multiple_basic.fragment`
- `uniform_api.value.assigned.by_pointer.get_uniform.multiple_basic_array.{both,fragment}`
- `uniform_api.value.assigned.by_pointer.get_uniform.multiple_nested_structs_arrays.fragment`
- `uniform_api.value.assigned.by_pointer.render.multiple_basic.fragment`
- `uniform_api.value.assigned.by_pointer.render.multiple_basic_array.{both,fragment}`
- `uniform_api.value.assigned.by_pointer.render.multiple_nested_structs_arrays.fragment`
- `uniform_api.value.assigned.by_value.get_uniform.multiple_basic_array.{both,fragment}`
- `uniform_api.value.assigned.by_value.get_uniform.multiple_nested_structs_arrays.fragment`
- `uniform_api.value.assigned.by_value.render.multiple_basic_array.{both,fragment}`
- `uniform_api.value.assigned.by_value.render.multiple_nested_structs_arrays.fragment`
- `uniform_api.value.initial.get_uniform.multiple_basic.fragment`
- `uniform_api.value.initial.get_uniform.multiple_basic_array.{both,fragment}`
- `uniform_api.value.initial.get_uniform.multiple_nested_structs_arrays.fragment`
- `uniform_api.value.initial.render.multiple_basic.fragment`
- `uniform_api.value.initial.render.multiple_basic_array.{both,fragment}`
- `uniform_api.value.initial.render.multiple_nested_structs_arrays.fragment`

**F2C-5, behind a vertex refusal (13):**

- `uniform_api.info_query.multiple_basic.both`
- `uniform_api.info_query.multiple_nested_structs_arrays.both`
- `uniform_api.random.{25}`
- `uniform_api.value.assigned.by_pointer.get_uniform.multiple_basic.both`
- `uniform_api.value.assigned.by_pointer.get_uniform.multiple_nested_structs_arrays.both`
- `uniform_api.value.assigned.by_pointer.render.multiple_basic.both`
- `uniform_api.value.assigned.by_pointer.render.multiple_nested_structs_arrays.both`
- `uniform_api.value.assigned.by_value.get_uniform.multiple_nested_structs_arrays.both`
- `uniform_api.value.assigned.by_value.render.multiple_nested_structs_arrays.both`
- `uniform_api.value.initial.get_uniform.multiple_basic.both`
- `uniform_api.value.initial.get_uniform.multiple_nested_structs_arrays.both`
- `uniform_api.value.initial.render.multiple_basic.both`
- `uniform_api.value.initial.render.multiple_nested_structs_arrays.both`

**F2C-6, first refusal at the tip (12):**

- `uniform_api.random.{4,5,9,19,28,42,43,47,50,62,89,97}`

**F2C-6, behind a vertex refusal (10):**

- `uniform_api.random.{0,8,17,29,55,67,71,74,90,94}`

**F2C-7, first refusal at the tip (2):**

- `shaders.constant_expressions.operators.{math_int_fragment,math_ivec_fragment}`
