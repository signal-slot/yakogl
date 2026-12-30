<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): what is left of the non-finite constant refusal at the tip, and its Mesa 26.2.1 references

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca018`, `01a2238e`, `42dd882d6`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: study** (plan #402, item `ref-vsconst2`; issue #20). Nothing under
`src/` changed. The references are `tools/mali/testdata/deqp_vsconst2_*`, and
`tests/mali_deqp_e/mali_deqp_vsconst2.rs` pins them. Measured HOST-ONLY at the tip
**`7183f6713`** (2026-11-29). Nothing here was checked on the NanoPC-T6.
This note follows `docs/notes/mali-deqp-vsconst.md` and
`docs/notes/mali-constres-lowering.md` (row CF-D).

## 1. Measure

`tools/mali/deqp-host-measure.sh --cases <259 cases> --slice ...` ran with
the features gpu-mali, shaderc-online and no-shader-table, on VK-GL-CTS
`93bca018` with `cts-yakogl-target.patch`, as the script prepares it in the
dependency cache. The 259 cases are those whose text in `refusals.tsv` of
`2026-11-24-t6-gles2-S{1..4}-8ff01055` is `MaliError::ConstantFold` ("a
constant operation on or to a value that is not a finite normal float"):
226 vertex shader and 33 fragment shader on the board. The host text was
matched with and without `Valhall: `. 185 cases have a host refusal and 74
compile. No process crashed.

| First host refusal at the tip | Cases |
|---|--:|
| this refusal (`ConstantFold`) | **19**, all fragment shader, 0 vertex shader |
| "a constant product in a shape Mesa's algebraic rules move or fold" | 107 (106 `shaders.indexing` loops, 1 `shaders.random`) |
| arithmetic, 40, or a fused multiply-add, 8 (#367's texts) | 48 |
| other: 5 uniform past 128 words, 2 integer value, 2 unwritten varying lane, 1 algebraic rewrite, 1 highp sampler | 11 |
| none (compiles on the host) | 74 |

At the tip this refusal has **0** vertex-shader cases, against 144 Fail on
the board at `8ff01055`. Since then the loop and constant lowerings have
moved those cases on to other refusals. 107 of them now stop at the
constant-product refusal, which the `deqp_vsconst_*` pins hold
(`tests/mali_deqp_e/mali_deqp_vsconst.rs`).

### Refusal sites, and which references cover them

The sites come from a scratch run with an `eprintln!` at `nir_fs.rs:1400`
(not committed, reverted). The coverage check compiled every `deqp_*` pair
of `tools/mali/testdata` (1,443) through `tests/mali_ref::compile_pair`
and kept those that refuse with this text. Besides this prefix, those are
`deqp_cfold2_const_call_transcendental_{log2,pow,atan}`,
`deqp_constres_cfd_trig_fragment_3`, `deqp_constres_cfd_allfeat_fragment_40`
and `deqp_constres_cdot_cse{0_highp,3_mediump}` (the last two are not among
the 259).

| Cases | Site | Shape | Covered by |
|--:|---|---|---|
| 16 | `nir.rs:2460` (the constant arm's `Fsin..Fddy` refusal; it was `:2424` in constres CF-B) | FS `log2`, `log`, `pow` and `atan` of constants (`constant_expressions`) | `deqp_cfold2_const_call_transcendental_{log2,pow,atan}` (constres CF-B) |
| 3 | `nir_fs.rs:1400` (`fold_rcp16` of a zero operand) | an `atan` of a zero lane at mediump: `random.trigonometric.fragment.{3,10}`, `random.all_features.fragment.40` | `deqp_constres_cfd_trig_fragment_3` and `_cfd_allfeat_fragment_40` (constres CF-D) for fragment.3 and .40; **none** for fragment.10 |

Constres CF-D described these cases as a mediump `rcp` of a constant that is
not exact in fp16. The tip now folds that rcp; what is left is the rcp of
**0.0** that an `atan` of a zero lane produces. `deqp_cfold2_zero_operand_rcp16`
compiles at the tip, so it does not hold this residue.

## 2. The references

The shape has existing references. What was missing was the
fragment.10 program and a minimal program for the residue. The earlier
attempt at this item (branch `01a2238e-7fc2`) also drew fragment.3 and .40.
Its `.vert`, `.frag` and `.expect.json` were byte-identical to the constres
pair (only the trace name differed), so this item drops them.

| Reference | Source | Refusal at the tip |
|---|---|---|
| `rcp0_atan_zero` | minimal: `vec4(atan(0.0), 0.0, 0.0, 1.0)` at mediump | this text, `nir_fs.rs:1400` |
| `rcp0_atan_vec4_lanes` | minimal: `atan(vec4(0.3, 0.0, -6.0, 0.0))` at mediump | this text, `nir_fs.rs:1400` |
| `rcp0_atan_uniform` | `shaders.random.trigonometric.fragment.10` verbatim (a constant `atan(float(false))` beside `atan(a.ragb)` of a uniform) | this text, `nir_fs.rs:1400` |

They were made with `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
--instrument shim`, on the drm-shim built from the pinned
`mesa-26.2.1.tar.xz`. All three are refused at the tip, so each test is
`#[ignore]`d and `refusals_pinned` holds the text. No `.nir.sha` was made.
The earlier attempt found the minimal pairs by cutting the cases down.
`atan(0.5)`, `atan(2.0)` and `asin` of non-zero lanes do not reach
`fold_rcp16`: they stop at #367's arithmetic text first, because `atan` is
not a supported operation. So it is a zero lane of `atan` that hands the
fold a 16-bit `frcp` of 0.0. The cause inside Mesa's `atan` lowering was
not traced.

## 3. On `lower-vsconst`'s branch

`lower-vsconst` (`42dd882d6`, unmerged) changes only
`docs/notes/mali-deqp-vsconst.md`. Its base `82326463` has the same
`src/` as the tip `7183f6713`. So the measure above holds there too, and
the branch moves none of these references.

## 4. For the lowering

To lower the residue, `fold_rcp16` must fold the 16-bit `frcp` of ±0.0 the
way Mesa does, or the `atan` expansion must not form it. Each candidate fix
must be checked byte-equal against `deqp_vsconst2_rcp0_*` and
`deqp_constres_cfd_{trig_fragment_3,allfeat_fragment_40}`. Constres CF-D
belongs to plan #387's lowering train. The 16 CF-B cases belong to plan
#387 as well (`mesa_fold::fold_glsl`).
