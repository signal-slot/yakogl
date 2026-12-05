<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: a late negation made at its reader, phong's lighting (plan #367 lower-train-6, step 3)

glmark2's shading scene with `shading=phong` (scene 7) has fragment shader
`8a64`: per-fragment Phong lighting at `precision mediump float`.

```glsl
vec3 e = normalize(-p.xyz);
vec3 l = normalize(k - p.xyz / p.w);
vec3 n = normalize(vn);
vec3 r = reflect(-l, n);
float s = pow(max(0.0, dot(r, e)), 100.0);
float d = max(0.0, dot(n, l));
gl_FragColor = K1 * s + K2 + K3 * d;
```

It was refused with FS_OPERAND ("an operand ... in a place no reference
draws") by the ready-place guard of `select`'s event loop
(`src/shaderc/online/mali/nir_fs.rs`; `mali-vec-div.md` put the guard
there): an operation whose source operation has no value yet.

## The cause

`normalize(-p)` is `fmul(fneg(p), rsq)`, which Mesa's rule makes
`fneg(fmul(p, rsq))` (nir_opt_algebraic.py:2387). The replacement is a
vector `fmul`, then a vector `fneg`, each split afterwards, so every pair's
product stands before every pair's negation: `late_neg` places the
negation two pair slots after its product's place (`gm2_cprod_1`).

In phong `e` is used once, so the front end grafts `normalize(-p)` into
`dot(r, e)`: the products, their negations and the dot's `ffma`s all
stand at one statement, and the place "two slots later" is after the
`ffma` that reads the negation. The guard saw a source without a value.

What mali-vec-div.md names as the cause (Mesa loading the second varying
before the `FRCP`) is the scheduler's doing, not the selection's: Mesa's
NIR has the divide first, as ours, and `bi_pressure_schedule` moves the
loads once the instruction stream is Mesa's.

## What Mesa does

The NIR before selection (`BIFROST_MESA_DEBUG=shaders`, `gm2_l6late_1`):

```
16x2  %41 = fmul %3, %40.xx
16    %42 = fmul %4.x, %40
16    %43 = fmul %42, %36
16    %44 = fneg %43
16x2  %45 = fneg %41.yx
16    %46 = ffma %45.x, %34.y, %44
16    %47 = ffma %45.y, %34.x, %46
```

The negation stands right before the `ffma` that reads it and is a source
modifier there: `FMA.v2f16 r1, r2.neg.h11, r3.h11, r1^.neg.h00`, then
`FMA.v2f16.clamp_0_inf r1, r2^.neg.h00, r3^.h00, r1^.h00`. No instruction
is the negation's own.

## The lowering

`select`'s event loop, the arm of an operation: a source that is an `fneg`
with no value yet, whose own source has one, is made there (it becomes the
reader's modifier), and its own event later finds the value and is
skipped. Any other operation without a value keeps the refusal.

Not for a shader in which a dot's negated lane took the order of a product
the walk made before it (`Fs::dot_read`, step 1's `dot_operands`): the
diffuse dot written before `reflect(-l, n)`. Mesa grafts both into the
colour's expression, the specular term first, so its program is
`gm2_l6late_1`'s; the walk has the diffuse dot's products in the source's
order. That shape keeps FS_OPERAND rather than compile to other words.

## References

Mesa 26.2.1, drm-shim, G610, drawn without `--uniform-values`:

| case | shape |
|---|---|
| `gm2_l6late_1` | the text above, the constants written out: phong `8a64` without its `compute_color` function |
| `gm2_l6late_2` | the diffuse dot written `dot(l, n)`: the same fragment words |
| `gm2_l6late_3` | the specular term without `pow` |

All three need steps 1 and 2 as well ([`mali-lower6-dot.md`](mali-lower6-dot.md),
[`mali-lower6-reflect.md`](mali-lower6-reflect.md)).

## Result

- `gm2_l6late_1` .. `_3` are byte-equal in every region
  (`tests/mali_lower6_late.rs`); before the step all three were refused.
- `gm2_cprod_2` (phong without the diffuse term) stays refused: step 1's
  guard (`tests/mali_constprod_left.rs`).
- `tools/mali/route.sh measure tools/mali/testdata` before and after: the
  three new cases are EQUAL, no other row moves.
- glmark2 on the host (`tests/mali_glmark2_corpus.rs`): 69 shaders, 61
  compiled, 40 pairs linked, **28 of 33 scenes compile-clean**; scene 7
  moves to clean, `e5f2+8a64` links.
- glmark2's own program `e5f2+8a64`, drawn with the drm-shim and not
  committed (the shader texts are GPL-3.0): the position, varying and
  fragment programs (62 fragment words) and their facts are equal to
  Mesa's.
