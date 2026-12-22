// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment shader on the shared program graph ([`Nir`]): the general
//! lowering's fragment stage (driver/docs/nanopc-t6-mali.md, "The general
//! lowering", S1). The shapes it takes, built as Mesa's
//! NIR has them, then selected through `bi_emit_alu`'s rows (emit.rs) and
//! Mesa's BIR passes (opt.rs):
//!
//! * the walk: each IR value as scalar lanes, the arithmetic as 16-bit
//!   nodes (the mediump lowering), the algebraic rules applied to a 16-bit
//!   lane pair (`bi_vectorize_filter` splits a mediump op into vec2s,
//!   bifrost_nir.c:1088, before the algebraic passes) ([`walk`]);
//! * the varyings: the lanes Mesa's link keeps (those read, or every
//!   lane of one a lowered tree converts, [`kept_whole`]), compacted from
//!   VAR0 in layout order (`compact_varyings`), each slot read loaded at
//!   its width where its first read stands ([`layout`]);
//! * the pairs: lanes `2p` and `2p + 1` of the colour as one two-lane node
//!   per operation (`nir_opt_vectorize` at the 16-bit width of two), the
//!   late fusion where the fadd stands, `fmul(a, 2.0)` as `fadd(a, a)`
//!   ([`pair`], [`late_rules`]);
//! * the selection: each load and its conversions, each two-lane operation
//!   as its row, every fneg and fabs as `FABSNEG` (the passes fold it into
//!   the users that take it, or make it an FADD), ATEST and BLEND
//!   ([`select`]).
//!
//! A highp shader ([`FsPrecision`]) is the vertex stage's form instead: its
//! arithmetic is scalar fp32 nodes (`bi_vectorize_filter` gives a 32-bit
//! op width 1, bifrost_nir.c:176-179) under the vertex stage's rules and
//! fusion (nir.rs), its loads stay fp32, its uniforms are the vertex
//! stage's fp32 loads of Mesa's packed block ([`uniform_load`], read as FAU
//! words by `bi_opt_push_ubo`, fau.rs), and only the colour is converted
//! to fp16 at its store ([`select_highp`]).
//!
//! A shape it does not take is refused with its own gap ([`MaliError`]).
//!
//! The files of `nir_fs/` hold one concern each: the walk's state ([`Fs`],
//! state.rs) and its methods by concern (fs_*.rs); the walk and its control
//! flow (walk*.rs); one instruction's arms by family (instr*.rs, tried in
//! [`walk_instr`]'s order); the layout, the pairs and the two selections.

use super::bir::{clamp, Cmpf, Dest, Idx, Ins, Op, Prog, RegFmt, Special, Src, Swz, VaryingName};
use super::emit::{self, Row};
use super::motion::{Moved, MAX_MOVED};
use super::nir::{self, Alu, Kind, Nir, NirNode, Val, IDIV_RCP_SCALE, MAX_LOCALS, MAX_NODES, MAX_VALUES};
use super::select::{
    alu, f16_exact, f16_rtne, generic_layout, preloads, split, UboLayout, VaryingAt, LOOP_CAP, MAX_VARYINGS,
};
use super::{Defect, FsGate, FsPrecision, MaliError};
use crate::gl::consts::{
    GL_BOOL, GL_BOOL_VEC2, GL_BOOL_VEC3, GL_BOOL_VEC4, GL_FLOAT, GL_INT, GL_INT_VEC2, GL_INT_VEC3, GL_INT_VEC4,
};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::ir::{self, AluOp, Es100Tex, IoKind, IoSlot, Module, Node};
use crate::shaderc::online::mesa_fold;

mod admitted;
mod asincos;
mod builtin_pair;
mod builtins;
/* matrix colour pairs Mesa computes a lane at a time (plan #494
 * fix-s3b-cf6m, S3b C-S3B-CF6M) */
mod cf6m_pairs;
/* a mat4 over a float whose swizzled column sums are the colour: the
 * sums Mesa leaves unfactored (S3b C-S3B-CF9B) */
mod cf9b_divcols;
mod colnode;
mod conversions;
/* TEX_MULTI's chain of look-ups through refract() (glmark2 refract fs 3fae) */
mod coord_chain;
mod coords16;
mod counter32;
/* a lone lane of a flattened early-return chain (glmark2 ideas fs 1aca) */
mod early_return;
/* a vector `exp2` of a varying read through a swizzle (c1 F-EXP2V) */
mod exp2_pair;
mod ffwd_pow;
mod fne_mixed;
/* the difference of a lane-and-constant word and a colour word's sum of
 * one, as Mesa draws them (plan #494 fix-c1-fobasic, c1 F-FO-OB, F-FO-MA) */
mod fo_basic;
/* an `ffma` of the `vec2` of two lanes second, split into its lanes (plan
 * #494 fix-c1-fofmab, c1 F-FO-FMAB) */
mod fo_fmab;
/* the `fneg` and `fabs` of a `vec2` of lanes in two words, per lane as
 * Mesa draws them (plan #494 fix-c1-fomods, c1 F-FO-SPLAT, F-FO-NEG,
 * F-FO-ABS) */
mod fo_mods;
mod fold;
mod fs_alu32;
mod fs_bool;
mod fs_int;
mod fs_io;
mod fs_node;
mod fs_reads;
/* a float `!=` lane the walk's `Fne` arm refused (plan #494 fix-fs-reduce) */
mod fs_reduce;
mod fs_rules;
mod fs_width;
mod fselect;
mod halfswap;
/* the fp16 swizzle forms of design-halfswap-rest's contracts C7 and C8 */
mod halfswap_rest;
mod instr;
mod instr_alu;
mod instr_arith;
mod instr_builtin;
mod instr_float;
mod instr_int;
mod instr_tex;
mod instr_uniform;
mod int_high;
mod lane_tree;
mod lanes;
mod layout;
mod leaves;
/* a `return` in a kept loop as Mesa's break plus flag (plan #494 fix-loop-return) */
mod loop_return;
mod mat_sum;
mod mates;
mod mixprec;
mod mod_floor;
mod multi_colour;
mod operands;
mod order;
mod pair_forms;
mod pairs;
mod passes;
/* texture2DProj of a computed coordinate (design-tex-proj) */
mod proj;
mod ret_chain;
mod select_highp;
mod selection;
mod sign32;
/* a lane of a vector `tan`'s `frcp` or a cross's `fneg` on lanes
 * `vector_mates` took apart (c1 F-TAN, F-CF11) */
mod split_lanes;
mod state;
/* the struct-member uniform words of contract F-FU1 */
mod struct_uniform;
/* dEQP's `ivecN(floor(a + 0.5)) == b` as a colour of booleans (cause U1 of
 * plan #494's forecast-s3de) */
mod swz_ivec;
mod trips;
mod types;
mod unfused;
mod uniforms;
mod vector16;
mod vectorise;
mod walk;
mod walk_if;
mod walk_loop;
mod walk_nodes;
mod wide_const;
mod words;

pub use self::admitted::*;
pub(super) use self::builtins::*;
pub use self::colnode::splat_words16;
use self::colnode::*;
use self::conversions::*;
use self::coord_chain::*;
pub use self::coords16::*;
use self::early_return::*;
pub(super) use self::fold::*;
pub use self::fselect::{fselect16, fselect16_order, fselect_alone, fselect_ints};
use self::instr::*;
use self::instr_alu::*;
use self::instr_arith::*;
use self::instr_builtin::*;
use self::instr_float::*;
use self::instr_int::*;
use self::instr_tex::*;
use self::instr_uniform::*;
use self::lane_tree::*;
use self::lanes::*;
pub use self::layout::*;
pub(super) use self::leaves::*;
use self::mat_sum::*;
use self::mates::*;
use self::multi_colour::*;
use self::operands::*;
pub use self::order::*;
use self::pair_forms::*;
pub use self::pairs::*;
use self::passes::*;
use self::proj::*;
use self::ret_chain::*;
pub use self::select_highp::*;
pub use self::selection::*;
use self::sign32::*;
pub use self::state::*;
pub use self::struct_uniform::*;
pub(super) use self::trips::*;
pub use self::types::*;
use self::unfused::crossed_pairs;
pub use self::uniforms::*;
pub use self::vector16::*;
use self::vectorise::*;
pub use self::walk::*;
use self::walk_if::*;
pub(super) use self::walk_loop::*;
use self::walk_nodes::*;
pub use self::wide_const::move_wide_constants;
pub use self::words::*;
