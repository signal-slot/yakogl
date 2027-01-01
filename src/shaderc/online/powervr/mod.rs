// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2024 Imagination Technologies Ltd.
// Derived from Mesa 26.2.1 src/imagination/pco/ (MIT).
// The upstream part stays under its licence (LICENSES/MIT.txt); our
// changes are Apache-2.0. See NOTICE.
//! The PowerVR Rogue USC half of the in-process shader compiler.
//!
//! The instruction set as data ([`isa_tables`], generated from Mesa's pco
//! declarations by `tools/pco-isa/`), a [`decode`]r that reads a USC binary
//! into instruction groups, an [`encode`]r that writes them back, and a
//! [`listing`] disassembler. The gate is in `roundtrip`: every one of the
//! 2,476 blobs of the PowerVR offline table decodes into instructions and
//! re-encodes byte for byte.
//!
//! The GPU the compiler targets first is the GC7000 ([`super::vivante`]);
//! this half stays as the reference and its round trip stays in the gate.
//!
//! Everything here but [`unroll`] and [`abi`] is in a `gpu-powervr` build
//! only. Those two are in every build of the compiler: the V3D and Mali code
//! generators unroll loops with [`unroll`] and place attributes with
//! [`abi::with_attrib_map`], and the front end's back-end glue
//! (`codegen.rs`) reads [`abi::matrix_columns`]. [`abi::assemble`], the
//! USC's `ShcShader` assembly, is PowerVR only.

/// The order the front end sums `m * v` in for this back end
/// ([`super::ir::MatOrder`]): the one the GC7000 corpus measured, kept for
/// the USC as it always was.
#[cfg(feature = "gpu-powervr")]
pub const MAT_TIMES_VEC_ORDER: super::ir::MatOrder = super::ir::MatOrder::HighestColumnFirst;

pub mod abi;
#[cfg(feature = "gpu-powervr")]
pub mod alloc;
#[cfg(feature = "gpu-powervr")]
pub mod assemble;
#[cfg(feature = "gpu-powervr")]
pub mod blend;
#[cfg(feature = "gpu-powervr")]
pub mod builtins;
#[cfg(feature = "gpu-powervr")]
pub mod cf;
#[cfg(feature = "gpu-powervr")]
pub mod chain;
#[cfg(feature = "gpu-powervr")]
pub mod dead_lanes;
#[cfg(feature = "gpu-powervr")]
pub mod decode;
#[cfg(feature = "gpu-powervr")]
pub mod encode;
#[cfg(feature = "gpu-powervr")]
pub mod fb_load;
#[cfg(all(feature = "gpu-powervr", feature = "pvr-fetch-gang"))]
pub mod fetch_gang;
#[cfg(feature = "gpu-powervr")]
pub mod fragment;
#[cfg(feature = "gpu-powervr")]
pub mod instr;
#[cfg(feature = "gpu-powervr")]
pub mod isa;
#[cfg(feature = "gpu-powervr")]
#[rustfmt::skip]
pub mod isa_tables;
#[cfg(feature = "gpu-powervr")]
pub mod legalise;
#[cfg(feature = "gpu-powervr")]
pub mod listing;
#[cfg(feature = "gpu-powervr")]
pub mod ms_load;
#[cfg(feature = "gpu-powervr")]
pub mod operands;
#[cfg(feature = "gpu-powervr")]
pub mod pack;
#[cfg(feature = "gpu-powervr")]
pub mod prepare;
#[cfg(feature = "gpu-powervr")]
pub mod scalar_share;
#[cfg(feature = "gpu-powervr")]
pub mod sel;
#[cfg(feature = "gpu-powervr")]
pub mod select;
#[cfg(feature = "gpu-powervr")]
pub mod shapes;
#[cfg(feature = "gpu-powervr")]
pub mod ubo_rows;
mod uniform_exits;
pub mod unroll;
#[cfg(feature = "gpu-powervr")]
pub mod verify;
/* The round trip and the default audit both read the offline table. */
#[cfg(all(test, feature = "gpu-powervr", not(feature = "no-shader-table")))]
mod roundtrip;
