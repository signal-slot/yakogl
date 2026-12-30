<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): the 67 `FusedMultiplyAdd` cases no step covers, measured, with Mesa 26.2.1 references

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: design** (plan #387, item `fmares2-refs`; issue #7). Nothing under
`src/` changed. Measured at the integration tip
**`ccc1dc05fe8fc083c23f1fdcd43a1236f9a991c7`** (2026-12-02). The new
references are `tools/mali/testdata/deqp_fmares2_*` (12), pinned by
`tests/mali_deqp_b/mali_deqp_fmares2.rs`. HOST-ONLY: every count is a compile or link
outcome on this host, never a board result.

`mali-deqp-families.md` section 22 (`host-measure-5`, at `34e59c8df`) ranks
`FusedMultiplyAdd` 8th with 110 first refusals, all vertex, and says train 5f's
FM-K6/K7 steps (`mali-fmares-lowering.md`) cover 43 and **67 have no step**.
This note lists the 110 again at the tip, takes out the 43, and gives the 67 a
step each. Read `mali-fmares-lowering.md` and `mali-kfold-lowering.md` (its
section K5) first; this note does not repeat their tables.

**The short answer:** the 67 are `mali-kfold-lowering.md`'s **K5**, the
`asin`/`acos`/`atan`/`atan2` polynomial `ffma`s of vertex values (66 cases at
`349f989f`; 67 now). K5 was designed and has references, but **it did not land
in train 4** (`mali-kfold-lowering.md`: "Not landed in train 4: K5 and fix C";
the train left it out because schedule 2.7 makes it wait for arith A7, which has
no item). No later train lists it, while `mali-lowering-schedule.md` 5.6's
5f row names "train 4 (K4, **K5**, cf-dead)" as merged. This note splits K5
into four steps, **K9 to K12**, by the arithmetic Mesa emits (fp32 or fp16),
and draws references for the shapes that the K5 references do not cover.

## 1. How this was measured

- **Host measure:** `tools/mali/deqp-host-measure.sh --cts
  "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" --out "$TMPDIR/m" --jobs 3 --chunk 100`.
  The case list is the default: the 10,597 board-refused cases of the slices
  `2026-11-15-t6-gles2-S{1..4}-37305608`. The CTS tree is the `HOST_DEQP_CTS`
  entry of `tools/cts/deps.toml` (VK-GL-CTS 93bca01, one shallow commit,
  `external/fetch_sources.py`, `cts-yakogl-target.patch`). All 10,597 cases
  began; 106 chunk processes exited 1 (dEQP's "not every case passed"), and
  none crashed. **3,286** cases carry a host refusal (3,573 at `34e59c8df`).
  **110** have `FusedMultiplyAdd` as their first refusal, all at the vertex stage,
  and all Fail on the board (`37305608`). The count is unchanged from section 22.
- **Sites:** I made a scratch worktree (in `$TMPDIR`, not committed) whose two
  `Err(MaliError::FusedMultiplyAdd)` in `src/shaderc/online/mali/nir.rs` print
  which one returned. The two are `vs_fmod` (`nir.rs:3109`) and the vertex walk's
  `AluOp::Ffma` catch-all (`nir.rs:9409`). The catch-all also prints the IR op
  behind each of the three `ffma` sources and the lane. Each case's program (the
  measure's `programs.tsv`) went through `tests/mali_ref`'s `compile_pair`.
  `vs_fmod` refuses none: K4 landed (`80998f3d5`). Every one of the 110 is refused
  at the catch-all.
- **Mesa's arithmetic per case:** each of the 35 random cases was also drawn
  on the shim into `$TMPDIR` (not committed). Its `vs.varying` words decide
  whether its `atan` is fp32 or fp16 (`MUX.v2i16` and `FRCP.f16` in the chain).
  Section 2's split rests on that, not on the GLSL text.
- **References:** `tools/mali/deqp_ref.sh <vert> <frag>
  tools/mali/testdata/deqp_fmares2_<name> --instrument shim`. They were drawn
  on the drm-shim that `tools/mali/drm_shim_ref.sh build` makes from the pinned
  `mesa-26.2.1.tar.xz` in `$CONNECTED_DEPS_DIR/mesa-shim`. The README's
  self-check (`gm2_cf_ifelse_vs`, `gm2_cf_ifelse_fs`) was byte-equal, and so was
  a redraw of `fmares2_k9_acos_mediump_vec2`. The `.nir.sha` files come from
  `tools/mali/nir_refs.sh 'deqp_fmares2_*'` (12 written, 0 errors). Each pair is
  its case's `.qpa` text, and each `.license` names the case. No shader declares
  a matrix attribute, so `--mat-columns` was not needed.
- **Next refusal (forecast only):** a second scratch change let the catch-all
  emit the `ffma` as it stands (`vs.alu(Alu::Ffma, ..)`). That is not Mesa's words
  (it is fp32 for every lane), and it is used only to read which text each case
  meets next (section 5).

## 2. The 110 cases, and the 67 that K6/K7 do not take

| `ffma` sources at `nir.rs:9409` | Shape | Cases | Step |
|---|---|--:|---|
| `LoadLocal`/`LoadInput`, `LoadInput`/`LoadUniform`, `Fmul` | matrix products | 24 | FM-K6 (matrix.mul 21, matrix.mul_assign 3) |
| `Fneg`/`Fmul`, `LoadLocal`, ... | `refract`, scalar `reflect`, invariance | 19 | FM-K7 (operator.geometric.refract 8, reflect 2, invariance 9) |
| `Fabs`, `ConstF32`, `ConstF32` | `build_asin`'s Horner term in `\|x\|` (`asin`, `acos`) | 28 | K9, K12 |
| `ConstF32`, `Fmul`, `ConstF32` | `nir_atan`'s polynomial term in `u * u` (`atan`, `atan2`) | 39 | K10, K11, K12 |
| | **Total** | **110** | 43 FM-K6/K7 + **67** |

The 43 are exactly `mali-fmares-lowering.md`'s K6 (24) and K7 (19), with the same
case names. The 67, by shape:

| Step | Shape (what Mesa emits) | Cases | dEQP cases | References (existing; **new**) |
|---|---|--:|---|---|
| **K9** | `asin`/`acos` of a vertex value: **fp32 at every precision** (`nir_asin`/`nir_acos` promote a 16-bit source with `f2f32` and narrow back); Horner `FMA.f32` in `\|x\|`, `FRSQ.f32`+`FRCP.f32` root, `FCMP_OR.f32.lt.f1` sign, the Taylor `bcsel` for `asin` | 27 | operator.angle_and_trigonometry.{asin,acos}.{highp,mediump}_{float,vec2,vec3,vec4}_vertex 16; random.trigonometric.vertex.{5,26,28,32,40,51,61,74,77,93} 10; random.all_features.vertex.51 | `fmaloc_fma_asin`, `constprod_fma_trig_acos_vs`, `kfold_k5_{asin_mediump,acos_highp_vec4,random_allfeat51}_vs`; **`fmares2_k9_{asin_mediump_vec3,acos_mediump_vec2,random_trig32,random_trig77}`** |
| **K10** | `atan`/`atan2` whose operand is fp32 (highp, or a random shader's default-highp vertex float): `FRCP.f32`, `FCMP_OR.f32.ge.m1`, `CSEL.u32.eq`, five `FMA.f32` with the coefficients as FAU words, **copysign as `LSHIFT_AND.i32 .. 0x80000000` / `0x7FFFFFFF` + `LSHIFT_OR.i32`** | 20 | operator.angle_and_trigonometry.{atan,atan2}.highp_{float,vec2,vec3,vec4}_vertex 8; random.trigonometric.vertex.{17,18,22,39,43,54,56,63,76,80,99} 11; random.all_features.vertex.95 | `fmaloc_fma_{atan,atan2}`, `constprod_fma_trig_atan2_vs`, `constprod_fma_random_trig_vs` (trig.22), `kfold_k5_random_trig17_vs`; **`fmares2_k10_{atan_highp_vec3,atan2_highp_vec4,random_allfeat95}`** |
| **K11** | `atan`/`atan2` of a **mediump** operand: **fp16** (`nir_atan` keeps the bit size): `V2F32_TO_V2F16`, `FRCP.f16`, `FCMP_OR.v2f16`, `MUX.v2i16`, `FMA.v2f16`/`FADD.v2f16` with fp16 coefficient pairs, `atan2`'s `huge_val` **16384** (`74007400`, not 1e18), `F16_TO_F32` at the store | 11 | operator.angle_and_trigonometry.{atan,atan2}.mediump_{float,vec2,vec3,vec4}_vertex 8; random.trigonometric.vertex.{10,45,94} 3 | `kfold_k5_{atan_mediump_vec2,atan2_mediump}_vs`; **`fmares2_k11_{atan_mediump_vec4,atan2_mediump_vec3,random_trig94}`** |
| **K12** | random shaders with **both** an `asin`/`acos` and an `atan` (every one fp32 `atan` in the shim's words; `trig.4` also has a mediump `FRCP.f16` division) | 9 | random.trigonometric.vertex.{0,4,19,31,42,52,64,65,98} | **`fmares2_k12_{random_trig19,random_trig4}`** |
| | | **67** | shaders.operator 32, shaders.random 35 | 12 new |

Against `mali-kfold-lowering.md`'s K5 list at `349f989f` (66): `trigonometric.vertex.23`
left the text, while `trigonometric.vertex.19` and `.32` came in (inflow; not traced
to a commit).

**Lane of the refusal.** 15 of the 35 random cases refuse at a lane other than 0.
These are vectors with a constant lane, which the catch-all's "three constants" arm
already folds (`deqp_constrnd_atan_zero_lanes_vs`). `fmares2_k10_random_allfeat95`
(lane 3) pins one: the step must keep that fold for the constant lanes and lower
only the computed ones. Mesa folds a constant lane through the same chain in NIR's
op order (`mali-kfold-lowering.md` K5, "Entry point": `mesa_fold::fma32`, never
`alu_sized`'s unfused rule).

All 12 new references are refused at the tip at `nir.rs:9409`, with the text that
`refusals_pinned` holds and with the source shape of their row (scratch probe). None
is in `DIFFERS`.

### 2.1 Word counts and what the references show

| Reference | `vs.varying` / `fs.fragment` words | Arithmetic (shim disassembly) |
|---|---|---|
| `k9_acos_mediump_vec2` | 42 / 7 | 10 `FMA.f32`, 2 `FRSQ.f32`, 2 `FRCP.f32`: fp32 although every GLSL value is mediump, no `V2F32_TO_V2F16` |
| `k9_asin_mediump_vec3` | 67 / 7 | 24 `FMA.f32`, 3 `FRSQ.f32`, 3 `FRCP.f32`, `FCMP_OR.f32.lt.m1` (the Taylor select) |
| `k9_random_trig32` | 20 / 8 | two `asin`; the first one's `v_color` is overwritten (dead), so the words are **one** scalar chain of `asin(d)` (8 `FMA.f32`): the step must drop the dead one, as Mesa's DCE does |
| `k9_random_trig77` | 147 / 7 | `asin` and `acos` of vec4s: 64 `FMA.f32`, 8 `FRSQ.f32`, 8 `FRCP.f32` |
| `k10_atan_highp_vec3` | 73 / 7 | 21 `FMA.f32`, 3 `FRCP.f32`; the harness's mediump `color * 0.5 + 0.5` is 2 `FMA.v2f16` + 4 `F16_TO_F32` |
| `k10_atan2_highp_vec4` | 161 / 7 | 44 `FMA.f32`, 8 `FRCP.f32`, 32 `CSEL.u32.eq`, `FCMP_OR.f32.{ge,eq,lt}` |
| `k10_random_allfeat95` | 48 / 7 | `atan` of lane w only (lanes x-z constant, `IADD_IMM #0x3F490FA4` = `atan(1.0)` stored); copysign is `LSHIFT_AND`/`LSHIFT_OR` |
| `k11_atan_mediump_vec4` | 69 / 7 | 16 `FMA.v2f16`, 4 `FADD.v2f16`, 4 `FRCP.f16`, 6 `MUX.v2i16`, 2 `V2F32_TO_V2F16` |
| `k11_atan2_mediump_vec3` | 114 / 7 | 24 `FMA.v2f16`, 10 `FADD.v2f16`, 6 `FRCP.f16`, 16 `MUX.v2i16` |
| `k11_random_trig94` | 56 / 7 | an fp16 chain (14 `FMA.v2f16`, 1 `FRCP.f16`) beside fp32 arithmetic (4 `FMA.f32`) |
| `k12_random_trig19` | 114 / 7 | `asin` + `atan`, both fp32: 44 `FMA.f32`, 4 `FRCP.f32` |
| `k12_random_trig4` | 146 / 7 | 55 `FMA.f32`, 4 `FRCP.f32`, 4 `FRCP.f16` (a mediump division), 2 `FMA.v2f16` |

**What the front end must change to match Mesa** (`src/shaderc/online/builtin_call.rs`
against `nir_builtin_builder.c` of 26.2.1). This is the substance of arith A7's
"chain order" for these shapes:

- `atan`'s sign: the front end writes `fabs(t) * fsign(x)`. Mesa writes
  `nir_copysign(tmp, y_over_x)`, which is integer masks on Valhall (`LSHIFT_AND.i32
  r, x, 0x0.b00, 0x80000000`, `LSHIFT_AND.i32 r, t, 0x0.b00, 0x7FFFFFFF`,
  `LSHIFT_OR.i32`; `k10_random_allfeat95`). The words differ, so K10/K11 need the
  front end to emit copysign (or the walk to recognise `fabs * fsign` of that
  shape). The comment at `builtin_call.rs` `atan` already names this difference.
- `atan2`'s `huge_val`: Mesa uses 1e18 at 32 bits and **16384 at 16 bits**. The
  front end always writes 1e18, which narrows to fp16 infinity. K11 needs the
  16-bit constant.
- `asin`/`acos`: same op order as Mesa (`ffma(|x|, c0, c1)`, two more `ffma` in
  `|x|`, `pi/2 - sqrt(1 - |x|) * tail` as `fadd(c, fneg(fmul))`, `fsign * ..`, the
  Taylor `bcsel` below 0.21502245 for `asin`). Mesa's `nir_a_minus_bc` and the
  late fusion give `FMA.f32 r, s.neg, p, u.w1`. For a 16-bit source K9 must
  promote (`f2f32`) and narrow back (`f2f16`) as `nir_asin` does. The mediump
  references show the narrowing folded into the store.

## 3. Steps

All four steps edit the same arm list as FM-K6/K7: the vertex walk's `AluOp::Ffma`
arms before the catch-all (`nir.rs:9409` at `ccc1dc05`; find it by the
`AluOp::Ffma => return Err(MaliError::FusedMultiplyAdd)` line). They also edit the
front end's `atan`/`atan2` in `builtin_call.rs`.

| Step | Mechanism (one line) | Cases | References to make byte-equal |
|---|---|--:|---|
| **K9** | accept `build_asin`'s three Horner `ffma`s in `\|x\|` (+ `fsqrt` as `FRSQ`+`FRCP`, the sign `fmul`, `asin`'s Taylor `bcsel`) in the vertex walk at fp32, a 16-bit source promoted and the result narrowed at its reader | 27 | `fmares2_k9_*` (4), `kfold_k5_{asin_mediump,acos_highp_vec4,random_allfeat51}_vs`, `fmaloc_fma_asin`, `constprod_fma_trig_acos_vs` |
| **K10** | accept `nir_atan`'s polynomial `ffma`s in `u * u` and the fixup `ffma(\|u\|, res, bias)` at fp32; `atan2`'s selects and `b2f * pi/2 + atan`; copysign as integer masks (front-end change) | 20 | `fmares2_k10_*` (3), `kfold_k5_random_trig17_vs`, `fmaloc_fma_{atan,atan2}`, `constprod_fma_trig_atan2_vs`, `constprod_fma_random_trig_vs` |
| **K11** | K10's chain at **fp16** for a mediump operand: `V2F32_TO_V2F16` of the loaded lanes, `FRCP.f16`, `FCMP_OR.v2f16`, `MUX.v2i16` selects, `FMA.v2f16` pairs with `f32_to_f16` coefficients, `huge_val` 16384, `F16_TO_F32` at the store | 11 | `fmares2_k11_*` (3), `kfold_k5_{atan_mediump_vec2,atan2_mediump}_vs` |
| **K12** | no new mechanism: K9 and K10 in one shader (both chains live, FAU words shared, Mesa's CSE across them); `trig.4` also needs a mediump `FRCP.f16` division in the vertex walk | 9 | `fmares2_k12_*` (2) |
| | | **67** | |

A step that lowers a mediump `atan` at fp32 makes it "compiled, not Mesa's" and must
leave it refused. K10 must not take the operator mediump shapes or the three random
fp16 cases: it must test the operand's precision, not the GLSL function.

## 4. Dependencies and train placement

- **K9 and K10 first, then K11, then K12.** K12 needs both K9 and K10. K11 needs
  K10's arms and the vertex walk's fp16 arithmetic.
- **A7** (arith step 7, fragment composites; no item). Schedule 2.7 made K5 wait for
  it because both edit the `builtin_call.rs` chains. Section 2.1 shows what that
  ordering actually is for the vertex chains: the copysign and the 16-bit
  `huge_val`. These are front-end changes that serve the fragment walk as well. I
  propose that **K10 makes them itself** and that the fragment references of A7
  (`mali-arith-lowering.md` step 7) are run with it. K9 needs no front-end change.
- **FM-K7 h needs K9/K10** (`mali-fmares-lowering.md` 4: "K5 before K7", for the
  `builtin_call.rs` order). **FM-K6 m and FM-K7 m need K11's** fp16 vertex arithmetic
  (`V2F32_TO_V2F16`, `FMA.v2f16`, `F16_TO_F32`): the fmares note named "K5's mediump
  `atan`" as the first step to build it. K11 is that step.
- K4 is merged (`80998f3d5`), so nothing waits on it here. FM-K6 h needs none of
  K9-K12.
- Tests to run with each step: this one, `mali_deqp_kfold`, `mali_deqp_fmaloc`,
  `mali_deqp_constprod`, `mali_deqp_fmares`, `mali_vs_fma`, `mali_glmark2_corpus`
  (the catch-all's existing `is_mix`/`is_reflect`/`is_cross` arms stay ahead of the
  new ones).

**Proposed placement: at the head of train 5f**, before FM-K6 h: **K9 → K10 →
FM-K6 h → FM-K7 h → K11 → FM-K6 m → FM-K7 m → K12**, then 5f's CT-4 and PV
steps as planned. 5f already depends on K5 and edits the same arm list, so a
separate train before 5f would only serialise the same file twice. If 5f is
already running when this lands, K9-K12 become a train of their own right after
5f, and 5f's FM-K7 h and the two m halves must then be left out and named,
because they wait on K9/K10/K11.

## 5. Forecast (HOST-ONLY)

From the scratch probe of section 1 (the catch-all let through at fp32). A case
listed as compiling compiles once every `ffma` of its vertex shader is accepted.
It is an upper bound, with no inflow.

| Step | First refusals at the tip | Compile after the step (forecast) | The rest meet next |
|---|--:|---|---|
| K9 | 27 | **19**: operator 16 (the fragment half is dEQP's 7-word varying-to-colour shader); random all_features.51, trig.32, trig.77 | `PositionLane` 5 (trig.5, 26, 28, 51, 74), `Arithmetic` 2 (trig.61, 93), `PrecisionUnknown` 1 (trig.40) |
| K10 | 20 | **11**: operator 8; random trig.22, 39, 76 | `PositionLane` 5 (all_features.95, trig.18, 43, 56, 80), `Arithmetic` 4 (trig.17, 54, 63, 99) |
| K11 | 11 | **8** (operator mediump; the probe's fp32 `ffma` makes them meet `Arithmetic` at the fp16 `FRCP`/select, which is K11's own work); the 3 random not forecast | `Arithmetic` (trig.10, 45, 94: whether it is K11's fp16 ops or another op was not separated) |
| K12 | 9 | **2**: trig.19, trig.98 | `PositionLane` 3 (trig.0, 64, 65), `Arithmetic` 4 (trig.4, 31, 42, 52) |
| | **67** | **40** | 13 `PositionLane`, 10 `Arithmetic`, 1 `PrecisionUnknown`, 3 not forecast |

`FusedMultiplyAdd` falls from 110 to 43 after K9-K12, and to 0 with FM-K6/K7. The
27 random cases that move on add to `PositionLane` (13) and to the vertex
`Arithmetic` of 5b (AR-AR5/AR2), which they may or may not cover; that was not
checked case by case.

## 6. What this note does not know

- The next refusal of K11's three random cases after a correct fp16 chain.
- Whether the 13 `PositionLane` cases belong to 5f's PV steps (PV1/PV2's
  shapes) or form a new shape.
- Whether Mesa's G310 words equal these G610 references: not rechecked
  (`tools/mali/g310_check.sh`; `g310-equiv-5`'s list does not yet name
  `fmares2`).
- Why `trigonometric.vertex.19` and `.32` came in, and why `.23` left, between
  `349f989f` and `ccc1dc05`.
