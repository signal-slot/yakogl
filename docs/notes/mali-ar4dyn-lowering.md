<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): AR-AR4's `dynamic_*` part, highp `mat3` division of a varying, Mesa references

Plan #387, item `ar4dyn-refs`. **HOST-ONLY**: Mesa references and a pinning
test. The compiler is not changed and nothing ran on a board. The schedule
(`mali-lowering-schedule.md` 5.6a, train 5d) marked AR-AR4's `dynamic_*` cases
"not ready": `gl_ref.py` was thought unable to bind a matrix attribute, so no
reference existed. It binds the columns (`--mat-columns`), and in a fragment
shader the matrix arrives through a varying anyway; the three references are
drawn and pinned in `tests/mali_deqp_a/mali_deqp_ar4dyn.rs`. The uniform part of AR4 is
train 5a's (`mali-arithres-lowering.md` section 5, step 4); this note does not
edit that file.

## 1. The cases

The must-pass cases of dEQP-GLES2 whose fragment shader divides a **highp
`mat3`** that the vertex shader passes through (`attribute highp mat3 a_mat3`
to `varying highp mat3 v_mat3`), listed from the board runs' result tables
(`tools/cts/log/*-R373-*/results.tsv`: the fragment cases of `matrix.div` and
`matrix.div_assign`, highp, `mat3`):

| case | reference | shape |
|---|---|---|
| `shaders.matrix.div.dynamic_highp_mat3_float_fragment` | `deqp_ar4dyn_mat3_float` | `v_mat3 / u_in1` (float uniform) |
| `shaders.matrix.div.dynamic_highp_mat3_mat3_fragment` | `deqp_ar4dyn_mat3_mat3` | `v_mat3 / u_in1` (mat3 uniform) |
| `shaders.matrix.div_assign.dynamic_highp_mat3_fragment` | `deqp_ar4dyn_assign_mat3` | `tmp = v_mat3; tmp /= u_in1; res = tmp` |

**3 cases, 3 distinct shapes, 2 distinct Mesa programs** (the assign form
compiles to the same 30 fragment words as `mat3_mat3`, checked word by word).
The schedule's "4 cases" of AR-AR4 are the two uniform cases plus the two of
these that the tip refuses (`mat3_mat3`, `assign_mat3`). `mat3_float` is not
refused at the tip (section 3), so it counts for no `Arithmetic` first refusal.
The lowp and mediump `dynamic_*_mat3` cases are fp16 shapes of other steps
(`mali-constres-lowering.md` CR-4, `mali-arith-lowering.md` 1a), and
mat2/mat4 are not AR4 (the mat4 uniform and dynamic forms of the matrix
division are `deqp_arith_matrix_div_fs_highp`, byte-equal). The vertex
`dynamic_highp_mat3_*_vertex` cases are the vertex walk's (train 5b), not this
step.

## 2. How the references were made

`tools/mali/deqp_ref.sh --instrument shim` on Mesa 26.2.1's G610 drm-shim
(`--uniform-values`), then `tools/mali/nir_refs.sh` for the `.nir.sha`. No dEQP
binary or CTS source tree is on this farm; the shader pairs are written after
the ShaderMatrixCase template as the committed `deqp_fsunires_highp_mat3_dyn_mul`
(`v_mat3 * u_in1`) and `deqp_arithres_matdiv_hp_mat3_*` pairs show it, so they
are not a verbatim `.qpa`. The `.license` files say so. The one guess is the
`div_assign` form (`tmpValue /= u_in1`); the words do not depend on the
spelling (SSA, one `fdiv`). Drawing the existing `fsunires_highp_mat3_dyn_mul`
with and without `--mat-columns` gives the same regions, so `deqp_ref.sh`'s
plain draw is the reference of these pairs too.

## 3. What Mesa generates and what the compiler does today

| reference | `fs.fragment` words | tip |
|---|---|---|
| `mat3_float` | 24 (uniform sibling: 21) | byte-equal (`LOWERED`, plan #494 `fix-fs-frcp32-hp`) |
| `mat3_mat3` | 30 (uniform sibling: 27) | byte-equal (`LOWERED`, plan #494 `fix-fs-frcp32-hp`) |
| `assign_mat3` | 30 | byte-equal (`LOWERED`, plan #494 `fix-fs-frcp32-hp`) |

`mat3_float`: `FRCP.f32.discard r0, u2.w0`, then the three varying loads
`LD_VAR_BUF_IMM.f32.slot{0,1,2}` interleaved with the column sums. Mesa again
factors the reciprocal out of the sum (`a*r + b*r + c*r` to `(a + b + c) * r`,
the AR4 step 2 rule), here over varying lanes: `FADD.f32 r1, r2^, r5^` (the
first two lanes of each column), then `FADD.f32 r1, r8^, r1^` (the third lane
**first** in the operand pair), the third column's last lane loaded after the
sums have started (`index:0x20`, `wait2`), three `FMA.f32 r, rcp, sum, 0x0.neg`,
three `FADD.f32 .h0` narrows and `MKVEC.v2i16`. The compiler already reaches
the same 24-word shape: words 0-5 and 12-23 are equal. The six that differ
(6-11) are the order of the operands of the third-lane `FADD.f32` (ours
`r1^, r8^`, Mesa `r8^, r1^`), that the compiler interleaves each `FMA.f32`
with its sum instead of Mesa's three sums, then the load, then three
`FMA.f32`, and the place of the `index:0x20` load. The hazard is the one the
schedule forbids: it compiles, it is **not Mesa's**, so it must not be counted
as a pass. Because it already compiles, step 2 of AR4 (factor over the
reciprocal) is not new code for the dynamic float case; the work is ordering.

`mat3_mat3` (30 words): the nine `FRCP.f32` of the uniform divisor's words
interleave with `FMA.f32` chains exactly as in the uniform reference, but the
dividend operands are **registers**, not FAU words (`FMA.f32 r0, r0^, r4^,
0x0.neg`): the loads `LD_VAR_BUF_IMM.f32.slot{0,1,2}` (`index:0x10`, `0x0`,
`0x20`) are issued in the order of the first use, not the matrix's order
(slot 0 reads the second vec4 first), and each load is waited on by the
`FRCP.f32.wait<slot>` that follows it. The chains are the same reassociated
order as the uniform reference's: `r0 = v.x*rcp(u4.w0)` start, `+ v.y*rcp(u2.w1)`
etc., so the column-sum order follows the varying load order. `assign_mat3`
has identical words.

## 4. How the step differs from AR4's uniform part

Train 5a lands the uniform part: `FRCP.f32` of a highp FAU word in `hp32`, the
shared-reciprocal factoring, the fused column chains (steps 1-3 of
`mali-arithres-lowering.md` section 5, item 4), where every operand is a FAU
word and the compare is against `deqp_arithres_matdiv_hp_mat3_{float,mat3}`.
The `dynamic_*` step adds, on top of those three:

1. **Varying operands in `hp32`.** The dividend lanes are loaded from the
   varying buffer: nine lanes in three vec4/vec4/scalar `LD_VAR_BUF_IMM`
   loads. The island must accept a load result as the multiplicand of the
   `FMA.f32` and as the addend of the sum `FADD.f32`.
2. **Load placement and operand order.** Mesa's schedule puts each load right
   before its first use and waits with the slot (`wait0`, `wait1`, `wait2`
   on the consuming instruction), where the uniform reference had no waits.
   The `FADD.f32` operand order follows the SSA chain Mesa builds
   (`r8^, r1^`: the load result first), which the uniform sibling never
   shows, since its operands are all FAU words.
3. **The `mat3_float` word-order fix** (the 6 differing words) is separate from
   the `Arithmetic` lowering: that program is not refused, so it needs a
   scheduler/order change, not a new refusal removal.
4. **Three words more** than the uniform reference in each program (24 vs 21,
   30 vs 27): the three loads. `work_reg_count` is 32 in all four.

None of the dynamic shaders reads `u2.w0` differently: the uniform numbering
(divisor first, `u2` is the first FAU pair after the viewport words) is the
same as in the uniform references, so the existing FAU table code is reused.

## 5. Forecast and order

Cases: 3 (section 1). With train 5a's uniform step in place, `mat3_mat3` and
`assign_mat3` need only items 1 and 2 above (2 cases, 1 shape in effect since
the words are equal); `mat3_float` needs the ordering fix (1 case). No other
dEQP case reads these programs. The dynamic step is not ready to start before
train 5a lands, because it edits the same `Frcp`/`hp32` code in `nir_fs.rs`
(held by `mali-train-5a`).

## 6. Caveats

- The shader pairs are reconstructed, not a `.qpa`; the divisor of
  `mat3_mat3` is assumed uniform (the vertex audit reference
  `deqp_audit_v1_matrix_div_dynamic_mediump_mat3_vs` has `a_mat3 / u_in1` with
  a uniform divisor, and `fsunires_highp_mat3_dyn_mul` the same for `*`).
- The case list is from the NanoPC-T6 result tables (R373), which predate
  later trains; the refusal text per case at the tip is the one
  `tests/mali_deqp_a/mali_deqp_ar4dyn.rs` pins (`refusals_pinned` names a change).
- G310 = G610 was not rechecked for these three references
  (`tools/mali/g310_check.sh` is the tool; `g310-equiv-4` style item).
