// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 `shaders.loops.while_dynamic_iterations.sequence_{fragment,vertex}`
//! against a freshly drawn Mesa 26.2.1 reference (plan #494, item
//! pin-whdyn-seq; contract PIN-WHDYN-SEQ of tipmeasure-s3c).
//!
//! The pair is two `while (i++ < one*N)` loops in sequence (`ui_two`, then
//! `ui_six`, the second skipping one iteration), `one` from a varying
//! (fragment case) or an attribute (vertex case). The sources are the
//! generator's text (es2fShaderLoopTests.cpp, LOOPCASE_SEQUENCE, dynamic
//! count), drawn with `tools/mali/deqp_ref.sh --instrument shim` as
//! `tools/mali/testdata/deqp_pin_whdyn_seq_{fs,vs}`.
//!
//! At the tip both pairs compile, so there is no refusal to pin. They are
//! not byte-equal: the kept loops carry the compiler's deliberate loop cap
//! (see `tests/mali_deqp_d/mali_deqp_loops.rs`), which the shared compare does not edit.
//! The contract is that each pair keeps compiling; one that becomes
//! byte-equal is an improvement (printed, not a failure), and every other
//! reference with the prefix compiles or is refused as a gap.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_pin_whdyn_seq
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Both pairs compile (no refusal), differing from Mesa's words by the
/// loop cap.
#[test]
fn sequence_pairs_compile() {
    mali_ref::assert_contract("deqp_pin_whdyn_seq_", &[], &["fs", "vs"]);
}
