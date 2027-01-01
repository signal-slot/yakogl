<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: a fragment `refract()` (plan #367 lower-train-2, FS_REFRACT)

Refract (scene 24) calls `refract(eye, normal, 1.2)` in its mediump
fragment shader. Our front end expands it with the specification's own
formula (builtin_call.rs `refract`): `d = dot(N, I)`, `k = 1.0 - eta * eta
* (1.0 - d * d)`, and `k < 0.0 ? 0.0 : eta * I - (eta * d + sqrt(k)) * N`.
The select is an IR `bcsel` of a constant 0.0 and a computed vector on a
mediump compare. The walk took a select on a 16-bit mask only when both
sides were constants. Anything else was refused at nir_fs.rs's `Bcsel` arm
as "arithmetic other than +, -, * ..." (`MaliError::Arithmetic`). That is
FS_REFRACT. The reference is gm2_nbshrf_6 (study-next-shadow-refract):
`vec4(refract(normalize(vp.xyz), normalize(vn), 1.5) * 0.5 + 0.5, 1.0)`.
The lowering is proto-fs-refract's, applied on main in lower-train-2.

## What Mesa does (gm2_nbshrf_6)

Mesa's GLSL builtin (builtin_functions.cpp `_refract`) computes `n_dot_i`
and `k` as `float`s and returns from an `if`. NIR's peephole makes that a
`bcsel`. The fragment program after the two `normalize`s:

```
FMA.v2f16 r4, r3.h00, r1.h00, 0x0.neg           d = dot(N, I), from z
FMA.v2f16 r4, r2.h11, r0.h11, r4^.h00
FMA.v2f16 r4, r2.h00, r0.h00, r4^.h00
FMA.v2f16 r5, r4.neg.h00, r4.h00, 0x3C000000.h11  1 - d*d          one lane
FMA.v2f16 r5, r5^.neg.h00, u2.w0, 0x3C000000.h11  k = 1 - om*2.25  one lane
FRSQ.f16 r6, r5.h00                               sqrt(k) = rcp(rsq(k))
FRCP.f16 r6, r6^.h00
FMA.v2f16 r4, u2.w1, r4^.h00, r6^.h00           t = 1.5*d + sqrt(k)
FMA.v2f16 r2, r4.h00, r2^, 0x0.neg              t * N.xy
FMA.v2f16 r3, r4^.h00, r3^.h00, 0x0.neg         t * N.z
FMA.v2f16 r0, u2.w1, r0^, r2^.neg               1.5 * I.xy - t*N.xy
FMA.v2f16 r1, u2.w1, r1^.h00, r3^.neg.h00       1.5 * I.z - t*N.z
FMA.v2f16 r0, r0^, 0x38000000.h11, 0x38000000.h11  * 0.5 + 0.5, before the select
FMA.v2f16 r1, r1^.h00, 0x38000000.h11, 0x38000000.h11
FCMP_OR.v2f16.lt.m1 r2, r5^.h00, 0x0, 0x0       k < 0
MUX.v2i16 r0, r0^, 0x38000000.h11, r2.h00       k < 0 ? 0.5 : ..
MUX.v2i16.wait0126 r1, r1^.h00, 0x38000000.h11, r2^.h00
```

Four rules give this shape:

1. `op(bcsel(a, #b, c), #d)` is `bcsel(a, op(b, d), op(c, d))` for an
   `fadd` or `fmul` whose select is read once (nir_opt_algebraic.py
   :3429-3433). The constant must be the select's *first* side. So
   `bcsel(k < 0, 0.0, r) * 0.5 + 0.5` is `bcsel(k < 0, 0.5, r * 0.5 +
   0.5)`, and the late fusion makes `r * 0.5 + 0.5` an `ffma`.
2. `k` and `t` are scalars, one lane each. The front end fills every lane
   of those steps with the same value and records 0 in its lane table
   (ir.rs `Module::lanes`). The walk read them as 4-wide operations
   (`Fs::wide`), and the pair graph went round `d * d`'s pair
   (`Defect(LaneCycle)`).
3. `eta * (eta * om)` is `om * (eta * eta)` (GLSL's `reassociate_constant`,
   opt_algebraic.cpp:175-202), the value first: `FMA.v2f16 r5, r5^.neg.h00,
   u2.w0, ..`. Our front end folds `eta * eta` first, so the walk had the
   constant first.
4. `eta * I - t * N` is `fadd(fmul(eta, I), fneg(fmul(t, N)))`. The late
   fusion (nir_opt_algebraic.py:3817) takes the first product. The front
   end's `ffma(fneg(t), N, eta * I)` is the other fusion. `t * N` is its
   own vector operation, so both of its pairs come before both
   multiply-adds.

## The lowering (src/shaderc/online/mali/nir_fs.rs)

- The walk's mask16 `Bcsel` arm takes a constant on one side and an fp16
  lane on the other as a 16-bit `Bcsel` node.
- `bcsel_const_ops`, after `mark_live`, applies rule 1 to the 16-bit
  graph, using `Fs::used_once` on the live nodes. The select's node becomes
  the operation on its computed side and the operation's node becomes the
  select, so node order holds. The constant is folded at fp16
  (`fold_const16`).
- `scalar_step`: a step the lane table records as 0, all of whose sources
  are splats, one-valued constants or such steps, is one lane wide for
  `Fs::wide` (rule 2). A matrix product's steps also record 0 but read
  their columns lane by lane, so they are not scalar steps.
- The walk's `Fmul` arm swaps `const_square_step(s[0]) * b` to `b * k`
  (rule 3). The `Ffma` arm rewrites `refract_ffma` (rule 4), the products
  standing at `fneg(t)`'s instruction so that their events sort first.
- In the pair graph, `computed_select` is a select with a constant on one
  side and an fp16 sum or product on the other, on a compare with a
  computed operand. For two selects on one mask, the mask is the lane's
  compare and both sides are paired (`MUX.v2i16 r0, r0^, 0x38000000.h11,
  r2.h00`). A third select alone beside a constant is a lane packed with
  it (`MKVEC`). A select whose computed side is a `b2f` or another select
  (the compare products of dEQP's `compare_float`) is not one: those stay
  refused as before.

## Results (measured at lower-train-2, on main 9a74631a plus the steps before)

- gm2_nbshrf_6 is byte-equal in every region (`tests/mali_fs_refract.rs`).
  In `cases.txt`, pan_shc's SPIR-V path differs: `mediump` in the fragment
  program, and `unanalysed` in the varying program, because it stores `vn`
  before `vp`.
- The sweep of every `tools/mali/testdata` reference before and after
  (`tests/mali_corpus_diff.rs`, 1,810 programs) moves only three.
  gm2_nbshrf_6 goes REFUSED → EQUAL. deqp_arith_op_geometric_refract_fs_
  {highp,mediump} go ARITH → "a gl_FragColor lane ..." (`ColourForm`): dEQP's
  scalar `refract` of three varyings, colour lane x alone. Their pins in
  `tests/mali_deqp_a/mali_deqp_arith.rs` move with them.
- `tests/mali_glmark2_corpus.rs`: 23 of 33 scenes clean, unchanged.
  Refract fs `3fae` still stops first at the constant product
  (ARITH_CONST: `normalize(-v)`, constprod-rest's, lower-train-3).

## What stops refract next

Measured by proto-fs-refract on stand-ins of fs `3fae` with glmark2's vertex
shader `7215`, `normalize(-v)` written `normalize(v)`:

1. The front `refract` with eta 1.2 compiles.
2. `MapCoord.xyz / MapCoord.w`: the fp16 `frcp` of a varying lane. Main's
   fragment divide of mediump lanes (dbdfb25b) may cover it; not re-measured
   here, since the constant product stops 3fae first.
3. Behind it: TEX_COORD2's wider forms (a lone look-up at refract's computed
   coordinate), TEX_DEPENDENT (DistanceMap's texel in NormalMap's
   coordinate) and CONST_RCP16 (`1.0 / RefractiveIndex`).

Building `refract` in Mesa's own order in builtin_call.rs would make rules 3
and 4 unnecessary, but would change the code the other back ends make.

## fs 3fae's look-ups (plan #508 study-tex-refract, TEX_MULTI)

With the constant product and the front `refract` done, refract fs `3fae`
stops at TEX_MULTI (`MaliError::TexCount`, "a fragment shader texture
look-up beside another in a form only a lone look-up takes"). Its three
look-ups form a chain: the distance map at the projected map coordinate
plus the front refraction, the normal map at the position moved along that
refraction by the distance, and the image at a second `refract()` of that
position by the fetched normal, with the reciprocal ratio. A specular term
from `reflect()` and `pow()` is added to the last texel.

The references are Mesa 26.2.1 on drm-shim, drawn with
`tools/mali/drm_shim_ref.sh run ... --uniform-values` and extracted with
`pan_ref_diff.py extract --draw`. They are original reductions with no
glmark2 text, sharing one vertex shader (`vp`, `vn` and a projected `mc`):

| Reference | Shape |
|---|---|
| gm2_refrtex_1 | `texture2D(m0, refract(normalize(-vp.xyz), normalize(vn), 1.2).st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5)`: a refract coordinate beside an independent look-up |
| gm2_refrtex_2 | `d = texture2D(m0, (mc.xyz / mc.w + r).st * 0.5 + 0.5).x`, then `texture2D(m1, (vp.xyz + r * d).st * 0.5 + 0.5)`: the first two links of the chain |
| gm2_refrtex_3 | _2, then `n = texture2D(m1, q.st ...).xyz` and `texture2D(m2, refract(q, n, 1.0 / k).st * 0.5 + 0.5)`: the whole chain of three |
| gm2_refrtex_4 | _3 plus `vec4(0.75) * pow(max(0.0, dot(reflect(l, nn), e)), 50.0)`, `l` from `vp / vp.w` and a constant light: 3fae's whole shape |

Our compiler refuses all four, and 3fae, at the same place: `pair_coords`
(nir_fs/coords16.rs, the `TexCount` after `coord_pair`). `coord_pair` does
not make a two-lane coordinate of them.

### What Mesa draws

gm2_refrtex_2, the fragment program (the normalizes and the front refract
as gm2_nbshrf_6, above):

```
LD_VAR_BUF_IMM.f32.slot0.v4 ... @r0:r1:r2:r3, index:0x0   vp
V2F32_TO_V2F16 r0, r0^, r1^                       vp.xy as a pair
FADD.f32 r1.h0, r2^, 0x0.neg                      vp.z alone to fp16
FMA.v2f16 r2, r1.h00, r1.h00, 0x0.neg             dot(vp, vp), z first
...  FRSQ.f16 r2, r2^.h00
FMA.v2f16 r3, r0, r2.h00, 0x0.neg                 e.xy = vp.xy * rsq (the fneg is folded later)
FMA.v2f16 r1, r1^.h00, r2^.h00, 0x0.neg           e.z
LD_VAR_BUF_IMM.f32.slot1.v3 ... index:0x20        vn, the same way
...
FMA.v2f16 r4, r1.neg.h00, r1.h00, 0x3C000000.h11  1 - d*d
FMA.v2f16 r4, r4^.neg.h00, u2.w0, 0x3C000000.h11  k, u2.w0 = 3dc3 (1.2 * 1.2)
FRSQ.f16 r5, r4.h00 ; FRCP.f16 r5, r5^.h00        sqrt(k)
FMA.v2f16 r1, u2.w1, r1^.h00, r5^.h00             t, u2.w1 = 3ccd (1.2)
FMA.v2f16 r1, r1^.h00, r2^, 0x0.neg               t * N.xy
FMA.v2f16 r1, r3^.neg, u2.w1, r1^.neg             eta * e.xy - t * N.xy
FCMP_OR.v2f16.lt.m1 r2, r4^.h00, 0x0, 0x0         k < 0
MUX.v2i16 r1, r1^, 0x0, r2^.h00                   r.xy, the select of 0.0 on the pair
LD_VAR_BUF_IMM.f32.slot2.v4 ... index:0x10        mc, loaded at its first read
V2F32_TO_V2F16 r2, r2^, r3^                       mc.xy
FADD.f32 r3.h0, r5^, 0x0.neg                      mc.w alone; mc.z is dead
FRCP.f16 r3, r3^.h00
FMA.v2f16 r2, r2^, r3^.h00, r1                    mc.xy * rcp(mc.w) + r.xy, fused
FMA.v2f16 r2, r2^, 0x38000000.h11, 0x38000000.h11
F16_TO_F32 ... TEX_SINGLE.slot0.reserved.16.r.2d.computed.wait0 @r2, ...    d, red only
FMA.v2f16 r0, r1^, r2^.h00, r0^                   r.xy * d + vp.xy
FMA.v2f16 r0, r0^, 0x38000000.h11, 0x38000000.h11
F16_TO_F32 ... TEX_SINGLE.slot1.skip.reserved.16.2d.computed.wait0126 ...
```

- **Only the coordinate's lanes live.** `.st` of `mc.xyz / mc.w + r` keeps
  x and y. The divide is `FRCP.f16` of the lone converted `w` (a one-lane
  `FADD.f32 .h0` with -0.0, as for `vp.z`), and the product and the sum
  fuse into one `FMA.v2f16` that reads the reciprocal as `.h00`.
- **A one-lane step is read as `.h00`** in a pair operation: the `FRSQ` of
  each normalize, `d`, `k`, `sqrt(k)`, `t`, `rcp(mc.w)` and the select's
  mask (`MUX.v2i16 ..., r2^.h00`). They are the steps `scalar_step` already
  makes one lane wide (rule 2 above).
- **The select is one `MUX.v2i16` of the pair** with the constant `0x0`,
  on the lane's compare. `r` is read twice (by `p` and `q`), so rule 1 does
  not move `* 0.5 + 0.5` into it. In gm2_refrtex_1 `r` is read once, and
  the select is `MUX.v2i16 r1, r1^, 0x38000000.h11, r2^.h00` after
  `FMA.v2f16 r1, r1^, 0x38000000.h11, 0x38000000.h11` (rule 1, as
  gm2_nbshrf_6).
- **One pair per value.** `r.xy` is computed once and read by both
  coordinates. The texel `d` is the word's low half, `r2^.h00`, as in
  gm2_nbshrf_8.

gm2_refrtex_3 adds the second refract:

```
MUX.v2i16 r3, r3^, 0x0, r4.h00                    r.xy
MUX.v2i16 r2, r2^.h00, 0x0, r4^.h00               r.z, its own select: dot(q, n) reads q.z
...  TEX_SINGLE.slot0 ... .r ...                  d
FMA.v2f16 r0, r3^, r4.h00, r0^                    q.xy = r.xy * d + vp.xy
FMA.v2f16 r1, r2^.h00, r4^.h00, r1^.h00           q.z
FMA.v2f16 r2, r0, 0x38000000.h11, 0x38000000.h11
...  TEX_SINGLE.slot1.reserved.16.rgb.2d.computed.wait1 @r2:r3, ...   n, rgb
FMA.v2f16 r1, r3^.h00, r1^.h00, 0x0.neg           dot(n, q) from z: n.z is the second word's low half
FMA.v2f16 r1, r2.h11, r0.h11, r1^.h00
FMA.v2f16 r1, r2.h00, r0.h00, r1^.h00
FMA.v2f16 r3, r1.neg.h00, r1.h00, 0x3C000000.h11
FMA.v2f16 r3, r3^.neg.h00, u4.w0, 0x3C000000.h11  u4.w0 = 398f
FRSQ.f16 r3, r3^.h00 ; FRCP.f16 r3, r3^.h00
FMA.v2f16 r1, u4.w1, r1^.h00, r3^.h00             u4.w1 = 3aab
FMA.v2f16 r1, r1^.h00, r2^, 0x0.neg               t * n.xy, n.xy the first word whole
FMA.v2f16 r0, u4.w1, r0^, r1^.neg                 eta * q.xy - t * n.xy
FMA.v2f16 r0, r0^, 0x38000000.h11, 0x38000000.h11   no compare, no MUX
...  TEX_SINGLE.slot2.skip ...
```

- **The second refract has no select.** Its ratio `1.0 / k` is below one,
  so `k = 1 - eta² (1 - d * d)` cannot be negative. Mesa's fp-class range
  analysis gives `d * d` (equal sources) no sign below zero, `1 - d * d` at
  most one and its product with `eta²` below one
  (nir_range_analysis.c `fmul_fp_class`, `fadd_fp_class`, the `ffma` case
  at :1328). So `flt(k, 0.0)` is false
  (`flt(a(is_not_negative), b(is_not_positive))`,
  nir_opt_algebraic.py:2047), and the `bcsel` is its computed side. The
  shader's NIR before selection has the compare and the selects of the
  first refract (`flt_pan`, `bcsel_pan`) and none for the second. The
  class arithmetic is read from the source; the NIR passes in between were
  not traced one by one.
- **The constants are fp16 halves folded at fp16.** `1.0 / k` is folded by
  GLSL at fp32 and rounded to fp16 (`3aab`). `eta²` is the product of that
  half with itself, rounded again (`398f`, not `398e`, the half of the
  exact square). That is rule 3's `om * (eta * eta)` on the lowered
  constant (CONST_RCP16 of gm2_nbshrf_7 is the same `1.0 / 1.2`).
- The normal's texel is read as words: `n.xy` the first word whole
  (`r2^`), `n.z` the second word's low half (`r3^.h00`).

gm2_refrtex_4 (and 3fae itself, drawn the same way for this study but not
committed) adds, after the second refract's coordinate and before its
look-up:

- `vp` is converted as two pairs right after its load, because `vp.w` is
  read (`V2F32_TO_V2F16 r1, r2^, r3^`); `vp.z` is then `r1.h00`, not a lone
  conversion.
- `vp.xyz / vp.w - lp.xyz / lp.w` is `FRCP.f16 r7, r1.h11` and two
  `FMA.v2f16` by the reciprocal with the constant folded into the addend
  (`u5.w0` for the pair, `0x3C000000.neg.h11` for z).
- `reflect` is `FADD.v2f16 r7, r7^.h00, r7^.h00` (2 * dot) and
  `FMA.v2f16 .neg.h00` pairs. `max(0.0, dot(..))` is the dot's last
  `FMA.v2f16.clamp_0_inf`.
- `pow` is fp32: `F16_TO_F32`, `FREXPE.f32.log`, `FLOGD.f32`,
  `FMA_RSCALE.f32` by the exponent, `FEXP.f32`, then `FADD.f32 .h0` back
  to fp16.
- The colour is two `FMA.v2f16 u.w1, h.h00, texel` over the last look-up's
  words.

### Where our walk stops

These were measured with a scratch build of main that printed each refusal
site (not committed):

1. `coord_pair` takes only two lanes of alike `fadd`, `fmul`, `ffma`,
   `fneg` or `fabs`. It refuses gm2_refrtex_1 at the root, a `Bcsel` (rule
   1's `bcsel(k < 0, 0.5, ..)` per lane). It refuses _2, _3, _4 and 3fae at
   the `Frcp` of `mc.w`: the same one-lane node in both lanes.
2. With a one-lane fp16 node read twice taken as `Pair(n, H00)` and the
   lanes of two `Bcsel` on one mask paired as a `Bcsel`, `pair_coords`
   passes _1 and _2, which then stop in `multi_forms` (the last
   `TexCount`): `Frsq`, `Frcp`, `Fcmp`, `Bcsel` and the normalize's dot
   chains are not among the forms it admits. _3, _4 and 3fae stop in
   `coord_pair` at its depth limit (`depth > 8`). On the way they pair a
   compare for the *second* refract, which Mesa does not have.

### Status (plan #508 fix-tex-refract)

Lowered. gm2_refrtex_1, _2 and _3 are byte-equal in every region
(`tests/mali_gm2_refract_tex.rs`), and so is gm2_cprod_3, the lone
`refract(normalize(-vp.xyz), n, 1.2)` (`tests/mali_fea0.rs`). Refract fs
`3fae` and gm2_refrtex_4 no longer stop at TEX_MULTI: their chain of
look-ups pairs, and the next refusal is the specular term's arithmetic
(`MaliError::Arithmetic`, "arithmetic other than +, -, * ..."), for `max`
and `pow` beside the look-ups. The code is `nir_fs/coord_chain.rs`:

- `coord_chain` picks the shaders: a computed coordinate that reads an
  fp16 `frsq`, `frcp`, compare or select. Every other TEX_MULTI shader
  keeps `pair_coords` and `multi_forms` as they were.
- `pair_chain` / `chain_pair` are rules 1 to 3. The later of two lanes'
  nodes becomes the operation of two lanes in place, and every reader of
  either lane is moved to its lane of it. That is the memo of rule 3, and
  it keeps the node's instruction, so the selection's order (by
  instruction) holds. A node inserted anew would take the next node's
  instruction in `select_highp`. `tree_order` runs after the pairing
  (rule 7); before it, its walk separates the two lanes.
- Rule 4 needs no code: the late fusion (`nir::fuse`) makes the `ffma` of
  the pair product and the sum.
- Rule 5 is `refract_never_total`, in the walk's `Bcsel` arm
  (instr_int.rs), on the shape `1 - c * (1 - d * d)` with `0 < c < 1` at
  fp16.
- Rule 6 is `chain_forms`: the admitted operations under a coordinate, a
  dot product of three terms only, the colour texels or sums and products
  of texels and constants. Any other kind of operation is
  `MaliError::Arithmetic`; an admitted one that no coordinate reads, or a
  uniform, stays `TexCount`.

Three things the references showed that the rules above did not name:

- **A negated `I`.** `refract(normalize(-v), ..)` reaches the walk as
  `ffma(fneg(t), N, fneg(fmul(eta, i)))`. Mesa has `t * N`, then
  `ffma(fneg(i), eta, fneg(t * N))` (`FMA.v2f16 r3, r3^.neg, u2.w1,
  r4^.neg`). The walk's `Ffma` arm (instr_float.rs) builds that, beside
  rule 4 of the first section.
- **A `const float` ratio.** `eta * eta` is then the square of one loaded
  value, not a product of two literals. `const_square_step` (builtins.rs)
  takes it too, so the value stands first (`FMA.v2f16 r7, r7^.neg.h00,
  u2.w0, ..`).
- **`1.0 / k` as a built-in's argument** is folded in `float` and rounded
  once (0x3aab), where the same quotient in an expression is folded on
  the halves (gm2_nbshrf_7's 0x3aaa). `call_arg_rcp` tells the two apart
  by the quotient's reader, a built-in's scalar step. Which GLSL pass
  folds the argument was not traced; the two references are the evidence.

### The rule (for fix-tex-refract)

In the order of the references, each one a step:

1. **A one-lane step in a coordinate pair** (gm2_refrtex_1, _2): in
   `coord_pair`, the same one-lane fp16 node in both lanes (`Val::Lane(n,
   0)` twice) is `Val::Pair(n, Swz::H00)`, with no new node. That covers
   the normalize's `FRSQ`, `d`, `k`, `sqrt(k)`, `t`, `rcp(w)` and the
   select's mask.
2. **Two selects on one mask** (gm2_refrtex_1, _2): two `Bcsel` lanes with
   the same mask lane and constant sides that pair (`0x0`, or rule 1's
   `0x38000000.h11`) are one 16-bit two-lane `Bcsel`, emitted as
   `MUX.v2i16 <pair>, <const>, <mask>.h00`. The pair graph's
   `computed_select` (above) already draws this for the colour.
3. **One pair per value**: memoize `coord_pair` by its two source lanes, so
   that `r.xy` read by two coordinates (and by `q.xy` through the texel) is
   one node, as Mesa's `MUX` is one. Today each call inserts a new node.
   Replace the depth limit of 8 with the memo plus the walk's existing
   bound: the chain to the third look-up is deeper than 8.
4. **A divide's reciprocal fused into the sum** (gm2_refrtex_2):
   `fadd(fmul(mc.xy, rcp(w).h00), r.xy)` is one `ffma` (the late fusion
   takes the first product, rule 4 above). `w` is converted alone, with
   `FADD.f32 .h0, w, -0.0` as for `vp.z`. `mc.z` is dead: loaded with
   the `.v4`, never converted.
5. **The second refract's select is dropped** (gm2_refrtex_3): when the
   ratio is a constant whose fp16 square is below 1.0, the front end's
   `bcsel(k < 0.0, 0.0, v)` is `v`. Do it in the front end's `refract`
   (builtin_call.rs) or the walk's `Bcsel` arm, before pairing. The test
   is Mesa's, on the same constants: `k = 1 - c * (1 - d * d)` with `0 < c
   < 1`. Leave a ratio of 1.0 or more, or a non-constant one, as it is
   (gm2_refrtex_1, _2 and gm2_nbshrf_6 keep their select).
6. **`multi_forms` / `dep_coord` admit the chain** (all four): fp16 pair
   `ffma`, `fadd` and `fmul`; one-lane `frsq`, `frcp`, `fcmp` and `fneg`
   read as `.h00`; the two-lane `Bcsel` of rule 2; a lone lane's
   conversion; texel words (`H00`, `H11`, `H01`, as gm2_nbshrf_8, _9); all
   under a computed coordinate. A coordinate that reads any other operation
   stays `TexCount`.
7. **The order** is glsl_to_nir's over the grafted tree (`tree_order`,
   mali-tex-dependent.md). `vn` is loaded after `normalize(-vp)` is done,
   `mc` after the first select, each at its first read.

### fs 3fae's specular term (plan #508 refract-3fae-arith)

Lowered. gm2_refrtex_4 is byte-equal in every region
(`tests/mali_gm2_refract_arith.rs`), gm2_refrtex_1..3 stay so, and refract
fs `3fae` compiles and links (its line in
`tests/fixtures/mali_glmark2_verdicts.txt` is `ok`). A run of
`tests/mali_corpus_diff.rs` over every reference of `tools/mali/testdata`
before and after the change moves gm2_refrtex_4 alone.

Of the four steps fix-tex-refract named, two needed no code: the `xy`
pairs of `l` and of the `reflect`, and `vp` converted as two pairs, are
made by `vectorize16` (nir_fs/vector16.rs), which the chain's shader
reaches (its pairs16 route) after `pair_chain`. The rest is:

- **`max(0.0, d)` and `pow(.., 50.0)` are admitted** in `chain_forms`
  under one shape only: a `pow` of a constant exponent, read by the
  colour, whose base is the `.clamp_0_inf` of a dot product of three
  terms. The nodes under that `pow` (the specular term) take the forms of
  a coordinate's operations. A `max` or a `pow` anywhere else stays
  `MaliError::Arithmetic`; another operand stays `TexCount`. The shader NIR
  path, the default build, compiles such forms to Mesa's words
  (gm2_refrtex_6 and _7, gm2_refrarith_1..3).
- **`pow` of an fp16 lane** is the fp32 expansion between a widening and a
  narrowing (`transc_rows`, as the pair graph's): `F16_TO_F32 r0, r0^.h0`,
  `FREXPE.f32.log` .. `FEXP.f32`, `FADD.f32 r0.h0, r0^, 0x0.neg`
  (select_highp.rs). Its exponent is the fp32 constant `bi_fexp_32`
  scales, the immediate `0x42480000`: `vectorize16` leaves it out of the
  one-lane nodes whose constants it makes halves.
- **`reflect`'s `-2.0 * d`** (`reflect_neg`): the front end's `fmul(d,
  -2.0)`, read only as the first source of `ffma`s, is `fadd(d, d)` and an
  `fneg` its readers fold (`FADD.v2f16 r7, r7^.h00, r7^.h00`, then
  `FMA.v2f16 r0, r7.neg.h00, r4^, r0^`), `reflect_scale`'s rule on the
  pair graph.
- **`vec4(0.75) * h + c`** (`colour_ffma`): the walk has one product of
  the constant and `h`, read by every colour sum; Mesa fuses the vector
  product into the vector sum before it splits the vector, so each sum is
  `ffma(0.75, h, c.k)`, paired by `vectorize16` as `FMA.v2f16 r1, u6.w1,
  r0.h00, r2^` per texel word.

The order needed nothing new: the scheduler puts the last look-up's
coordinate after the `pow`, as Mesa's tree grafting of `c` does.

### What stays refused

- A `max` or `pow` beside a chain in another shape than 3fae's specular
  term: a `max` inside a coordinate, a `pow` whose base is not a clamped
  dot product, a colour that scales the `pow` by a uniform. On the old
  walks only: the shader NIR path compiles the three, byte-equal to their
  references gm2_refrarith_1..3.
- A coordinate through a refract whose ratio is not a constant, or a
  `refract` of `vec2` or `vec4`, and an operation beside the look-ups that
  no coordinate reads. On the old walks only for the three that have a
  reference, which the shader NIR path compiles byte-equal: the uniform
  ratio (gm2_refrtex_5), the `vec2` (gm2_refrtex_6) and the operation
  (gm2_refrtex_7). The `vec4` has no reference.
- A cube map or a projected look-up beside another: unchanged (the
  `TexCount` of `selection.rs`).

Plan #494's U12 "texture residue" has nothing merged on main under
`src/shaderc/online/mali` (`git log --grep U12 --grep 'texture residue'`
finds only older commits), so nothing of it is taken here.
