// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 vertex shaders the Mali online compiler refused with
//! "a varying lane computed from no attribute (a constant or a uniform
//! alone, which Mesa's link moves or rewrites) is not lowered yet"
//! (`MaliError::VaryingNotFromAttribute`; plan #543, item varyconst). The
//! cases are those of the T6 slices' refusals.tsv with that text that
//! still refused at origin/main 683477e8; the pairs are the dEQP shaders
//! verbatim (the program set of tools/cts/deqp-es2-programs.sh, set
//! da11eb6b), the references `tools/mali/testdata/deqp_varyconst_*` drawn
//! with `tools/mali/deqp_ref.sh ... --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`).
//!
//! * `random.all_features.vertex.88` (`deqp_varyconst_allfeat_vs_88`): the
//!   walk folds both of its `if`s, and `v_color` is `(0.0, -m, 0.25, 0.0)`,
//!   one vector operation whose lane `y` reads the attribute `m`. Its
//!   constant lanes are interpolated beside it, as Mesa stores them
//!   (`IADD_IMM.i32 r1, 0x0, #0x0`, `#0x3E800000`, the smooth `.v4`). The
//!   walk kept the origins (nir/walk.rs `varying_origins`) of the stores
//!   of the side a folded `if` drops, so `v_color` was keyed to the dead
//!   `log(log(d + ..))` of uniforms alone and its constants taken as flat
//!   beside an interpolated lane. A folded `if` now leaves the origins of
//!   the side it keeps (`folded_origins`).
//! * `random.conditionals.combined.60` (`deqp_varyconst_cond_comb_60`): an
//!   `if` the walk folds leaves `i` the constant `(1.0, 0.5, 1.0, 1.0)`
//!   where its dropped side computes it. nir/build.rs refused every such
//!   lane for the sign a fragment fold gives a propagated zero
//!   (`Nir::dead_cf_const`, conditionals.combined.10); the link's constant
//!   pass then refused, and the program's vertex shader, built for a
//!   fragment shader that read every lane, refused the constant lane by
//!   this name. Only a zero is noted now (nir/ifs.rs): Mesa propagates the
//!   four lanes, the colour is two FAU words and no varying is left.
//! * `varyconst_attrsel`: tests/mali_draw_oom.rs's
//!   `conditionals_attribute_select` (`if (a_attr.x > 0.5) v_c = vec4(1.0,
//!   0.0, 0.0, 1.0); else v_c = vec4(0.0, 1.0, 0.0, 1.0);`), the shape the
//!   walk refused as "a convergent constant beside an interpolated lane".
//!   A lane both sides of an `if` store as one constant is a phi when the
//!   link runs; under an attribute's condition the phi is divergent, so
//!   the lane is interpolated and stored as its constant in place, not
//!   flat (`phis_divergent`).
//!
//! * `random.all_features.vertex.62` (`deqp_varyconst_allfeat_vs_62`):
//!   the same stale origins (its `v_color` written in a folded `if`'s
//!   kept side beside a dropped one). It compiles now, but not to Mesa's
//!   words: its varying program holds Mesa's operations and stores the
//!   same values at the same offsets, in another order (Mesa loads the
//!   three attributes and computes every lane before the first `STORE`;
//!   the walk stores each lane after its own arithmetic). That is the
//!   vertex scheduling model's, not the varying layout's; before, it was
//!   refused (on the host its retries ran out of scratch).
//!
//! The other cases of the class at that commit refuse for another cause,
//! which the class's text only reported (`contract` pins that they do not
//! panic or report a defect):
//!
//! * `random.conditionals.combined.10`, `.15`, `.19`,
//!   `random.all_features.vertex.82`: the link's constant pass refuses
//!   them for control flow (a nested kept `if`, a fold of the walk's that
//!   differs, the zero of combined.10), and backend.rs `link_consts_of`
//!   drops that refusal, so the program's vertex shader stops at the
//!   constant lane under this name.
//! * `indexing.tmp_array.float_const_write_dynamic_loop_read_vertex`
//!   (`deqp_varyconst_tmparr_loop`): Mesa keeps the array in thread-local
//!   storage (40 `STORE.i16` to `thread_local_pointer`, a loop of
//!   `LOAD.i16`) and propagates none of `v_color`'s constant lanes; the
//!   walk has no scratch array.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_varyconst
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn allfeat_vs_88() {
    mali_ref::assert_matches("deqp_varyconst_allfeat_vs_88");
}

#[test]
fn cond_comb_60() {
    mali_ref::assert_matches("deqp_varyconst_cond_comb_60");
}

#[test]
fn attrsel() {
    mali_ref::assert_matches("varyconst_attrsel");
}

/// Compiles, Mesa's varying lanes in another instruction order.
#[test]
#[ignore = "compiles, not Mesa's words yet: checked by contract"]
fn allfeat_vs_62() {
    mali_ref::assert_matches("deqp_varyconst_allfeat_vs_62");
}

/// Refused for its thread-local array, not for a varying lane.
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn tmparr_loop() {
    mali_ref::assert_matches("deqp_varyconst_tmparr_loop");
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_varyconst_", &["allfeat_vs_88", "cond_comb_60"], &["allfeat_vs_62"]);
}
