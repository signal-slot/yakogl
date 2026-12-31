// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2021 Google
// SPDX-FileCopyrightText: 2015 Red Hat
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_inline_helpers.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_control_flow.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_clone.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_dead_cf.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_dominance.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c, nir_print.c,
//    nir_control_flow.c, nir_dominance.c, nir_lower_io.c, nir_gather_types.c, nir_search.c,
//    nir_intrinsics.py)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir.h, nir_opcodes.py, nir_opt_dead_cf.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom and Copyright (C) 2021 Google
//    (nir_builder.c)
// Upstream-Copyright: Copyright (C) 2015, 2018 Red Hat (shader_enums.c, nir_intrinsics.py,
//    nir_clone.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The shader NIR: Mesa's NIR data structure, in the scratch arena.
//!
//! The design is docs/notes/mali-shader-nir.md, section 2.2. This is the
//! structure every later step of that note builds on: SSA defs with a bit
//! size and a component count, sources linked into their def's use list,
//! instructions in blocks, blocks in a control-flow tree, variables, and a
//! builder. The words the back end emits depend on the order of use lists
//! (nir_search, copy_prop, the vectoriser and `opt_move` walk them), so the
//! lists are intrusive doubly linked lists kept in Mesa's order:
//!
//! - inserting an instruction appends each of its sources, in source order,
//!   at the tail of its def's list (`add_defs_uses`, nir.c:1258-1262,
//!   `add_use_cb` :1231-1238), then numbers its def (`ssa_alloc++`,
//!   :1241-1256);
//! - rewriting a source unlinks it and appends it at the tail of the new
//!   def's list (`nir_src_rewrite`, nir.h:4873-4880);
//! - rewriting all uses walks the old list in order, `if` uses included, so
//!   they arrive at the new list's tail in the old order
//!   (`nir_def_rewrite_uses`, nir.c:1739-1745);
//! - removing an instruction unlinks its sources (`nir_instr_remove_v`,
//!   nir.c:1363-1376); its def keeps its index.
//!
//! The crate's rules hold (arena.rs): no heap, indices instead of pointers,
//! and running out of scratch is a refusal ([`MaliError::OutOfScratch`]).
//! The ids are `u32` indices into the [`Shader`]'s arena vectors; `NONE`
//! is Mesa's NULL. Nothing is freed: a removed instruction stays in its
//! vector, unlinked, as a `nir_instr_remove` without `nir_instr_free`.
//!
//! The control-flow editing of nir_control_flow.c is here as far as a
//! builder needs it: splitting a block, inserting an `if` or a loop, and
//! inserting a `break` or a jump out of the function
//! (`nir_handle_add_jump`). Removing control flow, a loop's continue
//! construct, `continue`, `goto` and inserting a block are not, and are
//! refused ([`MaliError::ControlFlow`]).
//! The opcode and intrinsic tables ([`opcodes`], [`intrinsics`]) are
//! generated from Mesa's Python by tools/mali/gen_nir_tables.py.
// A `gpu-mali` build takes this crate whatever its path. With `mali-old-walks`
// and no `host-test` nothing runs the shader NIR, and yakogl-shaderc leaves
// out what this module reads of the front end (`glsl::passes_nir`).
#![cfg(any(test, feature = "host-test", mali_snir))]

pub mod builtins;
#[cfg(test)]
mod cf_tests;
pub mod clone;
pub mod deref;
pub mod divergence_analysis;
pub mod fold;
mod fold_helpers;
pub mod fold_libm;
#[cfg(test)]
mod fold_tests;
pub mod fp_class;
#[cfg(test)]
mod fp_class_tests;
pub mod from_ir;
#[cfg(test)]
mod from_ir_aggregates_tests;
#[cfg(test)]
mod from_ir_alu_tests;
#[cfg(test)]
mod from_ir_builtin_call_tests;
#[cfg(test)]
mod from_ir_builtinconst_tests;
#[cfg(test)]
mod from_ir_cf_tests;
#[cfg(test)]
mod from_ir_glsl_ir_tests;
#[cfg(test)]
mod from_ir_int_bool_tests;
#[cfg(test)]
mod from_ir_io_precision_tests;
#[cfg(test)]
mod from_ir_join2_tests;
#[cfg(test)]
mod from_ir_join_tests;
#[cfg(test)]
mod from_ir_link_tests;
#[cfg(test)]
mod from_ir_locals_tests;
#[cfg(test)]
mod from_ir_precision_tests;
#[cfg(test)]
mod from_ir_statements_tests;
// Test support the Mali code generator's tests read too: a `host-test`
// build compiles it, its tests only in this crate's own.
#[cfg(any(test, feature = "host-test"))]
#[cfg_attr(not(test), allow(unused))]
#[doc(hidden)]
pub mod from_ir_tests;
#[cfg(test)]
mod from_ir_tex_tests;
#[cfg(test)]
mod from_ir_uniforms_tests;
pub mod glsl_const;
mod glsl_const_builtins;
#[cfg(test)]
mod glsl_const_tests;
pub mod intrinsics;
pub mod io_fs;
#[cfg(test)]
mod io_fs_tests;
pub mod io_link;
pub mod io_offset;
pub mod io_vs;
#[cfg(test)]
mod io_vs_tests;
pub mod lcssa;
pub mod link_uniforms;
pub mod link_varyings;
// Test support the Mali code generator's tests read too: a `host-test`
// build compiles it, its tests only in this crate's own.
#[cfg(any(test, feature = "host-test"))]
#[cfg_attr(not(test), allow(unused))]
#[doc(hidden)]
pub mod link_varyings_tests;
pub mod loop_analyze;
#[cfg(test)]
mod loop_tests;
pub mod lower_alu;
pub mod lower_alu_width;
pub mod lower_bit_size;
pub mod lower_explicit_io;
pub mod lower_flrp;
pub mod lower_frag_coord;
pub mod lower_idiv;
pub mod lower_indirect_derefs;
#[cfg(test)]
mod lower_indirect_derefs_tests;
pub mod lower_load_const_to_scalar;
pub mod lower_mediump_io;
pub mod lower_packed_varyings;
#[cfg(test)]
mod lower_packed_varyings_tests;
pub mod lower_phis_to_scalar;
pub mod lower_samplers;
pub mod lower_system_values;
pub mod lower_tex;
pub mod lower_undef_to_zero;
pub mod lower_var_copies;
pub mod lower_vars_to_ssa;
pub mod lower_wpos_ytransform;
#[cfg(test)]
mod lower_wpos_ytransform_tests;
pub mod nir_builder;
pub mod opcodes;
pub mod opt_combine_stores;
#[cfg(test)]
mod opt_combine_stores_tests;
pub mod opt_constant_folding;
pub mod opt_copy_prop;
pub mod opt_copy_prop_vars;
pub mod opt_cse;
pub mod opt_dce;
pub mod opt_dead_cf;
pub mod opt_dead_write_vars;
pub mod opt_find_array_copies;
pub mod opt_idiv_const;
pub mod opt_if;
pub mod opt_load_store_vectorize;
pub mod opt_loop;
pub mod opt_loop_unroll;
pub mod opt_move;
pub mod opt_move_to_top;
pub mod opt_peephole_select;
pub mod opt_phi_precision;
pub mod opt_phi_to_bool;
pub mod opt_remove_phis;
pub mod opt_shrink_vectors;
pub mod opt_sink;
pub mod opt_undef;
pub mod opt_varyings;
pub mod opt_vectorize;
mod order;
#[cfg(test)]
mod phi_to_bool_tests;
// Test support the Mali code generator's tests read too: a `host-test`
// build compiles it, its tests only in this crate's own.
#[cfg(any(test, feature = "host-test"))]
#[cfg_attr(not(test), allow(unused))]
#[doc(hidden)]
pub mod parse;
pub mod print;
pub mod range_analysis;
pub mod regs;
pub mod remove_dead_variables;
pub mod rules;
pub mod rules_late;
pub mod rules_opt;
pub mod scope;
pub mod search;
mod shader;
#[cfg(test)]
mod size_tests;
pub mod split_vars;
#[cfg(test)]
mod split_vars_tests;
#[cfg(test)]
mod tables_tests;
// Test support the Mali code generator's tests read too: a `host-test`
// build compiles it, its tests only in this crate's own.
#[cfg(any(test, feature = "host-test"))]
#[cfg_attr(not(test), allow(unused))]
#[doc(hidden)]
pub mod tests;
#[cfg(all(feature = "host-test", not(target_os = "none")))]
mod validate;
#[cfg(test)]
mod validate_tests;
#[cfg(test)]
mod vars_tests;

/// The check a hosted `host-test` build makes (validate.rs): none here.
#[cfg(not(all(feature = "host-test", not(target_os = "none"))))]
impl Shader<'_, '_> {
    #[inline(always)]
    pub fn validate(&self, _after: &str) {}
}

pub use intrinsics::{NirIndex, NirIndexInfo, NirIntrinsic, NirIntrinsicInfo, MAX_CONST_INDEX};
pub use opcodes::{alu_type, fp, NirOp, NirOpInfo, REACHABLE};
pub use shader::{compact_linked, Rows};

use super::MaliError;
use crate::shaderc::online::arena::{AVec, Arena, ArenaError, ChunkVec};

macro_rules! id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
        pub struct $name(pub u32);

        impl $name {
            /// Mesa's NULL.
            pub const NONE: $name = $name(u32::MAX);

            pub fn is_none(self) -> bool {
                self.0 == u32::MAX
            }

            fn ix(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id!(
    /// A `nir_def`.
    DefId
);
id!(
    /// A `nir_instr`.
    InstrId
);
id!(
    /// A `nir_src` (an instruction's source or an `if` condition).
    SrcId
);
id!(
    /// A `nir_block`.
    BlockId
);
id!(
    /// A `nir_cf_node` (a block, an `if` or a loop).
    CfId
);
id!(
    /// A `nir_variable`.
    VarId
);

fn oos(_: ArenaError) -> MaliError {
    MaliError::OutOfScratch
}

/// `nir_alu_type` (nir_defines.h:131-160): a base type ORed with a bit size.
/// The generated tables hold it as a bare `u8` ([`alu_type`]); this wraps it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AluType(pub u8);

impl AluType {
    pub const INVALID: AluType = AluType(alu_type::INVALID);
    pub const INT: AluType = AluType(alu_type::INT);
    pub const UINT: AluType = AluType(alu_type::UINT);
    pub const BOOL: AluType = AluType(alu_type::BOOL);
    pub const FLOAT: AluType = AluType(alu_type::FLOAT);
    pub const BOOL1: AluType = AluType(alu_type::BOOL | 1);
    pub const INT32: AluType = AluType(alu_type::INT | 32);
    pub const UINT32: AluType = AluType(alu_type::UINT | 32);
    pub const UINT64: AluType = AluType(alu_type::UINT | 64);
    pub const FLOAT16: AluType = AluType(alu_type::FLOAT | 16);
    pub const FLOAT32: AluType = AluType(alu_type::FLOAT | 32);

    /// `nir_alu_type_get_base_type` (`NIR_ALU_TYPE_BASE_TYPE_MASK`).
    pub fn base(self) -> AluType {
        AluType(self.0 & alu_type::BASE_TYPE_MASK)
    }

    /// `nir_alu_type_get_type_size` (`NIR_ALU_TYPE_SIZE_MASK`); 0 unsized.
    pub fn size(self) -> u8 {
        self.0 & alu_type::SIZE_MASK
    }
}

/// `nir_op_vec` (nir.c:3231-3246): the opcode that gathers `n` scalars
/// (`mov` for one); `None` for a count NIR has no vector of.
pub fn op_vec(n: u32) -> Option<NirOp> {
    Some(match n {
        1 => NirOp::Mov,
        2 => NirOp::Vec2,
        3 => NirOp::Vec3,
        4 => NirOp::Vec4,
        5 => NirOp::Vec5,
        8 => NirOp::Vec8,
        16 => NirOp::Vec16,
        _ => return None,
    })
}

/// `nir_op_is_vec` (nir.c:3248-3262).
pub fn op_is_vec(op: NirOp) -> bool {
    matches!(op, NirOp::Vec2 | NirOp::Vec3 | NirOp::Vec4 | NirOp::Vec5 | NirOp::Vec8 | NirOp::Vec16)
}

/// Why a ported pass stopped: every pass of `snir/` returns it.
///
/// A shape the pass does not port is [`PassError::Refused`], named by the
/// pass (Mesa's function name) and the shape, never a different result
/// (docs/notes/mali-shader-nir.md, section 0, item 8). A core error (out of
/// scratch, an opcode outside [`REACHABLE`], a defect) passes through as
/// [`PassError::Mali`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PassError {
    Refused { pass: &'static str, shape: &'static str },
    Mali(MaliError),
}

impl From<MaliError> for PassError {
    fn from(e: MaliError) -> PassError {
        PassError::Mali(e)
    }
}

/// `nir_metadata` bits (nir.h:3795-3880) that the core clears.
pub mod metadata {
    pub const NONE: u32 = 0;
    pub const BLOCK_INDEX: u32 = 0x1;
    pub const DOMINANCE: u32 = 0x2;
    pub const LIVE_DEFS: u32 = 0x4;
    pub const LOOP_ANALYSIS: u32 = 0x10;
    pub const INSTR_INDEX: u32 = 0x20;
    pub const DIVERGENCE: u32 = 0x40;
    pub const DOMINANCE_LCA: u32 = 0x80;
    /// `nir_metadata_control_flow` (nir.h:3894-3896).
    pub const CONTROL_FLOW: u32 = BLOCK_INDEX | DOMINANCE | DOMINANCE_LCA;
}

/// `nir_variable_mode` bits (nir_defines.h:60-100) of the modes ES 2
/// shaders have.
pub mod mode {
    pub const SYSTEM_VALUE: u32 = 1 << 0;
    pub const UNIFORM: u32 = 1 << 1;
    pub const SHADER_IN: u32 = 1 << 2;
    pub const SHADER_OUT: u32 = 1 << 3;
    pub const MEM_UBO: u32 = 1 << 7;
    pub const SHADER_TEMP: u32 = 1 << 22;
    pub const FUNCTION_TEMP: u32 = 1 << 23;
}

/// `mesa_shader_stage`, the stages an ES 2 program has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Vertex,
    Fragment,
}

/// The def table's chunks hold `1 << DEF_CHUNK_SHIFT` entries
/// ([`ChunkVec`]): 10,240 bytes. A shader of fewer defs has the table in
/// one buffer that doubles, as before the table had chunks; a larger one
/// grows by a chunk, and holds at most one chunk's room it does not use.
const DEF_CHUNK_SHIFT: u32 = 9;

/// The source table's chunks hold `1 << SRC_CHUNK_SHIFT` entries: 14,336
/// bytes, and what [`DEF_CHUNK_SHIFT`] says of the def table holds for it.
/// An instruction's sources are consecutive entries (`Shader::instr_src`)
/// that are read one by one, never as a slice, so a run may lie across two
/// chunks.
const SRC_CHUNK_SHIFT: u32 = 9;

/// The variable table's chunks hold `1 << VAR_CHUNK_SHIFT` entries: 6,144
/// bytes, and what [`DEF_CHUNK_SHIFT`] says of the def table holds for it.
/// A translation has far fewer variables than defs, so its chunks are the
/// smaller ones.
const VAR_CHUNK_SHIFT: u32 = 7;

/// The block table's chunks hold `1 << BLOCK_CHUNK_SHIFT` entries: 3,328
/// bytes, and what [`DEF_CHUNK_SHIFT`] says of the def table holds for it.
/// Most shaders have a few blocks only, in a first chunk that is a buffer
/// of their size.
const BLOCK_CHUNK_SHIFT: u32 = 6;

/// The control-flow node table's chunks hold `1 << CF_CHUNK_SHIFT` entries:
/// 2,304 bytes, as the block table's ([`BLOCK_CHUNK_SHIFT`]).
const CF_CHUNK_SHIFT: u32 = 6;

/// The pool of the load_consts' values has chunks of
/// `1 << CONST_CHUNK_SHIFT` entries: 1,024 bytes. A load_const's values (16
/// at most) are read as a slice (`Shader::const_values`), so they lie in
/// one chunk: a run that the rest of the last chunk does not hold starts
/// the next one (`ChunkVec::push_run`), and the entries it skips stay
/// unused.
const CONST_CHUNK_SHIFT: u32 = 7;

/// The pool of the intrinsics' `const_index` slots has chunks of
/// `1 << IX_CHUNK_SHIFT` entries: 4,096 bytes. An intrinsic's slots
/// ([`MAX_CONST_INDEX`] at most) are read as a slice
/// (`Shader::const_indices`) and lie in one chunk, as a load_const's values
/// do ([`CONST_CHUNK_SHIFT`]); the sweep keeps them so when it moves them.
const IX_CHUNK_SHIFT: u32 = 10;

/// A `nir_def`. `index` is given when its instruction is inserted, from
/// [`Shader::ssa_alloc`], and kept when it is removed (nir.c:1241-1256).
#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub instr: InstrId,
    pub index: u32,
    pub comps: u8,
    /// 1, 8, 16, 32 or 64; booleans are 1 (M2).
    pub bits: u8,
    pub divergent: bool,
    /// `nir_def::loop_invariant` (nir.h:1074-1079): set by the divergence
    /// analysis for a def in a loop that does not change between
    /// iterations.
    pub loop_invariant: bool,
    first_use: SrcId,
    last_use: SrcId,
}

/// What reads a source: an instruction, or an `if` as its condition.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Parent {
    Instr(InstrId),
    If(CfId),
}

/// A `nir_src` as a pass reads it ([`Shader::src`]), with the fields of
/// the structures that wrap it: an ALU source's swizzle (`nir_alu_src`), a
/// phi source's predecessor (`nir_phi_src`), a texture source's type
/// (`nir_tex_src`). The shader keeps it packed ([`SrcCell`]); a pass
/// changes the three fields through [`Shader::set_src_swizzle`] and
/// [`Shader::set_src_pred`].
#[derive(Clone, Copy, Debug)]
pub struct Src {
    def: DefId,
    parent: Parent,
    /// Whether the source is in its def's use list.
    linked: bool,
    /// The next source of the same parent, in `nir_foreach_src` order.
    next_src: SrcId,
    pub swizzle: [u8; 16],
    pub pred: BlockId,
    pub tex_src_type: TexSrcType,
}

/// A `nir_src` as the shader keeps it, 28 bytes where the unpacked
/// [`Src`] took 48 (docs/notes/mali-shader-nir.md, "The scratch arena":
/// the source table is the largest of a translated shader).
///
/// `parent` holds the parent's index in its low 28 bits and three marks
/// above them: the parent is an `if` ([`SrcCell::IF`]), the source is in
/// its def's use list ([`SrcCell::LINKED`]), and what `extra` holds. Mesa
/// keeps a swizzle on an ALU's source only, a predecessor on a phi's and a
/// type on a texture's (`nir_alu_src`, `nir_phi_src`, `nir_tex_src` each
/// wrap a `nir_src`), so `extra` is one of: nothing (the identity swizzle,
/// no predecessor, no type), the swizzle's 16 channels of 4 bits each, or
/// the predecessor and the type. A source that would need a swizzle other
/// than the identity beside a predecessor or a type does not exist in
/// NIR, and the setters refuse it.
#[derive(Clone, Copy, Debug)]
struct SrcCell {
    def: DefId,
    parent: u32,
    prev_use: SrcId,
    next_use: SrcId,
    next_src: SrcId,
    extra: [u32; 2],
}

impl SrcCell {
    /// The most parents (instructions, or `if`s) a source can name.
    const PARENTS: u32 = 1 << 28;
    const PARENT_MASK: u32 = Self::PARENTS - 1;
    const IF: u32 = 1 << 28;
    const LINKED: u32 = 1 << 29;
    const EXTRA_MASK: u32 = 3 << 30;
    /// `extra` is unused: the identity swizzle, no predecessor, no type.
    const PLAIN: u32 = 0;
    /// `extra` is the swizzle, channel `c` in bits `4 * c` of the 64.
    const SWIZZLE: u32 = 1 << 30;
    /// `extra[0]` is the predecessor block, `extra[1]` the texture
    /// source's type ([`TEX_SRC_TYPES`]' index).
    const PHI_TEX: u32 = 2 << 30;

    /// A source of `parent` reading `def`, in no list: `None` for a parent
    /// whose index does not fit.
    fn new(def: DefId, parent: Parent) -> Option<SrcCell> {
        let mut c = SrcCell {
            def,
            parent: 0,
            prev_use: SrcId::NONE,
            next_use: SrcId::NONE,
            next_src: SrcId::NONE,
            extra: [0; 2],
        };
        c.set_parent(parent).then_some(c)
    }

    fn parent(&self) -> Parent {
        let at = self.parent & Self::PARENT_MASK;
        /* Mesa's NULL is all ones at either width */
        let at = if at == Self::PARENT_MASK { u32::MAX } else { at };
        if self.parent & Self::IF != 0 {
            Parent::If(CfId(at))
        } else {
            Parent::Instr(InstrId(at))
        }
    }

    /// `false`, and nothing changes, when the parent's index does not fit.
    fn set_parent(&mut self, p: Parent) -> bool {
        let (at, is_if) = match p {
            Parent::Instr(i) => (i.0, 0),
            Parent::If(c) => (c.0, Self::IF),
        };
        let at = match at {
            u32::MAX => Self::PARENT_MASK,
            at if at < Self::PARENT_MASK => at,
            _ => return false,
        };
        self.parent = (self.parent & (Self::LINKED | Self::EXTRA_MASK)) | is_if | at;
        true
    }

    fn is_if(&self) -> bool {
        self.parent & Self::IF != 0
    }

    fn linked(&self) -> bool {
        self.parent & Self::LINKED != 0
    }

    fn set_linked(&mut self, linked: bool) {
        self.parent = (self.parent & !Self::LINKED) | if linked { Self::LINKED } else { 0 };
    }

    fn holds(&self) -> u32 {
        self.parent & Self::EXTRA_MASK
    }

    fn hold(&mut self, what: u32, extra: [u32; 2]) {
        self.parent = (self.parent & !Self::EXTRA_MASK) | what;
        self.extra = extra;
    }

    fn swizzle(&self) -> [u8; 16] {
        if self.holds() != Self::SWIZZLE {
            return IDENTITY;
        }
        let bits = self.extra[0] as u64 | (self.extra[1] as u64) << 32;
        let mut swz = [0u8; 16];
        for (c, s) in swz.iter_mut().enumerate() {
            *s = (bits >> (4 * c)) as u8 & 0xf;
        }
        swz
    }

    /// `swizzle()[c]`, without unpacking the other fifteen.
    #[inline]
    fn channel(&self, c: usize) -> u8 {
        assert!(c < 16);
        if self.holds() != Self::SWIZZLE {
            return c as u8;
        }
        (self.extra[c / 8] >> (4 * (c % 8))) as u8 & 0xf
    }

    fn pred(&self) -> BlockId {
        if self.holds() == Self::PHI_TEX {
            BlockId(self.extra[0])
        } else {
            BlockId::NONE
        }
    }

    fn tex_src_type(&self) -> TexSrcType {
        if self.holds() == Self::PHI_TEX {
            TEX_SRC_TYPES[self.extra[1] as usize]
        } else {
            TexSrcType::None
        }
    }

    /// `false`, and nothing changes, for a channel NIR has no component
    /// for (16 and up), or a swizzle other than the identity on a source
    /// with a predecessor or a type.
    fn set_swizzle(&mut self, swz: [u8; 16]) -> bool {
        if swz == IDENTITY {
            if self.holds() == Self::SWIZZLE {
                self.hold(Self::PLAIN, [0; 2]);
            }
            return true;
        }
        if swz.iter().any(|&c| c > 0xf) {
            return false;
        }
        if self.holds() == Self::PHI_TEX && (self.extra[0] != u32::MAX || self.extra[1] != 0) {
            return false;
        }
        let bits = swz.iter().enumerate().fold(0u64, |b, (c, &s)| b | (s as u64) << (4 * c));
        self.hold(Self::SWIZZLE, [bits as u32, (bits >> 32) as u32]);
        true
    }

    /// The predecessor and the type together, as [`SrcCell::set_swizzle`].
    fn set_pred_tex(&mut self, pred: BlockId, t: TexSrcType) -> bool {
        if pred.is_none() && t == TexSrcType::None {
            if self.holds() == Self::PHI_TEX {
                self.hold(Self::PLAIN, [0; 2]);
            }
            return true;
        }
        if self.holds() == Self::SWIZZLE {
            return false;
        }
        self.hold(Self::PHI_TEX, [pred.0, t as u32]);
        true
    }

    fn set_pred(&mut self, pred: BlockId) -> bool {
        self.set_pred_tex(pred, self.tex_src_type())
    }

    fn set_tex_src_type(&mut self, t: TexSrcType) -> bool {
        self.set_pred_tex(self.pred(), t)
    }
}

/// The jump kinds of `nir_jump_type`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JumpKind {
    Return,
    Halt,
    Break,
    Continue,
    Goto,
    GotoIf,
    Abort,
}

/// `nir_deref_type`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DerefType {
    Var,
    Array,
    ArrayWildcard,
    PtrAsArray,
    /// The member index.
    Struct(u32),
    Cast,
}

/// The base types of the GLSL types an ES 2 shader declares.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BaseType {
    Float,
    Float16,
    Int,
    Uint,
    /// The 16-bit integers: a mediump integer colour's local
    /// (`pan_nir_lower_fs_outputs`).
    Int16,
    Uint16,
    Bool,
    Sampler(SamplerType),
    /// `GLSL_TYPE_STRUCT`: its name and fields are in the shader's table
    /// ([`Shader::struct_name`], [`Shader::struct_field`]).
    Struct(StructId),
}

/// A structure type of the shader ([`Shader::struct_create`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StructId(pub u16);

/// One entry of a shader's structure types: a structure (its name), or
/// a field of one (`glsl_struct_field`: its name and type).
///
/// Mesa's print makes structures here (`parse.rs`), and the print
/// names a structure's fields only where a `deref_struct` reaches them
/// (`print_deref_link`, nir_print.c:1117-1124): a field holds the place
/// the print first names it, which is not `glsl_struct_field`'s order,
/// and a field no deref reaches is not there. So a field's index
/// ([`DerefType::Struct`]) tells fields apart and nothing more, and a
/// pass that needs the layout (each field's place, the structure's size)
/// refuses it. A structure the translation makes with every field in
/// declaration order (a structure uniform, from_ir/struct_uniforms.rs)
/// is marked `whole` ([`Shader::struct_complete`]): its layout is known.
#[derive(Clone, Copy, Debug)]
pub enum StructEntry<'a> {
    Struct { name: &'a str, whole: bool },
    Field { owner: StructId, name: &'a str, ty: Type },
}

/// The base type of a sampler's look-ups (`glsl_type::sampled_type`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SampledType {
    Float,
    Int,
    Uint,
}

/// A sampler type's own fields (`glsl_type`: `sampler_dimensionality`,
/// `sampler_array`, `sampler_shadow`, `sampled_type`), which its name
/// spells (`glsl_get_type_name`: `isampler2DArray`, `samplerCubeShadow`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SamplerType {
    pub dim: SamplerDim,
    pub array: bool,
    pub shadow: bool,
    pub sampled: SampledType,
}

impl SamplerType {
    /// The dimension's part of the type name (glsl_types.c, the sampler
    /// names), for the dimensions a GLSL ES sampler has.
    pub fn dim_name(dim: SamplerDim) -> Option<&'static str> {
        Some(match dim {
            SamplerDim::D1 => "1D",
            SamplerDim::D2 => "2D",
            SamplerDim::D3 => "3D",
            SamplerDim::Cube => "Cube",
            SamplerDim::Rect => "2DRect",
            SamplerDim::Buf => "Buffer",
            SamplerDim::External => "ExternalOES",
            SamplerDim::Ms => "2DMS",
            _ => return None,
        })
    }
}

/// A `glsl_type`, the part ES 2 uses: a scalar, vector, matrix or
/// structure, or an array of one (`array` elements, 0 for none).
///
/// A structure has no components: `vec` and `cols` are 0, as
/// `vector_elements` and `matrix_columns` of Mesa's (zeroed by
/// `make_struct_type`, glsl_types.c:103-124). An unsized array
/// (`glsl_type_is_unsized_array`: `length` 0, glsl_types.h:716-720) is
/// `unsized_array` with `array` 0; a pass that needs its length or its
/// slots refuses it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Type {
    pub base: BaseType,
    pub vec: u8,
    pub cols: u8,
    pub unsized_array: bool,
    pub array: u32,
}

/* The type is in every deref instruction and variable; a structure's
 * index and the unsized mark fit in the room it had. */
const _: () = assert!(core::mem::size_of::<Type>() == 12);

impl Type {
    pub const fn vec(base: BaseType, n: u8) -> Type {
        Type { base, vec: n, cols: 1, unsized_array: false, array: 0 }
    }

    /// A structure, not an array.
    pub const fn structure(s: StructId) -> Type {
        Type { base: BaseType::Struct(s), vec: 0, cols: 0, unsized_array: false, array: 0 }
    }

    /// The type without its array (`glsl_without_array`).
    pub const fn without_array(self) -> Type {
        Type { unsized_array: false, array: 0, ..self }
    }

    /// `glsl_type_is_unsized_array`.
    pub const fn is_unsized_array(&self) -> bool {
        self.unsized_array
    }

    /// `glsl_type_is_struct` (of the type itself, not of an array of
    /// one).
    pub const fn is_struct(&self) -> bool {
        matches!(self.base, BaseType::Struct(_)) && self.array == 0 && !self.unsized_array
    }

    /// `glsl_type_is_struct` of `glsl_without_array`: a structure or an
    /// array of one.
    pub const fn holds_struct(&self) -> bool {
        matches!(self.base, BaseType::Struct(_))
    }

    /// `glsl_get_components`: 0 for an array or a structure.
    pub fn components(&self) -> u32 {
        if self.array != 0 || self.unsized_array {
            0
        } else {
            self.vec as u32 * self.cols as u32
        }
    }

    /// `nir_get_nir_type_for_glsl_type`.
    pub fn alu_type(&self) -> AluType {
        if self.array != 0 || self.unsized_array {
            return AluType::INVALID;
        }
        match self.base {
            BaseType::Float => AluType(AluType::FLOAT.0 | 32),
            BaseType::Float16 => AluType::FLOAT16,
            BaseType::Int => AluType::INT32,
            BaseType::Uint => AluType::UINT32,
            BaseType::Int16 => AluType(AluType::INT.0 | 16),
            BaseType::Uint16 => AluType(AluType::UINT.0 | 16),
            BaseType::Bool => AluType::BOOL1,
            BaseType::Sampler(_) | BaseType::Struct(_) => AluType::INVALID,
        }
    }
}

/// A `nir_deref_instr`'s own fields; its parent and array index are its
/// sources, in that order (`nir_foreach_src`).
#[derive(Clone, Copy, Debug)]
pub struct Deref {
    pub deref_type: DerefType,
    /// [`mode`] bits.
    pub modes: u32,
    pub var: VarId,
    pub ty: Type,
}

/// `nir_texop`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TexOp {
    Tex,
    Txb,
    Txl,
    Txd,
    Txf,
    TxfMs,
    TxfMsFb,
    TxfMsMcsIntel,
    Txs,
    Lod,
    Tg4,
    QueryLevels,
    TextureSamples,
    SamplesIdentical,
    TexPrefetch,
    LodBias,
    FragmentFetchAmd,
    FragmentMaskFetchAmd,
    DescriptorAmd,
    SamplerDescriptorAmd,
    ImageMinLodAgx,
    HasCustomBorderColorAgx,
    CustomBorderColorAgx,
    HdrDimNv,
    TexTypeNv,
    SamplePosNv,
    GradientPan,
    SampleWeightedQcom,
    BoxFilterQcom,
    BlockMatchSadQcom,
    BlockMatchSsdQcom,
    ResinfoIntel,
    SparseResidencyIntel,
    SparseResidencyTxfIntel,
}

/// `nir_tex_src_type`, the sources an ES 2 look-up and Panfrost's lowering
/// make; [`TexSrcType::None`] on every source that is not a texture's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TexSrcType {
    None,
    Coord,
    Projector,
    Comparator,
    Offset,
    Bias,
    Lod,
    MinLod,
    MsIndex,
    Ddx,
    Ddy,
    TextureDeref,
    SamplerDeref,
    TextureOffset,
    SamplerOffset,
    TextureHandle,
    SamplerHandle,
    Plane,
    Backend1,
    Backend2,
}

/// Every [`TexSrcType`] at its own number, to read one back from the
/// number a packed source keeps ([`SrcCell`]).
const TEX_SRC_TYPES: [TexSrcType; 20] = [
    TexSrcType::None,
    TexSrcType::Coord,
    TexSrcType::Projector,
    TexSrcType::Comparator,
    TexSrcType::Offset,
    TexSrcType::Bias,
    TexSrcType::Lod,
    TexSrcType::MinLod,
    TexSrcType::MsIndex,
    TexSrcType::Ddx,
    TexSrcType::Ddy,
    TexSrcType::TextureDeref,
    TexSrcType::SamplerDeref,
    TexSrcType::TextureOffset,
    TexSrcType::SamplerOffset,
    TexSrcType::TextureHandle,
    TexSrcType::SamplerHandle,
    TexSrcType::Plane,
    TexSrcType::Backend1,
    TexSrcType::Backend2,
];

const _: () = {
    let mut k = 0;
    while k < TEX_SRC_TYPES.len() {
        assert!(TEX_SRC_TYPES[k] as usize == k);
        k += 1;
    }
};

/// `glsl_sampler_dim`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SamplerDim {
    D1,
    D2,
    D3,
    Cube,
    Rect,
    Buf,
    External,
    Ms,
    Subpass,
    SubpassMs,
}

/// A `nir_tex_instr`'s own fields; its sources carry their
/// [`TexSrcType`].
#[derive(Clone, Copy, Debug)]
pub struct Tex {
    pub op: TexOp,
    pub dim: SamplerDim,
    pub dest_type: AluType,
    pub coord_components: u8,
    pub is_array: bool,
    pub is_shadow: bool,
    pub is_new_style_shadow: bool,
    pub is_sparse: bool,
    pub component: u8,
    pub array_is_lowered_cube: bool,
    pub is_gather_implicit_lod: bool,
    pub skip_helpers: bool,
    pub tg4_offsets: [[i8; 2]; 4],
    pub texture_non_uniform: bool,
    pub sampler_non_uniform: bool,
    pub embedded_sampler: bool,
    pub offset_non_uniform: bool,
    pub can_speculate: bool,
    pub texture_index: u32,
    pub sampler_index: u32,
    pub backend_flags: u32,
}

impl Tex {
    /// The fields as `nir_tex_instr_create` (nir.c:960-984) leaves them,
    /// with the opcode, dimension and type given.
    pub fn new(op: TexOp, dim: SamplerDim, dest_type: AluType) -> Tex {
        Tex {
            op,
            dim,
            dest_type,
            coord_components: 0,
            is_array: false,
            is_shadow: false,
            is_new_style_shadow: false,
            is_sparse: false,
            component: 0,
            array_is_lowered_cube: false,
            is_gather_implicit_lod: false,
            skip_helpers: false,
            /* `default_tg4_offsets` (nir.c:953-958) */
            tg4_offsets: [[0, 1], [1, 1], [1, 0], [0, 0]],
            texture_non_uniform: false,
            sampler_non_uniform: false,
            embedded_sampler: false,
            offset_non_uniform: false,
            can_speculate: false,
            texture_index: 0,
            sampler_index: 0,
            backend_flags: 0,
        }
    }
}

/// An intrinsic's `const_index` slots: where they start in the shader's
/// pool of them ([`Shader::const_indices`]). An intrinsic has the slots its
/// opcode names (`NirIntrinsicInfo::num_index_slots`), not Mesa's nine
/// (`NIR_INTRINSIC_MAX_CONST_INDEX`) in every instruction: 36 bytes that
/// an ALU, a constant or a deref instruction carried too.
///
/// The slots are one instruction's: [`Shader::intrinsic_create`] makes
/// them and the clone makes its own. A pass does not make an intrinsic's
/// [`Kind`] from another's.
#[derive(Clone, Copy, Debug)]
pub struct ConstIx(u32);

/// What an instruction is, with the fields of its `nir_*_instr`.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Alu {
        op: NirOp,
        fp_math_ctrl: u8,
        nsw: bool,
        nuw: bool,
    },
    /// The def's components are `Shader::consts[first..first + comps]`, one
    /// `nir_const_value` each, zero above the bit size.
    LoadConst {
        first: u32,
    },
    Undef,
    /// `const_index` names the intrinsic's own slots of the shader's pool
    /// ([`ConstIx`]), in `nir_intrinsic_infos[op].index_map` order.
    /// `name` is `nir_intrinsic_instr::name` (nir.h:2078): the variable
    /// whose name `nir_lower_io` gave the access (nir_lower_io.c:421,
    /// :583), which the printer writes after an IO intrinsic in place of
    /// a variable it finds by location; `NONE` when unset.
    Intrinsic {
        op: NirIntrinsic,
        num_components: u8,
        const_index: ConstIx,
        name: VarId,
    },
    /// Its fields are `Shader::texs[n]`.
    Tex(u32),
    /// The sources are the phi's, each with its `pred`, in list order.
    Phi,
    Jump {
        kind: JumpKind,
        target: BlockId,
        else_target: BlockId,
    },
    Deref(Deref),
}

/// A `nir_instr`. `block` stays set after a removal, as in Mesa; `linked`
/// says whether the instruction is in its block's list.
///
/// Its sources are a list from `first_src` ([`SrcCell`]'s `next_src`);
/// the list's end is found by walking it (an instruction has a few
/// sources, a phi one per predecessor).
///
/// `nir_instr::index` (nir.h:1004-1022) is not here: the few passes that
/// number instructions keep the numbers in a table of their own while they
/// run (`InstrNumbers`, shader/index.rs).
#[derive(Clone, Copy, Debug)]
pub struct Instr {
    pub block: BlockId,
    prev: InstrId,
    next: InstrId,
    linked: bool,
    pub pass_flags: u8,
    num_srcs: u16,
    pub kind: Kind,
    first_src: SrcId,
    pub def: DefId,
}

/* A translated shader has tens of thousands of them in the scratch arena. */
const _: () = assert!(core::mem::size_of::<Instr>() <= 52);

/// A `nir_block`. The predecessors are an ordered array, as Mesa's
/// `util_dynarray` (`Shader::preds[preds_at..preds_at + num_preds]`).
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub cf: CfId,
    first: InstrId,
    last: InstrId,
    pub succ: [BlockId; 2],
    preds_at: u32,
    num_preds: u32,
    preds_cap: u32,
    pub idom: BlockId,
    pub index: u32,
    pub divergent: bool,
    /// `nir_block::dom_pre_index` and `dom_post_index` ([`Shader::calc_dominance`]).
    dom_pre: u32,
    dom_post: u32,
}

/// A list of control-flow nodes: a function body, an `if` side, a loop body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CfList {
    pub first: CfId,
    pub last: CfId,
}

/// What a control-flow node is.
#[derive(Clone, Copy, Debug)]
pub enum CfKind {
    Block(BlockId),
    /// `control` is `nir_selection_control`.
    If {
        cond: SrcId,
        then_list: CfList,
        else_list: CfList,
        control: u8,
    },
    /// `control` is `nir_loop_control`; `cont` is empty without a continue
    /// construct. `do_while` and `partially_unrolled` are the flags the
    /// loop passes set (nir.h `nir_loop`).
    Loop {
        body: CfList,
        cont: CfList,
        control: u8,
        divergent_continue: bool,
        divergent_break: bool,
        do_while: bool,
        partially_unrolled: bool,
    },
}

/// A `nir_cf_node`. `parent` is `NONE` for the function body's nodes.
#[derive(Clone, Copy, Debug)]
pub struct Cf {
    pub kind: CfKind,
    pub parent: CfId,
    pub prev: CfId,
    pub next: CfId,
}

/// A `nir_variable`, the fields ES 2 shaders use. `precision` is
/// `glsl_precision`: 0 none, 1 highp, 2 mediump, 3 lowp.
#[derive(Clone, Copy, Debug)]
pub struct Var<'a> {
    pub mode: u32,
    pub ty: Type,
    pub precision: u8,
    pub location: i32,
    pub location_frac: u8,
    /// `glsl_interp_mode`: 0 none, 1 smooth, 2 flat, 3 noperspective.
    pub interpolation: u8,
    /// `data.centroid`: read at `load_barycentric_centroid`.
    pub centroid: bool,
    pub driver_location: u32,
    pub name: &'a str,
}

/// `nir_function_impl`.
#[derive(Clone, Copy, Debug)]
pub struct Impl {
    pub body: CfList,
    pub end_block: BlockId,
    pub ssa_alloc: u32,
    pub valid_metadata: u32,
}

/// `nir_cursor`, reduced to its four options; the cf-node forms are the
/// helpers [`Shader::before_cf_node`] and the like, as in nir.h.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cursor {
    BeforeBlock(BlockId),
    AfterBlock(BlockId),
    BeforeInstr(InstrId),
    AfterInstr(InstrId),
}

/// An ALU source as the builder takes it: a def and a swizzle, identity by
/// default (`alu_src_init`).
#[derive(Clone, Copy, Debug)]
pub struct AluSrc {
    pub def: DefId,
    pub swizzle: [u8; 16],
}

const IDENTITY: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

impl AluSrc {
    /// `def` read through `swz` (its first channels; the rest identity).
    pub fn swz(def: DefId, swz: &[u8]) -> AluSrc {
        let mut swizzle = IDENTITY;
        swizzle[..swz.len()].copy_from_slice(swz);
        AluSrc { def, swizzle }
    }
}

impl From<DefId> for AluSrc {
    fn from(def: DefId) -> AluSrc {
        AluSrc { def, swizzle: IDENTITY }
    }
}

/// `nir_io_semantics` (nir.h:2147-2176), two `const_index` slots.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct IoSemantics {
    pub location: u8,
    pub num_slots: u8,
    pub dual_source_blend_index: bool,
    pub fb_fetch_output: bool,
    pub fb_fetch_output_coherent: bool,
    pub gs_streams: u8,
    pub medium_precision: bool,
    pub per_view: bool,
    pub high_16bits: bool,
    pub high_dvec2: bool,
    pub no_varying: bool,
    pub no_sysval_output: bool,
    pub interp_explicit_strict: bool,
    pub no_validate: bool,
    pub no_signed_zero: bool,
    pub clamp: bool,
}

impl IoSemantics {
    /// The two slots, as the C bit-field lays them out.
    pub fn pack(&self) -> [i32; 2] {
        let b = |v: bool, at: u32| (v as u32) << at;
        let lo = (self.location as u32 & 0x7f)
            | (self.num_slots as u32 & 0x3f) << 7
            | b(self.dual_source_blend_index, 13)
            | b(self.fb_fetch_output, 14)
            | b(self.fb_fetch_output_coherent, 15)
            | (self.gs_streams as u32) << 16
            | b(self.medium_precision, 24)
            | b(self.per_view, 25)
            | b(self.high_16bits, 26)
            | b(self.high_dvec2, 27)
            | b(self.no_varying, 28)
            | b(self.no_sysval_output, 29)
            | b(self.interp_explicit_strict, 30)
            | b(self.no_validate, 31);
        let hi = b(self.no_signed_zero, 0) | b(self.clamp, 1);
        [lo as i32, hi as i32]
    }

    pub fn unpack(s: [i32; 2]) -> IoSemantics {
        let (lo, hi) = (s[0] as u32, s[1] as u32);
        let b = |w: u32, at: u32| (w >> at) & 1 != 0;
        IoSemantics {
            location: (lo & 0x7f) as u8,
            num_slots: ((lo >> 7) & 0x3f) as u8,
            dual_source_blend_index: b(lo, 13),
            fb_fetch_output: b(lo, 14),
            fb_fetch_output_coherent: b(lo, 15),
            gs_streams: (lo >> 16) as u8,
            medium_precision: b(lo, 24),
            per_view: b(lo, 25),
            high_16bits: b(lo, 26),
            high_dvec2: b(lo, 27),
            no_varying: b(lo, 28),
            no_sysval_output: b(lo, 29),
            interp_explicit_strict: b(lo, 30),
            no_validate: b(lo, 31),
            no_signed_zero: b(hi, 0),
            clamp: b(hi, 1),
        }
    }
}

/// A const index the builder sets on an intrinsic.
#[derive(Clone, Copy, Debug)]
pub enum Ix {
    Set(NirIndex, i32),
    Io(IoSemantics),
}

/// `nir_shader` with its one `nir_function_impl` (`main`), every node in
/// the scratch arena.
pub struct Shader<'r, 'a> {
    pub arena: &'r Arena<'a>,
    pub stage: Stage,
    pub imp: Impl,
    /// `shader_info::flrp_lowered` (shader_info.h:260): set by the first
    /// `nir_lower_flrp`, which makes every later call do nothing.
    pub flrp_lowered: bool,
    /// `nir_shader::scratch_size` (nir.h): the bytes of scratch memory the
    /// function-temp variables take, set by
    /// [`lower_explicit_io::lower_vars_to_explicit_types`] (Panfrost's
    /// `info->tls_size`, bifrost_nir.c:1289).
    pub scratch_size: u32,
    /// The `pan_arch` the Mali's pass pipeline lowered the shader for
    /// (snir/pipeline/), `None` for a shader it has not run on. Arch 9
    /// and up is Valhall's NIR; below it the NIR is Bifrost's (other IO
    /// and texture intrinsics), which the Valhall selection refuses.
    pub lowered_for: Option<u32>,
    /// The link's first `gl_nir_opts` ran on the shader already, ahead of
    /// its link (the Mali's pass pipeline, snir/pipeline/link.rs
    /// `link_opts_ahead`): the link's head starts after it, once.
    pub link_opts_run: bool,
    /// The sysval UBO's table (`panfrost_compiled_shader::sysvals`), as
    /// `panfrost_nir_lower_sysvals` left it ([`io_vs::lower_sysvals`]):
    /// `None` until the Mali's pass pipeline ran that pass on a shader
    /// that uses a sysval. The driver fills UBO 1 by it (one vec4 per
    /// entry, pan_cmdstream.c `panfrost_upload_sysvals`).
    pub sysvals: Option<io_vs::Sysvals>,
    defs: ChunkVec<'a, Def, DEF_CHUNK_SHIFT>,
    instrs: AVec<'a, Instr>,
    srcs: ChunkVec<'a, SrcCell, SRC_CHUNK_SHIFT>,
    blocks: ChunkVec<'a, Block, BLOCK_CHUNK_SHIFT>,
    cfs: ChunkVec<'a, Cf, CF_CHUNK_SHIFT>,
    /// The blocks' predecessors, each block's a range (`Block::preds_at`)
    /// that is read as a slice and has no bound a chunk could hold: a
    /// vector that doubles, the smallest of the tables that grow.
    preds: AVec<'a, BlockId>,
    consts: ChunkVec<'a, u64, CONST_CHUNK_SHIFT>,
    /// The intrinsics' `const_index` slots ([`ConstIx`]).
    ixs: ChunkVec<'a, i32, IX_CHUNK_SHIFT>,
    texs: AVec<'a, Tex>,
    /// Shader variables and the impl's function-temp locals, in the order
    /// they were added (Mesa keeps two lists; each is in this order).
    vars: ChunkVec<'a, Var<'a>, VAR_CHUNK_SHIFT>,
    /// The structure types and their fields ([`StructEntry`]).
    structs: AVec<'a, StructEntry<'a>>,
    /// `[from, to)` of the arena that the last [`Shader::compact`] packed
    /// the shader into, which held nothing else then, and the tables'
    /// places and capacities there ([`Shader::tables_sig`]); `(0, 0, 0)`
    /// before one.
    packed: (usize, usize, u64),
    /// The entries of the instructions a pass discarded for good
    /// ([`Shader::instr_discard`]), which the next creations take before
    /// the tables grow; empty outside such a pass.
    freed: Freed,
    /// The translation's pieces ([`lower_vars_to_ssa::lower_closed`]).
    piece: Piece,
    /// The variables' creation numbers, while a translation is open
    /// ([`Shader::number_vars`]).
    numbers: Numbers<'a>,
}

/// The creation numbers of the variables, kept while a translation is
/// open ([`Shader::number_vars`] to [`Shader::vars_to_creation_order`]):
/// each variable made then takes the next one. A variable's place in the
/// table (its [`VarId`]) says where it lies, and its number when it was
/// made: the translation's pieces are ranges of numbers, and the table is
/// put in the numbers' order when the translation ends, which is the order
/// of Mesa's lists. The two are the same while every variable takes the
/// table's next entry.
struct Numbers<'a> {
    /// The numbers are kept.
    open: bool,
    /// The next variable's.
    next: u32,
    /// By [`VarId`], as long as `Shader::vars`; empty unless `open`.
    of: ChunkVec<'a, u32, VAR_CHUNK_SHIFT>,
    /// The first place of the table that has no variable
    /// ([`lower_vars_to_ssa::give_slots`]), as an entry of `of`.
    free: u32,
}

impl Numbers<'_> {
    /// No translation is open.
    fn closed() -> Self {
        Numbers { open: false, next: 0, of: ChunkVec::new(), free: lower_vars_to_ssa::NO_SLOT }
    }
}

/// What the shader knows of the pieces the translation lowered ahead of
/// `nir_lower_vars_to_ssa` ([`lower_vars_to_ssa::lower_closed`]).
#[derive(Clone, Copy)]
struct Piece {
    /// The creation number ([`Numbers`]) of the first variable of the
    /// piece being built, `u32::MAX` outside one, and how many
    /// `deref_var`s were made of the variables from it on
    /// ([`Shader::deref_var_create`]): a piece that does not meet as many
    /// has one where it does not look, and lowers nothing.
    lo: u32,
    derefs: u32,
    /// A piece lowered a variable: the whole pass restores the numbering
    /// and the use order of what the pieces made.
    ran: bool,
    /// A `deref_var` was made of a variable a piece had lowered: the
    /// shader is not the source's, and its translation is made again
    /// without pieces ([`Shader::reopened`]).
    reopened: bool,
}

impl Piece {
    const NONE: Piece = Piece { lo: u32::MAX, derefs: 0, ran: false, reopened: false };
}

/// The heads of the free lists of [`Shader::instr_discard`]: an
/// instruction's entry chained through its `next`, a def's through its
/// `instr`, a single source's and the first of a pair of adjacent
/// sources' through its `next_src`, each ending at NONE. A discarded
/// entry is unlinked and named by no live entry, so [`Shader::sweep`]
/// drops it like any dead one.
#[derive(Clone, Copy)]
struct Freed {
    instr: InstrId,
    def: DefId,
    src: SrcId,
    pair: SrcId,
    /// The instruction whose sources are being appended, the entry its
    /// next source takes and how many such entries are left
    /// (`Shader::src_run`).
    run: (InstrId, SrcId, u16),
}

impl Freed {
    const NONE: Freed = Freed {
        instr: InstrId::NONE,
        def: DefId::NONE,
        src: SrcId::NONE,
        pair: SrcId::NONE,
        run: (InstrId::NONE, SrcId::NONE, 0),
    };
}

/// The blocks at the ends of an `if`'s lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct IfBlocks {
    pub first_then: BlockId,
    pub last_then: BlockId,
    pub first_else: BlockId,
    pub last_else: BlockId,
}

/// Over an instruction's sources.
pub struct SrcIter<'s, 'r, 'a> {
    sh: &'s Shader<'r, 'a>,
    next: SrcId,
}

impl Iterator for SrcIter<'_, '_, '_> {
    type Item = SrcId;

    fn next(&mut self) -> Option<SrcId> {
        if self.next.is_none() {
            return None;
        }
        let s = self.next;
        self.next = self.sh.srcs[s.ix()].next_src;
        Some(s)
    }
}

/// Over a block's instructions.
pub struct InstrIter<'s, 'r, 'a> {
    sh: &'s Shader<'r, 'a>,
    next: InstrId,
}

impl Iterator for InstrIter<'_, '_, '_> {
    type Item = InstrId;

    fn next(&mut self) -> Option<InstrId> {
        if self.next.is_none() {
            return None;
        }
        let i = self.next;
        self.next = self.sh.instr(i).next;
        Some(i)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UseFilter {
    All,
    Instr,
    If,
}

/// Over a def's uses, in list order.
pub struct UseIter<'s, 'r, 'a> {
    sh: &'s Shader<'r, 'a>,
    next: SrcId,
    filter: UseFilter,
}

impl Iterator for UseIter<'_, '_, '_> {
    type Item = SrcId;

    fn next(&mut self) -> Option<SrcId> {
        while !self.next.is_none() {
            let s = self.next;
            self.next = self.sh.next_use(s);
            let is_if = self.sh.src_is_if(s);
            match self.filter {
                UseFilter::All => return Some(s),
                UseFilter::Instr if !is_if => return Some(s),
                UseFilter::If if is_if => return Some(s),
                _ => {}
            }
        }
        None
    }
}

/// `nir_builder`: a cursor, the `fp_math_ctrl` it gives ALU instructions,
/// and constructors that insert at the cursor and move it after the new
/// instruction (`nir_builder_instr_insert`, nir_builder.c:490-512).
pub struct Builder<'s, 'r, 'a> {
    pub sh: &'s mut Shader<'r, 'a>,
    pub cursor: Cursor,
    pub fp_math_ctrl: u8,
    /// `constant_fold_alu` (nir_builder.h:39-40): a new ALU instruction
    /// whose sources are constants (or `bcsel`s of two constants) becomes
    /// the constant it computes ([`Builder::alu_comps`]), and
    /// `nir_builder::mov_alu` of a constant becomes a constant. Off, as
    /// `nir_builder_create` leaves it; `nir_lower_bit_size` and
    /// `nir_lower_flrp` set it.
    pub constant_fold_alu: bool,
}
