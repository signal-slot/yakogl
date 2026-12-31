// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `refract` with a uniform ratio on the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md; plan
//! #557 item refract-irindex), against the Mesa 26.2.1 drm-shim reference
//! `tools/mali/testdata/gm2_refrtex_5`, byte for byte.
//!
//! With a ratio that is not a constant the translation builds Mesa's own
//! body of `refract` (src/shaderc/online/nir/builtins/refract.rs): two
//! temporaries and an `if (k < 0.0)`, placed before the statement the call
//! is grafted into. That statement had made its look-up's sampler
//! `deref_var` already, so inserting the `if` split the start block there
//! and moved the body in front of it (cf_edit.rs `split_block_before_instr`,
//! as Mesa's). The translation still walked the initializers from the old
//! start block, missed the body's `const_temp`s and refused the program
//! with "an invariant of the pipeline did not hold (IrIndex)". The start
//! block now follows the split (from_ir/call.rs `Tx::split_head`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_refract_uniform
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;

/// `refract(normalize(-vp.xyz), normalize(vn), u)` with `u` a mediump
/// uniform, its `.st` a look-up's coordinate beside a look-up at a
/// varying: the product (the GL core's compile and link) gives Mesa's
/// words in every region.
#[test]
fn gm2_refrtex_5_refract_by_a_uniform_matches_its_reference() {
    mali_ref::assert_matches("gm2_refrtex_5");
}
