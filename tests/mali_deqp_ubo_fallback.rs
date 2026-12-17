// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 on the
//! vertex shaders of dEQP-GLES2 `functional.light_amount.*` whose uniforms
//! do not fit the FAU's 128 words (plan #494, item ubo-ldpka). Mesa's
//! `bi_pick_ubo` stops pushing at the first load that no longer fits, and
//! every load from there on stays an `LD_PKA` from uniform buffer 0
//! (bi_opt_push_ubo.c:120-147, :183-186); so does the compiler's
//! (`src/shaderc/online/mali/fau.rs` `push_ubo`, `keep_loads`), where it
//! refused before (`MaliError::UboFallback`, "a uniform past the FAU's 128
//! words").
//!
//! * `light10omni`: `tools/mali/testdata/deqp_newtext_ubo_light_10omni`
//!   (`light_amount.10omni`). The varying program loads
//!   `u_modelviewMatrix[3].xyz` (`LD_PKA.i96` at byte 0x210) and
//!   `u_normalMatrix`'s nine words (`.i128` at 0x260 and 0x270, `.i32` at
//!   0x280); the first two offsets take the FAU's last two words, the other
//!   two are `IADD_IMM.i32`.
//! * `light16dir`: `deqp_newtext_ubo_light_16dir` (`light_amount.16dir`).
//!   `u_normalMatrix`'s first four words are pushed; `.i128` at 0x350 and
//!   `.i32` at 0x360 are loaded.
//!
//! Both references were drawn with `tools/mali/deqp_ref.sh --instrument
//! shim` (Mesa's GLSL path on the G610 drm-shim, `--uniform-values`: the
//! struct members' FAU words are gl_ref.py's values). The pan_shc reference
//! of the same 10omni pair, `deqp_rest2_fau_light10omni`, is not compared:
//! pan_shc's SPIR-V path sums a matrix product from the last column
//! (`tools/mali/README-pan_shc.md`, "Known gaps", mat-order), so its FMA
//! chains, and with them the order of the loads and of their offsets in
//! the FAU, are not the GL driver's. `tests/mali_ref` does the compare;
//! `tests/mali_deqp_newtext.rs` and `tests/mali_deqp_intval5.rs` hold the
//! other three references of the family (12omni, 14omni, 0 + 16 lights).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_ubo_fallback
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The pair of reference `name` compiles and is byte-equal to its
/// expect.json in every region, the struct members' FAU words included.
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `light_amount.10omni`: four loads stay in the uniform buffer.
#[test]
fn light10omni() {
    assert_matches("deqp_newtext_ubo_light_10omni");
}

/// `light_amount.16dir`: two loads stay in the uniform buffer.
#[test]
fn light16dir() {
    assert_matches("deqp_newtext_ubo_light_16dir");
}
