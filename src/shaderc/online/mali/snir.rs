// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's part of the shader NIR path: the Panfrost passes, the Mali's
//! pass pipeline, the selection to the Mali's instructions and the
//! product's compile.
//!
//! The shader NIR itself (Mesa's NIR, its builder, `from_ir` and the
//! generic passes) is the crate `yakogl-shaderc-nir`,
//! [`crate::shaderc::online::nir`]. This module re-exports all of it, so
//! that the files here name a pass or a type of the shader NIR as
//! `super::...`, as Panfrost's files name nir.h's.
//!
//! The design is docs/notes/mali-shader-nir.md.

pub use crate::shaderc::online::nir::*;

#[cfg(all(test, feature = "host-test"))]
mod bifrost_tri_tests;
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub mod blend_bifrost;
#[cfg(all(test, feature = "host-test"))]
mod blend_bifrost_tests;
#[cfg(all(test, feature = "host-test"))]
mod builtin_order_tests;
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub mod compile_bifrost;
#[cfg(all(test, feature = "host-test"))]
mod compile_bifrost_tests;
#[cfg(test)]
mod deqp_measure_tests;
#[cfg(test)]
mod from_ir_call_tests;
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
mod linked;
pub mod loop_cap;
pub mod pan_lower_tex;
pub mod pipeline;
#[cfg(test)]
mod pipeline_tests;
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub mod preload_bifrost;
#[cfg(all(test, feature = "host-test"))]
mod preload_bifrost_tests;
#[cfg(any(feature = "host-test", mali_snir))]
pub mod product;
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub mod product_bifrost;
#[cfg(all(test, feature = "host-test"))]
mod product_bifrost_tests;
pub mod rows;
pub mod rules_bifrost;
pub mod rules_bool_bitwise;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod search_tests;
pub mod select;
#[cfg(test)]
mod select_alu_tests;
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub mod select_bifrost;
#[cfg(test)]
mod select_tests;
#[cfg(test)]
mod uniform_index_tests;

/// `bifrost_nir_lower_algebraic_late` (bifrost_nir_algebraic.py): Mesa's
/// algebraic pass driver on the Bifrost table (rules_bifrost.rs).
pub fn bifrost_nir_lower_algebraic_late(sh: &mut Shader) -> Result<bool, search::SearchError> {
    search::nir_algebraic_impl(sh, &rules_bifrost::BIFROST)
}

/// `bifrost_nir_opt_boolean_bitwise` (bifrost_nir_algebraic.py
/// `opt_bool_bitwise`): the pass `bi_optimize_late` runs below arch 9
/// (bifrost_nir.c:346-348), on its table (rules_bool_bitwise.rs).
pub fn bifrost_nir_opt_boolean_bitwise(sh: &mut Shader) -> Result<bool, search::SearchError> {
    search::nir_algebraic_impl(sh, &rules_bool_bitwise::BOOL_BITWISE)
}
