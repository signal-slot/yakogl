// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2.functional.shaders.random.all_features.fragment.80 on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #11251, item
//! snir-snsq-f80). The old path refuses the program; the shader NIR path
//! compiles it to Mesa 26.2.1's words (tools/mali/testdata
//! `deqp_snsq_allf_f80.expect.json`).
//!
//! Its fragment shader reads `tan(atan(float(o)))`. GLSL puts the call of
//! `atan` before the statement in its `atan_retval`, and `tan`'s body
//! reads that one value in `sin` and in `cos`, so tree grafting leaves it
//! there. The translation made `atan`'s body inside the copy of `tan`'s
//! argument, after the statement's other operand `float(t) * s * ...`, and
//! the words differed from Mesa's at fs word 44 (the product's three
//! instructions before the atan sequence instead of after it, measured at
//! ac00a3906). b72bd1d9d (from_ir/call.rs `Tx::retval_args`: such a call
//! is its own statement first) gives Mesa's words; this pins them on the
//! product's route, as tools/mali/route.sh takes it
//! (`mali_ref::assert_matches`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsq_f80
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

/// random.all_features.fragment.80: both stages are Mesa's words.
#[test]
fn allf_f80() {
    mali_ref::assert_matches("deqp_snsq_allf_f80");
}
