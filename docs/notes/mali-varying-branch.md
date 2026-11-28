<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): a fragment branch on a varying lane

**Status: vbranch_1..6 byte-equal; vbranch_7..9 stay refused** (plan #367
lower-train-3 step 7, from proto-varying-branch; issues #32/#33). A mediump
fragment shader that branches on one lane of a varying, `if (v_uv.x > 0.5)
c = c * 0.5;`, was refused at FS_OPERAND ("a fragment shader operand of a
form or in a place no reference draws"). The references are Mesa 26.2.1 on
drm-shim, `tools/mali/testdata/vbranch_1..9` (drawn with
`tools/mali/deqp_ref.sh --instrument shim`, `--uniform-values`); the host
test is `tests/mali_varying_branch.rs`. The shape came from a GL-level
draw test's own shader (mali-scene-draw-test), not from glmark2.

## 1. The refusal

The front end flattens the `if` into selects (`walk_if16`), and
`vectorise`'s one-compare `Bcsel` arm made the compare with `cmp_node`.
`cmp_node` took only a uniform's half or a constant as a compare operand,
and the arm allowed only uniforms as the two sides (cflow_68_armselect).
A varying's lane as the compare's operand, or a varying's pair as a side,
had no production.

## 2. What Mesa draws

vbranch_1, `vec2 c = v_uv; if (v_uv.x > 0.5) c = c * 0.5;`:

```
LD_VAR_BUF_IMM.f32 ... .v2 @r0:r1
V2F32_TO_V2F16.discard r0, r0^, r1^              the pair converted whole
FMA.v2f16 r1, r0, 0x38000000.h11, 0x0.neg        the side's product
FCMP_OR.v2f16.lt.m1 r2, 0x38000000.h11, r0.h00, 0x0   0.5 < v.x
MUX.v2i16 r0, r0^, r1^, r2^.h00                  the select of the pair
```

- The compare reads the lane through its half of the converted pair
  (`r0.h00`; `r0.h11` for `.y`, vbranch_3).
- Mesa's late `nir_opt_move` with `nir_move_comparisons`
  (bifrost_nir.c:375-381) places the compare after the sides' arithmetic,
  just before its first `MUX`.
- For a vec4 (vbranch_5) the two pairs are selected on the one compare;
  Mesa's pressure scheduler then reorders, as `sched.rs` already does.

## 3. The lowering (`nir_fs.rs`)

1. `cmp_node` takes a varying's lane as a compare operand: `Leaf::Half` of
   the pair the colour converts whole (`pair_read`). A lane that is
   converted alone is not taken (vbranch_9).
2. `cmp_node` has a new `at` argument, the place of the compare. The
   one-compare `Bcsel` arm of `vectorise` passes its own place for a
   varying's compare, so the compare stands after the sides' nodes; the
   uniform callers pass `None` and keep their place.
3. `varying_cmp` names the compares this holds for: exactly one operand is
   a varying's lane. Under such a compare the arm takes any pair of sides,
   where a uniform's compare still selects only between uniforms.

## 4. Cases and verdicts

| Case | Shape | Ours against Mesa |
|---|---|---|
| vbranch_1 | `if (v_uv.x > 0.5) c = c * 0.5` | byte-equal |
| vbranch_2 | if/else, each side its own product | byte-equal |
| vbranch_3 | the compare on `.y` | byte-equal |
| vbranch_4 | `v_uv.x > u_c.x`, a uniform bound | byte-equal |
| vbranch_5 | a vec4: two pairs on one compare | byte-equal |
| vbranch_6 | the side swaps the lanes, `<` | byte-equal |
| vbranch_7 | the colour `vec4(v_uv, 0.5, 1.0)`: the compare also selects a pair of constants | refused: Mesa uses one `MUX.v2i16` of two pushed constant pairs |
| vbranch_8 | `v.x > v.y` | refused: Mesa folds the narrowed compare back to `FCMP_OR.f32` |
| vbranch_9 | the compared lane is converted alone | refused: Mesa converts it with `FADD.f32 r1.h0`; letting it through only moves it to the VARYING_LOAD rule |

Over every reference of `tools/mali/testdata` (`tests/mali_corpus_diff.rs`,
before and after the step) only vbranch_1..6 are new EQUAL rows; no other
row changes. One pinned row of the lib tests moved: the `gap_cases` row
that pinned vbranch_5's shape as refused now pins a uniform's compare
selecting varying pairs, which is still refused.

## 5. glmark2

The form reaches no glmark2 shader, so
`tests/fixtures/mali_glmark2_verdicts.txt` does not move. The only glmark2
compare on a varying lane is shadow fs cf4b's `ShadowCoord.w > 0.0`; it is
the first term of an `&&` and selects a scalar between two constants,
which is another path. The other fragment `if`s compare computed values
(conditionals a5b5, cel fea0, terrain 4d26) or a texture result (ideas
df64, a discard).

## 6. Left

- vbranch_7: a select of two constant pairs on a varying's compare, the
  next refusal of the plain `vec4(v_uv, k, k)` colour.
- vbranch_8: a compare of two varying lanes, at fp32 in Mesa.
- vbranch_9: a compared lane that no pair converts.
