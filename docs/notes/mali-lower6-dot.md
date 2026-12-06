<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: a mediump `dot` with a negated operand (plan #367 lower-train-6, step 1)

glmark2's lit fragment shaders take the dot of a vector and a negation:
`reflect(-l, n)`'s `dot(N, I)` (phong `8a64`, ideas `c565` and `1aca`),
`dot(r, e)` of `e = normalize(-p)`, and after them the diffuse `dot(n, l)`
of the same vectors. Until this step the mediump walk
(`src/shaderc/online/mali/nir_fs.rs`, the `Fdot` arm) kept each lane's two
operands in the source's order. Such a program compiled, to words that were
not Mesa's: the factors of the products were exchanged, and the scheduler,
fed another order, placed other instructions differently.

## What Mesa does

Mesa 26.2.1, drm-shim, G610, drawn without `--uniform-values`
(`tools/mali/testdata/gm2_l6dot_1` .. `_4`; the NIR is the one
`BIFROST_MESA_DEBUG=shaders` prints before selection).

1. `lower_fdot` makes each lane an `fmul` and the chain `fadd`s from the
   last lane: `fadd(fmul(x), fadd(fmul(y), fmul(z)))`.
2. A lane whose operand is a negation meets `fmul(fneg(a), b)` ->
   `fneg(fmul(a, b))` (nir_opt_algebraic.py:2387). The match is
   commutative and `a` is the negated operand wherever it stood, so the
   product is `fmul(a, b)` with the negated operand's value first.
3. `nir_opt_cse` reads a commutative operation's sources in either order
   and keeps the earlier instruction: the diffuse `dot(n, l)` after
   `dot(n, -l)` reads the products `l.i * n.i` made in step 2.
4. The late fusion (nir_opt_algebraic.py:3816-3820, last instruction
   first) makes `fadd(fneg(fmul(a, b)), c)` into `ffma(fneg(a), b, c)`: the
   negated operand stays first.

| case | shape | the dots in `fs.fragment` |
|---|---|---|
| `gm2_l6dot_1` | `dot(n, -l)` then `dot(n, l)`, `l = normalize(k - p.xyz / p.w)` | `FMA.v2f16 r1, r3^.h00, r1^.h00, 0x0.neg` (z: `-l.z` is a product itself, first), `FMA.v2f16 r3, r2.neg.h11, r0.h11, r1.h00`, `FMA.v2f16.clamp_0_inf r3, r2.neg.h00, r0.h00, r3^.h00`; the diffuse dot `FMA.v2f16 r1, r2.h11, r0.h11, r1^.neg.h00`, `FMA.v2f16.clamp_0_inf r0, r2^.h00, r0^.h00, r1^.h00` |
| `gm2_l6dot_2` | the same of `l = normalize(p.xyz)` | every lane's product negated, `l` first |
| `gm2_l6dot_3` | `pow(max(0.0, dot(n, -l)), 100.0)` beside the diffuse dot | as `_1`, the `pow` kernel between |
| `gm2_l6dot_4` | `dot(-l, n)`, the negation written first | the words of `_3` |

## The lowering

`Fs::dot_operands` orders one lane's operands:

- no product of the two values was made before: the operand that is an
  `fneg` node goes first; when the dot's second vector is a negation as a
  whole (the IR's `fneg`), every lane of it goes first, also a lane whose
  own negation cancelled (`-l.z` where `l.z` is `-(p.z / p.w)` scaled);
- a product of the two values was made before (an `fmul` or `ffma` of one
  fp16 lane over them, negations aside): its order is taken.

The last lane then goes through the `fmul` rule as before
(`fneg(fmul(a, b))`), the other lanes are `ffma(p, q, acc)`.

### The guard (`dot_forms`)

The walk's `ffma(fneg(a), b, acc)` for the lane above the last is Mesa's
only when the late fusion cannot fuse the last lane's product into the
chain's first `fadd`. Its first rule, `fadd(fmul(a, b), c)`, needs the
product `is_only_used_by_fadd` (nir_search_helpers.h). A later reader of
that product, already fused into an `ffma` because the fusion runs last
instruction first, makes that false: the diffuse dot does. Without a later
reader Mesa fuses the last lane's product instead and pairs the negated
ones (`gm2_cprod_2`: `FMA.v2f16 r6, r4.h10, r0.h10, 0x0.neg`, then
`FMA.v2f16 r6, r5.h00, r1.h00, r6^.neg.h00`).

So a dot with a negated lane over a last lane's product that is not
negated is recorded (`Fs::neg_dots`), and `select` / `select_highp` refuse
the shader (`MaliError::FsOperandForm`, the refusal such a shader had)
unless a node made after the chain reads that product.

## Not lowered

- The negated dot alone (`gm2_cprod_2`, phong without its diffuse term):
  refused, as before.
- The plain dot written first, both used once: Mesa's front end grafts
  both into the colour's expression and the negated one comes first there
  (the reference of `float d = ..dot(n, l); float s = ..dot(n, -l);` is
  `gm2_l6dot_1`'s program). The walk sees the statements' order, takes the
  plain dot's products as written and the negated dot reads them: compiled
  as before this step, not Mesa's words
  (`tests/mali_lower6_dot.rs` `the_plain_dot_written_first_keeps_its_own_order`).
- The plain dot really first in Mesa's order (used twice, so not grafted):
  Mesa keeps the source's order and vectorises the negated products
  (`fmul %9.yx, %24.yx`), another form. Drawn, not committed, not lowered.

## Result

- `gm2_l6dot_1` .. `_4` are byte-equal in every region
  (`tests/mali_lower6_dot.rs`); before the step all four compiled and
  differed.
- `gm2_cprod_3` (refract's reduction): words 18..20 are Mesa's now, the
  first differing word moves from 18 to 22 (`tests/mali_fea0.rs`).
- `tools/mali/route.sh measure tools/mali/testdata` before and after: no
  other row moves (`route.sh compare`: rule 1 0, rule 2 0).
- glmark2: no verdict moves with this step alone; phong `8a64` needs steps
  2 and 3 of the train as well.
