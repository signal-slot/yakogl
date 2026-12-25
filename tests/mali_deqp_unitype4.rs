// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
//!
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_unitype4_*` (plan #435, items
//! unitype4-refs and unitype4-lower): the two dEQP-GLES2 shapes of the
//! UNITYPE family that had no reference of their own.
//!
//! - `fs_other`: `shaders.random.basic_expression.combined.46`
//!   (`gl_FragColor = vec4(float(a), c - float(b), a, 0.5 * float(a))` of a
//!   mediump float uniform `a`, `c - b` the 1.0 the link folds from the
//!   vertex shader's constant varying). Byte-equal: the colour's first word
//!   is the uniform's half beside the pushed constant, `MKVEC.v2i16 r1,
//!   u2.w0.h0, u2.w1.h0` (nir_fs/vectorise.rs, the pair of a uniform's
//!   component then a constant as the colour's first word).
//! - `fs_struct_uniform`: `uniform_api.random.23` (a struct of structs with
//!   matrix, `bvec4`, `ivec4`, bool and sampler members, every leaf compared
//!   with constants; Mesa's fragment program is 1342 words). Refused before
//!   any lowering: the module is past the walk's tables (`nir/types.rs`
//!   `MAX_VALUES` and `MAX_LOCALS`, nir_fs/walk.rs `walk`'s first check).
//!   Its test is ignored and `refusals_pinned` asserts the refusal; a
//!   lowering removes the `ignore` and the pin together. The shader NIR
//!   path (`cfg(mali_snir)`, the default) takes the program and runs out
//!   of the product's scratch; the link reports that refusal (backend.rs
//!   `awaiting_refusal`), which the pin holds in that build.
//!
//! `fs_struct_uniform` was drawn with every struct member set
//! (`gl_ref.py --uniform-values`, `tools/mali/README-deqp_ref.md`), so it is
//! compared with the members' values ([`mali_ref::differences_members`]),
//! as `tests/mali_deqp_fclane3_uapi.rs` compares its references.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_unitype4
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// 10 words: `MOV.i32 r0, 0x0` (the product's `-0.0` addend, the third FAU
/// word of its instruction), `FMA.v2f16` of 0.5 and the uniform's half,
/// ATEST of the product, the two `MKVEC.v2i16` of the colour's words.
#[test]
fn fs_other() {
    mali_ref::assert_matches("deqp_unitype4_fs_other");
}

#[test]
#[ignore = "refused: the module is past the walk's value and local tables; pinned by refusals_pinned"]
fn fs_struct_uniform() {
    let name = "deqp_unitype4_fs_struct_uniform";
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// The ignored reference above and the refusal the compiler gives it now.
#[test]
fn refusals_pinned() {
    #[cfg(not(mali_snir))]
    let refused =
        "Valhall: a shader of more than 2048 IR values (or 1536 instructions before selection) is not lowered yet";
    #[cfg(mali_snir)]
    let refused = mali_ref::OUT_OF_SCRATCH;
    let moved = mali_ref::refusal_change("deqp_unitype4_fs_struct_uniform", refused);
    assert!(moved.is_none(), "{}", moved.unwrap_or_default());
}
