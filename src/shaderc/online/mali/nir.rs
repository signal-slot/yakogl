// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! A vertex shader as Mesa's NIR has it when instruction selection starts
//! (the program `BIFROST_MESA_DEBUG=shaders` prints first), for the shapes
//! this back end takes: scalar float arithmetic over attributes, uniforms
//! and constants.
//!
//! The front end's IR is walked in its order, which is the order of the
//! GLSL source as Mesa's GLSL front end emits it too, and each step Mesa
//! takes on the way is done here, by name:
//!
//! * `nir_lower_alu_width`: a vector operation becomes one scalar operation
//!   per lane, in lane order, where the vector one stood; a dot product
//!   becomes the product of its last lanes and a fused multiply-add per
//!   lane below it (measured: tools/mali/testdata/sel_u_vecmat);
//! * `nir_opt_constant_folding` and the algebraic rules these shapes meet
//!   (`x + 0.0`, `x * 1.0`, `x * 0.0` under GL's float controls,
//!   nir_opt_algebraic.py), at the instruction they fold;
//! * `nir_opt_cse`: an instruction equal to an earlier one (commutative
//!   operands in either order) is the earlier one;
//! * `nir_lower_viewport_transform` (nir_lower_viewport_transform.c:62-96)
//!   on the position, before its store;
//! * `pan_nir_lower_vs_outputs`: per output a `lea_buf_pan`, then one store
//!   per lane, at the end of the program;
//! * the late fusion (nir_opt_algebraic.py:3793-3816): `fadd(fmul(a, b),
//!   c)` becomes `ffma(a, b, c)` where the `fadd` stood, when every use of
//!   the product is an `fadd`; the commutative match takes the `fadd`'s
//!   first source first;
//! * `nir_opt_dce`, `nir_opt_shrink_vectors` (a load keeps the lanes up to
//!   the highest one read: measured on sel_u_zw and sel_u_yz);
//! * `nir_opt_move` (nir_opt_move.c), transcribed: each load moves to just
//!   before its first user, which is where `LD_ATTR` stands in the BIR.
//!
//! Constants are not instructions here (`load_const` moves too, but makes
//! no BIR). What the IR has that these steps do not cover is refused with
//! its own gap ([`MaliError`]).
//!
//! The files of `nir/` hold one concern each: the graph's types and state
//! ([`Nir`], types.rs and state.rs) and its methods by concern (cfg.rs,
//! peephole.rs, queries.rs, nodes.rs, alu_sized.rs); the vertex walk
//! (walk.rs) and the helpers it calls, by family (the 16-bit lanes, the
//! mask chains, the loops and `if`s); the passes after the walk.

use super::bir::{clamp, Cmpf, Swz, Sysval, MAX_BLOCKS};
/* the ALU ops the back half selects, defined in emit.rs */
pub use super::emit::Alu;
use super::fau;
use super::select::{self, generic_layout, VaryingAt, MAX_VARYINGS};
use super::{Defect, MaliError};
use crate::gl::consts::{
    GL_FLOAT_MAT2x3, GL_FLOAT_MAT2x4, GL_FLOAT_MAT3x2, GL_FLOAT_MAT3x4, GL_FLOAT_MAT4x2, GL_FLOAT_MAT4x3, GL_BOOL,
    GL_BOOL_VEC2, GL_BOOL_VEC3, GL_BOOL_VEC4, GL_FLOAT, GL_FLOAT_MAT2, GL_FLOAT_MAT3, GL_FLOAT_MAT4, GL_FLOAT_VEC2,
    GL_FLOAT_VEC3, GL_FLOAT_VEC4, GL_INT, GL_INT_VEC2, GL_INT_VEC3, GL_INT_VEC4, GL_UNSIGNED_INT, GL_UNSIGNED_INT_VEC2,
    GL_UNSIGNED_INT_VEC3, GL_UNSIGNED_INT_VEC4,
};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::fold;
use crate::shaderc::online::ir::{
    self, AluOp, IoKind, IoSlot, Module, Node as IrNode, Op as IrOp, Prec, ScalarType, TexDim, TexLod, ValueId,
};

mod alu16;
mod alu16u;
mod alu32;
mod alu_sized;
mod atan_vs;
mod bool_chain;
mod build;
mod ceilsign16;
mod cfg;
mod chain16;
mod chain_step;
mod class;
mod cmp16;
mod const_mat16;
mod consts;
mod dce;
mod div_clamp;
mod ffract16;
mod fma16;
mod forms;
mod fp16;
mod fuse;
mod ifs;
mod index_tree;
mod int_fold;
mod ir_dead;
mod kept;
mod kept_dwexits;
mod kept_end;
mod kept_head;
mod kept_whnest;
mod kernel16;
mod kernel_uni16;
mod kj;
mod ladder;
mod lanes16;
mod late_rules;
mod layout;
mod liveness;
mod mask_chain;
mod mask_tree;
mod members16;
mod model;
mod model_mixed;
mod narrowings;
mod nodes;
mod ops16;
mod opt_move;
mod peephole;
mod queries;
mod reduce;
mod registration;
mod shapes;
mod shrink;
mod state;
mod step_loops;
mod steps;
mod tex16;
mod trig;
mod types;
mod uniforms;
mod vectorize16;
mod walk;

use self::alu16::*;
use self::alu16u::*;
use self::alu32::vs_alu32;
use self::bool_chain::vs_reduction_inot_first;
pub use self::build::*;
use self::chain16::*;
use self::chain_step::*;
pub(super) use self::class::*;
use self::cmp16::*;
use self::const_mat16::vs_const_mat16;
pub(super) use self::consts::*;
pub use self::dce::*;
pub(super) use self::div_clamp::*;
use self::ffract16::*;
use self::fma16::{vs_is_refract16, vs_reflect16, vs_reflect16_ok, vs_refract16, vs_refract16_ok, vs_refract16_select};
use self::forms::{vs_form16, AluSite};
use self::fp16::*;
pub(super) use self::fuse::*;
use self::ifs::*;
use self::index_tree::vs_index_tree;
pub(super) use self::int_fold::*;
use self::ir_dead::*;
use self::kept::*;
use self::kept_end::*;
use self::kept_head::*;
use self::kernel16::vs_kernel16;
use self::kernel_uni16::vs_kernel_uniform16;
use self::kj::*;
pub(super) use self::ladder::*;
use self::lanes16::*;
pub(super) use self::late_rules::*;
pub(super) use self::layout::*;
pub(super) use self::liveness::*;
use self::mask_chain::*;
use self::mask_tree::*;
pub(super) use self::members16::*;
use self::model::*;
use self::model_mixed::*;
pub use self::narrowings::*;
use self::ops16::*;
pub(super) use self::opt_move::*;
use self::reduce::*;
pub use self::registration::*;
pub(super) use self::shapes::*;
use self::shrink::*;
pub use self::state::*;
use self::step_loops::*;
pub(super) use self::steps::*;
pub(super) use self::tex16::*;
pub(super) use self::trig::*;
pub use self::types::*;
pub use self::uniforms::*;
use self::vectorize16::*;
use self::walk::*;
