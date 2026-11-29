<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): a colour an `if` selects (FRAGCOLOR_LANE) and arithmetic on it under a later `if`

**Status: gm2_fcsel_1..5 byte-equal; cel fs fea0 still refused, at
CMP_PAIR** (plan #367 lower-train-3 step 8, from proto-fragcolor-lane;
issues #32/#33). glmark2's cel shader (fs fea0, scene 8) sets a local colour
to constants under `if`s on its lighting and then blends it under a third
`if`. The compiler refused the colour at FRAGCOLOR_LANE ("a gl_FragColor
lane other than the varying's own lane or a constant") and the blend at
FS_OPERAND. The references are Mesa 26.2.1 on drm-shim,
`tools/mali/testdata/gm2_fcsel_1..5` (original reductions, drawn with
`--uniform-values`); the host test is `tests/mali_fragcolor_lane.rs`.

## 1. What Mesa draws

Every case compares a computed fp16 lane (`dot(Normal, Normal) >= 0.1`,
`Normal.z * Normal.z > 0.5`), so the mask is an `FCMP_OR.v2f16 .. .m1` of
one lane, read through its low half.

| Case | Shape | Mesa |
|---|---|---|
| gm2_fcsel_1 | gl_FragColor written in both arms, the colours apart in one lane | the output's per-lane stores fold the lanes the arms agree on; the one select left is a lane alone beside a constant: `MUX.v2i16 r0, u2.w0, u2.w1, r0^.h00` of the splat words 0x34CD34CD and 0x38CD38CD, then `MKVEC.v2i16 r0, 0x0.h0, r0^.h0` |
| gm2_fcsel_2 | a local colour of constants set again under an `if`, written with its alpha replaced (fea0's form) | `nir_opt_peephole_select` makes one vector `bcsel` of the local's phi, a lane the arms agree on included; `nir_lower_alu_width` splits it into lane pairs only after the last `bcsel(a, b, b)` fold: `MUX.v2i16 r1, u2.w0, u2.w1, r0.h00` of the xy words 0x34CD0000 and 0x38CD0000, and `MUX.v2i16 r0, 0x0, 0x0, r0^.h00` of z |
| gm2_fcsel_4 | a chain of two such `if`s (fea0's diffuse and outline steps) | each `if` is one vector select, its sides the constants and the earlier select: `MUX.v2i16 r2, r2^, 0x0, r1.h00` |
| gm2_fcsel_3 | the colour of _2 blended with a constant colour under a second `if` (fea0's specular step) | the blend's xy pair is `FMA.v2f16 r3, u3.w1, r2, r3^` on the local's select, then `MUX.v2i16 r2, r2^, r3^, r0.h00`. The z lane, beside the alpha, has its arithmetic folded into each side of the local's select (`fadd(bcsel(a, #b, #c), #d)` is `bcsel(a, fadd(b, d), fadd(c, d))`), that select is paired with the local's own (`MUX.v2i16 r0, u3.w0, u3.w0, r0^.h00` of 0x399A0000), and the second select reads the pair's two halves (`MUX.v2i16 r0, r0^.h00, r0^.h11, r1^.h00`) |
| gm2_fcsel_5 | the chain of _4 blended under a third `if` (fea0's colour whole) | over a chain the z lane's blend is an operation of its own, `FMA.v2f16 r2, u3.w0, r3.h00, u3.w1`, then `MUX.v2i16 r2, r3^.h00, r2^.h00, r0.h00`. The lanes of a vector select are not CSE'd with each other |

A scalar local is different: `nir_opt_vectorize` leaves its `bcsel`s one
lane each (`tools/shaders/es100/cond_sequence.frag`: `MUX.v2i16 r1, 0x0,
0x3C000000.h11, r0.h00`, `MUX.v2i16 r0, 0x3C000000.h11, 0x0, r0^.h00`, then
`MKVEC.v2i16`), which the compiler already made.

## 2. The lowering (`nir_fs.rs`)

- **The walk (`walk_if16`).** A local vector whose two sides are float
  constants (or lanes an earlier such `if` selected), apart in at least one
  lane, under an fp16 compare, becomes one select per lane, also for a lane
  the sides agree on. Those lanes are recorded in `Fs::vsel` (`is_vsel`)
  and are not CSE'd with each other. Guards: only a compare of sums and
  products of varying lanes and constants (`plain_cmp`); not a boolean's
  lanes, not a constant that is no normal fp16 value (an int's), and not a
  scalar local.
- **`vectorise`, five arms:**
  1. a constant, then a select of two constants, as a word of the colour
     (`const_select`): the select a lane alone, its constants the splat
     words, `Leaf::Lane { first: true }` (gm2_fcsel_1);
  2. two lanes of a local's select of constants (`vsel_select`): one select
     of two lanes on the compare's mask, its sides the constants' words
     (gm2_fcsel_2, _4);
  3. a second `if` that sets the local again from arithmetic on it: one
     select of two lanes, the then side the arithmetic's pair, the else
     side the local's select (gm2_fcsel_3's xy);
  4. the lane beside a constant whose arithmetic folds into each side of
     the local's select (`sides_folded`, each operation rounded to fp16 as
     `nir_opt_constant_folding` folds a 16-bit one): the pair of the two
     folded selects, then the second select of its halves (gm2_fcsel_3's z);
  5. the "computed lane then a constant" arm also takes a `vsel_select`
     lane and a `vsel_operand` lane, the one-lane blend over a chain
     (gm2_fcsel_5's z).
- **`mask_node`** makes the mask of a computed fp16 compare as a node of
  one lane, placed where its select stands (`nir_move_comparisons`).

## 3. Results

gm2_fcsel_1..5 are byte-equal in every region (words, FAU words, work
registers, preload). The five references were redrawn on a Mesa 26.2.1
drm-shim for this step and carry the words proto-fragcolor-lane reported.
Over every reference of `tools/mali/testdata`
(`tests/mali_corpus_diff.rs`, before and after) the five are the only rows
that change; `tools/mali/corpus-verdicts.txt` and
`tests/fixtures/mali_glmark2_verdicts.txt` do not move. The forms were
checked together with the varying-lane branch of step 7
(mali-varying-branch.md): a bare varying lane counts as plain in
`plain_cmp`, and vbranch_1..9 keep their verdicts.

No glmark2 scene changes: fea0 is the only glmark2 shader with an
`if`-selected vec4 colour, and its compares read lit arithmetic, which
`plain_cmp` keeps out.

## 4. Left

- **CMP_PAIR (no owner).** Mesa pairs the operands of two `if`s' compares
  (`nir_opt_vectorize` across the `if`s: gm2_nonfin_5's `max(dot(N, L),
  0.0)` as one `FADD.v2f16.clamp_0_inf` of two lanes), and two compares on
  one operand become one `FCMP_OR.v2f16`. The lone lanes of `mask_node` do
  not draw that, so such a select keeps its refusal: admitted for every
  compare, fea0 compiled (80 words) but gm2_nonfin_5 came out with one
  fusion and two `MOV`s that are not Mesa's. This is what stops fea0
  (scene 8) and ideas fs c565; gm2_nonfin_5 is its reference and
  `tests/mali_fragcolor_lane.rs` pins its refusal.
- A computed lane both arms keep, which Mesa keeps in the vector select;
  no reference draws it yet.
- Scalar locals selected on a computed compare (`cond_sequence.frag`)
  would compile Mesa's way if `cmp_node` took computed compares through
  `mask_node`; no reference case is committed for it.
