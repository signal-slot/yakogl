<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the matrix shapes of the `gl_FragColor` lane refusal (fclane3): what Mesa draws and how the lowering is shaped

The matrix shapes of the FRAGCOLOR_LANE refusal (`MaliError::ColourForm`, "a
gl_FragColor lane other than the varying's own lane or a constant") and the
two lowerings in `src/shaderc/online/mali/nir_fs.rs` that make them
byte-equal to Mesa 26.2.1: a `vec3` product by a `mat3` uniform's column,
and the colour word made of the first lanes of a `mat2` varying's two
columns. Plan #435 item `fclane-lower` (issue #11251, ROADMAP stage 5). It
continues [`mali-fclane-lowering.md`](mali-fclane-lowering.md) and
[`mali-fclres-lowering.md`](mali-fclres-lowering.md).

**HOST-ONLY.** The references are the G610 drm-shim's
(`tools/mali/testdata/deqp_fclane3_mat_*`, drawn by item `fclane-refs-mat`
with `tools/mali/deqp_ref.sh`); the test is `tests/mali_deqp_b/mali_deqp_fclane3.rs`. No
board ran for this note and it states no board result.

## 1. The shapes

The references are dEQP-GLES2 `shaders.matrix` `*_fragment` cases. Their
colour is the generator's reduction of the result to three lanes and a
constant alpha:

| Result type | Colour |
|---|---|
| `mat2` | `vec4(res[0][0], res[1][0], res[0][1] + res[1][1], 1.0)` |
| `mat3` | `vec4(res[0] + res[1] + res[2], 1.0)` |
| `vec3` | `vec4(res, 1.0)` |
| `vec4` | `vec4(res.x, res.y, res.z + res.w, 1.0)` |

| Reference | Expression | State |
|---|---|---|
| `mul_uniform_lowp_mat3_vec3` | `u_in0 * v_coords` | lowered here (section 2) |
| `unary_addition_dynamic_lowp_mat2` | `+v_mat2` | lowered here (section 3) |
| `mul_uniform_mediump_mat2_mat2` | `u_in0 * u_in1` | byte-equal before this item |
| `mul_uniform_mediump_mat4_vec4` | `u_in0 * v_coords` | byte-equal before this item |
| `mul_uniform_lowp_vec3_mat3` | `v_coords * u_in1` | byte-equal before this item |
| `negation_dynamic_mediump_mat3` | `-v_mat3` | byte-equal before this item |
| `mul_uniform_lowp_mat3_mat3` | `u_in0 * u_in1` | refused (section 4) |

The four that were byte-equal already are reached by earlier lowerings (a
matrix's halves in two words, `matrix_halves`; a vector times a matrix as
one dot product per lane; a column's negation as its own operation,
`column_lanes`). They are in the test so they stay so.

## 2. A `vec3` product by a `mat3` uniform's column

### What Mesa draws

`u_in0 * v_coords` is `col0 * v.x + col1 * v.y + col2 * v.z`. The front end
makes each term one operation of three lanes: an `fmul` for the first term
and an `ffma` for each later one. `nir_lower_alu_width` splits every
three-lane operation into its (x, y) pair and its z lane *where the
operation stands*, so each term's two instructions follow each other:

```text
FMA.v2f16 r2, u3.w0, r0.h11, 0x0.neg        col1.xy * v.y
FMA.v2f16 r3, u3.w1.h00, r0.h11, 0x0.neg    col1.z  * v.y
FMA.v2f16 r2, u2.w0, r0.h00, r2^            col0.xy * v.x + ..
FMA.v2f16 r0, u2.w1.h00, r0^.h00, r3^.h00   col0.z  * v.x + ..
FMA.v2f16 r2, u4.w0, r1.h00, r2^            col2.xy * v.z + ..
FMA.v2f16 r0, u4.w1.h00, r1^.h00, r0^.h00   col2.z  * v.z + ..
```

A `mat3` column takes two words of the fp16 uniform block: (x, y) in the
first and z in the low half of the second. The pair's operation reads the
first word whole; z's reads the second word's low half as one lane
(`.h00`). The colour's first word is the pair's result; the second is
`MKVEC.v2i16` of z's result and the alpha.

A `mat4` column's `vec4` product has two whole pairs and needs none of
this, which is why `mul_uniform_mediump_mat4_vec4` already matched.

### Why it was refused

The IR holds a three-lane operation as four lanes whose last is undefined.
`Fs::pair_lane` reports the lanes of a vector operation that Mesa keeps in
pairs; it dropped an undefined last lane only for a product on a matrix
*varying's* column (`deqp_fcr4_mat3_vec3_mul_mp`). For a uniform's column
the width stayed four, so z was taken as the first half of a pair
`(z, undefined)`, and `vectorise` has no form for that pair: `ColourForm`.

### The lowering

- **`Fs::uniform_column(v)`** says that lane `v` is a lane of such a
  product: an `fmul` or `ffma` of four IR lanes, the last undefined, one
  factor a uniform's component, in a shader with no matrix varying (those
  keep the rule their references pin).
- **`Fs::pair_lane`** drops the undefined lane for it, so the operation's
  width is three: x and y are the pair, and `lane_tree` builds z as an
  operation of one lane, its uniform operand the half of the block's word
  (the existing uniform leaf).
- **`column_origin`** gives the lanes of such an operation the order of
  their IR instruction among the nodes of one key, as it does for a matrix
  varying's column. That is `nir_lower_alu_width`'s order: each term's pair,
  then its lane. Without it the pair graph places nodes by lane pair, and
  all three pair operations would stand before the z operations.

The guard is the reference's shape and no wider: a product by a uniform's
component. A sum of three-lane vectors of a uniform and a varying (a light
vector, `u.xyz - v.xyz`) is not a product and keeps its refusal; no
reference draws its order.

## 3. The first lanes of a `mat2` varying's two columns

### What Mesa draws

`+v_mat2` is no operation, so the colour reads the varying's lanes
themselves: `vec4(m[0][0], m[1][0], m[0][1] + m[1][1], 1.0)`. A mediump or
lowp `mat2` varying is one compacted load of four lanes, column 0 in lanes
0 and 1 and column 1 in lanes 2 and 3.

```text
LD_VAR_BUF_IMM .. .v4 @r0:r1:r2:r3
V2F32_TO_V2F16 r0, r1^, r0^        (m[0][1], m[0][0])
V2F32_TO_V2F16 r1, r3^, r2^        (m[1][1], m[1][0])
FADD.v2f16 r2, r0.h00, r1.h00      m[0][1] + m[1][1]
MKVEC.v2i16 r0, r0^.h1, r1^.h1     (m[0][0], m[1][0])
MKVEC.v2i16 r1, r2^.h0, u2.w0.h0   (the sum, 1.0)
```

Each column is one conversion, **its second lane low**. The reason is the
order of the `f2fmp`s: the sum reads `m[0][1]` and `m[1][1]` first, the
colour's own lanes come after, and `nir_opt_vectorize` pairs two `f2fmp`s
of an aligned pair of one load at the first one's place with the first
one's lane low. The sum then reads the two low halves, and the colour's
first word is the `vec2` of the two high halves.

`-v_mat2` (`deqp_fcr4_mat2_neg_mp`) is another program: there each
column's negation is an operation of two lanes on a conversion that stands
even lane low, and the word packs the two results (`column_lanes`).

### Why it was refused

`vectorise` got the colour's first word as two lanes of one load that are
neither an aligned pair, a swapped pair, one lane twice, nor a load the
link keeps whole: the `else` of the load-lane forms, `ColourForm`.

### The lowering

- **`column_firsts(f)`** recognises the colour: the first two lanes are
  lanes of two columns of one matrix varying (not highp), both even lanes
  of two aligned pairs of one compacted load, and the third lane is the
  `fadd` of the same columns' next lanes. It returns the load and the two
  lanes.
- **`vectorise`** makes that word `Leaf::Lanes` of the two lanes: a `vec2`
  of two lanes of a load that are no aligned pair.
- **`conversion_order`** already has the rule Mesa follows here: an
  aligned pair whose odd lane a tree reads first and whose even lane is a
  lone colour lane is one conversion with the odd lane low
  (`deqp_varyload2_rnd46`). It applied only when no `Leaf::Half` or
  `Leaf::Lanes` of the load exists, because such a leaf normally reads a
  conversion that stands even lane low. The word of `column_firsts` is
  exempt: each of its lanes *is* the lone even lane of such a pair. With
  the conversions swapped (`Conversions::swap`), the existing emission of
  `Leaf::Lanes` reads each lane where its conversion put it, the high
  half, and the sum's lanes read the low halves.

Nothing new is emitted: the lowering only lets two existing rules meet.
The guard names the whole colour (the two first lanes and the sum of the
two second lanes) because the swapped conversions follow from the sum
being read first. The same word beside another third lane would be
converted otherwise, and no reference draws it.

## 4. Left: `mat3 * mat3` summed into the colour

`deqp_fclane3_mat_mul_uniform_lowp_mat3_mat3` (`res = u_in0 * u_in1`,
colour `vec4(res[0] + res[1] + res[2], 1.0)`) stays refused and is not in
the test. With section 2's rule the compiler reaches further than before
and stops at the operand-form admission of `select` (the refusal text is
now the fragment operand form's, not the colour lane's).

What Mesa draws is not three column products and two sums. The
`reassoc_fma_optimizations` rules of `nir_opt_algebraic` (the `~fadd` of a
chain of `ffma`s) turn `res[0] + res[1] + res[2]` into one chain per lane
group: the last product of one column takes the whole next column as its
addend. The (x, y) chain and the z chain are then scheduled into one
another, and the operands that do not fit an instruction's FAU reads are
moved to registers first (`MOV.i32 r0, u3.w1`, read as `r0.h11` and
`r0.h00` by several products). The order of the block's words follows the
order in which the fused chain first reads them, the two matrices'
columns interleaved.

A lowering needs, in this order: the reassociation across three columns
for a vector operation's lanes (`fma_chain` does it for scalar chains
only, and declines a lane of a vector operation because
`is_used_once` fails in Mesa there); the schedule of the two chains; the
`MOV`s of the block's words that several products read. It is the shape of
`deqp_fcr4_mat3_mat3_mul_lp`, `_mp` and `deqp_fcr4_mat3_mulassign_mp`
(a `mat3` varying times a uniform), refused in `tests/mali_deqp_b/mali_deqp_fcr4.rs`;
one lowering should take all four references.

## 5. How the change was checked

Every reference of `tools/mali/testdata` that has a vertex and a fragment
shader was compiled and compared with its reference through
`tests/mali_corpus_diff.rs` (`YAKOGL_MALI_CORPUS_DIR`,
`YAKOGL_MALI_CORPUS_LIST`) before and after the change. The two lowered
references are the only rows whose verdict moves; one row's refusal text
moves (the `mat3 * mat3` reference of section 4). Repeat this compare for
any change to `pair_lane`, `column_origin` or `conversion_order`: they are
shared by every fragment shader, and the references are what pins them.
