// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The program of dEQP-GLES2 `shaders.random.all_features.fragment.55`
//! (program id 65804c487b7b5c4b of `tools/cts/deqp-es2-programs.sh`) and
//! its Mesa 26.2.1 reference `tools/mali/testdata/fs55` (plan #336, item
//! fs55-defect-fix). panic-sweep-2 found it the one dEQP-GLES2 program whose
//! fragment shader ended in `Defect(IrIndex)`.
//!
//! The cause: the shader is mediump and its colour is joined at 32 bits by a
//! flattened `if` (mod.rs's `select32` route), so a highp shader's selection
//! (`nir_fs::select_highp`) takes it. Its last statement,
//! `gl_FragColor = sqrt(sin(vec4(b, b, 1, a)))`, leaves an fp16 `sin` node;
//! that selection lowers no fp16 `sin`, `cos`, `log2`, `exp2` or `pow` (only
//! a refract chain's `pow` by a constant), and the node fell through to
//! `emit::emit_row`'s last arm, the defect. Mesa widens it to fp32
//! (`bi_lower_bit_size`). No reference draws that shape on this route, and
//! the old walks take no new shape (owner, 2026-12-20): the selection now
//! refuses it by name (`MaliError::Arithmetic`). Lowering it is a class of
//! the shader NIR path (issue #11251).
//! That path (`cfg(mali_snir)`, the default Mali build) now compiles the
//! pair byte-equal to Mesa's; the refusal is the old walks'
//! (`mali-old-walks`).
//!
//! The pair is the program's sources as dEQP-GLES2 hands them to the GL
//! (VK-GL-CTS 93bca01), verbatim; the reference was drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/fs55
//! --instrument shim` (the G610 drm-shim; the G310's words are the same,
//! `docs/notes/mali-g310-vs-g610.md`) and its `.nir.sha` with
//! `tools/mali/nir_refs.sh 'fs55*'`. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fs55::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The gap that refuses the pair on the old walks: `MaliError::Arithmetic`'s
/// message.
#[cfg(not(mali_snir))]
const GAP: &str = "Valhall: arithmetic other than +, -, * and a dot or matrix product";

/// The reference the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's.
const SNIR_LOWERED: &[&str] = &["fs55"];

/// Every `fs55*` reference compiles or is refused as a gap, never a
/// back-end defect or a panic (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let lowered: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    mali_ref::assert_contract("fs55", lowered, &[]);
}

/// The old walks refuse the pair by name at the fp16 `sin`, not
/// `Defect(IrIndex)`; old walks that compile it are printed with their
/// verdict, not a failure.
#[cfg(not(mali_snir))]
#[test]
fn refused_by_name() {
    mali_ref::assert_gap_or_compiles_ref("fs55", GAP);
}

/// The pair byte-equal to Mesa's words: the shader NIR path's; the old walks
/// refuse it (an fp16 transcendental on the `select32` route).
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: an fp16 sin on the select32 route (shader NIR class, issue #11251)"
)]
fn matches_mesa() {
    mali_ref::assert_matches("fs55");
}
