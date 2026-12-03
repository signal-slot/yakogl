<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: `reflect`'s doubled dot under a negation (plan #367 lower-train-6, step 2)

glmark2's lit fragment shaders reflect the negated light direction:
`reflect(-light_direction, normalized_normal)` in phong `8a64`, ideas
`c565` and `1aca`, where the light direction is `normalize(k - p.xyz /
p.w)`. `reflect(I, N)` is `I - 2.0 * dot(N, I) * N`; the front end lowers
it to `ffma(-2.0 * d, N, I)` per lane.

Until this step the mediump selection made `-2.0 * d` Mesa's way only for
`vec_tree`'s forms: a dot of varyings' lanes and uniforms' components
(`fsvec_reflect_mediump`). A negation or a constant under the dot (both in
`-l` above) left the product by the constant: `FMA.v2f16 r7, r7^.h00,
0x40000000.neg.h11, 0x0.neg`. The program compiled, to words that were not
Mesa's.

## What Mesa does

`fmul(a, 2.0)` is `fadd(a, a)` (nir_opt_algebraic.py:274), whatever `a`
is, and the negation of `I - (2.0 * d) * N` ends as a source modifier of
the products that read the sum. References (Mesa 26.2.1, drm-shim, G610,
drawn without `--uniform-values`):

| case | shape | the doubling in `fs.fragment` |
|---|---|---|
| `gm2_l6refl_1` | `r = reflect(-l, n)`, `l = normalize(k - p.xyz / p.w)`, read by `dot(r, n)`, beside the diffuse `dot(n, l)` | `FADD.v2f16 r5, r5^.h00, r5^.h00`, then `FMA.v2f16 r2, r5.neg.h00, r3.h00, r2^.h00` (z) and `FMA.v2f16 r3, r5^.neg.h00, r1, r0.neg` (x, y) |
| `gm2_l6refl_2` | the reflection's z alone under `pow(.., 100.0)` | the `FADD.v2f16` and the z product only |
| `gm2_l6refl_3` | `l = normalize(p.xyz)`: no constant under the dot | as `_1` |
| `gm2_l6refl_4` | the reflection's z alone | as `_2`, no `pow` kernel |

## The lowering

`src/shaderc/online/mali/nir_fs.rs`, `lane_tree`'s arm for `fmul(d,
-2.0)`: it made `fneg(fadd(d, d))` when `vec_tree(v)`; it does so too when
`reflect_scale(v)`: the product is read only as the first source of
`ffma`s, the form the front end's `reflect` has. `d`'s tree goes through
`lane_tree` as any operand does, so a dot the selection cannot build is
refused there as before.

The dot under it is step 1's (`mali-lower6-dot.md`): the four references
need both steps.

## Result

- `gm2_l6refl_1` .. `_4` are byte-equal in every region
  (`tests/mali_lower6_reflect.rs`); after step 1 alone all four compiled
  and differed. `fsvec_reflect_mediump` is unchanged.
- `tools/mali/route.sh measure tools/mali/testdata` before and after: the
  four new cases are EQUAL, no other row moves.
- glmark2: no verdict moves with this step alone (phong `8a64` is refused
  at the order of its late negations, step 3).
