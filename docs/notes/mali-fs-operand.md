<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: a uniform first in `mix` (plan #367 lower-nonfinite-const, step fsoperand)

jellyfish fs `8ee5` (glmark2's gradient, `mix(color1, color2, uv.x *
uv.y)` of two vec3 uniforms in a mediump shader) was refused at
FS_OPERAND: "a fragment shader operand of a form or in a place no reference
draws". The vectoriser records each operand form in each place it makes
(`nir_fs.rs` `prod`). Anything outside `ADMITTED` is refused until a
reference draws it, and `the_fragment_productions_are_the_references`
(src/shaderc/online/mali/tests.rs) keeps `ADMITTED` equal to what the
listed references make.

## What Mesa does (gm2_fsop_4)

The front end's `mix(a, b, t)` is `ffma(t, b + fneg(a), a)`. Mesa's program
for `vec4(mix(color1, color2, uv.x), 1.0)`:

```
FADD.f32.discard r0.h0, r0^, 0x0.neg              uv.x to fp16
FADD.v2f16 r1, u2.w1, u2.w0.neg                   color2.xy - color1.xy
FADD.v2f16 r2, u3.w1.h00, u3.w0.neg.h00           color2.z - color1.z
FMA.v2f16 r1, r0.h00, r1^, u2.w0
FMA.v2f16 r0, r0^.h00, r2^.h00, u3.w0.h00
```

The difference has a uniform first in a sum (`Uniform` at `AddA`) and a
uniform under the negation, as its source modifier (`Uniform` at `NegSrc`).

## The lowering

Both productions are admitted, and gm2_fsop_4 joins the production test's
list. Nothing else changes. Admitting `Op` second in a sum as well (for
gm2_fsop_5's `color1 + vec3(uv.x * uv.y)`) was tried and left out. It lets
deqp_arith_matrix_storeout_fs_mediump, deqp_posvary_flat_sep_kau_bs26 and
gm2_nonfin_3 compile with differences from their references. Mesa fuses
the product into each lane pair's sum, which the walk's fusion does not.

## Results

`tests/mali_fs_operand.rs`:

- gm2_fsop_4 is byte-equal, and so are fsmix_uniforms; _2, _3 and _6.._9
  match as before.
- gm2_fsop_1, the mediump gradient itself, compiles in another order: Mesa
  has both differences before both multiply-adds, while the pair graph
  orders one key's nodes by lane pair (every node of the gradient has the
  key of the colour's store). It is an ignored match test.
- gm2_fsop_5 stays refused.

glmark2: `8ee5` compiles. Jellyfish stays refused at vs `08a2`
(ARITH_CONST, constprod-rest), so the clean scenes stay at 22 of 33.
`tools/mali/corpus-verdicts.txt` does not move.

Left: the order rule (nodes of one key ordered by their IR operation
before the lane pair), which makes gm2_fsop_1 and so 8ee5 byte-equal; the
fusion of a product two lane pairs read (gm2_fsop_5).

## An operand an `if` selected (plan #367 lower-train-3 step 8, proto-fragcolor-lane)

Cel fs `fea0` blends its colour under the specular `if`: `0.7 * k + 0.3 *
fragColor`, where an earlier `if` selected `fragColor` from constants. The
operand is the local's vector select, and the compare is a computed fp16
lane. `cmp_node` reads only compares of constants and uniforms, so the pair
was refused at FS_OPERAND. The select arms of `vectorise` now take it:

- **The blend's pair:** a vectorised `FMA.v2f16` whose operand is the
  local's select pair (`MUX.v2i16` of the constants' words).
- **The second select:** one `bcsel` of two lanes on the computed compare's
  mask (`mask_node`), placed where the select stands.
- **The lane beside the alpha:** its arithmetic folded into each side of the
  local's select, then paired with it.

The rules and the references (gm2_fcsel_3, _5) are in
`docs/notes/mali-fragcolor-lane.md`. Only plain compares (sums and products
of varying lanes) take these forms. The selects are made in `vectorise`'s
pair arms, which record no operand production, so `ADMITTED` does not
change.

## Cel fs fea0: the `&&` of two compares as a select's mask (plan #508 study-op-cel)

Design only; no compiler code changes with this section. The references are
Mesa 26.2.1 on drm-shim (`tools/mali/drm_shim_ref.sh run ... --uniform-values`,
then `pan_ref_diff.py extract --draw`), original reductions with no glmark2
text: `tools/mali/testdata/gm2_celop_1..4`.

### What fea0 makes that nothing admits

Cel's last `if` (the specular step) has the condition `a && b` of two fp16
compares. The front end makes it one `iand` of the two 16-bit masks, and the
flattened `if`'s selects of the colour are `bcsel(iand(fcmp, fcmp), t, e)`.
The refusal does not come from an `ADMITTED` production. `select`'s
production gates never run; no `prods` bit is outside `ADMITTED`. It comes
from the select arms of `vectorise` (`nir_fs/vectorise.rs`):

- fea0's compares read lit arithmetic (`normalize`, `pow`, `max`), so
  `plain_cmp` (`nir_fs/lane_tree.rs`) is false. The local colour gets no
  `Fs::vsel` lanes (`walk_if16`), and the `vsel` arms of
  mali-fragcolor-lane.md do not take the pair.
- The pair of xy selects (pair 0) falls through to the generic
  flattened-`if` arm (`(Bcsel, Bcsel) if sa[0] == sb[0]`, the cflow_68 /
  vbranch_1 arm). That arm calls `cmp_node` on the condition, and
  `cmp_node` takes only one `Fcmp` of uniforms, constants or varying lanes.
  On the `Iand` it returns `FsOperandForm` at its first `let ... else`.

So the production is **a select's mask that is the `iand` of two fp16
compares**, in the condition of a flattened `if`. Its message is the generic
FS_OPERAND text. The same stop is reached by gm2_celop_2, _3 and _4.
gm2_celop_1 (constant sides) compiled but differed from its reference until
rule 1 below landed (plan #508 cel-iand, `lane_tree.rs` `and_cmps`;
`tests/mali_gm2_cel_operand.rs` pins it byte-equal). gm2_celop_2 and _3
became byte-equal with rules 3 and 4 (plan #508 cel-and-lanes).

### Mesa's listing

Mesa keeps each compare as an `FCMP_OR.v2f16 .. .m1` of one lane and ands
the two masks with `LSHIFT_AND.v2i16`. The first operand of the `&&` is read
through its low half, the second whole, with a zero shift. The select reads
the result through its low half. The compares and the `and` stand just
before the first select that reads the mask (`nir_move_comparisons`).

| Reference | Shape | Mesa |
|---|---|---|
| gm2_celop_1 | a local colour of constants set again under `a && b` (two compares of varying lanes) | `FCMP_OR.v2f16.lt.m1 r1, 0x0, r1^.h00, 0x0`, `FCMP_OR.v2f16.lt.m1 r0, 0x34000000.h11, r0^.h00, 0x0`, `LSHIFT_AND.v2i16 r0, r1^.h00, 0x0.b00, r0^`, then gm2_fcsel_2's vector select: `MUX.v2i16 r1, u2.w0, u2.w1, r0.h00` (words 0x34CD0000, 0x38CD0000) and `MUX.v2i16 r0, 0x0, 0x0, r0^.h00` of z |
| gm2_celop_2 | gm2_fcsel_3's blend (`0.7 * k + 0.3 * c`) under `a && b` | gm2_fcsel_3's arms with the mask of _1: `LSHIFT_AND.v2i16 r0, r1^.h00, 0x0.b00, r0^`, `FMA.v2f16 r1, u3.w1, r3, r1^`, `MUX.v2i16 r1, r3^, r1^, r0.h00`, and the z lane's folded pair `MUX.v2i16 r2, u3.w0, u3.w0, r2^.h00` read by `MUX.v2i16 r0, r2^.h00, r2^.h11, r0^.h00` |
| gm2_celop_3 | gm2_fcsel_5's chain, its third condition `a && b` | gm2_fcsel_5's arms with `LSHIFT_AND.v2i16 r0, r0^.h00, 0x0.b00, r1^` of the two compares (first operand the `&&`'s first): `FMA.v2f16 r2, u3.w0, r3.h00, u3.w1`, `MUX.v2i16 r2, r3^.h00, r2^.h00, r0.h00`, `FMA.v2f16 r3, u3.w0, r1, u3.w1`, `MUX.v2i16 r0, r1^, r3^, r0^.h00` |
| gm2_celop_4 | fea0's shape at large: three thresholds on lit arithmetic (attenuation, facing ratio, specular power), the last `a && b` and a blend with white | the tail has fea0's operations in fea0's order (only constants and their FAU slots differ): the facing compare `FCMP_OR.v2f16.lt.m1 r1, r1^.h00, r4^.h00, 0x0` on `mix`'s `FMA.v2f16 r4, r4^.h00, u4.w0, u4.w1` of `FADD.v2f16.clamp_0_inf r4, r0, 0x0.neg`, then the `&&`'s `FCMP_OR.v2f16.lt.m1 r2, u6.w0, r2^.h00, 0x0`, `FCMP_OR.v2f16.lt.m1 r0, 0x0, r0^.h00, 0x0`, `LSHIFT_AND.v2i16 r0, r0^.h00, 0x0.b00, r2^`, and the selects and blends of gm2_celop_3 |

`max(lambert, 0.0)` in gm2_celop_4 (and in fea0) is one
`FADD.v2f16.clamp_0_inf` of a pair: `nir_opt_vectorize` pairs it with
another lane of lit arithmetic across the `if`s. This is mali-fragcolor-lane.md's
CMP_PAIR.

### The rule

1. **The mask of `iand(c1, c2)`.** `c1` and `c2` are two fp16 compares, each
   one the select arms already take alone (today: `plain_cmp`'s). The mask
   is a lone node `Iand` of the two lone compare nodes (`mask_node` for
   each), emitted as `LSHIFT_AND.v2i16 m, c1.h00, 0x0.b00, c2`. Place the
   compares and the `Iand` where the first select that reads them stands.
   `plain_cmp`, `mask_node` and `cmp_node` should take this form in the same
   places they take one compare. The `vsel` walk (`walk_if16`'s `whole`)
   and `vsel_select` / `vsel_operand` / `const_select` then see the `&&` as
   a plain compare.
2. **Order.** The `iand`'s sources keep the front end's order: the `&&`'s
   left compare is the `.h00` operand. The same mask is made once for all
   the selects that read it (`nir_opt_cse`), as `cmp_node` already does for
   one compare.
3. **The compares inside the `&&` are single lanes** (plan #508
   cel-and-lanes, `mates.rs` `mates`). gm2_celop_2's `Normal.x * Normal.y`
   was paired with the first `if`'s dot term `Normal.z * Normal.z`: `mates`
   took any two lanes of one varying as shared sources. Mesa's
   `nir_opt_vectorize` (`alu_srcs_equal`, `swizzle[0] & ~1`) shares two
   lanes of one vector only in one aligned pair, so z (pair 1) and x (pair
   0) are not shared and Mesa builds each product alone (`FMA.v2f16 r2,
   r1.h00, r1.h00, 0x0.neg` of the dot, `FMA.v2f16 r0, r0^.h00, r0^.h11,
   0x0.neg` of the `&&`'s product). `mates` now asks for the aligned pair
   when either operation is an operand of a compare inside an `&&`, as it
   already did for `min` and `max`.
4. **A select of one lane on the `&&` with computed sides** (`lane_tree`'s
   `Bcsel` arm). gm2_celop_3's z lane is the blend under the third `if`,
   selected on the `LSHIFT_AND`'s mask: `FMA.v2f16 r2, u3.w0, r3.h00,
   u3.w1`, `MUX.v2i16 r2, r3^.h00, r2^.h00, r0.h00`. The arm that takes a
   lone compare's select now takes the `&&` of two plain compares as well,
   its mask from `mask_node`. Two constant sides keep the gm2_nbshrf_2 arm.
   An `&&` whose compares are not plain stays refused: gm2_ideaslane_6/_7's
   `p.w == 0.0 && q.w == 0.0` of a uniform would otherwise compile with
   words that are not Mesa's (rule 2 of `route.sh compare`).

Measured with `tools/mali/route.sh measure tools/mali/testdata`, before and
after rules 3 and 4: gm2_celop_2 and _3 go from REFUSED to EQUAL. They are
the only rows that move, and `compare` breaks no landing rule.

The aligned-pair check is Mesa's rule for every operation, not only for the
compares inside an `&&`. Applied to every scalar operation in `mates`, it
also makes gm2_celop_2 byte-equal and deqp_fclres_matsub_loop as well. But
deqp_fclane_vec3_local, deqp_fclres_vecsub_loop, deqp_idxloc_fs_mat3_dl_sl
and deqp_posvaryres_var_vec3_sloop then go from refused to words that are
not Mesa's: the first differing word of the first is `r0.h11` where Mesa
reads the pair (y, x) as `r0.h10`. Until that swizzle is lowered, the rule
applies only where a reference checks it.

Measured with a local experiment (not committed) that made `plain_cmp` and
`mask_node` take an `iand` of two plain compares:

- gm2_celop_1 became byte-equal.
- No other reference of `tools/mali/testdata` changed its verdict or words
  (`tools/mali/route.sh measure`, then `compare`, before and after; no
  landing rule broken).
- gm2_celop_2 and _3 moved on to ColourForm. Inside `mask_node`, the
  `&&`'s compare operand reached `lane_tree` → `pair_node` → `vectorise` of
  the lanes `(Normal.z, Normal.x)`, which the varying-lanes arm refuses. A
  sub-compare of the `&&` must be built as a lone lane (`lane_tree`'s lone
  forms, as `mask_node` builds it for one compare), not paired. Once that
  holds, these two references are the check of rule 1 on the
  gm2_fcsel_3 / _5 arms.
- fea0 and gm2_celop_4 did not move. Their compares are not plain, so they
  still reach the generic arm's `cmp_node`.

### What must stay refused

- **Compares on lit arithmetic (CMP_PAIR).** In the same experiment,
  `plain_cmp` was also widened to every fp16 compare. gm2_nonfin_5 then
  went from refused to compiled with words that are not Mesa's (rule 2 of
  `route.sh compare`; its first differing word is the pairing of
  `max(dot(N, L), 0.0)`), which is what mali-fragcolor-lane.md section 4
  recorded. fea0 and gm2_celop_4 then stopped at `lane_tree`'s last arm
  (ColourForm: lit arithmetic as a lone lane). The `iand` rule must
  therefore require each of its two compares to be admitted on its own, and
  must not widen `plain_cmp` for the compares themselves.
- `iand` of a compare and a boolean that is not a compare, an `ior`, an
  `inot` or a nest of `&&`s: no reference draws them.
- The generic arm's restriction stays as it is: sides other than uniforms,
  unless the compare reads a varying lane.
- `ADMITTED` does not change. Admitting `Op` second in a sum broke dEQP
  references (section 1), and this cause needs no operand production.

### What this means for fea0

Rules 1 to 4 do not change fea0's verdict (`tests/fixtures/mali_glmark2_verdicts.txt`,
regenerated after rule 4, does not move). fea0 and gm2_celop_4 still stop at
the generic arm's `cmp_node` (`lane_tree.rs`), the FS_OPERAND text: the
compares of their three `if`s read lit arithmetic, which `plain_cmp` does
not take. That is the next cause. `tests/mali_gm2_cel_operand.rs` pins
gm2_celop_4 at this refusal.

Rule 1 alone does not change fea0's verdict. Its `&&` joins compares of lit
arithmetic, so fea0 keeps the FS_OPERAND text at the same `cmp_node` until
CMP_PAIR is lowered: the pairing of the compares' operand trees across the
`if`s (gm2_nonfin_5, gm2_celop_4). Then fea0 needs rule 1 on top. fea0's
Mesa program (drawn on the host and not committed, because its source is
glmark2 text) ends with the same operations as gm2_celop_4's, from the
facing compare to the `MKVEC.v2i16` of the colour. Only the constants and
which of them are pushed differ. gm2_celop_4 is the reference for the shape
of the whole shader.
