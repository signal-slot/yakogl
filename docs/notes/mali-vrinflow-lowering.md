<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: the VR1 inflow (11 dEQP cases), references and what each meets

Plan #387, item `vrinflow-refs`. `mali-lowering-schedule.md` 5.6b names an
"VR1 inflow" of 11 `FsVaryingLoad` first-refusal cases that no reference
pinned (`mali-train5-forecast.md` 2.4 lists them). This note gives each a
Mesa 26.2.1 reference and says what the online compiler does with it at
`758a4bb0a`, re-measured unchanged at `a4681b6f7` (`tools/mali/route.sh
measure` and the test). No compiler code changed. HOST-ONLY: the compile outcomes come
from `tools/mali/deqp-host-measure.sh --cases` (the shaders are verbatim from
its `.qpa`); nothing ran on a board.

References: `tools/mali/testdata/deqp_vrinflow_*` (shim instrument, G610,
`--uniform-values`, `.nir.sha` by `tools/mali/nir_refs.sh`), pinned by
`tests/mali_deqp_e/mali_deqp_vrinflow.rs`
(`cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e -- mali_deqp_vrinflow::`).
`random.comparison_ops.fragment.0` and `random.scalar_conversion.fragment.0`
are **one program** (`cmp0`), so 11 cases are 10 references.

## 1. Finding: the schedule's premise is out of date

At this tip **none** of the 11 cases has `FsVaryingLoad` as its first
refusal any more. Three meet the `gl_FragColor`-lane text
(`refract.highp_vec{2,3}_float`, which met `FsVaryingLoad` earlier, and
`step.highp_float_vec2`), and eight **compile**: seven programs, three
byte-equal and four with other words than Mesa's, of which `cmp0` is two
cases. The `random.*` ones therefore do not "meet other texts": they no
longer meet a refusal at all, and what is left for them is a word difference.

## 2. Per case

| Reference | dEQP case(s) | Outcome at `758a4bb0a` | Fragment words (Mesa) | What it meets | Step |
|---|---|---|--:|---|---|
| `step_vec2` | `operator.common_functions.step.highp_float_vec2_fragment` | refused, `gl_FragColor` lane text ("a gl_FragColor lane other than the varying's own lane or a constant") | 16 | `FsVaryingLoad` is **not** reached: `color.yz = step(in0, in1.yx)` stores a lane computed from two highp varyings (`v_in0.z` scalar, `v_in1.yx` pair), a general lane source | not VR1a/VR1b; `fclres` FC-F2C family (gl_FragColor lane residue). After it, the shape is VR1a-like (vector with scalar), so it may meet `FsVaryingLoad` next |
| `step_vec3` | `...step.highp_float_vec3_fragment` | **byte-equal** (LOWERED) | 18 | nothing: `color.xyz = step(in0, in1.yzx)` is own-lane-order | none |
| `refract_vec2` | `operator.geometric.refract.highp_vec2_float_fragment` | refused, `gl_FragColor` lane text (was `FsVaryingLoad` before the lane-source work landed) | 31 | three highp varyings (`v_in0.wy`, `v_in1.yx`, `v_in2.y`) read as a pair, a pair and a scalar; Mesa's packing of them is the VR1c shape (three highp varyings, one read in part). `layout`/`conversion_order` refuse | **VR1c** (the `layout` check VR1a/VR1b/VR1c edit). Not VR1a/VR1b (those have two varyings) |
| `refract_vec3` | `...refract.highp_vec3_float_fragment` | refused, `gl_FragColor` lane text | 36 | same, three-lane pair; VR1c | **VR1c** |
| `basic18` | `random.basic_expression.vertex.18` | **byte-equal** (LOWERED) | 10 | nothing (vertex case, the fragment shader is the pass-through) | none |
| `basic30` | `random.basic_expression.combined.30` | compiles, **differs**: 15 words both sides, but the fragment program converts with `V2F32_TO_V2F16` and `MKVEC` where Mesa computes at fp32 (`FADD.f32 .h0`) | 15 | not a varying-load refusal; the conversion order word difference of **VR3** (the `rnd_basic30`/`rnd_basic71` kind of `mali-varyres-lowering.md`) | VR3 |
| `cmp0` (and `scalar_conversion.fragment.0`) | `random.comparison_ops.fragment.0`, `random.scalar_conversion.fragment.0` | compiles, **differs**: 19 words ours, 17 Mesa | 17 | mixed-precision arithmetic: ours converts the pair with `V2F32_TO_V2F16` and does `FMA.v2f16`/`FADD.v2f16`, Mesa's fp32 sequence differs | VR3-like (`conversion_order`) or `mixres` MX steps; decide when the first word diff is fixed |
| `cond75` | `random.conditionals.combined.75` | compiles, **differs**: 10 words ours, 9 Mesa; also the FAU words (ours carry an extra `3800bf00` pair constant) | 9 | its old link refusal (varying offsets) is gone; now `MKVEC`/`FMA.v2f16` where Mesa folds into fp32, constants packed differently | VR3 (as `rnd_cond75`, `mali-varyres-lowering.md`) |
| `sconv0` | `random.scalar_conversion.combined.0` | **byte-equal** (LOWERED) | 7 | nothing | none |
| `swz27` | `random.swizzle.vertex.27` | compiles, **differs** in the **vertex** program: `vs.varying` 12 words ours against 4 Mesa's, and different `vs.position` FAU words (ours store a position through memory with `STORE`/`SHADDX`) | 8 | not a fragment issue: the vertex varying-store / position lowering (`posvary`, `mali-posvaryres-lowering.md`) | posvary (vertex), not VR1 |

Counts: 3 byte-equal (`step_vec3`, `basic18`, `sconv0`), 4 differ
(`basic30`, `cmp0`, `cond75`, `swz27`), 3 refused (`refract_vec2`,
`refract_vec3`, `step_vec2`).

## 3. Does VR1a/VR1b cover them?

- **VR1a / VR1b** (two highp varyings, vector beside scalar) cover **none** of
  the 10 references as they stand: `step_vec3` already passes, and
  `step_vec2` is stopped earlier by the `gl_FragColor` lane text. Once that is
  lifted its shape is `step(scalar, vec2)` of two varyings, the VR1a/VR1b
  family; **re-measure** then.
- **VR1c** covers `refract_vec2` and `refract_vec3` (three highp varyings).
  Their Mesa fragment programs (31 and 36 words) are the longest of the set;
  `refract` is a polynomial with a `sqrt`, so after `FsVaryingLoad` expect
  the arithmetic text (`Arithmetic`, `mali-arithres-lowering.md`) next.
- The four differing cases are **VR3** or vertex (`swz27`) words, not
  varying-load refusals.
- The three byte-equal ones need nothing; they stay pinned so a later step
  cannot break them.

## 4. What a later train does

1. Train 5e (VR1c) moves `refract_vec2`/`refract_vec3` from `REFUSED` to the
   next text, or to `LOWERED`/`DIFFERS` in the same commit, as the header of
   `tests/mali_deqp_e/mali_deqp_vrinflow.rs` says.
2. `step_vec2` follows the FC-F2C step (train 5a/d), not VR1.
3. VR3 (`conversion_order` word differences) is the owner of `basic30`,
   `cmp0`, `cond75`; their forecast row is "compiles", not "FsVaryingLoad".
4. The schedule's "11 cases" line for the VR1 inflow should read: 2 VR1c, 1
   FC-F2C, 4 word differences, 3 done (11 cases, one program twice).
   `mali-lowering-schedule.md` and `mali-varyres-lowering.md` were not edited
   by this item.
