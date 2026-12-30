<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): step FC-F2C, the `gl_FragColor` lanes that are the float of a compare: shapes, Mesa references, lowering steps

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca018`, `27ae27ae`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**HOST-ONLY design.** Plan #387 items `fcf2c-refs` (sections 1-8) and
`fcf2c-steps` (section 9: the step text, re-measured at main `901d277b7`)
(issue #7, ROADMAP stage 5). No change under `src/` is part of it. It gives step **FC-F2C** of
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

`tests/mali_deqp_b/mali_deqp_fcf2c.rs` pins the 15 new references as refused with the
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

**Superseded by section 9** (item `fcf2c-steps`, re-measured at main
`901d277b7` after train 5a and train IVS): the step ids stay, the counts,
prerequisites and the order there are current. This section is kept as the
`758a4bb0a` forecast.

Each step names the references whose pin it moves (from `REFUSED` to
`LOWERED`, `#[ignore]` dropped) in `tests/mali_deqp_b/mali_deqp_fcf2c.rs` and, for the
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
- `tests/mali_deqp_b/mali_deqp_fcf2c.rs`: `REFUSED` (all 15), `LOWERED`/`DIFFERS`
  (empty), `FS_WORDS`, `references_parse`, `refusals_pinned`. Run:
  `cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b -- mali_deqp_fcf2c::`.

## 9. Step text at main `901d277b7` (item `fcf2c-steps`)

Train 5a (FC-R1, FC-R2, AR-AR1, IR-R1, AR-AR3, ...) and train IVS have
landed since section 1's `758a4bb0a`; train 5a moved `vectorise` and
`lane_tree` in `src/shaderc/online/mali/nir_fs.rs`. This section re-measures
the FC-F2C cases and refusal sites at **main `901d277b7`** (its `src/` is
byte-equal to the integration tip `37c926741`: the one commit between them
is a `tools/cts/log` record) and gives every step its text. It replaces
section 5's counts and order; the shapes of section 2 and the words of
section 3 stand.

### 9.1 How it was measured

- **Host measure.** `tools/mali/deqp-host-measure.sh --jobs 3 --chunk 100
  --cases <list>` at `37c926741` (= main's `src/`), CTS `93bca018`, the list
  being every must-pass case of `functional.uniform_api.*` and
  `functional.shaders.constant_expressions.*` (1,729 cases; section 1's
  appendix puts every FC-F2C case in these two groups). All 1,729 began;
  18 chunk processes exited 1 (dEQP's "not every case passed"), none
  crashed. `tools/mali/host-rank.py` on it: 554 cases with a host first
  refusal, **218** of them "a gl_FragColor lane other than the varying's own
  lane or a constant" (rank 1 in these groups).
- **Sites.** A scratch worktree of `37c926741` (in `$TMPDIR`, never
  committed; `git diff src` here is empty) printed `line!()` at every
  `Err(MaliError::ColourForm)` of `nir_fs.rs` (the substitution keeps the
  line numbers) and, at the two sites below, the operand trees (`alu_of`,
  `uniform_dword`, `input_lane`, node kind and bit size). The 885 programs of
  the measure (`programs/`) and the 41 FC-F2C references (the 15
  `deqp_fcf2c_*` and the 26 earlier ones of section 2) went through
  `tests/mali_ref::route` in a scratch test. Every FC-F2C case's fragment
  shader fires exactly one of two sites:

| Site at `901d277b7` | Function | What reaches it | FC-F2C cases | Steps |
|---|---|---|--:|---|
| `nir_fs.rs:13331` | `vectorise`, the final `_` arm of the `(input_lane(a), input_lane(b), a, b)` match | the pair `(chain, 1.0)`: `Bcsel/16(Fcmp(Lt)(Fmax tree of one element, 0.05), Bcsel/16(.., Bcsel/16(.., L, 0), 0), 0)`, one `Bcsel` per array element, struct member or texel, the innermost one selecting the varying `L` | 161 | F2C-1..F2C-4 |
| `nir_fs.rs:14614` | `lane_tree`, the last `_` arm | a 32-bit `B2f` or `Bcsel` of a 32-bit mask: `B2f/32(Iand/32(Icmp(Eq)/32(W, K), ..))`, `Bcsel/32(W, 0.0, 1.0)`, `Bcsel/32(Iand/Ior/Inot of W.., L, 0)`, `B2f/32(Icmp(Eq)(integer K-tree, W))` | 57 | F2C-5..F2C-7 |

At 13331 each element's own reduction is already built (the `Fmax` tree
over a `vec4`/`mat4` element's lanes, from `cmp_product`/`and_masks`); what
is left is only the select *chain across* the elements. The trees are the
scratch test's dumps, e.g. `deqp_fcf2c_arr_vec4_fs`:
`Bcsel/16(Fcmp(Lt)/16(Fmax/16(Fmax/16(Fabs(Fadd(..)), Fabs(Fadd(..))),
Fmax/16(..)), 0.05), Bcsel/16(.., Bcsel/16(.., L0.0, 0), 0), 0)` paired with
`1.0`. The site lines moved from section 1's 13205/14431 to 13331/14614;
the arms are the same.

- **What the cases meet next.** In the same scratch worktree a throwaway
  fold (in `Fs::op`'s `fmul(b2f(a), b)` arm: `bcsel(m, bcsel(m2, c, 0), 0)`
  made `bcsel(and_masks(m, m2), c, 0)`) was run over the programs and the
  references: section 9.3's "next" column. It is evidence for the step
  split only; nothing of it is committed, and it is not Mesa's order
  (section 9.4).

### 9.2 The cases at `901d277b7`

| Step | Shape (section 2) | First refusal | Inflow | Inflow is behind | Changed since `758a4bb0a` |
|---|---|--:|--:|---|---|
| F2C-1 | S4a `float`/`vec4` arrays | **46** | 0 | | none |
| F2C-2 | S4b `mat4` arrays | **17** | 0 | | none |
| F2C-3 | S4c struct members | **87** | 0 | | +23: the `_both` cases that were behind the vertex "integer or boolean value" now reach this text (train IVS) |
| F2C-4 | S4d `sampler2D` arrays | **11** | 11 | `sampler2D_both`: "a vertex shader texture look-up other than 2D or cube ..." (TexVertex, train 5h-v's TV1) | none |
| F2C-5 | S5 int and bool word compares beside float ones | **42** | 10 | 5 vertex arithmetic (`multiple_nested_structs_arrays.both`: `info_query` + 4 `value.assigned`), 4 vertex "integer or boolean value" (`random.{8,25,29,94}`), 1 TexVertex (`random.55`) | +10: 7 `multiple_basic.both`/`multiple_nested_structs_arrays.both` cases from the inflow (IVS); `random.{5,42,43}` from F2C-6 (they have an `Icmp` in the refused lane: section 9.2's rule); of the former F2C-6 inflow `random.{8,29,55,94}` are now F2C-5's |
| F2C-6 | S9/S3 bool word logic | **13** | 2 | `random.0` TexVertex, `random.74` vertex "integer or boolean value" | `random.{17,67,71,90}` from the inflow (IVS); `random.{5,42,43}` to F2C-5 |
| F2C-7 | S9c constant integer expression | **2** | 0 | | none |
| | | **218** | **23** | | 184 + 57 = 241 before, 218 + 23 = 241 now |

46 + 17 + 87 + 11 + 42 + 13 + 2 = **218**, the measure's 218 first refusals
with this text in the two groups, so no remainder; 11 + 10 + 2 = **23**
inflow. The rule that puts a case on a step: at 13331, a `sampler2D` case
(texel leaves) is F2C-4, a struct case (`F2f16(W)` leaves; `basic_struct`,
`struct_in_array`, `array_in_struct`, `nested_structs_arrays`,
`unused_uniforms`, `random.75`) F2C-3, a `mat4` array (`random.80` too)
F2C-2, the rest (`float`, `vec4` arrays, `random.{60,70}`) F2C-1; at 14614,
a `constant_expressions` case is F2C-7, a lane with an `Icmp` F2C-5, a lane
of bool words only F2C-6. The appendix's lists stand with the moves of the
last column (section 9.7 lists the moved cases).

### 9.3 The steps

"Tip" is the forecast of first-refusal cases a step removes at
`901d277b7`, "+ inflow" what it removes once the vertex refusal in front is
gone; both count new compiles, upper bounds of byte-equal programs (the pins
decide). "Next" is what the cases met with the throwaway fold of 9.1 in
place. Pins: `tests/mali_deqp_b/mali_deqp_fcf2c.rs` (this family's `REFUSED` list; a
step moves its references to `LOWERED`, drops the `#[ignore]`) and, for the
earlier references, their own tests (named per row). Prerequisite trains are
the schedule's (`mali-lowering-schedule.md` 5.6a-5.6c).

| Step | What it lowers (the words: section 3) | Functions it edits (`nir_fs.rs`) | Tip | + inflow | Next with the throwaway fold | Pins it moves | Must follow |
|---|---|---|--:|--:|---|---|---|
| **F2C-1** | (a) The select chain: `bcsel(m, bcsel(m2, c, 0.0), 0.0)` is `bcsel(iand(m, m2), c, 0.0)` (nir_opt_algebraic.py's `bcsel(a, bcsel(b, c, d), d)`), and `iand(flt(x, k), flt(y, k))` is `flt(fmax(x, y), k)`, so a whole chain is one `FCMP_OR.v2f16.lt` of one `FMAX` tree. (b) Mesa's association of that tree across the elements (9.4: not the order the walk meets them). (c) The colour: `_fragment` (varying folded to 1.0 at the link) `FCMP_OR.v2f16.lt.f1` and the broadcast `IADD.v2u16 r, m.h00, 0x0` / `MKVEC.v2i16 m.h0, alpha` / `MOV.i32` x2; `_both` `FCMP_OR.lt.m1`, `LD_VAR_BUF_IMM.f32` of the varying, `FADD.f32 .h0`, `MUX.v2i16 0, v.h00, m.h00`. (d) In `_both` scalar `float` arrays Mesa does **not** pair two elements' sums: each is `FADD.v2f16 u.h00, r` with the constant pair `(K, K)` from the FAU (`MOV.i32 r, uN.wM`), not `MKVEC` + `FADD_IMM` (`deqp_uniarray_api_float` words 0-7) | `Fs::op` (the `fmul(b2f(a), b)` arm builds the chain), `Fs::and_masks`, a chain record beside `Fs::cmp_product`'s `cmp_chain` (the leaves in source order, for (b)); `vectorise` (the pair `(lane, 1.0)` then reaches the broadcast frame `select` already draws for `fclane_bcast_compare_int`; (d) is `vectorise`'s pairing decision for two scalar uniform sums) | **46** | 0 | 46 compile (`program_ok`); the four `deqp_fcf2c_arr_*` references compile with Mesa's word count and differ only in `FMAX` operand order and placement | `arr_float_initial_fs`, `arr_vec4_fs`; `deqp_uniarray_api_float` (`tests/mali_deqp_e/mali_deqp_uniarray.rs`), `deqp_unif2_vs_mediump_array` (`mali_deqp_unif2`), `deqp_fclane_bcast_compare_array` (`mali_deqp_fclane`) | train 5e (it edits `Fs` selects; rebase), FC-R5/FC-R6 of 5d (same file, ready first). Not FC-R4 |
| **F2C-4** | The texel leaves: three `TEX_SINGLE.slotN.skip.reserved.16.2d.computed` (sampler index from `u2.w0`, `u2.w1`, `u3.w0`), each element's `FADD_IMM.v2f16` of the two texel words and its `FMAX` tree, one compare, the broadcast. Beyond F2C-1 only the look-up placement differs: Mesa issues every look-up before the trees that read them (the throwaway fold put the third `TEX_SINGLE` after the first two trees, words 20-31) | the look-up order in the fragment program (`Fs::op`'s chain record of F2C-1 keeps the leaves; the `Tex` lanes' placement where `vectorise` meets them) | **11** | 11 (after 5h-v's TV1) | 11 compile, `deqp_fcf2c_arr_sampler2d_fs` differs in words 20-31 (look-up and tree order) | `arr_sampler2d_fs` | F2C-1 |
| **F2C-2** | (a) The `mat4` element trees in Mesa's column order: four columns per element pairwise, then across the elements (3.1 point 5). (b) The assigned `mat4` arrays exceed the pair graph: 3 x 16 lanes of `FADD_IMM` + `FMAX` is more than `MAX_PAIRS` = 255 (`Pairs::push` refuses with `FragmentTooLarge`): newtext's **NT1** (`mali-newtext-lowering.md` 3.1, widen the pair index to `u16`) must land first; the schedule gives NT1 no train | `cmp_product`'s tree order for a `mat4` element (or F2C-1's chain record), `Pairs` (NT1) | **17** (5 without NT1: the two `initial` pairs and `random.80`) | 0 | 5 compile (`arr_mat4_initial_fs`: same 56 words, differs in the tree order, words 6-45); 12 refused `FragmentTooLarge` | `arr_mat4_initial_fs`; `deqp_fsunif_arr_mat4` (`mali_deqp_fsunif`), `deqp_fsunif3_random_80` (`mali_deqp_fsunif3`) | F2C-1; NT1 for 12 |
| **F2C-3** | Struct members Mesa keeps fp32: two member words narrowed by one `V2F32_TO_V2F16`, lanes re-paired across two converts with `MKVEC.v2i16 a.h1, b.h0`, a lone float member `FADD.f32 r.h0, u, -0`, then `FADD_IMM.v2f16` and F2C-1's fold (3.3). Today the `_both` programs narrow every member word alone (`FADD.f32 .h0` each, constants from the FAU): `deqp_uniarray_struct` is 69 words against Mesa's 54. The `_fragment` programs (varying 1.0 after the link) take `select`'s `bool_colour` route, refused at `reads_member_words_apart` (`mod.rs:1838`, FsUniform) | `vectorise`/`lane_tree` uniform leaves (the pair convert of two fp32 member words, the FsUniform family's narrowing helpers), `reads_member_words_apart` and `bool_colour`'s route in `mod.rs` (FR7) | **87** (43 `_both` after F2C-1; 43 `_fragment` after FR7; `random.75` after NT1) | 0 | 43 compile (all `_both`; the one drawn `_both` reference, `deqp_uniarray_struct`, differs: 69 words against 54); 43 refused FsUniform at `vs_linked` (all `_fragment`); 1 `FragmentTooLarge` (`random.75`) | `struct_float_vec4_fs`, `struct_mat4_mat2_fs`, `sia_float_vec4_fs`, `nested_float_vec4_fs`; `deqp_fclane2_struct_{array,arrmember,basic,nested}_float` (`mali_deqp_fclane2`), `deqp_unif2_vs_mediump_struct` (`mali_deqp_unif2`), `deqp_uniarray_struct` (`mali_deqp_uniarray`), `deqp_intvalvs_rnd75` (`mali_deqp_intvalvs`) | F2C-1; fsunires FR5 one-word narrowing, FR6 pair narrowing, FR7 the `bool_colour` member layout (`mali-train-fsunires` landed FR1-FR3 only); NT1 for `random.75` |
| **F2C-5** | 32-bit int masks in the colour product (3.5): `ICMP_OR.u32.eq.m1` / `ICMP_AND.u32.eq.m1` (an `Iand` of compares folded into the second compare's `AND`), `ivec == 0` as the `umax` of its lanes (`CSEL.u32.gt a, b, a, b`, nir_opt_algebraic's `iand(ieq(a, 0), ieq(b, 0))` = `ieq(umax(a, b), 0)`), each run of float compares one `FCMP_OR.v2f16.lt.m1` of its `FMAX` tree (two runs in `multi_basic_fs`, `random_42` one), the 16-bit masks widened (`S16_TO_S32`) and joined by `LSHIFT_AND.i32`, the bool words' `LSHIFT_AND.i32` (Mesa's `~0` trues), then `MUX.v2i16 0, 0x3C00.h11, m.h00` and the broadcast | `lane_tree` (an arm for a 32-bit `B2f`/`Bcsel` of a mask, replacing the refusal at 14614), `Fs::mask_op` (16- with 32-bit masks), `Fs::bool_product` / `bool32` (the int compares' `iand` tree in Mesa's order), `Fs::op` (the product of an fp16 compare chain and a 32-bit boolean's float) | **42** | 10 (5 after the vertex arithmetic refusal in front, 4 after the vertex IntValue residue, 1 after 5h-v) | unchanged: all 42 still refused at 14614 (the fold does not reach them) | `multi_basic_fs`, `random_42`; `deqp_fsunif2_multi_{basic_array,nested}` (`mali_deqp_fsunif2`), `deqp_fclane_bcast_compare_float` (`mali_deqp_fclane`), `deqp_unitype_fsmulti` (`mali_deqp_unitype`), `deqp_fsunif3_random_{31,34}` (`mali_deqp_fsunif3`) | F2C-1 (the float runs); train 5c's FS-FR3 (`mask_op` taking 16- with 32-bit masks) |
| **F2C-6** | Bool words only (3.6): `inot` as `LSHIFT_OR.i32 r, 0, 0.b00, w.not`, `ior`/`iand` chains as `LSHIFT_OR.i32`/`LSHIFT_AND.i32`; beside one 16-bit compare mask Mesa ANDs at 16 bits (`LSHIFT_AND.v2i16 r, m.h00, 0.b00, w`: `random_19`, `random_50`), beside two it widens (`random_89`); `Bcsel(W, 0.0, 1.0)` of one bool word is that `.not` and the `MUX.v2i16`. `random_89` also reads fp32 struct members (`V2F32_TO_V2F16`, F2C-3's narrowing) and keeps alpha a constant (`IADD_IMM.i32 0x3C003C00`, `MKVEC`) | `lane_tree` (F2C-5's arm), `Fs::mask_op` (the 16-bit `iand` of a 32-bit word and a 16-bit mask) | **13** | 2 (`random.0` after 5h-v, `random.74` after the vertex IntValue residue) | unchanged: all 13 still refused at 14614 | `random_19`, `random_47`, `random_50`, `random_89`; `deqp_fsunif3_random_{4,9,62}` (`mali_deqp_fsunif3`) | F2C-5; F2C-3 for `random_89` |
| **F2C-7** | The integer constant expression folded with Mesa's bits (our NIR keeps `Isub(K, Bcsel(Icmp(Lt)(K, 0), Ineg(Iadd(..)), Iadd(..)))`, the integer division lowered before it is folded), so the lane is `B2f(Icmp(Eq)(7, W))`: `ICMP_OR.u32.eq.m1 r0, 0x7060504.b3, u2.w0, r0^`, `MUX.v2i16`, the broadcast | the integer fold through `mesa_fold.rs` before the walk (the `fold_int` path), then F2C-5's `lane_tree` arm | **2** | 0 | unchanged: refused at 14614 | `const_math_int_fs`; `deqp_fclane_bcast_const` (`mali_deqp_fclane`) | F2C-5; a fragment caller of `mesa_fold.rs` (FC-R5's prerequisite too) |
| | | | **218** | **23** | | | |

The function names are those at `901d277b7`; the train reads them by name
(the lines drift). `select` is the colour frame of every row and is not
edited beyond its callers.

### 9.4 The shapes checked against Mesa's words

No step above is planned as "compiled, not Mesa's": each row's target is the
`text` of its references' `fs.fragment` region, and where the throwaway fold
compiled a reference the remaining difference is named in the step.

- **F2C-1 order.** With the fold alone, `deqp_fcf2c_arr_float_initial_fs`
  compiles to `FMAX u2.w0, u2.w1` then `FMAX u3.w0, r0^`; Mesa's is `FMAX
  u2.w1, u2.w0` then `FMAX r0^, u3.w0` (every operand pair swapped).
  `deqp_fcf2c_arr_vec4_fs`: the three element trees are Mesa's (words 0-9,
  15), but Mesa computes all three before joining them as `fmax(fmax(e2,
  e1), e0)` (words 10-16: `FMAX r1, r2^.h00, r1^.h00`, `FMAX r0, r1^.h00,
  r0^.h00`); the incremental fold joins `e0` and `e1` first. Folding with
  the operands the other way round (`and_masks(m2, m)`) gives the same
  differences in both. So the association is not a product of the walk's
  order: F2C-1 records the chain's leaves (as `cmp_chain` does for four
  leaves) and builds the tree once, in the order the two references show,
  scalar and vector elements differently. A shape that compiles in another
  order is a `DIFFERS` entry, not a lowering.
- **F2C-1 `_both`.** `deqp_uniarray_api_float` compiles to 15 words against
  Mesa's 18: ours pairs `u[0]`, `u[1]` (`MKVEC.v2i16 u2.w0.h0, u2.w1.h0`,
  `FADD_IMM`), Mesa reads each element `.h00` with a FAU constant pair
  (`MOV.i32 r0, u4.w0`, `FADD.v2f16 r0, u2.w1.h00, r0^`; the FAU list gains
  `27ae27ae`, `45764576`). Step (d).
- **F2C-2.** `arr_mat4_initial_fs` (no sums) compiles at 56 words with a
  different tree in words 6-45 (the column pairing). The assigned ones stop
  at `FragmentTooLarge` before any word.
- **F2C-3.** `deqp_uniarray_struct` (a `_both` program) compiles to 69 words
  with one `FADD.f32 .h0` per member against Mesa's 54 with
  `V2F32_TO_V2F16` pairs; the `_fragment` references stop at FsUniform.
  `deqp_unif2_vs_mediump_struct` compiles and differs only in the
  **vertex** shader's FAU words (`vs.position`), outside this family: the
  step cannot move that pin to `LOWERED` until the vertex side is fixed
  (vsunif/vsuarr owners); leave it in its test's `DIFFERS` with that reason.
- **F2C-4.** As F2C-1 plus the look-up placement (words 20-31).
- **F2C-5, F2C-6, F2C-7** were not reached by the fold; their targets are
  3.5-3.7, re-read here against `multi_basic_fs`, `random_42`, `random_19`,
  `random_89` and `const_math_int_fs`. Two details 3.5 did not spell out:
  the `ivec == 0` lanes are `umax` (`CSEL.u32.gt a, b, a, b`) before one
  `ICMP_OR.u32.eq.m1`, and the float compares are not always one tree: in
  `multi_basic_fs` and `random_89` two `FCMP_OR.v2f16.lt.m1` each widen by
  `S16_TO_S32` and are joined by `LSHIFT_AND.i32` with the 32-bit masks
  between them (Mesa's `iand` order stops `fmax` from merging them).

### 9.5 Order for `mali-train-5d`

One commit per step, in this order (the schedule's 5d also holds FC-R5,
FC-R6 and FC-R4; FC-F2C does not wait on FC-R4: no FC-F2C reference has a
`mat2`/`mat3` varying):

1. FC-R5, FC-R6 (5d-ready, not this note's).
2. **F2C-1** (46). After 5e is on main.
3. **F2C-4** (11 + 11 after 5h-v). Small, on F2C-1's chain record.
4. **NT1** (`mali-newtext-lowering.md` 3.1, widen the pair index; 19 cases of
   its own in that note at its tip) if no other train has taken it, then
   **F2C-2** (17; 5 of them do not need NT1, so F2C-2 can land without it
   and leave 12 at `FragmentTooLarge`).
5. **F2C-3** (87), after fsunires FR5-FR7 are on main. `mali-train-fsunires`
   landed only FR1-FR3 (main `124defa34`; its commit says FR5-FR7 "not
   started"), so FR5-FR7 still need an owner. Until they land, F2C-3 lands
   its `_both` half (43: the pair narrowing) and the `_fragment` 43 stay at
   FsUniform's text, not this one.
6. **F2C-5** (42 + 10), after 5c's FS-FR3.
7. **F2C-6** (13 + 2).
8. **F2C-7** (2), after a fragment caller of `mesa_fold.rs`.
9. FC-R4 (after `fcr4-design`).

Two groups if the train is split: F2C-1, F2C-4, F2C-2 (`Fs::op`, the chain
record, `vectorise`: 74 cases, 62 without NT1) and F2C-3 (87, gated by
fsunires), then F2C-5..F2C-7 (`lane_tree`, `mask_op`: 57) after 5c.

### 9.6 Forecast

| | Cases |
|---|--:|
| F2C-1 + F2C-4 + F2C-2 (with NT1) | 46 + 11 + 17 = 74 |
| F2C-3 (with fsunires FR5-FR7 and NT1) | 87 |
| F2C-5 + F2C-6 + F2C-7 | 42 + 13 + 2 = 57 |
| **Sum, first refusal at `901d277b7`** | **218** |
| Inflow once the vertex arithmetic refusal (5 cases), 5h-v (TexVertex) and the vertex IntValue residue are gone | 23 (F2C-4 11, F2C-5 10, F2C-6 2) |

Remainder: none of the 218 is outside a step. The forecast counts compiles:
a case whose program compiles in another order than Mesa's is counted only
when its step's references are byte-equal. Without NT1, 13 (12 F2C-2, 1
F2C-3) stay at `FragmentTooLarge`; without fsunires FR5-FR7, 43 F2C-3 stay
at FsUniform.

**Recheck at main `e827f9792`.** Main moved past `901d277b7` while this
section was written; four commits of it touch `src/shaderc/online/mali`
(mixprec2 M2-4a and fsunires FR1-FR3). At `e827f9792`
`tests/mali_deqp_b/mali_deqp_fcf2c.rs` still passes with every one of the 15 references
refused with the same pinned refusal, so the steps and their sites stand;
the case counts are those of `901d277b7` (not re-measured over the 1,729
cases at `e827f9792`).

### 9.7 Cases that moved since the appendix

- F2C-3 now holds its former inflow (23 `float_vec4_both` cases of
  `array_in_struct`, `struct_in_array`, `nested_structs_arrays`) as first
  refusals: 64 + 23 = 87.
- F2C-5 gains `uniform_api.random.{5,42,43}` (from F2C-6: an `Icmp` in the
  lane) and, from its inflow, `uniform_api.info_query.multiple_basic.both`,
  `uniform_api.value.assigned.by_pointer.{get_uniform,render}.multiple_basic.both`,
  `uniform_api.value.initial.{get_uniform,render}.multiple_basic.both` and
  `uniform_api.value.initial.{get_uniform,render}.multiple_nested_structs_arrays.both`.
  Its inflow is now `uniform_api.info_query.multiple_nested_structs_arrays.both`,
  `uniform_api.value.assigned.{by_pointer,by_value}.{get_uniform,render}.multiple_nested_structs_arrays.both`
  (vertex arithmetic), `uniform_api.random.{8,25,29,94}` (vertex integer or
  boolean value), `uniform_api.random.55` (TexVertex); `random.{8,29,55,94}`
  were F2C-6's inflow.
- F2C-6 is `uniform_api.random.{4,9,17,19,28,47,50,62,67,71,89,90,97}`; its
  inflow `uniform_api.random.0` (TexVertex) and `.74` (vertex integer or
  boolean value).
- F2C-1, F2C-2, F2C-4 (and its inflow) and F2C-7 are as listed.

## Appendix: the cases per step (at `758a4bb0a`; section 9.7 gives the moves since)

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

## 10. What landed (plan #387 item `mali-train-5d`)

One row per step; each commit's message has the step's dEQP groups and
forecast. "Byte-equal" is `tests/mali_ref`'s compare with the Mesa 26.2.1
reference. Section 10.1 is the measure the tree order of F2C-1 stands on.

| Step | Landed | References now byte-equal | Left refused |
|---|---|---|---|
| F2C-1 | yes, in `nir_fs.rs`. (a, b) `Fs::chain_fold` (from `Fs::op`'s `fmul(b2f(a), b)` arm, the varying kept: the shader object and the `_both` programs) and `Fs::chain_product` (the walk's compare-product arm, once the link folded the varying to 1.0: `Fs::link_one`, the chain started at the identity product, `Fs::chain_start`) keep the chain's masks in source order (`Fs::sel_chain`, `MAX_SEL_CHAIN` chains of `MAX_SEL_LEAVES` = 5 links) and build the whole tree again at each link: `Fs::chain_mask`, one `flt(fmax tree, 0.05)` in the association of 10.1. A link is `Fs::chain_leaf`: `abs(u - K) < k` of a float uniform (bare `fabs(u)` when `K` is 0.0, else `fabs(fadd(u, -K))`) or a `vec4`'s tree of four such lanes, every link of one kind and one bound. (c) Nothing new: the linked `_fragment` program is `bool_colour`'s route, the `_both` one the pair graph's `Bcsel` arm. (d) `mates` shares two uniform lanes only when they are components of one load: the elements of a float array are each a load of its own. Also `load`: a one-component varying load has no `SPLIT` (Mesa's `MOV.i32` there is copy-propagated before `bi_pressure_schedule`), so the scheduler takes the load before the compare as Mesa's does (`FCMP_OR`, `LD_VAR_BUF_IMM`, `FADD.f32 .h0`, `MUX`) | `fcf2c`: `arr_float_initial_fs`, `arr_vec4_fs`; `fclane`: `bcast_compare_array`; `unif2`: `vs_mediump_array`; `uniarray`: `api_float` | a chain of more than five links, of mixed kinds or bounds, or whose link is none of `chain_leaf`'s (a struct member's `F2f16(W)`: F2C-3; a `mat4`'s columns: F2C-2; texels: F2C-4; an int or bool mask: F2C-5) keeps its nested selects and the old text |
| F2C-4 | yes: `Fs::chain_leaf` takes a link whose four lanes are a look-up's fp16 texels (`fabs(fadd(t, -K))`, or `fabs(t)` where `K` is 0.0), a kind of its own, plain 2D look-ups only (a chain of `vec4` uniforms and look-ups mixed, or of a cube map's look-ups, `deqp_texcoord_uapi_struct_cube`, stays refused with its text). The tree is F2C-1's; the look-ups stand where the walk has them, each before its element's tree, which is Mesa's order with the tree right (9.3's "placement" was the throwaway fold's wrong association). Measured as 10.1: constructed `sampler2D u_var[N]` programs, `N` = 1 to 4, `_fragment` and `_both` (the `_both` vertex look-ups are train 5h-v's TV1), and `N` = 3 with a 0.0 lane: all ten byte-equal | `fcf2c`: `arr_sampler2d_fs` | none of the step |
| F2C-2 | in part, the arrays compared with 0.0 ("initial"): `Fs::cmp_product` gives each product a level (`Fs::cmp_level`: 1 a product of compares, 2 a product of those; `MAX_CMP_CHAIN` 64, a `mat4` array of three is 45 products) and a product of products times one more product folds as the chain of compares does one level down, `iand(iand(c3, c2), iand(c0, c1))`: a `mat4` is `fmax(fmax(c3, c2), fmax(c0, c1))` of its columns' trees. The join of the first two columns stands where the last column's tree ends (its node's origin and place in `Nir::order` moved there, with the shorter chain's nodes that still read it). `Fs::chain_leaf` takes such an element as a link (kind 4) only when every `K` is 0.0. Measured as 10.1 (10.2) | `fcf2c`: `arr_mat4_initial_fs` | `fsunif` `arr_mat4` (the assigned array): same text as before, by `chain_leaf`'s gate. Without the gate it stops at `FragmentTooLarge` (NT1), and one assigned element alone already compiles to other words than Mesa's (10.2), so NT1 alone would not make it byte-equal. `fsunif3` `random_80` (a chain of `mat3`, `mat3`, `mat2`, `vec2`, `mat3` links): with every tree taken as a link it compiles to 39 words against Mesa's 41, so links other than `chain_leaf`'s stay refused |
| F2C-5 | in part, in `nir_fs.rs`: the measured arrangements of masks (10.3). `Fs::mix_product` (from `Fs::op` and the walk's two product arms) takes a product of dEQP's check whose masks are 16-bit compares and 32-bit booleans both, reads the masks in source order out of the product so far (`Fs::mix_parts`: a select chain, a product of booleans, a select of the lane, an earlier mixed product) and builds the one mask Mesa's rules leave: pairs from the top, the later mask first, each `iand` where its later mask was multiplied in, the pairs paired in turn, an odd mask at the bottom last (`Fs::mix_and`: a 32-bit mask first widens the other, `S16_TO_S32` right before the `LSHIFT_AND.i32`; a 16-bit mask first keeps `LSHIFT_AND.v2i16`). `Fs::mask_op`: `iand(ieq(a, 0), ieq(b, 0))` is `ieq(umax(a, b), 0)` (`CSEL.u32.gt`). The colour: `b2f` of the mask (`MUX.v2i16 0, 1.0, m.h00`) when the link folded the varying, else the 16-bit select of the varying's lane narrowed alone (`FADD.f32 r1.h0`, `MUX.v2i16 r0, 0x0, r1^.h00, r0^.h00`; `bool_colour`, `select_highp`'s store). `resized_and_order` puts the `inot` of a `bvec == bvec(false)` after a compare the move pass brought to the same `iand`. `Fs::mix_measured` refuses (the colour's text, at the store) every product of mixed masks outside 10.3's arrangements | `multi_basic_fs`, `random_42`; `deqp_fclane_bcast_compare_float`, `deqp_fsunif2_multi_basic_array`, `deqp_unitype_fsmulti`, `deqp_intvalvs_rnd90` | `deqp_fsunif3_random_34` (a `mat3` with constants as the odd bottom mask: Mesa's tree of that `mat3` is another one there, 51 words against 47) and every arrangement not in 10.3 keep the colour's text; `deqp_fsunif2_multi_nested` and `deqp_fsunif3_random_31` read struct members (F2C-3, fsunires FR5-FR7): `multi_nested` now stops at the FsUniform text. `deqp_fsunif2_random_13`, `deqp_fsunif3_random_81` and `deqp_newtext_ftl_random20` were refused for the pair graph's 255 operations and are now refused with the colour's text, at the store, before the graph is filled |
| F2C-7 | yes: `Fs::idiv` folds a quotient of two integer constants (C's truncating division, as GLSL folds the constant expression and nir_opt_constant_folding an `idiv` of constants before `nir_lower_idiv`); the rest of the expression was folded already (`nir::fold_int`), so the lane is `b2f(ieq(7, W))`, a colour `bool_colour` took before. It needed neither `mesa_fold.rs` nor F2C-5's arm | `const_math_int_fs`; `deqp_fclane_bcast_const` | none of the step (a zero divisor and `INT_MIN / -1` are refused with the integer text: no reference) |
| F2C-6 | in part: one bool word's `== false` beside one float compare. That factor is `bcsel(b, 0.0, x)` in Mesa's NIR (a select with its sides swapped), and `bcsel(a, b, bcsel(c, d, b))` is `bcsel(iand(c, inot(a)), d, b)`: the compare is the first source of a 16-bit `iand` whichever factor comes first, the `inot` right before it (`LSHIFT_OR.i32 r1, 0x0, 0x0.b00, u3.w0.not`, `FCMP_OR.v2f16.lt.m1`, `LSHIFT_AND.v2i16 r0, r0^.h00, 0x0.b00, r1^`). `Fs::mix_product` builds it for exactly two masks (24 constructed programs, both orders, `_fragment` and `_both`, all byte-equal); with more masks the word's select pairs by other rules (with a `bvec == false` below it the two merge into one `inot(ior(..))`, `random_50`), not modelled: no such product is built | `random_19` | `random_47`, `random_50`, `random_89`, `deqp_fsunif3_random_{4,9,62}`: three and more masks with a bool word's `== false`, `bvec` logic beside several compares, struct members (`random_89`, `random_62`): the colour's text, as before |
| F2C-3 | not in this train: no reference of it was made byte-equal. The `_fragment` references stop at the FsUniform text (fsunires FR5-FR7, no owner), the `_both` ones need the struct members' pair narrowing (`V2F32_TO_V2F16` of two member words, `MKVEC.v2i16 a.h1, b.h0`) and a measured tree order for a new link kind of `Fs::chain_leaf`; not started | | all of its references |

### 10.1 The tree order, measured (F2C-1)

Mesa 26.2.1's G610 drm-shim (`tools/mali/drm_shim_ref.sh run .. --prim
triangles --uniform-values`, `pan_ref_diff.py extract --draw`) on
constructed pairs of dEQP's shape, `result = v_vtxOut; result *=
compare_T(u_var[i], K_i);` for `i` in `0..N`, `gl_FragColor = vec4(result,
result, result, 1.0)`: `float u_var[N]` with every `K` 0.0 ("initial") and
with distinct `K` ("assigned"), `vec4 u_var[N]` the same two ways, each as
a `_fragment` program (the vertex shader writes `v_vtxOut = 1.0`) and as a
`_both` program (the vertex shader runs the same chain), `N` = 1 to 5 (40
programs), and the float ones as `_fragment` for `N` = 6 to 9. The probes
are not in the tree; the five references above are the `N` = 3 ones of
them. `eI` is element `I`'s operand (`fabs(..)` or the `vec4`'s tree).

| elements | N = 2 | N = 3 | N = 4 | N = 5 |
|---|---|---|---|---|
| float, `K` = 0.0 | `fmax(e1, e0)` | `fmax(fmax(e1, e0), e2)` | `fmax(fmax(e3, e2), fmax(e1, e0))` | `fmax(fmax(fmax(e3, e2), fmax(e1, e0)), e4)` |
| float, other `K`; `vec4`, any `K` | `fmax(e1, e0)` | `fmax(fmax(e2, e1), e0)` | `fmax(fmax(e3, e2), fmax(e1, e0))` | `fmax(fmax(fmax(e4, e3), fmax(e2, e1)), e0)` |

The same tree in the `_fragment` and the `_both` program (the link's 1.0
arrives after the shader object's rules made the tree). With these trees
all 40 programs compile byte-equal, fragment program and FAU (the `_both`
float programs of one element differ in their **vertex** program only, the
vertex mediump compare, not this family). Past five elements the rule
changes (`N` = 6, `K` = 0.0: `fmax(fmax(fmax(e5, e4), fmax(e3, e2)),
fmax(e1, e0))`; `N` = 7: `fmax(fmax(fmax(e5, e4), fmax(e3, e2)),
fmax(fmax(e1, e0), e6))`; assigned `N` = 7 pairs `(e2, e1)` and joins `e0`
before the other pairs): not lowered, dEQP's arrays have three elements.

### 10.2 `mat4` arrays, measured (F2C-2)

The same constructed programs with `mat4 u_var[N]` and `compare_mat4`:

| program | N = 1 | N = 2 | N = 3 |
|---|---|---|---|
| `K` = 0.0, `_fragment` | byte-equal | byte-equal | byte-equal (the reference) |
| `K` = 0.0, `_both` | byte-equal | byte-equal | byte-equal |
| other `K`, `_fragment` | differs, 30 words against 32 | (refused, the gate) | (refused; `FragmentTooLarge` without the gate) |
| other `K`, `_both` | byte-equal | (refused, the gate) | (refused; `FragmentTooLarge` without the gate) |

The one assigned element that differs (`N` = 1, `_fragment`, no chain: it
compiled before this train too) has Mesa's tree and other placements:
Mesa makes the sums of two columns (`FADD_IMM.v2f16` x4) before their
`FMAX`es and starts with columns 0 and 1 where the walk starts with column
2. That is the next step for the assigned `mat4` arrays (12 cases), with
NT1; `chain_leaf` keeps their chain refused until then.


### 10.3 Products of mixed masks, measured (F2C-5)

Constructed programs in dEQP's form (`result = v_vtxOut; result *=
compare_T(u_varN, K); ..`, the vertex shader storing 1.0 or a uniform), drawn
on the same Mesa 26.2.1 drm-shim (G610) as 10.1 and compared byte for byte
through `tests/mali_ref`; 160 programs, `_fragment` and `_both` of each list
of factors. What Mesa does, in every one of them: the masks pair from the
last factor down (`iand(m3, m2)`, `iand(m1, m0)`), the later mask the first
source, each pair where its later factor stands; the pairs then pair in the
order they were made; an odd mask at the bottom joins last. The width is the
first source's (`pan_nir_lower_bool_to_bitsize`): a 32-bit mask first, the
16-bit one is widened right before the `iand`; a 16-bit mask first, the
`iand` is `LSHIFT_AND.v2i16`. With the varying kept the select is 16 bits
wide, of the lane narrowed alone.

The arrangements `Fs::mix_measured` lets through are those every measured
program of which is byte-equal, both variants:

| Masks, in source order | Measured |
|---|---|
| one compare of a `float`, `vec2`, `vec3`, `vec4`, `mat2` or `mat3` (any constants) or of a `mat4` with zeros, and one int or bool mask, either order | about 30 programs |
| `float`, int mask, `mat3`, bool mask (dEQP's `multiple_basic`) | the references `multi_basic_fs`, `deqp_fclane_bcast_compare_float`, `deqp_unitype_fsmulti`; 6 programs (initial and assigned values, a `bvec` of mixed trues) |
| three `float`s, then six int and bool masks (`multiple_basic_array`) | `deqp_fsunif2_multi_basic_array`; 6 programs |
| int mask, `mat4` with zeros, int mask | `random_42`; 6 programs |
| `vec3` with constants, then two int or bool masks | `deqp_vsuniarr2_bvec3_part` only (plan #377 lower-vsuniarr2-rest) |
| two `mat2` and a `mat3` with zeros, then an int or bool mask | `deqp_vsuniarr2_mat2_struct` only (plan #377 lower-vsuniarr2-rest) |

An int or bool mask is a compare or the logic of compares and words
(`ivec ==`, `bvec ==` of two or more lanes, `int ==`); one bool uniform's
word alone (`bool == true`) is not let through (its programs differ in the
FAU's order). Not let through, because some measured program differs: three
masks in other arrangements (a `mat3` or `mat4` with constants at the bottom
is another tree; two float compares side by side merge into one `fmax` tree
whose order was not modelled), four and more masks outside the two dEQP
shapes. 53 of the 160 programs are byte-equal, the other 107 are refused
with the colour's text; none compiles to other words.
