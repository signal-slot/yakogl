<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): glmark2's fragment arithmetic (ARITH)

**Status: gm2_fsmisc_1..8 and gm2_fsarith_1..2 byte-equal; gm2_fsarith_3..7
open** (plan #367 lower-fs-arith, issues #32/#33). Section 5 is the design
for terrain fs `1637` (plan #508 study-arith-terrain; references
gm2_terrarith_1..9); gm2_terrarith_2, _3 and _8 are byte-equal (plan #508
fix-arith-terrain, section 5.6). The fragment ARITH family
of docs/notes/mali-glmark2-forecast.md: the arithmetic the Mali online
compiler (`src/shaderc/online/mali/`) refused in glmark2's fragment shaders.
The references are Mesa 26.2.1 on drm-shim (`tools/mali/testdata/
gm2_fsmisc_*`, `gm2_fsarith_*`, drawn without `--uniform-values`); the host
test is `tests/mali_fs_arith.rs`, the pan_shc verdicts are in
`tools/mali/testdata/cases.txt`.

## 1. What each reference needed

| Case | Shape | What the compiler had not | Where |
|---|---|---|---|
| gm2_fsmisc_1 | `sqrt(x)` of a vec4 varying | `frsq` of a varying's lane (only a computed one); a pair of one-lane ops packed; `FRSQ.f16`/`FRCP.f16` of a high half (`.h11`, bits 28-29: the table's 1-bit `lane0` and bit 29 set after the encoding); every lane's `frsq` before every lane's `frcp` (`lower_fsqrt` runs on the vector) | nir_fs.rs walk `Frsq`/`Fsqrt`, `vectorise`, `lane_tree`; pack.rs |
| gm2_fsmisc_2 | `fract(3.0 * x.x)` squared, `vec4(d, x.yzw)` | a word of a computed lane and a varying's lane (`MKVEC.v2i16 r0, r1^.h0, r0^.h1`, the lane converted with its pair at the load); the late `ffma` fusion takes a product used once only (`fmul(is_used_once)`) | `mixed_word`, `pair_read`, `Fs::used_once` |
| gm2_fsmisc_3 | `clamp(x, 0.25, 0.75)` | mediump `fmax`/`fmin` (`FMAX.v2f16`, `FMIN.v2f16` of pairs, rows `(Fmax,16,2)`, `(Fmin,16,2)`) | walk `Fmax`/`Fmin`, emit.rs |
| gm2_fsmisc_4 | `vec4(smoothstep(0.25, 0.75, x.x))` | `frcp` of a constant folded; `fmin(fmax(a, 0.0), 1.0)` as `fsat` fused into its producer; `fmul(a, 2.0)` as the late `fadd(a, a)` after fusion; Mesa's `t * (t * (3 - 2t))` (`_smoothstep`, builtin_functions.cpp) where the front end writes `(t * t) * ..`; one scalar in both lanes of a word (`MKVEC x.h0, x.h0` as `IADD.v2u16`, the other word its `MOV.i32`) | walk `Frcp`, `smoothstep_tail`, `late_rules`, `select` roots |
| gm2_fsmisc_5 | `exp2(x)` of a vec4 varying | `exp2` at all: `bi_fexp_32` (`FMA_RSCALE.f32 x, 1.0, -0.0, 24`, `F32_TO_S32` with round 0, new `Op::F32ToS32Rte`, `FEXP.f32`); of a varying's lane on the load's fp32 words (its `f2fmp` gone), the results narrowed in pairs (`Leaf::Raw`) | emit.rs `fexp2`, `Leaf::Raw`, bir.rs |
| gm2_fsmisc_6 | `exp2(-2.0 * d * d)`, `mix` of two `const vec4` | `min` of two computed lanes; `nir_opt_vectorize` of separate scalar ops with shared sources (`mates`: `dist.x * dist.w` and `dist.y * dist.w` one `FMA.v2f16`, `dist.z * dist.w` alone); a negated literal first in a one-lane product (glsl.rs leaves it, the walk makes `fneg(fmul(2.0, d))`); `exp2` of a computed fp16 lane (`transc_rows`); constants folded at fp16 (`1.0 - 0.8` is `0x3268`: 0.8 rounds to `0x3A66` first) | `mates`, `neg_literal`, walk's constant fold |
| gm2_fsmisc_7 | `mix(a, b, t)` of varyings | production `(Splat, FmaA)` | `ADMITTED` |
| gm2_fsmisc_8 | `step(0.5, x) * y` | `inot(flt)` as the inverse 16-bit compare; `fmul(b2f(m), y)` as `bcsel(m, y, 0.0)` (nir_opt_algebraic.py:1695); two lanes' compares one `FCMP_OR.v2f16.ge.m1` (row `(Fcmp(Ge),16,2)`) read whole by `MUX.v2i16`, its 0 side `.h00` so `va_lower_isel` keeps the `MUX` | `int_lane`, `Fs::op`, `vectorise`, `op` |
| gm2_fsarith_1 | mediump directional light: `normalize(vec3(nm * vec4(n, 1.0)))`, `normalize(light)`, `max(dot(), 0.0)`, `pow(.., 100.0)` | a `mat4` uniform in the fp16 block (`UboLayout::fs16`, columns in order as halves, a load each); `M * vec4(v, 1.0)` reassociated (`reassoc_fma_optimizations`: `c2 z + (c0 x + (c1 y + c3))`); the lanes of a vector operation kept in pairs although only a reduction reads them (`Fs::pair_lane`, `Leaf::Part`), its dead lanes dropped (`Fs::mark_live`), the colour's own lane index preferred for CSE'd lanes (`Pairs::hint`); a vec3 operation's undefined fourth lane; GLSL tree grafting of a vec3/float local the front end widened to 4 (`grafted_locals`); `fmax(a, 0.0)` as `.clamp_0_inf`; `pow` as `bi_fpow_32` (`fexp2(fmul(flog2(a), b))` is `fpow`, nir_opt_algebraic.py:1872; `log2` of a computed lane, then `FMA_RSCALE` of the exponent by the log); a scalar product fused into a pair's sum reads its constant as a pair; productions `(Const, FmaA)` | select.rs, nir_fs.rs |
| gm2_fsarith_2 | the same at highp | `pow` at fp32 (row `(Fpow,32,1)`); the three-term matrix chain, each lane's chain whole | `Fs::alu32_lanes`, `lane32` |

The case-77 program (`fsarith_77_transc`, `sin`, `cos`, `log2`, `exp2` of
uniforms) is byte-equal whole with `exp2` (fs_transc_tests.rs), and
`tools/shaders/es100/transc.frag` moved to `ok` in corpus-verdicts.txt.

## 2. Rules kept narrow

Each new form is admitted where a reference draws it and refused elsewhere
(`tests/mali_fs_arith.rs` `the_shapes_no_reference_draws_stay_refused`):
`pow` by 1.0 to 4.0 (rewritten by nir_opt_algebraic.py:1882-1886) refuses;
`exp2` of a varying's lane alone beside a constant refuses; a lone-lane word
takes a tree with a `pow` (gm2_fsarith_1's blue beside 1.0), not one with
`sin`; a `mat2`/`mat3` fragment uniform refuses; the negated-literal product
is left to the walk only for one lane in a mediump fragment shader; the
mediump reassociation of `M * vec4(v, 1.0)` takes three terms only (two
terms are `ffma(m1, y, ffma(m0, x, m2))` at fp32, unmeasured at fp16).

## 3. The FAU of the lit programs

The gm2_fsarith references hold 0 for every uniform word, so the test pins
which uniform each pushed word is from the instructions that read it:
gm2_fsarith_1's `FMA.v2f16 r2, u2.w0, r0.h11, u2.w1` is `nm[1].xy * n.y +
nm[3].xy`, so `u2.w0` is dwords 12-13 and `u2.w1` 20-21
(`gm2_fsarith_push_the_columns_mesa_reads`).

## 4. Open

- gm2_fsarith_1/2's program link: their vertex shader writes `uv`, which the
  fragment shader does not read, and the link refuses ("a Mali link whose
  stages place a varying at different offsets", `'n'`); even `gl_FragColor
  = vec4(n, 1.0)` is refused with that vertex shader. A varying-link item,
  not this one; the test compares the fragment program compiled alone.
- gm2_fsarith_3/4 (point light, Phong): `normalize(-v)`, `reflect(-ld, nn)`
  and `lpos.xyz / lpos.w - vp.xyz / vp.w` need NIR's fneg propagation
  (`fmul(fneg(a), fneg(b))` is refused as `ArithConstant`; Mesa folds the
  negations into the readers' `.neg`).
- gm2_fsarith_5 (cel): refused as `ConstantFold` (a constant operation on
  a value that is not a finite normal float; its constant `lsp` vector is
  read by `length` and a difference); not analysed further.
- gm2_fsarith_6 (bump normal map): a texel read `.xyz` (TEX_SWIZZLE,
  lower-tex-swizzle). Compiles since plan #367 lower-train-3 step 3, the
  same instructions as Mesa's with three constants as immediates where
  Mesa pushes them (mali-tex-swizzle.md section 3).
- gm2_fsarith_7 (shadow map): refused as `Arithmetic` at `sc / sc.w`
  (`frcp` of a varying's lane, which no reference draws alone); behind it
  a computed look-up coordinate (TEX_COORD).

## 5. terrain fs 1637: the simplex-noise pass (plan #508)

terrain (glmark2 scene 22) draws its height map with
`data/shaders/terrain-noise.frag` (fs `1637` of
`tests/fixtures/mali_glmark2_verdicts.txt`): a mediump fragment shader of a
mediump vec2 varying and two uniforms that sums four octaves of 3D simplex
noise, each octave the same noise function inlined (its locals are why the
front end gives this shader the most locals of the corpus). One octave is:
`floor` of the point plus its scaled lane sum; the corner offsets by
`step` of two swizzles of the remainder, then `min` and `max` of that and
its complement; `mod` by a constant of the cell; three nested calls of a
helper whose parameter is **highp** (`mod` by a constant of `(x * K + 1) *
x`); `floor`s of products and differences for the gradients; `abs`; the
negated `step` against 0.0; four `dot`s of vec3s; `max(K - vec4(dots),
0.0)` squared twice; a last `dot`. The octaves' results go through `abs`,
are weighted by 1, 0.5, 0.25 and 0.125 and summed; the colour is that sum
in three lanes and 1.0. The references below are original reductions of
each form (no glmark2 text), drawn on Mesa 26.2.1 panfrost on drm-shim
with `--uniform-values` (`tools/mali/drm_shim_ref.sh run`,
`pan_ref_diff.py extract --draw`, `tools/mali/nir_refs.sh` for the
`.nir.sha`); all of them read one mediump `vec4` varying `x`.

### 5.1 What is refused, in the order the compile meets it

Measured on main 9fb51a58f by marking each refusal site locally (never
committed) and, to see past one, letting it through locally:

| # | Refusal | Site | The operation of 1637 | References |
|---|---|---|---|---|
| 1 | `Arithmetic` (ARITH, the fixture's line) | `nir_fs/instr_float.rs:155` | `ffloor` of a computed mediump lane: the walk takes `floor`/`ceil` of a varying's lane, `ceil` of a computed lane and `floor` of a quotient whose divisor is an `frcp` node, nothing else. 1637's first is the first corner's `floor(v + sum)`; then every `mod` by a constant (the front end's `x - K * floor(x * (1/K))`, its `1/K` already a constant, so not the quotient form), the gradients' `floor`s of products and differences, and `floor` of the gradient pairs | gm2_terrarith_1, _2, _8 |
| 2 | `Arithmetic`, same site | `nir_fs/instr_float.rs:155` | the **highp** helper's `mod`: its `ffloor` is a highp operation on an fp32 value, which goes to the fp16 walk's arm and is refused there; `Fs::alu32` has the fp32 `ffloor` (`fs_alu32.rs:284`) but is not reached for it | gm2_terrarith_3 (a varying into the highp parameter), _9 (a computed mediump value into it, nested twice) |
| 3 | `TooManyValues` | `nir/nodes.rs:66` (`push_node`, `MAX_NODES` 1536 of `nir/types.rs`) | with 1 and 2 let through, the fragment walk of the four inlined octaves needs between 1536 and 1792 nodes, one per lane of each scalarised operation | none: the whole shader (not a reduction) |
| 4 | `ColourForm` | `nir_fs/vectorise.rs:1199` (the last arm of the pair graph's operand match) | a word of two lanes of two separate scalar nodes read by a further operation: `ffloor` lanes (after 1) and `fmax(a, 0.0)` lanes (the walk's `Fclamp(ZERO_INF)`, of `max(K - vec4(dots), 0.0)`); in the whole shader the `fmax` pair is the first met | gm2_terrarith_1, _2, _5, _8 (ffloor), _6 (fmax) |
| 5 | `FsOperandForm` (met in the reduction; in the whole shader 4 refuses first) | `nir_fs/vectorise.rs:808` (a `min`/`max` pair whose bound is neither a constant pair nor a splat) | `min`/`max` of the `step` lanes and the swizzled complement | gm2_terrarith_4 |
| 6 | `Spill` (expected, not reached) | `ra.rs:701` | Mesa's program for the whole shader has 36 registers in use and `work_reg_count` 64 (the full file, one thread, `1 threads` in its shaderdb line); our RA has the split file's 32 only and no full-file retry (`ra.rs` header) | none: the whole shader |

Not refused, but not Mesa's bytes: the octave sum (`abs` of a computed
scalar, weighted, summed) compiles; gm2_terrarith_7 (two such terms)
differs, Mesa's `nir_opt_vectorize` putting the two scalar chains into one
`FMA.v2f16 r0, r0^, r0^.h11, u2.w0` with the constant pair `(-1.0, -0.75)`
pushed, then one `FADD.v2f16 r0, r0^.abs, 0x0.neg` of the pair and
`FMA.v2f16 r0, 0x38000000.h11, r0^.h11, r0^.h00`; ours keeps the two
chains apart (14 words against 11). The colour `vec4(n, n, n, 1.0)` was
not reached (4 refuses first); `vec4(n)` (gm2_terrarith_6, _7) compiles.

### 5.2 Mesa's listings

- **`floor` of a computed pair** (gm2_terrarith_1): `FADD.v2f16 r2, r0.h11,
  r1.h00`, `FADD.v2f16 r2, r0.h00, r2^.h00` (the sum), `FMA.v2f16 r0,
  0x34000000.h11, r2.h00, r0^` and `FMA.v2f16 r2, 0x34000000.h11, r2^.h00,
  r1.h00` (`x + 0.25 * sum`, the lanes vectorised x,y and z alone), then
  `FROUND.v2f16.rtn r0, r0^` and `FROUND.v2f16.rtn r2, r2^.h00`. Mesa's
  NIR: `16x2 %10 = ffloor %8`, `16 %11 = ffloor %9`.
- **`mod` by a constant at fp16** (gm2_terrarith_2): `FMA.v2f16 r2, r0,
  u2.w1, 0x0.neg` (the product by `1/K` as an FMA with -0.0, `1/37` pushed
  as the pair `0x26eb26eb`), `FROUND.v2f16.rtn r2, r2^`, `FMA.v2f16 r0,
  u3.w0, r2^, r0^` (`-K` pushed, `0xd0a0d0a0`). NIR: `fmul %7, 0.027023.xx`,
  `ffloor`, `ffma -37.0.xx, %12, %7`. Both constants are FAU pairs, not
  inline immediates.
- **`mod` in the highp helper** (gm2_terrarith_3, _9): all fp32. A varying
  operand is the load's own fp32 word (no `V2F32_TO_V2F16` for it); a
  computed mediump operand is widened lane by lane, `F16_TO_F32 r3, r2.h1`,
  `F16_TO_F32 r2, r2^.h0`. Per lane `FMA.f32 r4, r3, u2.w0, 0x3F800000`
  (`x * 13.0 + 1.0`, 13.0 pushed), `FMA.f32 r3, r4^, r3^, 0x0.neg`, `FMA.f32
  r5, r3, u2.w1, 0x0.neg` (`1/97` pushed as fp32 `0x3c28e83f`), `FROUND.f32
  .rtn r5, r5^`, `FMA.f32 r3, u3.w0, r5^, r3^` (`-97.0` pushed); the result
  narrowed `FADD.f32 r3.h0, r3^, 0x0.neg` and paired `MKVEC.v2i16 r2,
  r2^.h0, r3^.h0`. Mesa's NIR keeps the helper's operations scalar 32-bit
  (`32 %18 = ffloor %14`). In 1637 the same appears as `F16_TO_F32`,
  `FMA.f32`, `FROUND.f32.rtn` and `FADD.f32` narrowing, with 34.0, 1/289
  and -289.0 pushed as fp32 words.
- **`floor` of varying lanes used further** (gm2_terrarith_5):
  `FROUND.v2f16.rtn r3, r0`, `FROUND.v2f16.rtn r4, r1`, `FMA.v2f16 r3, r3^,
  0x40000000.h11, 0x3C000000.h11`; the negated `step` against 0.0 is `fge_pan
  0.0, x` and `bcsel_pan` (`FCMP_OR.v2f16.ge.f1 r2, 0x0, r1.h10, 0x0`) read
  by the product as a mask (`FMA.v2f16 r3, r2, r3^, 0x0.neg`), its
  negation a `.neg` on the sums' reads (`FADD.v2f16 r3, r0.h00,
  r4.neg.h00`).
- **`max(K - dot, 0.0)`** (gm2_terrarith_6): `FADD.v2f16.clamp_0_1 r3,
  0x38000000.h11, r3^.neg`. Range analysis knows `K - (sum of squares)` is
  at most 0.5, so `fmax(a(is_le_pos_one), 0.0)` is `fsat(a)`
  (nir_opt_algebraic.py:1134), and the clamp is fused into the sum that
  makes it; NIR `16x2 %18 = fsat %16`. The squares that follow are
  `FMA.v2f16 r3, r3^, r3^, 0x0.neg` per pair.
- **`step`, `min`, `max`** (gm2_terrarith_4): on the varying at fp32
  `FCMP_OR.f32.ge.m1 r4, r1, r0, 0x0` then `MUX.v2i16 r2, 0x0,
  0x3C000000.h11, r4^.h00`; each lane's `FMAX.v2f16 r5, r2.h00, r4.h00` /
  `FMIN.v2f16` alone, words made by `MKVEC.v2i16`. In 1637 (fp16 lanes)
  the compares are `FCMP_OR.v2f16.ge.f1` and `.m1`.
- **The gradients' `floor`s and `abs`** (gm2_terrarith_8): `FMA.v2f16 r1,
  u2.w0, r2, 0x0.neg` (`0.75` pushed, `3.0 * 0.25` folded),
  `FROUND.v2f16.rtn r1, r1^`, `FMA.v2f16 r2, r2^, u2.w1, r3^.neg` (`j - 4a`
  as one FMA of the negated product), `FADD.v2f16 r1, 0x3C000000.h11,
  r1^.neg.abs` (`1 - |a|` with `.neg.abs` on the read).
- **The whole of 1637** (drawn locally, not committed: it is glmark2
  text): `FADD_IMM.v2f16 r13, r5, #0x31553155` (a sum with a constant pair
  as `FADD_IMM.v2f16`, `va_fuse_add_imm`), `FROUND.v2f16.rtn`,
  `FADD.v2f16.clamp_0_1`, `FCMP_OR.v2f16.ge.f1`, `MUX.v2i16`, the fp32
  helper as above, one `IADD.v2u16 r0, r0^.h00, 0x0` for the colour; no
  spill, `work_reg_count` 64.

### 5.3 The rules for the fix

1. **`ffloor` of a computed fp16 lane** (refusal 1): a node, as `ceil` of a
   computed lane already is (`FROUND.v2f16.rtn`). The pair graph then needs
   an arm for two lanes of `Ffloor` (refusal 4): the pair of their operands
   vectorised, `P::Op(Alu::Ffloor, ..)`, as the `Fmul` arm above it does
   (vectorise.rs, `(Some((Alu::Fmul, ..)), Some((Alu::Fmul, ..)))`); a lone
   lane reads `.h00` (gm2_terrarith_1's z). Byte-equality targets:
   gm2_terrarith_1, _5, _8.
2. **`mod` by a constant** (refusal 1, the quotient arm): `x - K *
   floor(x * c)` with `c` the front end's folded `1/K` is the same as the
   quotient form with the `frcp` folded: admit `floor` of `fmul(x, Const)`
   and keep Mesa's operand order, `fmul(x, c)` as `FMA x, c, -0.0` and the
   outer `ffma(-K, floor, x)` with `-K` first; both constants are pushed
   pairs (gm2_terrarith_2's FAU `26eb26eb`, `d0a0d0a0`), the products
   folded at fp16 (`1/37` rounds to `0x26eb`).
3. **The highp helper** (refusal 2): a highp operation whose operands are
   fp32 values (the parameter's, or a mediump value widened for the call)
   is `Fs::alu32`'s, `ffloor` included (`fs_alu32.rs:284`), its constants
   fp32 FAU words; a mediump computed operand is widened per lane
   (`F16_TO_F32 .h0` / `.h1`, high lane first as in gm2_terrarith_9) and
   the result narrowed per lane and paired (`FADD.f32 rX.h0`, `MKVEC.v2i16`).
   The route is decided in `instr_alu.rs` (the `alu16` / `alu32` choice) and
   `instr_float.rs`'s `floor` arm, not in a new table. Targets:
   gm2_terrarith_3, _9.
4. **`fmax(a, 0.0)` of a value at most 1.0** (refusal 4): Mesa's range
   analysis rewrites it as `fsat`, fused into the producing `fadd`
   (`.clamp_0_1`). Transcribe the rule for the case Mesa proves: `a = K -
   s` with `K` a constant in [0, 1] and `s` a sum of squares (a `dot` of a
   value with itself, non-negative); the pair is then two `Fclamp(ZERO_ONE)`
   lanes, which the pair graph already takes (`vectorise.rs` arm after
   808). Target: gm2_terrarith_6.
5. **`min`/`max` of two computed pairs** (refusal 5): each lane its own
   `FMAX.v2f16 a.h00, b.h00`, the word made by `MKVEC.v2i16`
   (gm2_terrarith_4). This is the FS_OPERAND family; plan #494's U9
   FsOperandForm design owns `vectorise.rs:808`: take its rule for this
   case, do not write a second one.
6. **The node table** (refusal 3): `MAX_NODES` bounds the walk's per-node
   tables, which `tests/mali_locals.rs` guards against the 256 KiB stack a
   compiling thread gets. Do not just raise it: measure where the nodes
   go (the walk keeps one node per lane of each scalarised operation;
   Mesa keeps pairs as `16x2` operations), and either keep paired lanes as
   one node or move the tables that grow with it out of the stack, then
   size the cap from the measurement with mali_locals' bound still held.
7. **The register file** (refusal 6): Mesa allocates 1637 in the full
   file (`bi_ra.c`'s retry with 64 registers and one thread when the
   split file fails). That retry is a separate item of the register
   allocator; without it 1637 is refused as `Spill` after every rule above.

### 5.4 What stays refused

Each rule is admitted where a reference draws it and nowhere else:
`ffloor`/`fceil` of a computed lane at fp16 only in the forms above (a
`floor` of a uniform's lane keeps its refusal); `mod` by a constant only
with a finite constant whose reciprocal is a normal fp16 (a divisor
that is not a constant keeps the `frcp` quotient form); `fsat` from `fmax` only for `K -
dot(v, v)` with `K` in [0, 1] (another `fmax(a, 0.0)` stays
`.clamp_0_inf`). The colour `vec4(n, n, n, 1.0)` is unmeasured: if it is
refused once 1 to 7 hold, it is the FRAGCOLOR_LANE family
(mali-fragcolor-lane.md), not this one.

### 5.5 The references

| Reference | Form | On main 9fb51a58f |
|---|---|---|
| gm2_terrarith_1 | `floor(x.xyz + dot(x.xyz, vec3(0.25)))` | `Arithmetic` (1) |
| gm2_terrarith_2 | `mod(x * 5.0 + 0.5, 37.0)` | `Arithmetic` (1) |
| gm2_terrarith_3 | a highp-parameter helper `mod((s * 13.0 + 1.0) * s, 97.0)` of the varying | `Arithmetic` (2) |
| gm2_terrarith_4 | `step` of two swizzles, `min`/`max` with the complement | `FsOperandForm` (5) |
| gm2_terrarith_5 | `floor(x) * 2.0 + 1.0`, a negated `step` against 0.0, a swizzled product sum | `ColourForm` (4) |
| gm2_terrarith_6 | `max(0.5 - vec4(dots), 0.0)` squared twice, `dot` | `ColourForm` (4) |
| gm2_terrarith_7 | weighted sum of `abs` of two computed scalars | compiles, differs |
| gm2_terrarith_8 | `floor` of products and differences, `1 - abs - abs` | `Arithmetic` (1) |
| gm2_terrarith_9 | the helper of 3 nested, on a computed mediump value | `Arithmetic` (2) |

Each is `tools/mali/testdata/gm2_terrarith_<n>.{vert,frag,expect.json,
nir.sha}`. With rules 1 to 5 the fix's test can hold 1, 2, 3, 5, 6, 8 and 9
byte-equal and 4 with plan #494's rule; 7 is the vectorisation of separate
scalar chains, left as `differs` unless the fix takes it on. 1637 itself
also needs 6 and 7 of 5.3 before its fixture line can move to `ok`.

### 5.6 What fix-arith-terrain lowered

Rules 1 to 3 of 5.3, in `nir_fs/mod_floor.rs` and one-line calls from the
walk and the pair graph; the test is `tests/mali_gm2_terrain_arith.rs`.

- **Rule 1.** `floor` of a computed fp16 lane is taken when its operand is
  a product by a constant, a sum or a fused product (`floor_operand`); the
  pair graph has the `(Ffloor, Ffloor)` arm for two such lanes. A `floor`
  two operations read is one node (`made`): the pair graph builds a tree
  again for each reader, and `va_count_constants` then counted the
  constant under the `floor` twice, so that gm2_terrarith_8's 3.0 missed
  the promotion threshold (an `IADD_IMM.i32` where Mesa pushes
  `0x42004200`). `j - 4.0 * floor(..)` needs the production `(Neg, FmaC)`,
  admitted only for the negated product of a constant and a `floor`
  (`floor_products`).
- **Rule 2.** `mod` by a constant is `ffma(-K, floor(x * c), x)`, the
  negation folded into the constant (`instr_float.rs`, beside the quotient
  form's arm).
- **Rule 3.** In a mediump shader that holds a highp `mod` by a constant,
  a highp-class product, sum, `floor`, negation or that `mod` whose
  operands are constants, a mediump varying's lanes as loaded, fp16 values
  or the helper's own values is `Fs::alu32`'s (`highp_helper`,
  `Fs::helper32`); the results are roots of a highp island (`Fs::int_hi`),
  so the island's arms take what reads them and the colour narrows them.
  The helper's `1 / K` is folded at fp32 (gm2_terrarith_3's `0x3c28e83f`).

Byte-equal: gm2_terrarith_2, _3, _8. What stays, each pinned in the test:

| Reference | Now | What it needs |
|---|---|---|
| gm2_terrarith_1 | `FsOperandForm` | Mesa's `dot(v, vec3(k))` as `k * (v.x + v.y + v.z)` (the listing's two `FADD.v2f16` of single halves, then `FMA.v2f16 r0, 0x34000000.h11, r2.h00, r0^`): ours keeps `fma(v.x, k, fma(v.y, k, v.z * k))`, whose sum is an `Op` second in a sum. A reassociation of the dot product, not a `floor` form |
| gm2_terrarith_4 | `FsOperandForm` | rule 5, plan #494's U9 |
| gm2_terrarith_5 | `ColourForm` | `floor` of two varying lanes as a pair read further (the arm takes computed operands only: with it ours compiled to 21 words against Mesa's 23, the `step` products vectorised where Mesa keeps each lane) |
| gm2_terrarith_6 | `ColourForm` | rule 4 (`fsat` from `fmax(K - dot, 0.0)`) |
| gm2_terrarith_7 | compiles, differs | the vectorisation of two scalar chains |
| gm2_terrarith_9 | byte-equal since terrain-1637-highp (5.7) | the helper's result read by a mediump operation: Mesa narrows it at the return, a lane at a time, high lane first (`FADD.f32 r3.h0`, `FADD.f32 r2.h0`, `MKVEC.v2i16 r2, r2^.h0, r3^.h0`), and widens the next call's argument (`F16_TO_F32 r3, r2.h1`) |

terrain fs `1637` itself is past the ARITH refusal. The next one the walk
met was gm2_terrarith_9's: `MixedPrecision`, a mediump operation on the
highp helper's result (the octave's nested helper calls), lowered in 5.7;
behind it lie rules 4 to 7 of 5.3.

### 5.7 The helper's result read by a mediump operation (terrain-1637-highp)

gm2_terrarith_9 (`wrap(wrap(c) + x.x)`) is byte-equal; the test is
`tests/mali_gm2_terrain_highp.rs`. Three steps, each in its own place:

- **The narrowing at the return** (`nir_fs/mod_floor.rs`,
  `Fs::narrow_result`, called before `instr_alu_forms`' arms when
  `reads_result` holds). Each lane of an operand that is the helper's
  result (`helper_result`: an fp32 `ffma` of the island `Fs::helper32`
  made) is narrowed in place in the walk's values by `narrow_stored`
  (`FADD.f32 rN.h0, x, 0x0.neg`), lanes 1, 0, 3, 2 in turn, Mesa's high
  lane of each pair first. The result is mediump (the helper's return
  type), so every later reader takes the narrowed lane; the mediump
  operation itself is then the walk's own fp16 arm.
- **The route** (`nir_fs/vector16.rs`, `int_colour16`). The shader is a
  highp shader's program over fp16 pairs, as gm2_terrarith_3's: the one
  node the route did not admit is the `f2f32` that widens a computed fp16
  lane for the next call (`helper_argument`: an operation of the island
  reads it).
- **The pair** (`vector16.rs`, `int_pair16`). Two narrowed lanes of the
  result are the same operand of two one-lane fp16 operations, which
  `vectorize16` pairs over their `vec2` (`MKVEC.v2i16 r2, r2^.h0,
  r3^.h0`), as it pairs two narrowed integers' floats.

A mediump operation on the result with no reference (`wrap(x) * 0.5`,
`wrap(x) + wrap(x.yxwz)`) now compiles on the same steps; the test
holds those as a gap or a compile, not as a byte comparison.

One more step was needed for 1637 and has no reference of its own: the
walk's arm for fp16 arithmetic on a narrowed fp32 island
(`instr_alu.rs`, `Fs::narrowed` / `Fs::alu16`, case 218's) took the
narrowed result too and refused the octave's `permute(..) + i.y +
vec4(0.0, i1.y, i2.y, 1.0)` (a pair of a constant and a lane against the
narrowed pair) as `FragCoordMediump`. The helper's narrowed result is
left out of that arm (`narrowed_result`), so its readers are the walk's
own fp16 arms, as gm2_terrarith_9's sum is.

terrain fs `1637` is then past this refusal and meets refusal 3 of 5.1:
`TooManyValues`, the fragment walk's node table full at `MAX_NODES`
(1536, `nir/nodes.rs` `push_node`), rule 6 of 5.3. The test pins that
when the glmark2 corpus is at hand. Rules 4 to 7 of 5.3 remain, rule 6
first.

### 5.8 The node table (terrain-1637-nodes, rule 6)

Measured on main b3d5a3c08 with the walk's table dumped when it filled
(local instrumentation, never committed), then with the cap lifted
locally to see the whole walk.

**Where the nodes go.** The walk fills all 1536 slots with live nodes
(none of them a slot `Nir::leave` freed); the whole fragment walk of
1637 needs 1805:

| Nodes | At the cap (1536) | Whole walk (1805) |
|---|---|---|
| fp16 one-lane `fadd` | 347 | 396 |
| fp16 one-lane `fmul` | 277 | 360 |
| fp16 one-lane `fneg` | 177 | 213 |
| fp16 one-lane `ffma` | 109 | 136 |
| fp16 one-lane `ffloor` | 84 | 104 |
| fp16 `f2f16` (the helper's narrowings) | 44 | 48 |
| fp16 `fabs`, `b2f`, `fcmp ge`, `fcmp lt` | 27, 24, 24, 24 | 36, 28, 28, 28 |
| fp16 `fclamp(0, inf)`, `fmax`, `fmin` | 12, 12, 12 | 16, 12, 12 |
| fp32 helper: `fmul`, `f2f32`, `fadd`, `ffloor`, `ffma`, `fneg` | 135, 48, 44, 44, 44, 44 | 144, 48 each |
| the varying and three uniform loads | 4 | 4 |

Every node is one lane (width 1): 1417 of the 1805 are fp16 lanes of
scalarised operations, 384 the fp32 helper's (`mod289`/`permute`, 4
octaves). No node is two equal lanes of one operation: a pair is only
made after the walk, by the pair graph (`vectorise.rs`, `mates.rs`), as
Mesa makes it (`nir_lower_alu_to_scalar`, then `nir_opt_vectorize`). A
paired form in the walk would share at most one node of each fp16 lane
pair, about 700 of the 1417 (an upper bound: the `z`/`w` lanes left alone
and the lanes the octaves read apart would not pair), and the 213 `fneg`
lanes are source modifiers in Mesa's program, not instructions. Keeping
pairs as one node would move the pairing from after the walk into it, in
front of every rule that reads a lane (mates, the pair graph, the colour
routes): a redesign of the fp16 walk, not of the table.

**What the cap costs.** The table and every per-node table of the walk
are in the scratch arena (`Nir::new`), so the node count does not reach
the stack through them. What did reach it were three bitsets of
`MAX_NODES` bits inside the `Nir` struct (`member_f16`, `member_mat`,
`medium32`), which travel with every by-value `Nir` and `Fs` through the
frames of a compile. The deepest pair of tests/mali_locals.rs's survey
(deqp_loops2_vs_do_dyn_conditional_continue, a vertex shader's loop):

| Build | Deepest stack | terrain fs 1637's compile and link |
|---|---|---|
| main b3d5a3c08, cap 1536 | 247960 B (242 KiB, over the 240 KiB bound) | 219 KiB (stops at the table) |
| cap 2048, bitsets inline | 249560 B (+1600 B) | 231 KiB |
| cap 2048, bitsets in the scratch arena | 244536 B (238 KiB; 239 KiB with `mali-shader-nir`) | 228 KiB (walks to the end) |

**The fix.** The three bitsets are scratch slices beside the node table
(`nir/state.rs`), and the cap is sized from the measurement: 2048, which
holds 1637's 1805 nodes with 243 to spare for the rules still to come
(how many lanes rules 4, 5 and 7 add is not measured). The deepest stack falls below the bound again. The
passes' own `[_; MAX_NODES]` tables on the stack still grow with the cap
(`nir_fs`: `pairs.rs` `mate`/`apart`, `mates.rs`, `coords16.rs`,
`coord_chain.rs`, `passes.rs`, `lane_tree.rs`, `vector16.rs`,
`fs_rules.rs`, `Fs::live`/`int_hi`; `motion.rs` `Dom`; `nir/`
`queries.rs`, `ffract16.rs`, `chain16.rs`, `narrowings.rs`); none of
them is on the deepest path, which the survey checks. `MaliError::
TooManyValues`' text keeps "1536 instructions", the board logs' key.

**Past the table.** 1637 walks to its end and meets rule 4: the pair
graph's last operand arm (`nir_fs/vectorise.rs`, `ColourForm`, "a
gl_FragColor lane other than the varying's own lane") refuses a pair of
two `fclamp(0, inf)` lanes over two `fadd` lanes, the `max(K -
vec4(dots), 0.0)` of an octave (gm2_terrarith_6). The test is
`tests/mali_gm2_terrain_nodes.rs`: it pins that refusal when the corpus
is at hand, and holds four mediump shapes of 1536 to 2048 nodes, which the
table refused before, as past the walk.

### 5.8a The variables table of `nir_lower_const_arrays_to_uniforms` (snir-vars-table)

Cause 4 of the shader NIR path's list in 5.10. The guard
`no_constant_local_array` (`snir/pipeline/guards_vars.rs`) stands where
glLinkProgram runs `nir_lower_const_arrays_to_uniforms`
(gl_nir_linker.c:4141-4144). Its walk keeps, for each variable, what
Mesa's `struct var_info` keeps (constant so far, read yet, the block of
its stores), so that it can tell a constant local array, which Mesa makes
a hidden uniform (issue #11939, not ported), from a temporary. That table
was a 256-entry array on the stack, and a shader with more variables was
refused as "more than 256 variables": a limit of the table, not a shape.
Mesa has no such count: it allocates `var_infos` with one entry per
local (`ralloc_array(NULL, struct var_info, num_locals)`, :254).

The table is now sized from the shader, one entry per variable, in the
scratch arena, and given back when the walk ends (the arena's last
allocation). No count stands in the way, and the stack the guard takes
no longer grows with a cap (it lost its 256 entries; the bound of
`tests/mali_locals.rs` holds). A shader whose arena is too small for the
table gets `OutOfScratch`, as every other pass's does.

terrain fs 1637's inlined octaves leave 447 variables at the guard.
Walked with a local variant (glmark2 text, never committed) changed only
to get past causes 1 to 3 (`C` and `D` not `const`, the divisions
`1.0 / 6.0`, `1.0 / 3.0`, `1.0 / 7.0` and `1.0 / 289.0` written as
literals, each `mod(x, 289.0)` written as `x - 289.0 * floor(x *
0.00346021)`), the path now goes past the guard and meets the next
refusal: the Valhall back end's "a program defining more than the back
end's 1536 SSA values is not lowered yet" (cause 5, not measured further).

The test is `tests/mali_gm2_terrain_vars.rs`: a shader of our own (eight
inlined octaves of three inlined helper calls, 321 variables at the
guard, which the old table refused) compiles on the path. A unit test in
`pipeline/guards_tests.rs` finds a constant array declared after 300
locals and checks the table is given back.

### 5.9 `fmax(K - dot(v, v), 0.0)` as `fsat` (terrain-1637-fsat, rule 4)

gm2_terrarith_6 is byte-equal (tests/mali_gm2_terrain_fsat.rs). Three
pieces, each Mesa's:

- **The clamp.** `fmax(x, 0.0)` of a lane `x = K - s`, `K` a constant
  in [0, 1] and `s` a sum of squares (`a * a`, `ffma(a, a, s)`, `s + t`
  of such), is `Fclamp(ZERO_ONE)`, not `Fclamp(ZERO_INF)`
  (`nir_fs/instr_float.rs` `at_most_one`, `non_negative`): Mesa's range
  analysis proves `x <= 1` and the algebraic pass makes the `fmax` an
  `fsat`, which the `fadd` takes as `.clamp_0_1`. The existing pair arm
  for two `Fclamp(ZERO_ONE)` lanes then takes the pair.
- **The dots under it.** The four `dot`s of `vec4(dot(..), ..)` are four
  scalar IR instructions; `nir_opt_vectorize` pairs none of their `ffma`s
  (the addends differ), so the pair of two such lanes is each lane's own
  chain and the word their `vec2` (`nir_fs/vectorise.rs` `square_sums`;
  a `dot` of three or four lanes is one instruction's chain,
  `dot_chain`).
- **The products' pairing.** `hash_alu_src` keys every source by its
  aligned pair (`swizzle[0] & ~(max_vec - 1)`, nir_opt_vectorize.c), so
  two `a * a` products of two such dots share a varying's lanes only in
  one aligned pair: `y * y` with `x * x`, `z * z` with `w * w`
  (`FMA.v2f16 r2, r0.h10, r0.h10, 0x0.neg`). `mates` applies the aligned
  test to these squares only (`nir_fs/mates.rs` `dots`); applying it to
  every operation moves deqp_fclane_vec3_local and
  deqp_idxloc_fs_mat3_dl_sl (lanes of one vector `fmul`, which
  `nir_lower_alu_width` splits by position, not by the hash) to a defect.

In terrain fs 1637 the walk now takes `max(0.6 - vec4(dot(x0, x0), ..),
0.0)` and stops below it, at `snoise`'s `v - i` of `coord = vec3(vUv.x,
uvScale.y - vUv.y, -time)`: the pair of a varying's lane and a uniform
minus a varying's lane as an operand is refused as `ColourForm` (the
smallest form: `vec2 c = vec2(x.x, u.y - x.y); gl_FragColor = vec4(c *
c, 0.0, 1.0);`). Rules 5 and 7 of 5.3 stay behind it.

### 5.12 `mod` on the shader NIR path (snir-mod-body, cause 3 of 5.10's list)

Cause 3 of the list that ends 5.10: the path refused every call to `mod`
("a call to mod (Mesa's body is not translated yet, S10c)"). Mesa's body
is one operation: builtin_functions.cpp `_mod` (:6672-6677) is `binop(..,
ir_binop_mod, x_type, x_type, y_type)`, `return x % y` of x's type with a
`y` of that type or a float. No GLSL pass rewrites it, and glsl_to_nir
makes it one `fmod` (glsl_to_nir.cpp:2431-2434), the float `y` broadcast,
16-bit in the copy `lower_precision` lowered. `x - y * floor(x / y)` is
NIR's own, later: nir_opt_algebraic's `lower_fmod` rule, which bifrost
sets (bifrost_compile.h:87) and the path already had (`rules_opt.rs`). So
`src/shaderc/online/nir/builtins/fmod.rs` (`Body::Fmod`; the file is named
for the opcode, `mod` being Rust's keyword) reads `x`, reads `y` and
builds the `fmod`; the front end's own expansion (`frcp`, `fmul`,
`ffloor`, `fneg`, `ffma`) is dropped as any built body's is. A call of
constants alone stays GLSL's folding (`glsl_const`).

The test is `tests/mali_gm2_terrain_mod.rs`. Byte-equal on the path, in
the product too, four new references drawn on Mesa 26.2.1's drm-shim
(`tools/mali/deqp_ref.sh --instrument shim`, `.nir.sha` by
`tools/mali/nir_refs.sh`):

| Reference | Form |
|---|---|
| gm2_terrmod_1 | 1637's `permute`: `mod(((x * 34.0) + 1.0) * x, 289.0)` of a highp `vec4` parameter in a mediump shader (all fp32) |
| gm2_terrmod_2 | 1637's `i = mod(i, 289.0)`: a mediump `vec3` (a `floor`) by a float, the 16-bit lowered body |
| gm2_terrmod_3 | mediump: a float by a uniform float, and a `vec2` by a `vec2` |
| gm2_terrmod_4 | the same at highp |

Of the committed references whose source calls `mod`, those the path
refused only for `mod` now compile there and are byte-equal (the dEQP
`mod` families, gm2_terrarith_2, _3 and _9, gm2_fma_6 among them); the
others are refused on the path for another cause and keep the old walks'
verdict. None compiles to other words; the test holds that for every
reference on disk that calls `mod`.

With causes 1 and 2 written out by hand (a local variant of the glmark2
text, never committed), 1637 on the path now passes both `mod` calls and
meets cause 4, the 256-variable guard.

### 5.10 `step` and its `min` / `max` on the shader NIR path (terrain-1637-finish, rule 5)

Rule 5 of 5.3 was planned in the old walk's pair graph
(`nir_fs/vectorise.rs`, the `min`/`max` arm). The owner's rule of
2026-12-20 keeps new shapes out of the old walks (`nir.rs`, `nir/`,
`nir_fs.rs`, `nir_fs/`), so the same class is lowered on the shader NIR
path instead (`snir/`, feature `mali-shader-nir`, issue #11251). There the
`min` and `max` need no rule: Mesa's own passes make them. What the path
lacked was the body of the `step` under them. `snir/builtins.rs`
(`Body::Step`) builds it as builtin_functions.cpp `_step` (:6758-6801)
does: a `compiler_temp` of x's type (16-bit in a lowered body), each lane
its own assignment `t.i = b2f(x.i >= edge.i)` in lane order (the float
edge read whole), each assignment's value spread over the temporary's width
as glsl_to_nir spreads a write-masked right-hand side, then a read of `t`.
`from_ir/call.rs` places the assignments before the caller's statement
(`Site::temp_lanes`) and lists `step` among the bodies it builds.

The test is `tests/mali_gm2_terrain_minmax.rs`. Byte-equal on the path, in
the product too: gm2_terrarith_4 (the listing in 5.2) and _5 (the negated
`step` read as a mask), and three new references drawn on Mesa 26.2.1's
drm-shim (`tools/mali/deqp_ref.sh --instrument shim`, `.nir.sha` by
`tools/mali/nir_refs.sh`):

| Reference | Form |
|---|---|
| gm2_terrarith_11 | 1637's corners of a computed fp16 `fract`: `step(f.yzx, f.xyz)`, `min` and `max` with the complement's `zxy`, read as a `vec3` |
| gm2_terrarith_12 | the same, with only the `.z` lanes of `min` and `max` read beside constants (`x.w + vec4(0.0, lo.z, hi.z, 1.0)`) |
| gm2_terrarith_13 | a float edge against a vector (`step(0.5, v)`) and a float `step` |

On the old walks all five keep their refusals, which are gaps. Every
committed reference whose source calls `step` gives the same verdict as
before or becomes byte-equal on the path; none compiles to other words.

**terrain fs 1637 is not `ok` yet.** The corpus test's build has no
`mali-shader-nir`, and on the path 1637 stops before its `step`. Walking it
with local variants (glmark2 text, never committed), each variant changed
only to get past one refusal, the path meets these in order:

1. `glsl_const`: "a constructor's argument whose own origin the table lost
   (a division)", `const vec2 C = vec2(1.0 / 6.0, 1.0 / 3.0)`. GLSL folds
   the constant constructor whole (ast_function.cpp); the origin table
   lost the division. Lowered by snir-const-div (5.11).
2. `glsl_const`: "a folded constant read through a swizzle" (`C.yyy`,
   `D.wyz`). Not met once 1 is lowered (5.11).
3. `glsl_to_nir`: `mod`'s body is not built (S10c). 1637 calls it in
   `permute` (highp parameter) and on `i`.
4. `nir_lower_const_arrays_to_uniforms`: "more than 256 variables", the
   guard of `pipeline/guards_vars.rs`. It comes from the inlined octaves'
   temporaries and is a limit of a table, not a shape.

Nothing past 4 was measured. The old walk's own list of what 1637 needs
there (study-1637-rest: the coord pair, the swizzled product sum, the
highp helper in the pair graph, the 255-node pair graph) belongs to the
old walks and is left as it is.

### 5.11 A constant constructor of divisions (snir-const-div, cause 1)

GLSL evaluates a constructor whose arguments are all constant expressions
to one `ir_constant` (ast_function.cpp:2442-2453): each argument's
`constant_expression_value` first, a division `ir_binop_div` of floats as
the C expression `a / b` on `float` (ir_expression_operation.py), rounded
once. `const vec2 C = vec2(1.0 / 6.0, 1.0 / 3.0)` is therefore the fp32
quotients, not the dividend times the divisor's reciprocal: for `5.0 /
3.0` and `9.0 / 5.0` the two differ in the last bit.

The front end lowers `a / b` as `a * rcp(b)` and records the division
(`Origin::Div`, with the divisor as the source had it when the reciprocal
was folded). `lower.rs` `convert` then marks each constructor argument
that is a constant expression (`mark_ctor_arg`), and that mark replaced
the division's origin by `CtorArg { lost: true }`, so `glsl_const` could
no longer divide and refused it. The argument is now `Origin::CtorDiv {
literal }`: a constructor's argument that keeps the division's divisor.
`glsl_const` evaluates it as the `Div` it is (`a / b` of the divisor,
through the `frcp` when the divisor was no literal) and folds it where it
folds any constructor's argument; the folded value's origin becomes
`Plain`, so no translation sees `CtorDiv`. `CtorArg { lost: true }` is
left for a matrix product's term and `++` / `--`, and its refusal text
says so.

The test is `tests/mali_gm2_terrain_constdiv.rs`. Byte-equal on the path,
in the product too, two references drawn on Mesa 26.2.1's drm-shim
(`tools/mali/deqp_ref.sh --instrument shim`, `.nir.sha` by
`tools/mali/nir_refs.sh`):

| Reference | Form |
|---|---|
| gm2_terrconst_1 | 1637's `const vec2 C = vec2(1.0 / 6.0, 1.0 / 3.0)`, mediump, read whole by a product with the varying |
| gm2_terrconst_2 | highp: `vec2(5.0 / K, 9.0 / 5.0)` with `const float K = 3.0` (a divisor that is a `const` variable beside a literal one); Mesa loads the fp32 quotients `0x3fd55555` and `0x3fe66666`, each one bit below the product with the reciprocal |

On the old walks both compile; neither is refused with a defect.

**1637 after this.** On the path 1637 now meets cause 3, `mod`'s body
(`glsl_to_nir`, S10c), which `tests/mali_gm2_terrain_minmax.rs` pins.
With both `mod` calls written out by hand (a local variant, never
committed), it meets cause 4, the 256-variable guard, next. Cause 2 did
not appear in either walk, nor with `C` written as two literals, so it
was not met by 1637 itself on this path; it may have come from the
variant the earlier walk used to get past cause 1.

### 5.13 A folded vector read through a swizzle (snir-const-swizzle, cause 2)

1637's own reads of this kind, `C.yyy` and `C.xxx` of `const vec2 C`
and `D.wyz` and `D.xzx` of `const vec4 D`, are reads of a `const`
variable. The front end loads the local and the reader swizzles the load,
as glsl_to_nir does with the variable, so these reads never reach the
refusal. Two references drawn from those lines, gm2_terrconstswz_1 (the
first corner) and gm2_terrconstswz_2 (`n_ * D.wyz - D.xzx` and the reads
of `ns`), were Mesa's words before this change. As 5.11 says, cause 2 is
not met by 1637 on the path.

The refusal itself (glsl_const.rs `swizzled_reads`, "a folded constant
read through a swizzle") was left for a value that GLSL evaluates and
that has more than one read, one of them not in order. No committed
reference has such a value, and neither does 1637 with `mod` written
out by hand. The one form found is a product with a uniform matrix whose vector is a folded
call: `u_m * exp2(c).zyx`, `exp2(c).zyx * u_m`, and also `u_m * exp2(c)`
with no swizzle in the source. The front end's terms read the folded
value lane by lane (`fmul(m[1], v.yyy)`, then `ffma(m[j], v.jjj, _)`;
`fdot3(v.zyx, m[j])` for `v * m`), so no single read is in order.

Mesa: GLSL folds the call to an `ir_constant` and keeps the source's
swizzle on it as an `ir_swizzle`. `do_mat_op_to_vec` stores any operand
that is not a dereference in a `mat_op_to_vec` temporary
(lower_mat_op_to_vec.cpp:329-357) and reads the temporary for each term:
`get_element` of lane `j` for column `j` of `m * v` (`do_mul_mat_vec`), or
the whole temporary for each `dot` of `v * m` (`do_mul_vec_mat`).
glsl_to_nir's `nir_swizzle` of the constant is a `mov`, which
nir_opt_constant_folding turns into a constant of the lanes read. So the
temporary holds the swizzled constant.

The path now does the same (glsl_const.rs `product_vectors`). Every read
of the folded vector must be a term of one product with a uniform matrix
that reads all of the vector's lanes. When it is, the value becomes the
swizzled constant. Each `m * v` term then reads lane `j` for its column
`j`, and each `v * m` dot reads the value in order. That is the form
from_ir/matrix.rs `mat_vec_chains` builds, with the vector stored in its
`mat_op_to_vec` temporary (`column_of` is shared with glsl_const for
this). A product that reads a different number of lanes than the folded
vector has (`u_m * exp2(vec2(..)).yxy`: GLSL's temporary is a `vec3`, the
value a `vec2`) and any other read with more than one reader still meet
the refusal, by name.

The test is `tests/mali_gm2_terrain_constswz.rs`. The references were
drawn on Mesa 26.2.1's drm-shim (`tools/mali/deqp_ref.sh --instrument
shim`, `.nir.sha` by `tools/mali/nir_refs.sh`) and are byte-equal on the
path and in the product:

| Reference | Form |
|---|---|
| gm2_terrconstswz_1 | 1637's first corner, mediump: `dot(v, C.yyy)`, `dot(i, C.xxx)`, `k * C.xxx` |
| gm2_terrconstswz_2 | 1637's `ns = n_ * D.wyz - D.xzx`, read as `ns.z`, `ns.x`, `ns.yyyy` |
| gm2_terrconstswz_3 | vertex: `u_m * exp2(vec3(..)).zyx + a_v`, `mat3` |
| gm2_terrconstswz_4 | vertex: `exp2(vec3(..)).zyx * u_m` (the dots) |
| gm2_terrconstswz_5 | vertex: `u_m * exp2(vec3(..))`, no swizzle in the source |
| gm2_terrconstswz_6 | vertex: `u_m * sqrt(vec4(..)).wzxy`, `mat4` |

**1637 after this.** Nothing changes: on the path it still meets cause 3
(`mod`'s body) next, then cause 4.

### 5.14 The back end's per-value tables (snir-1637-values, cause 5)

On the shader NIR path the BIR takes NIR's def indices as its SSA values
(`bi_def_index`, snir/select.rs `def_index`), and nothing squeezes them
before the RA's `squeeze_index`. terrain fs 1637 has 2400 indices in its
1040 instructions; the RA squeezes them to 1039. The back end kept every
per-value table at `bir::MAX_NODES` = 1536 entries, so the compile was
refused with "a program defining more than the back end's 1536 SSA
values" once the arena was large enough (study-1637-snir-rest, cause 5).

The tables were fixed arrays, on the stack or in the arena, all of the
same size:

| Pass | Table | Was |
|---|---|---|
| sched.rs `liveness_ssa` | each block's live-in and live-out bits | `MAX_BLOCKS` sets of 1536 bits, arena |
| sched.rs `schedule_block`, `schedule_capped` | the walking sets | copies of a 1536-bit set, stack |
| sched.rs `create_dag` | each value's last writer | `[Option<u16>; 1536]`, stack |
| ra.rs `LiveRa` | each block's live-in and live-out words per value | `MAX_BLOCKS * 1536` bytes twice, arena |
| ra.rs `liveness_ra`, `lower_vector`, `allocate_registers` | the walking set | `[u8; 1536]`, stack |
| ra.rs `lower_split_64bit`, `out_of_ssa`, `lower_vector`, `squeeze` | producers, uses, remaps, renumbering | `[_; 1536]`, stack |
| flow.rs `analyze_helper_requirements` | the helper dependencies | `[bool; 1536]`, stack |
| opt.rs `lower_swizzle` | the replicated values | 1536 bits, stack |
| snir/select.rs `Ctx` | the collect cache (`allocated_vec`) | 1536 entries, arena |
| bir.rs `Prog::cap`, `cap_words` | the kept loops' pass counters | 1536-bit sets |

The redesign sizes each table from the program. `Prog::value_count` is
`ssa_alloc`, or one past the highest value an instruction names if that is
higher, as it can be in a program built by hand. Each pass takes its table
from the scratch arena at that size when it starts. A value the pass makes
itself is past the table's end, and the pass reads it as having no entry,
which is what the fixed table held for it. The RA's live sets are taken
after the out-of-SSA pass, the last pass that makes values; the
renumbering after it only lowers them. A set the schedulers walk is a row
of the arena, not a copy on the stack. The collect cache is a growing
arena vector, with room for the NIR defs taken at the start and an entry
made when a temporary is cached. Mesa keeps it in a hash table. The two
pass-counter sets are lists of at most `6 * MAX_LOOPS` values, because
every walk bounds its own list at three per kept loop. A list that would
overflow marks itself, and the schedulers refuse the program as a defect.

`MAX_NODES` is now `u16::MAX`, the range of the index (`Idx::Ssa`'s `u16`,
`ssa_alloc`), and no table is sized by it. A program meets the
instruction table (1536 entries, at most four values each) or the front
end's IR values long before that, so `ValueTableFull` has no ES 1.00 case
any more (tests.rs `unreachable_from_es100`). The table sizes now follow
the program, so a small program takes less arena than before: one block
of 50 values took 2 x 128 x 1536 bytes for the RA's live sets and now
takes 2 x 50.

The test is `tests/mali_gm2_terrain_values.rs`. A program of two blocks
and 936 instructions has its values numbered `3k + 7`, as NIR numbers
1637's, which is up to 2815. It is scheduled and allocated on a thread of
128 KiB of stack, to the same instructions and registers as the same
program numbered from 0. With the glmark2 corpus, 1637 and its vertex
shader 8b69 compile and link on the path in a 256 MiB arena. The
product's own arena is cause 6 (snir-1637-scratch). The stack bound of a
whole compile is still `tests/mali_locals.rs`'s.
