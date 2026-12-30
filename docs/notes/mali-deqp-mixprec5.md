<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# dEQP-GLES2 mixed-precision and varying-load references, set 5 (`deqp_mixprec5_*`)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `81b3ce19`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #402 item `ref-mixprec5`. Test: `tests/mali_deqp_d/mali_deqp_mixprec5.rs`.

## Method

* **Measure.** `tools/mali/deqp-host-measure.sh` HOST-ONLY at the tip
  (14e7a7421; features host-test-equivalent `osal-linux gpu-mali
  shaderc-online no-shader-table report-es2`), the slices
  `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`, VK-GL-CTS 93bca01
  (`HOST_DEQP_CTS`, `tools/cts/deps-env.sh --build`): 5,838 cases began, 4,574
  with a host refusal. The tool names a family from the refusal text, with or
  without the `Valhall: ` prefix. Family `mixprec` at the tip: 190 cases
  (`fs_varying_other` 96, `fs_highp_declared` 60, `fs_mixed_other` 32,
  `fs_varying_plain` 2). Those are the board's MIX 168 and LOAD 50 minus the
  cases the host refuses differently, plus a few of other families that now
  land here.
* **Tip only.** `lower-mixprec3` (81b3ce19, branch
  `connected/01a21f6f-c1d8-76ce-9751-bcc81024775c`, reachable, not merged) was
  not measured over the whole tree: it is based on c04d3fdef, whose
  `capi/Cargo.toml` still has the duplicate `vivante-st` key. Only the six new
  references were run on it, in a scratch worktree with the duplicate line
  deleted (never committed): `lt_vec3` byte-equal, `refract_vec2` refused
  "arithmetic other than +, -, * ...", `length_vec3` refused MIX, the other
  three unchanged.
* **Coverage.** Every candidate fragment shader of the non-random cases was
  compared byte for byte with every `tools/mali/testdata/*.frag`; a shader
  with an identical text in an existing reference is covered and dropped.
  Dropped that way: `binary_operator.add.highp_vec2_float`
  (`deqp_varyres_st_vec2_float`), `common_functions.smoothstep.highp_float_vec2`
  (`deqp_varyres_st_smooth_vec2`), `exponential.{log,pow}.highp_float`,
  `angle_and_trigonometry.cos.highp_float`, `common_functions.mod.highp_float`
  (`deqp_arith_op_*_fs_highp`), `common_functions.fract.highp_float`
  (`deqp_mixprec2_hp_fract`), `float_compare.equal.highp_vec3`
  (`deqp_irindex_load_vec3_cmp`).
* **References.** Sources are the verbatim programs of the measure
  (`programs/<id>.vert|.frag`), drawn with `tools/mali/deqp_ref.sh
  --instrument shim` (Mesa 26.2.1 drm-shim in `$CONNECTED_DEPS_DIR/mesa-shim`).

## Shape table

| reference | stands for | board cases of its kind | refusal at the tip |
|---|---|---|---|
| `mulasg_vec3_float` | `binary_operator.mul_assign_result.highp_vec3_float_fragment`; the sibling `{add,sub,div,mul}_assign_{effect,result}.highp_{vec2,vec3}_float` | 16 | LOAD |
| `div_vec2_float` | `binary_operator.div.highp_vec2_float_fragment`; also `div.highp_vec3_float`, `div.highp_float_{vec2,vec3}` | 4 | LOAD |
| `refract_vec2` | `geometric.refract.highp_vec2_float_fragment`; also `highp_vec3_float` | 2 | LOAD |
| `length_vec3` | `geometric.length.highp_vec3_fragment`; also `highp_vec4` | 2 | LOAD |
| `mod_vec2_float` | `common_functions.mod.highp_vec2_float_fragment`; also `highp_vec3_float`, `highp_float` is covered | 2 | LOAD |
| `lt_vec3` | `float_compare.lessThan.highp_vec3_fragment`; the five operators on vec3 | 5 | MIX |

All six were refused when drawn. The state now (plan #402 item
`lower-mixprec5`, section "Lowered" below): `lt_vec3`, `mulasg_vec3_float`
and `div_vec2_float` byte-equal; `refract_vec2` and `mod_vec2_float` refused
"a gl_FragColor lane other than the varying's own lane or a constant";
`length_vec3` refused MIX until plan #377's lower-mixprec2-4c (f74f4ae66),
byte-equal since (section "length_vec3" below). `refusals_pinned` holds the
texts of the two still refused.

## Shapes left without a reference (cap of six reached)

`common_functions.{clamp,max,min}.highp_{vec2,vec3}_float`,
`common_functions.mix.highp_{vec2,vec3}_float`,
`geometric.distance.highp_{vec2,vec3,vec4}`, `geometric.reflect.highp_float`,
`exponential.sqrt.highp_float`, `binary_operator.{equal,less,greater,...}.
highp_{float,vec2,vec3,vec4}` (highp compare into a lane), `operator.sequence.*`,
`matrix.{add,sub,div}.const_highp_mat{2,3,4}_mat{2,3,4}`, `matrix.mul.const_highp_mat4_vec4`,
`functions.qualifiers.{in,out,inout}_highp_float` (covered by `mixcol_hp_param`),
the six `loops.*.basic_highp_float` NotSupported cases, the `shaders.random.*`
cases (28 `fs_varying_other`, 29 `fs_mixed_other`) and
`fragment_ops.interaction.basic_shader.{1,64}`. Only identical-text coverage
was checked for the non-random ones above, so some may be covered by a
reference of a different spelling.

Note: `unary_operator.{plus,post_{in,de}crement_result}.{mediump,lowp}_vec3`
(6 cases) still refuse at the tip although `deqp_mixprec3_{mp,lp}_vec3_scale`
exist for them: `lower-mixprec3` is their lowering.

## Lowered (plan #402 item `lower-mixprec5`)

The LOAD refusal of `mulasg_vec3_float`, `div_vec2_float`, `refract_vec2`
and `mod_vec2_float` came from one check in nir_fs.rs `layout` (plan #387
fclane-lower-1, 4455e85c4): a highp varying kept whole with lanes no one
reads (`v_in0`, read `.wy` or `.zxy`), beside a varying whose read lanes
alone are kept (`v_in1.x`), was refused because the slots did not pack the
whole one after the other's lane. The slot layout below the check
(`compact_varyings`' scalar slots, `nir::fill`) draws that packing as Mesa's
link does by now: with the check removed, every reference it refused that
now compiles is byte-equal to Mesa. Nothing else changed.

| reference | before | after |
|---|---|---|
| `deqp_mixprec5_mulasg_vec3_float` | LOAD | byte-equal |
| `deqp_mixprec5_div_vec2_float` | LOAD | byte-equal |
| `deqp_mixprec5_refract_vec2` | LOAD | gl_FragColor lane |
| `deqp_mixprec5_mod_vec2_float` | LOAD | gl_FragColor lane |
| `deqp_mixprec3_hp_vec3_sum` | LOAD | byte-equal |
| `deqp_missing_mixprec_fs_highp_declared` | LOAD | byte-equal |
| `deqp_audit_l1_op_mul_highp_int_ivec2_fs` | LOAD | byte-equal |
| `deqp_varyres_st_{clamp_vec2,clamp_vec3,float_vec2,int_ivec3,ivec2_int,ivec3_int,vec2_float,vec3_float}` | LOAD | byte-equal |
| `deqp_varyres_st_mix_vec2` | LOAD | MIX |
| `deqp_varyres_st_mix_vec3` | LOAD | fragment shader operand |
| `deqp_varyres_st_smooth_vec2` | LOAD | gl_FragColor lane |
| `deqp_fsint_sequence_bool_vec2_highp` | LOAD | gl_FragColor lane |
| `deqp_highpfs_hp_{mod_vec3_float,smoothstep_float_float_vec3}` | LOAD | gl_FragColor lane |

13 references byte-equal, 8 past their varying load to a later refusal. The
glmark2 corpus verdicts do not move (26 of 33 scenes compile-clean). HOST-ONLY;
nothing ran on the board.

Still refused among the shapes this item was given: `refract_vec2`,
`mod_vec2_float` (the highp result's lanes into the mediump colour's
`* 0.5 + 0.5`, ColourForm), `length_vec3` (MIX), mixprec3 `hp2_sum`
(ColourForm, the link moves the sum into the vertex shader), varyload
`swz41` (LOAD, another site: the vertex store of a lane only an unselected
lane reads), and the mixcol `hp_param`, `int_uniform_struct` (MIX),
`ck_rnd_other`, `lz_rnd` (ColourForm) and `f2i_dead` (one FAU word).

## `length_vec3` and varyload `swz41` (plan #402 item `lower-mixlen`)

Both are byte-equal at 3e5216d1b, through `tests/mali_ref`, un-ignored and
in `MATCHED` of their tests; neither needed a change of its own in this item.

* `length_vec3` (MIX): the `sqrt` inside `length` of the highp varying was
  built as fp16 work in the mediump shader. f74f4ae66 (plan #377
  lower-mixprec2-4c, M2-4c) put `AluOp::Fsqrt` into nir_fs.rs `hp32_op`, so
  the sum of squares and its `sqrt` stay fp32 (`FRSQ.f32` then `FRCP.f32`)
  and convert to fp16 once, where the mediump colour stores it, as Mesa
  does.
* varyload `swz41` (LOAD): see `docs/notes/mali-deqp-varyload.md` section 5.

Plan #402's proto-mixlen prototyped the same two fixes before those commits
landed (its diff, not committed, also had a link-side
`unread_lane_stores`); the tip reached the same words another way, so its
diff is not applied. Left here: `refract_vec2`, `mod_vec2_float`
(gl_FragColor lane, plan #402 lower-fraglane, next section). HOST-ONLY; nothing ran on the
board.

## Lowered (plan #402 item `lower-fraglane`)

`mod_vec2_float` is byte-equal (`MATCHED`). `mod`'s `ffma` (the front
end's `ffma(y, fneg(ffloor(x * frcp(y))), x)`, nir.rs `is_fmod`) is now
taken into the highp island of nir_fs.rs `walk_nodes`. It is emitted with
Mesa's negation on the first factor, `FMA.f32 r1, r0.neg, r4^, r1^`.
Before, the `ffma` stood outside the island (`hp32_op`), and a pair of
fp16 `ffloor` reached the colour (ColourForm). The same arm also makes
arith `op_common_mod_fs_highp` and highpfs `hp_mod_vec3` and
`hp_mod_vec3_float` byte-equal. Only `mod`'s `ffma` is taken: adding
`ffma` to `hp32_op` as a whole moves `refract_vec2` to the Arithmetic text.

`refract_vec2` is still refused with the gl_FragColor lane text. Its fp32
island needs four things the fp16 refract path already has
(`bcsel_const_ops`, `refract_ffma`):

- `sqrt` as `FRSQ.f32` then `FRCP.f32`;
- Mesa's `eta * (eta * b)` order;
- `k < 0.0` as `FCMP_OR.f32` and `CSEL.u32`;
- the colour's `* 0.5 + 0.5` kept out of the highp select, so that it
  narrows (`FADD.f32 .h0`), then `MKVEC`, then `FMA.v2f16`.

Moves: mixprec5 `mod_vec2_float`, mixprec3 `hp2_sum`, arith
`op_common_mod_fs_highp`, highpfs `hp_mod_vec3` and `hp_mod_vec3_float`
are byte-equal. intvalvs `rnd75` is still refused with the gl_FragColor
lane text. It needs a fragment-side `vs_chain_step` (the nested
`bcsel(|u - k| < 0.05, ..., 0)` chain as one fp16 tree, then `MUX.v2i16`),
a lowering of its own. HOST-ONLY; nothing ran on the board.
