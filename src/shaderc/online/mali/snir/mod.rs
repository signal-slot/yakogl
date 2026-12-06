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

pub mod builtins;
#[cfg(test)]
mod cf_tests;
pub mod clone;
#[cfg(test)]
mod deqp_measure_tests;
pub mod deref;
pub mod divergence_analysis;
pub mod fold;
mod fold_helpers;
pub(crate) mod fold_libm;
#[cfg(test)]
mod fold_tests;
pub mod fp_class;
#[cfg(test)]
mod fp_class_tests;
pub mod from_ir;
#[cfg(test)]
mod from_ir_aggregates_tests;
#[cfg(test)]
mod from_ir_call_tests;
#[cfg(test)]
mod from_ir_cf_tests;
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
#[cfg(test)]
mod from_ir_tests;
#[cfg(test)]
mod from_ir_tex_tests;
#[cfg(test)]
mod from_ir_uniforms_tests;
pub mod glsl_const;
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
#[cfg(test)]
mod link_varyings_tests;
pub mod loop_analyze;
#[cfg(test)]
mod loop_tests;
pub mod lower_alu_width;
pub mod lower_bit_size;
pub mod lower_flrp;
pub mod lower_frag_coord;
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
pub mod pan_lower_tex;
#[cfg(test)]
mod parse;
pub mod pipeline;
#[cfg(test)]
mod pipeline_tests;
pub mod print;
#[cfg(feature = "mali-shader-nir")]
pub mod product;
pub mod range_analysis;
pub mod regs;
pub mod remove_dead_variables;
pub mod rows;
pub mod rules;
pub mod rules_bifrost;
pub mod rules_late;
pub mod rules_opt;
#[cfg(test)]
mod rules_tests;
pub mod scope;
pub mod search;
#[cfg(test)]
mod search_tests;
pub mod select;
#[cfg(test)]
mod select_alu_tests;
#[cfg(test)]
mod select_tests;
pub mod split_vars;
#[cfg(test)]
mod split_vars_tests;
#[cfg(test)]
mod tables_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vars_tests;

pub use intrinsics::{NirIndex, NirIndexInfo, NirIntrinsic, NirIntrinsicInfo, MAX_CONST_INDEX};
pub use opcodes::{alu_type, fp, NirOp, NirOpInfo, REACHABLE};

use super::MaliError;
use crate::shaderc::online::arena::{AVec, Arena, ArenaError};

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

/// A `nir_src`, with the fields of the structures that wrap it: an ALU
/// source's swizzle (`nir_alu_src`), a phi source's predecessor
/// (`nir_phi_src`), a texture source's type (`nir_tex_src`).
#[derive(Clone, Copy, Debug)]
pub struct Src {
    def: DefId,
    parent: Parent,
    prev_use: SrcId,
    next_use: SrcId,
    /// Whether the source is in its def's use list.
    linked: bool,
    /// The next source of the same parent, in `nir_foreach_src` order.
    next_src: SrcId,
    pub swizzle: [u8; 16],
    pub pred: BlockId,
    pub tex_src_type: TexSrcType,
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
/// Only Mesa's print makes structures here (`parse.rs`), and the print
/// names a structure's fields only where a `deref_struct` reaches them
/// (`print_deref_link`, nir_print.c:1117-1124): a field holds the place
/// the print first names it, which is not `glsl_struct_field`'s order,
/// and a field no deref reaches is not there. So a field's index
/// ([`DerefType::Struct`]) tells fields apart and nothing more, and a
/// pass that needs the layout (each field's place, the structure's size)
/// refuses it.
#[derive(Clone, Copy, Debug)]
pub enum StructEntry<'a> {
    Struct { name: &'a str },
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
    /// `const_index` slots in `nir_intrinsic_infos[op].index_map` order.
    /// `name` is `nir_intrinsic_instr::name` (nir.h:2078): the variable
    /// whose name `nir_lower_io` gave the access (nir_lower_io.c:421,
    /// :583), which the printer writes after an IO intrinsic in place of
    /// a variable it finds by location; `NONE` when unset.
    Intrinsic {
        op: NirIntrinsic,
        num_components: u8,
        const_index: [i32; MAX_CONST_INDEX],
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
#[derive(Clone, Copy, Debug)]
pub struct Instr {
    pub block: BlockId,
    prev: InstrId,
    next: InstrId,
    linked: bool,
    pub pass_flags: u8,
    /// `nir_instr::index` (nir.h:1004-1022): a number a pass gives
    /// (`nir_index_instrs`, or `nir_opt_move`'s own walk); 0 when made.
    pub index: u32,
    pub kind: Kind,
    first_src: SrcId,
    last_src: SrcId,
    num_srcs: u32,
    pub def: DefId,
}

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
    defs: AVec<'a, Def>,
    instrs: AVec<'a, Instr>,
    srcs: AVec<'a, Src>,
    blocks: AVec<'a, Block>,
    cfs: AVec<'a, Cf>,
    preds: AVec<'a, BlockId>,
    consts: AVec<'a, u64>,
    texs: AVec<'a, Tex>,
    /// Shader variables and the impl's function-temp locals, in the order
    /// they were added (Mesa keeps two lists; each is in this order).
    vars: AVec<'a, Var<'a>>,
    /// The structure types and their fields ([`StructEntry`]).
    structs: AVec<'a, StructEntry<'a>>,
}

impl<'r, 'a> Shader<'r, 'a> {
    /// `nir_shader_create` and `nir_function_impl_create_bare`
    /// (nir.c:679-709): the start block in the body, linked to the end
    /// block.
    pub fn new(arena: &'r Arena<'a>, stage: Stage) -> Result<Shader<'r, 'a>, MaliError> {
        let mut sh = Shader {
            arena,
            stage,
            flrp_lowered: false,
            imp: Impl {
                body: CfList { first: CfId::NONE, last: CfId::NONE },
                end_block: BlockId::NONE,
                ssa_alloc: 0,
                valid_metadata: 0,
            },
            defs: AVec::new(),
            instrs: AVec::new(),
            srcs: AVec::new(),
            blocks: AVec::new(),
            cfs: AVec::new(),
            preds: AVec::new(),
            consts: AVec::new(),
            texs: AVec::new(),
            vars: AVec::new(),
            structs: AVec::new(),
        };
        let start = sh.block_create(CfId::NONE)?;
        let end = sh.block_create(CfId::NONE)?;
        sh.imp.end_block = end;
        let cf = sh.block(start).cf;
        sh.imp.body = CfList { first: cf, last: cf };
        sh.blocks[start.ix()].succ[0] = end;
        sh.block_add_pred(end, start)?;
        Ok(sh)
    }

    pub fn def(&self, d: DefId) -> &Def {
        &self.defs[d.ix()]
    }

    /// A def's own fields, for a pass that changes them in place as Mesa
    /// writes `def->num_components` (nir_opt_shrink_vectors.c:126, :356);
    /// the use list is not reachable through it.
    pub fn def_mut(&mut self, d: DefId) -> &mut Def {
        &mut self.defs[d.ix()]
    }

    pub fn instr(&self, i: InstrId) -> &Instr {
        &self.instrs[i.ix()]
    }

    pub fn instr_mut(&mut self, i: InstrId) -> &mut Instr {
        &mut self.instrs[i.ix()]
    }

    /// How many instructions were made (an array by [`InstrId`]).
    pub fn num_instrs(&self) -> usize {
        self.instrs.len()
    }

    pub fn src(&self, s: SrcId) -> &Src {
        &self.srcs[s.ix()]
    }

    /// The swizzle and the other per-source fields; the def and the use
    /// links change only through [`Shader::src_rewrite`].
    pub fn src_mut(&mut self, s: SrcId) -> &mut Src {
        &mut self.srcs[s.ix()]
    }

    /// The def a source reads (`src->ssa`).
    pub fn src_def(&self, s: SrcId) -> DefId {
        self.srcs[s.ix()].def
    }

    pub fn src_parent(&self, s: SrcId) -> Parent {
        self.srcs[s.ix()].parent
    }

    /// `nir_src_is_if`.
    pub fn src_is_if(&self, s: SrcId) -> bool {
        matches!(self.srcs[s.ix()].parent, Parent::If(_))
    }

    pub fn block(&self, b: BlockId) -> &Block {
        &self.blocks[b.ix()]
    }

    pub fn cf(&self, c: CfId) -> &Cf {
        &self.cfs[c.ix()]
    }

    pub fn block_mut(&mut self, b: BlockId) -> &mut Block {
        &mut self.blocks[b.ix()]
    }

    pub fn cf_mut(&mut self, c: CfId) -> &mut Cf {
        &mut self.cfs[c.ix()]
    }

    pub fn var(&self, v: VarId) -> &Var<'a> {
        &self.vars[v.ix()]
    }

    /// A variable's fields, which passes change as Mesa's do (a name, a
    /// mode).
    pub fn var_mut(&mut self, v: VarId) -> &mut Var<'a> {
        &mut self.vars[v.ix()]
    }

    /// Take a variable out of its list, as `nir_remove_dead_variables`
    /// does (nir_remove_dead_variables.c:155-157): its mode becomes 0, the
    /// mark Mesa reads for "dead", and no walk of a mode finds it again.
    pub fn var_remove(&mut self, v: VarId) {
        self.vars[v.ix()].mode = 0;
    }

    pub fn num_vars(&self) -> u32 {
        self.vars.len() as u32
    }

    // ---- structure types ----

    /// A new structure type named `name`, with no field yet.
    pub fn struct_create(&mut self, name: &'a str) -> Result<StructId, MaliError> {
        let n = self.structs.len();
        let id = u16::try_from(n).map_err(|_| MaliError::OutOfScratch)?;
        self.structs.push(self.arena, StructEntry::Struct { name }).map_err(oos)?;
        Ok(StructId(id))
    }

    /// The structure type named `name`, if the shader has one.
    pub fn struct_by_name(&self, name: &str) -> Option<StructId> {
        (0..self.structs.len()).find_map(|k| match self.structs[k] {
            StructEntry::Struct { name: n } if n == name => Some(StructId(k as u16)),
            _ => None,
        })
    }

    /// `glsl_get_type_name` of a structure.
    pub fn struct_name(&self, s: StructId) -> &'a str {
        match self.structs[usize::from(s.0)] {
            StructEntry::Struct { name } => name,
            StructEntry::Field { .. } => unreachable!("a StructId names a structure entry"),
        }
    }

    /// The fields of `s` in index order: (name, type).
    fn struct_fields(&self, s: StructId) -> impl Iterator<Item = (&'a str, Type)> + '_ {
        (0..self.structs.len()).filter_map(move |k| match self.structs[k] {
            StructEntry::Field { owner, name, ty } if owner == s => Some((name, ty)),
            _ => None,
        })
    }

    /// The field `index` of `s` (`glsl_get_struct_elem_name`,
    /// `glsl_get_struct_field`).
    pub fn struct_field(&self, s: StructId, index: u32) -> Option<(&'a str, Type)> {
        self.struct_fields(s).nth(index as usize)
    }

    /// The index of the field `name` of `s` (`glsl_get_field_index`).
    pub fn struct_field_index(&self, s: StructId, name: &str) -> Option<u32> {
        self.struct_fields(s).position(|f| f.0 == name).map(|k| k as u32)
    }

    /// How many fields of `s` the shader knows (not `glsl_get_length` of
    /// it: a print names only the fields a deref reaches).
    pub fn struct_num_known_fields(&self, s: StructId) -> u32 {
        self.struct_fields(s).count() as u32
    }

    /// Add the field `name` of type `ty` to `s`, at the next index.
    pub fn struct_field_add(&mut self, s: StructId, name: &'a str, ty: Type) -> Result<u32, MaliError> {
        let index = self.struct_fields(s).count() as u32;
        self.structs.push(self.arena, StructEntry::Field { owner: s, name, ty }).map_err(oos)?;
        Ok(index)
    }

    pub fn tex(&self, n: u32) -> &Tex {
        &self.texs[n as usize]
    }

    pub fn tex_mut(&mut self, n: u32) -> &mut Tex {
        &mut self.texs[n as usize]
    }

    /// A load_const's values, one per component.
    pub fn const_values(&self, i: InstrId) -> &[u64] {
        match self.instr(i).kind {
            Kind::LoadConst { first } => {
                let n = self.def(self.instr(i).def).comps as usize;
                &self.consts.as_slice()[first as usize..first as usize + n]
            }
            _ => &[],
        }
    }

    /// A load_const's values, to change in place as Mesa writes
    /// `instr->value[]` (nir_opt_shrink_vectors.c:441); as many as the def
    /// had components when the instruction was made.
    pub fn const_values_mut(&mut self, i: InstrId) -> &mut [u64] {
        match self.instr(i).kind {
            Kind::LoadConst { first } => {
                let n = self.def(self.instr(i).def).comps as usize;
                &mut self.consts.as_mut_slice()[first as usize..first as usize + n]
            }
            _ => &mut [],
        }
    }

    /// The instruction that defines `d` (`nir_def_instr`).
    pub fn def_instr(&self, d: DefId) -> InstrId {
        self.def(d).instr
    }

    /// `nir_block_num_preds` and the predecessors in their array's order.
    pub fn block_preds(&self, b: BlockId) -> &[BlockId] {
        let bl = self.block(b);
        &self.preds.as_slice()[bl.preds_at as usize..(bl.preds_at + bl.num_preds) as usize]
    }

    // ---- creation (instructions not yet inserted) ----

    fn block_create(&mut self, parent: CfId) -> Result<BlockId, MaliError> {
        let b = BlockId(self.blocks.len() as u32);
        let cf = CfId(self.cfs.len() as u32);
        self.cfs
            .push(self.arena, Cf { kind: CfKind::Block(b), parent, prev: CfId::NONE, next: CfId::NONE })
            .map_err(oos)?;
        self.blocks
            .push(
                self.arena,
                Block {
                    cf,
                    first: InstrId::NONE,
                    last: InstrId::NONE,
                    succ: [BlockId::NONE; 2],
                    preds_at: 0,
                    num_preds: 0,
                    preds_cap: 0,
                    idom: BlockId::NONE,
                    index: 0,
                    divergent: false,
                    dom_pre: u32::MAX,
                    dom_post: 0,
                },
            )
            .map_err(oos)?;
        Ok(b)
    }

    /// `nir_block_add_pred` (nir.h:3507): append to the array, growing it
    /// by a copy at the pool's end when full.
    pub fn block_add_pred(&mut self, b: BlockId, pred: BlockId) -> Result<(), MaliError> {
        let bl = self.blocks[b.ix()];
        if bl.num_preds == bl.preds_cap {
            let cap = (bl.preds_cap * 2).max(2);
            let at = self.preds.len() as u32;
            for k in 0..cap {
                let v = if k < bl.num_preds { self.preds[(bl.preds_at + k) as usize] } else { BlockId::NONE };
                self.preds.push(self.arena, v).map_err(oos)?;
            }
            let m = &mut self.blocks[b.ix()];
            m.preds_at = at;
            m.preds_cap = cap;
        }
        let m = self.blocks[b.ix()];
        self.preds[(m.preds_at + m.num_preds) as usize] = pred;
        self.blocks[b.ix()].num_preds += 1;
        Ok(())
    }

    /// `nir_block_remove_pred` (nir.h:3513): `util_dynarray_delete_unordered`,
    /// the first equal entry takes the last one's place.
    pub fn block_remove_pred(&mut self, b: BlockId, pred: BlockId) {
        let bl = self.blocks[b.ix()];
        for k in 0..bl.num_preds {
            if self.preds[(bl.preds_at + k) as usize] == pred {
                let last = self.preds[(bl.preds_at + bl.num_preds - 1) as usize];
                self.preds[(bl.preds_at + k) as usize] = last;
                self.blocks[b.ix()].num_preds -= 1;
                return;
            }
        }
    }

    fn def_create(&mut self, instr: InstrId, comps: u8, bits: u8) -> Result<DefId, MaliError> {
        let d = DefId(self.defs.len() as u32);
        /* nir_def_init on an instruction not in a block: index UINT_MAX
         * until the insertion numbers it. Divergent is the safe default. */
        self.defs
            .push(
                self.arena,
                Def {
                    instr,
                    index: u32::MAX,
                    comps,
                    bits,
                    divergent: true,
                    loop_invariant: false,
                    first_use: SrcId::NONE,
                    last_use: SrcId::NONE,
                },
            )
            .map_err(oos)?;
        Ok(d)
    }

    fn instr_create(&mut self, kind: Kind) -> Result<InstrId, MaliError> {
        let i = InstrId(self.instrs.len() as u32);
        self.instrs
            .push(
                self.arena,
                Instr {
                    block: BlockId::NONE,
                    prev: InstrId::NONE,
                    next: InstrId::NONE,
                    linked: false,
                    pass_flags: 0,
                    index: 0,
                    kind,
                    first_src: SrcId::NONE,
                    last_src: SrcId::NONE,
                    num_srcs: 0,
                    def: DefId::NONE,
                },
            )
            .map_err(oos)?;
        Ok(i)
    }

    /// Append a source to `parent`'s source list (not to a use list).
    fn src_append(&mut self, parent: InstrId, def: DefId, swizzle: [u8; 16]) -> Result<SrcId, MaliError> {
        let s = SrcId(self.srcs.len() as u32);
        self.srcs
            .push(
                self.arena,
                Src {
                    def,
                    parent: Parent::Instr(parent),
                    prev_use: SrcId::NONE,
                    next_use: SrcId::NONE,
                    linked: false,
                    next_src: SrcId::NONE,
                    swizzle,
                    pred: BlockId::NONE,
                    tex_src_type: TexSrcType::None,
                },
            )
            .map_err(oos)?;
        let p = &mut self.instrs[parent.ix()];
        if p.last_src.is_none() {
            p.first_src = s;
        } else {
            let last = p.last_src;
            self.srcs[last.ix()].next_src = s;
        }
        let p = &mut self.instrs[parent.ix()];
        p.last_src = s;
        p.num_srcs += 1;
        Ok(s)
    }

    /// `nir_alu_instr_create` with its sources and def. A swizzle channel
    /// that reads past its source's components becomes the last one, as
    /// `nir_builder_alu_instr_finish_and_insert` does with the identity
    /// channels past them (nir_builder.c:112-120); a channel the caller
    /// set inside the source is kept (`nir_mov_alu` and `nir_vec_scalars`
    /// clamp nothing, so `mov %9.xyxx` of a vec2 stays `.xyxx`).
    ///
    /// An opcode outside [`REACHABLE`] is refused: the algebraic tables
    /// keep only the items built of reachable opcodes, so an instruction of
    /// another one could miss a rule Mesa applies (the note's section 3.3,
    /// rule 2).
    pub fn alu_create(&mut self, op: NirOp, srcs: &[AluSrc], comps: u8, bits: u8) -> Result<InstrId, MaliError> {
        if !op.is_reachable() {
            return Err(MaliError::Arithmetic);
        }
        let i = self.instr_create(Kind::Alu { op, fp_math_ctrl: 0, nsw: false, nuw: false })?;
        for s in srcs {
            let n = self.def(s.def).comps;
            let mut swz = s.swizzle;
            for c in swz.iter_mut().skip(n as usize) {
                if *c >= n {
                    *c = n - 1;
                }
            }
            self.src_append(i, s.def, swz)?;
        }
        let d = self.def_create(i, comps, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_load_const_instr_create` with its values (masked to `bits`).
    pub fn load_const_create(&mut self, bits: u8, values: &[u64]) -> Result<InstrId, MaliError> {
        let first = self.consts.len() as u32;
        let mask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
        for &v in values {
            self.consts.push(self.arena, v & mask).map_err(oos)?;
        }
        let i = self.instr_create(Kind::LoadConst { first })?;
        let d = self.def_create(i, values.len() as u8, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_undef_instr_create`.
    pub fn undef_create(&mut self, comps: u8, bits: u8) -> Result<InstrId, MaliError> {
        let i = self.instr_create(Kind::Undef)?;
        let d = self.def_create(i, comps, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_intrinsic_instr_create` with its sources; the def is made when
    /// the intrinsic has one (`dest`: components and bit size).
    pub fn intrinsic_create(
        &mut self,
        op: NirIntrinsic,
        num_components: u8,
        srcs: &[DefId],
        dest: Option<(u8, u8)>,
    ) -> Result<InstrId, MaliError> {
        let i = self.instr_create(Kind::Intrinsic {
            op,
            num_components,
            const_index: [0; MAX_CONST_INDEX],
            name: VarId::NONE,
        })?;
        for &s in srcs {
            self.src_append(i, s, IDENTITY)?;
        }
        if let Some((comps, bits)) = dest {
            let d = self.def_create(i, comps, bits)?;
            self.instrs[i.ix()].def = d;
        }
        Ok(i)
    }

    /// `nir_intrinsic_set_<idx>`; false when the intrinsic has no such
    /// index.
    pub fn set_index(&mut self, i: InstrId, idx: NirIndex, v: i32) -> bool {
        if let Kind::Intrinsic { op, ref mut const_index, .. } = self.instrs[i.ix()].kind {
            if let Some(slot) = op.slot(idx) {
                const_index[slot] = v;
                return true;
            }
        }
        false
    }

    /// `intrin->name = var->name`, as `nir_lower_io` sets it.
    pub fn set_intrinsic_name(&mut self, i: InstrId, var: VarId) {
        if let Kind::Intrinsic { ref mut name, .. } = self.instrs[i.ix()].kind {
            *name = var;
        }
    }

    /// `nir_intrinsic_set_io_semantics`.
    pub fn set_io_semantics(&mut self, i: InstrId, io: IoSemantics) -> bool {
        if let Kind::Intrinsic { op, ref mut const_index, .. } = self.instrs[i.ix()].kind {
            if let Some(slot) = op.slot(NirIndex::IoSemantics) {
                const_index[slot..slot + 2].copy_from_slice(&io.pack());
                return true;
            }
        }
        false
    }

    /// The value of `idx` on an intrinsic, `None` when it has none.
    pub fn index(&self, i: InstrId, idx: NirIndex) -> Option<i32> {
        match self.instr(i).kind {
            Kind::Intrinsic { op, const_index, .. } => op.slot(idx).map(|s| const_index[s]),
            _ => None,
        }
    }

    pub fn io_semantics(&self, i: InstrId) -> Option<IoSemantics> {
        match self.instr(i).kind {
            Kind::Intrinsic { op, const_index, .. } => {
                op.slot(NirIndex::IoSemantics).map(|s| IoSemantics::unpack([const_index[s], const_index[s + 1]]))
            }
            _ => None,
        }
    }

    /// `nir_phi_instr_create`: no sources yet.
    pub fn phi_create(&mut self, comps: u8, bits: u8) -> Result<InstrId, MaliError> {
        let i = self.instr_create(Kind::Phi)?;
        let d = self.def_create(i, comps, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_phi_instr_add_src` (nir.c:1052): append to the phi's list. On a
    /// phi already in a block the use is linked too, which is what Mesa's
    /// callers do next (nir_control_flow.c:222-223).
    pub fn phi_add_src(&mut self, phi: InstrId, pred: BlockId, def: DefId) -> Result<SrcId, MaliError> {
        let s = self.src_append(phi, def, IDENTITY)?;
        self.srcs[s.ix()].pred = pred;
        if self.instr(phi).linked {
            self.use_link(s);
        }
        Ok(s)
    }

    /// `nir_deref_instr_create` of a variable.
    pub fn deref_var_create(&mut self, var: VarId) -> Result<InstrId, MaliError> {
        let v = *self.var(var);
        let i = self.instr_create(Kind::Deref(Deref { deref_type: DerefType::Var, modes: v.mode, var, ty: v.ty }))?;
        /* nir_build_deref_var: the pointer's size is the shader's (32 for
         * function temporaries in GL), one component. */
        let d = self.def_create(i, 1, 32)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_deref_instr_create` of an array element: the parent, then the
    /// index (`nir_foreach_src` order). The element type is the parent's
    /// without the array; of a matrix, its column; of a vector, its scalar
    /// (`glsl_get_array_element`, glsl_types.c:3475-3482).
    pub fn deref_array_create(&mut self, parent: DefId, index: DefId) -> Result<InstrId, MaliError> {
        let pi = self.def_instr(parent);
        let Kind::Deref(p) = self.instr(pi).kind else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let ty = match p.ty {
            /* a structure has no elements */
            Type { base: BaseType::Struct(_), array: 0, unsized_array: false, .. } => {
                return Err(MaliError::Defect(super::Defect::IrIndex))
            }
            Type { array: 0, unsized_array: false, cols: 2.., .. } => Type::vec(p.ty.base, p.ty.vec),
            Type { array: 0, unsized_array: false, .. } => Type::vec(p.ty.base, 1),
            _ => p.ty.without_array(),
        };
        let i =
            self.instr_create(Kind::Deref(Deref { deref_type: DerefType::Array, modes: p.modes, var: p.var, ty }))?;
        self.src_append(i, parent, IDENTITY)?;
        self.src_append(i, index, IDENTITY)?;
        let bits = self.def(parent).bits;
        let d = self.def_create(i, 1, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_deref_instr_create` of a structure member
    /// (`nir_build_deref_struct`, nir_builder.h:1827-1847): the parent its
    /// one source, the type the field's (`glsl_get_struct_field`).
    pub fn deref_struct_create(&mut self, parent: DefId, index: u32) -> Result<InstrId, MaliError> {
        let pi = self.def_instr(parent);
        let Kind::Deref(p) = self.instr(pi).kind else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let BaseType::Struct(s) = p.ty.base else { return Err(MaliError::Defect(super::Defect::IrIndex)) };
        if !p.ty.is_struct() {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        }
        let Some((_, ty)) = self.struct_field(s, index) else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let i = self.instr_create(Kind::Deref(Deref {
            deref_type: DerefType::Struct(index),
            modes: p.modes,
            var: p.var,
            ty,
        }))?;
        self.src_append(i, parent, IDENTITY)?;
        let bits = self.def(parent).bits;
        let d = self.def_create(i, 1, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_deref_instr_create` of an array wildcard
    /// (`nir_build_deref_array_wildcard`, nir_builder.h:1806-1825): the
    /// parent its one source, the element type [`Shader::deref_array_create`]
    /// gives.
    pub fn deref_array_wildcard_create(&mut self, parent: DefId) -> Result<InstrId, MaliError> {
        let pi = self.def_instr(parent);
        let Kind::Deref(p) = self.instr(pi).kind else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let ty = match p.ty {
            /* a structure has no elements */
            Type { base: BaseType::Struct(_), array: 0, unsized_array: false, .. } => {
                return Err(MaliError::Defect(super::Defect::IrIndex))
            }
            Type { array: 0, unsized_array: false, cols: 2.., .. } => Type::vec(p.ty.base, p.ty.vec),
            Type { array: 0, unsized_array: false, .. } => return Err(MaliError::Defect(super::Defect::IrIndex)),
            _ => p.ty.without_array(),
        };
        let i = self.instr_create(Kind::Deref(Deref {
            deref_type: DerefType::ArrayWildcard,
            modes: p.modes,
            var: p.var,
            ty,
        }))?;
        self.src_append(i, parent, IDENTITY)?;
        let bits = self.def(parent).bits;
        let d = self.def_create(i, 1, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_tex_instr_create` with its sources.
    pub fn tex_create(
        &mut self,
        tex: Tex,
        srcs: &[(TexSrcType, DefId)],
        comps: u8,
        bits: u8,
    ) -> Result<InstrId, MaliError> {
        let n = self.texs.len() as u32;
        self.texs.push(self.arena, tex).map_err(oos)?;
        let i = self.instr_create(Kind::Tex(n))?;
        for &(t, d) in srcs {
            let s = self.src_append(i, d, IDENTITY)?;
            self.srcs[s.ix()].tex_src_type = t;
        }
        let d = self.def_create(i, comps, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_tex_instr_src_index`: the number of the texture instruction
    /// `i`'s source of type `t`.
    pub fn tex_src_index(&self, i: InstrId, t: TexSrcType) -> Option<u32> {
        self.instr_srcs(i).position(|s| self.src(s).tex_src_type == t).map(|n| n as u32)
    }

    /// `nir_instr_move_src` (nir.c:1704-1714) from source `from` to `to`
    /// of the same instruction: both leave their use lists, `to` takes the
    /// def and the type and joins the tail of the def's list. The use
    /// lists of an instruction outside a block stay empty.
    fn tex_move_src(&mut self, i: InstrId, to: SrcId, from: SrcId) {
        for s in [to, from] {
            if self.src(s).linked {
                self.use_unlink(s);
            }
        }
        let f = self.srcs[from.ix()];
        let t = &mut self.srcs[to.ix()];
        t.def = f.def;
        t.tex_src_type = f.tex_src_type;
        t.parent = Parent::Instr(i);
        if self.instr(i).linked {
            self.use_link(to);
        }
    }

    /// `nir_tex_instr_remove_src` (nir.c:1007-1021): source `n` leaves its
    /// use list and the later sources move down one place, each to the
    /// tail of its def's list.
    pub fn tex_remove_src(&mut self, i: InstrId, n: u32) {
        let count = self.instr(i).num_srcs;
        debug_assert!(n < count && matches!(self.instr(i).kind, Kind::Tex(_)));
        let first = self.instr(i).first_src.0;
        let gone = SrcId(first + n);
        if self.src(gone).linked {
            self.use_unlink(gone);
        }
        for k in n + 1..count {
            self.tex_move_src(i, SrcId(first + k - 1), SrcId(first + k));
        }
        let ins = &mut self.instrs[i.ix()];
        ins.num_srcs -= 1;
        if ins.num_srcs == 0 {
            ins.first_src = SrcId::NONE;
            ins.last_src = SrcId::NONE;
        } else {
            let last = SrcId(first + ins.num_srcs - 1);
            ins.last_src = last;
            self.srcs[last.ix()].next_src = SrcId::NONE;
        }
    }

    /// `nir_steal_tex_src` (nir.h:2878-2888): the def of the source of type
    /// `t`, which is removed ([`Shader::tex_remove_src`]).
    pub fn tex_steal_src(&mut self, i: InstrId, t: TexSrcType) -> Option<DefId> {
        let n = self.tex_src_index(i, t)?;
        let d = self.src_def(self.instr_src(i, n));
        self.tex_remove_src(i, n);
        Some(d)
    }

    /// `nir_tex_instr_add_src` (nir.c:985-1005): the sources move to a new
    /// array (each to the tail of its def's use list, in order), then the
    /// new source of type `t` reading `d` is added at the end.
    pub fn tex_add_src(&mut self, i: InstrId, t: TexSrcType, d: DefId) -> Result<(), MaliError> {
        debug_assert!(matches!(self.instr(i).kind, Kind::Tex(_)));
        /* the old sources are consecutive (`instr_src`) */
        let (first, count) = (self.instr(i).first_src.0, self.instr(i).num_srcs);
        let ins = &mut self.instrs[i.ix()];
        ins.first_src = SrcId::NONE;
        ins.last_src = SrcId::NONE;
        ins.num_srcs = 0;
        for k in 0..count {
            let s = SrcId(first + k);
            let new = self.src_append(i, self.src(s).def, IDENTITY)?;
            self.tex_move_src(i, new, s);
        }
        let s = self.src_append(i, d, IDENTITY)?;
        self.srcs[s.ix()].tex_src_type = t;
        if self.instr(i).linked {
            self.use_link(s);
        }
        Ok(())
    }

    /// The sources of the texture instruction `i` leave their use lists
    /// and the instruction has none (`nir_instr_clear_src` of each, then
    /// `num_srcs = 0`, as pan_nir_lower_tex.c:34-66 does): (type, def) of
    /// each, in order, into `out`; their count.
    pub fn tex_clear_srcs(&mut self, i: InstrId, out: &mut [(TexSrcType, DefId)]) -> Result<usize, MaliError> {
        let n = self.instr(i).num_srcs as usize;
        if n > out.len() {
            return Err(MaliError::OutOfScratch);
        }
        let first = self.instr(i).first_src.0;
        for (k, o) in out.iter_mut().enumerate().take(n) {
            let s = SrcId(first + k as u32);
            if self.src(s).linked {
                self.use_unlink(s);
            }
            *o = (self.src(s).tex_src_type, self.src(s).def);
        }
        let ins = &mut self.instrs[i.ix()];
        ins.first_src = SrcId::NONE;
        ins.last_src = SrcId::NONE;
        ins.num_srcs = 0;
        Ok(n)
    }

    /// `nir_jump_instr_create`; [`Shader::instr_insert`] links its block
    /// to the target (`nir_handle_add_jump`).
    pub fn jump_create(&mut self, kind: JumpKind) -> Result<InstrId, MaliError> {
        self.instr_create(Kind::Jump { kind, target: BlockId::NONE, else_target: BlockId::NONE })
    }

    /// `nir_variable_create` (a shader variable, or with `FUNCTION_TEMP`
    /// `nir_local_variable_create`): added at the end of its list.
    pub fn var_create(&mut self, var: Var<'a>) -> Result<VarId, MaliError> {
        let v = VarId(self.vars.len() as u32);
        self.vars.push(self.arena, var).map_err(oos)?;
        Ok(v)
    }

    // ---- the instruction list ----

    /// `nir_foreach_src` order: the instruction's sources.
    pub fn instr_srcs(&self, i: InstrId) -> SrcIter<'_, 'r, 'a> {
        SrcIter { sh: self, next: self.instr(i).first_src }
    }

    /// The source after `s` of the same instruction (`nir_foreach_src`
    /// order), for a walk that edits the sources it passes.
    pub fn instr_srcs_after(&self, s: SrcId) -> Option<SrcId> {
        let n = self.src(s).next_src;
        (!n.is_none()).then_some(n)
    }

    pub fn instr_num_srcs(&self, i: InstrId) -> u32 {
        self.instr(i).num_srcs
    }

    /// Source `n` of an ALU, intrinsic, deref or texture instruction (their
    /// sources are made together, so they are consecutive).
    pub fn instr_src(&self, i: InstrId, n: u32) -> SrcId {
        debug_assert!(n < self.instr(i).num_srcs && !matches!(self.instr(i).kind, Kind::Phi));
        SrcId(self.instr(i).first_src.0 + n)
    }

    /// `nir_instr_next`.
    pub fn instr_next(&self, i: InstrId) -> InstrId {
        self.instr(i).next
    }

    /// `nir_instr_prev`.
    pub fn instr_prev(&self, i: InstrId) -> InstrId {
        self.instr(i).prev
    }

    pub fn block_first_instr(&self, b: BlockId) -> InstrId {
        self.block(b).first
    }

    pub fn block_last_instr(&self, b: BlockId) -> InstrId {
        self.block(b).last
    }

    /// `nir_foreach_instr`.
    pub fn block_instrs(&self, b: BlockId) -> InstrIter<'_, 'r, 'a> {
        InstrIter { sh: self, next: self.block(b).first }
    }

    /// The impl's start block, the first node of its body.
    pub fn start_block(&self) -> BlockId {
        match self.cf(self.imp.body.first).kind {
            CfKind::Block(b) => b,
            _ => BlockId::NONE,
        }
    }

    // ---- cursors (nir.h) ----

    /// `nir_before_cf_node`.
    pub fn before_cf_node(&self, c: CfId) -> Cursor {
        match self.cf(c).kind {
            CfKind::Block(b) => Cursor::BeforeBlock(b),
            _ => match self.cf(self.cf(c).prev).kind {
                CfKind::Block(b) => Cursor::AfterBlock(b),
                _ => unreachable!("a non-block cf node follows a block"),
            },
        }
    }

    /// `nir_after_cf_node`.
    pub fn after_cf_node(&self, c: CfId) -> Cursor {
        match self.cf(c).kind {
            CfKind::Block(b) => Cursor::AfterBlock(b),
            _ => match self.cf(self.cf(c).next).kind {
                CfKind::Block(b) => Cursor::BeforeBlock(b),
                _ => unreachable!("a non-block cf node is followed by a block"),
            },
        }
    }

    /// `nir_before_cf_list`.
    pub fn before_cf_list(&self, l: CfList) -> Cursor {
        self.before_cf_node(l.first)
    }

    /// `nir_after_cf_list`.
    pub fn after_cf_list(&self, l: CfList) -> Cursor {
        self.after_cf_node(l.last)
    }

    /// `nir_before_impl`.
    pub fn before_impl(&self) -> Cursor {
        self.before_cf_list(self.imp.body)
    }

    /// `nir_after_impl`.
    pub fn after_impl(&self) -> Cursor {
        self.after_cf_list(self.imp.body)
    }

    /// `reduce_cursor` (nir.c:1176-1218): after rather than before, and the
    /// block rather than its first or last instruction.
    fn reduce_cursor(&self, c: Cursor) -> Cursor {
        match c {
            Cursor::BeforeBlock(b) if self.block(b).first.is_none() => Cursor::AfterBlock(b),
            Cursor::BeforeBlock(_) | Cursor::AfterBlock(_) => c,
            Cursor::BeforeInstr(i) => match self.instr_prev(i) {
                p if p.is_none() => self.reduce_cursor(Cursor::BeforeBlock(self.instr(i).block)),
                p => self.reduce_cursor(Cursor::AfterInstr(p)),
            },
            Cursor::AfterInstr(i) if self.instr_next(i).is_none() => Cursor::AfterBlock(self.instr(i).block),
            Cursor::AfterInstr(_) => c,
        }
    }

    /// `nir_cursors_equal` (nir.c:1220-1228).
    pub fn cursors_equal(&self, a: Cursor, b: Cursor) -> bool {
        self.reduce_cursor(a) == self.reduce_cursor(b)
    }

    // ---- use lists ----

    /// `list_addtail(&src->use_link, &src->ssa->uses)`.
    fn use_link(&mut self, s: SrcId) {
        let d = self.srcs[s.ix()].def;
        let last = self.defs[d.ix()].last_use;
        {
            let src = &mut self.srcs[s.ix()];
            src.prev_use = last;
            src.next_use = SrcId::NONE;
            src.linked = true;
        }
        if last.is_none() {
            self.defs[d.ix()].first_use = s;
        } else {
            self.srcs[last.ix()].next_use = s;
        }
        self.defs[d.ix()].last_use = s;
    }

    /// `list_del(&src->use_link)`.
    fn use_unlink(&mut self, s: SrcId) {
        let Src { def, prev_use, next_use, .. } = self.srcs[s.ix()];
        if prev_use.is_none() {
            self.defs[def.ix()].first_use = next_use;
        } else {
            self.srcs[prev_use.ix()].next_use = next_use;
        }
        if next_use.is_none() {
            self.defs[def.ix()].last_use = prev_use;
        } else {
            self.srcs[next_use.ix()].prev_use = prev_use;
        }
        let src = &mut self.srcs[s.ix()];
        src.prev_use = SrcId::NONE;
        src.next_use = SrcId::NONE;
        src.linked = false;
    }

    /// The first use in `d`'s list, `NONE` when it has none; with
    /// [`Shader::next_use`] this is the `_safe` walk (save the next before
    /// changing the current one).
    pub fn first_use(&self, d: DefId) -> SrcId {
        self.def(d).first_use
    }

    pub fn next_use(&self, s: SrcId) -> SrcId {
        self.src(s).next_use
    }

    /// `nir_foreach_use_including_if`: every use, in list order.
    pub fn foreach_use_including_if(&self, d: DefId) -> UseIter<'_, 'r, 'a> {
        UseIter { sh: self, next: self.def(d).first_use, filter: UseFilter::All }
    }

    /// `nir_foreach_use`: the instruction uses, in list order.
    pub fn foreach_use(&self, d: DefId) -> UseIter<'_, 'r, 'a> {
        UseIter { sh: self, next: self.def(d).first_use, filter: UseFilter::Instr }
    }

    /// `nir_foreach_if_use`: the `if` uses, in list order.
    pub fn foreach_if_use(&self, d: DefId) -> UseIter<'_, 'r, 'a> {
        UseIter { sh: self, next: self.def(d).first_use, filter: UseFilter::If }
    }

    /// `nir_def_is_unused` (nir.h:4966).
    pub fn def_is_unused(&self, d: DefId) -> bool {
        self.def(d).first_use.is_none()
    }

    /// `nir_src_rewrite` (nir.h:4873-4880): unlink, then append at the tail
    /// of the new def's list. A source of an instruction not in a block is
    /// in no list and only changes its def (Mesa's passes assign
    /// `nir_src_for_ssa` there).
    pub fn src_rewrite(&mut self, s: SrcId, new: DefId) {
        if !self.src(s).linked {
            self.srcs[s.ix()].def = new;
            return;
        }
        self.use_unlink(s);
        self.srcs[s.ix()].def = new;
        self.use_link(s);
    }

    /// `nir_def_rewrite_uses` (nir.c:1739-1745): every use of `old`, `if`
    /// uses included, in list order (the `_safe` walk).
    pub fn def_rewrite_uses(&mut self, old: DefId, new: DefId) {
        /* Mesa asserts; the walk would not end. */
        debug_assert!(old != new);
        if old == new {
            return;
        }
        let mut s = self.first_use(old);
        while !s.is_none() {
            let next = self.next_use(s);
            self.src_rewrite(s, new);
            s = next;
        }
    }

    /// `nir_def_rewrite_uses_after` (nir.h:4936): after the instruction
    /// that defines `new`.
    pub fn def_rewrite_uses_after(&mut self, old: DefId, new: DefId) {
        let after = self.def_instr(new);
        self.def_rewrite_uses_after_instr(old, new, after);
    }

    /// `nir_def_rewrite_uses_after_instr` (nir.c:1802-1823): the uses not
    /// between `old`'s instruction and `after_me` (inclusive of
    /// `after_me`); `if` uses always.
    pub fn def_rewrite_uses_after_instr(&mut self, old: DefId, new: DefId, after_me: InstrId) {
        if old == new {
            return;
        }
        let start = self.def_instr(old);
        let mut s = self.first_use(old);
        while !s.is_none() {
            let next = self.next_use(s);
            if let Parent::Instr(user) = self.src(s).parent {
                if self.is_instr_between(start, after_me, user) {
                    s = next;
                    continue;
                }
            }
            self.src_rewrite(s, new);
            s = next;
        }
    }

    /// `is_instr_between` (nir.c:1770-1789): `between` is in (start, end],
    /// searched backwards from `end`.
    fn is_instr_between(&self, start: InstrId, end: InstrId, between: InstrId) -> bool {
        if self.instr(between).block != self.instr(start).block {
            return false;
        }
        let mut end = end;
        while start != end {
            if between == end {
                return true;
            }
            end = self.instr_prev(end);
            debug_assert!(!end.is_none());
        }
        false
    }

    // ---- insertion and removal ----

    /// `nir_instr_insert` (nir.c:1265-1310): link the sources in source
    /// order at their defs' tails, number the def, then put the
    /// instruction in the block's list. A jump goes only into an empty
    /// block or after its block's last instruction, and then links the
    /// block to its target (`nir_handle_add_jump`); nothing goes after a
    /// jump. Mesa asserts these; here they are refused
    /// ([`MaliError::ControlFlow`]).
    pub fn instr_insert(&mut self, cursor: Cursor, i: InstrId) -> Result<(), MaliError> {
        if self.instr(i).linked {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        }
        let jump = matches!(self.instr(i).kind, Kind::Jump { .. });
        let is_jump = |sh: &Self, k: InstrId| !k.is_none() && matches!(sh.instr(k).kind, Kind::Jump { .. });
        let legal = match cursor {
            Cursor::BeforeBlock(b) => !jump || self.block(b).first.is_none(),
            Cursor::AfterBlock(b) => !is_jump(self, self.block(b).last),
            Cursor::BeforeInstr(_) => !jump,
            Cursor::AfterInstr(c) => !is_jump(self, c) && (!jump || self.instr(c).next.is_none()),
        };
        if !legal {
            return Err(MaliError::ControlFlow);
        }
        let block = match cursor {
            Cursor::BeforeBlock(b) | Cursor::AfterBlock(b) => b,
            Cursor::BeforeInstr(c) | Cursor::AfterInstr(c) => self.instr(c).block,
        };
        self.instrs[i.ix()].block = block;
        self.add_defs_uses(i);
        let (prev, next) = match cursor {
            Cursor::BeforeBlock(b) => (InstrId::NONE, self.block(b).first),
            Cursor::AfterBlock(b) => (self.block(b).last, InstrId::NONE),
            Cursor::BeforeInstr(c) => (self.instr(c).prev, c),
            Cursor::AfterInstr(c) => (c, self.instr(c).next),
        };
        {
            let ins = &mut self.instrs[i.ix()];
            ins.prev = prev;
            ins.next = next;
            ins.linked = true;
        }
        if prev.is_none() {
            self.blocks[block.ix()].first = i;
        } else {
            self.instrs[prev.ix()].next = i;
        }
        if next.is_none() {
            self.blocks[block.ix()].last = i;
        } else {
            self.instrs[next.ix()].prev = i;
        }
        if jump {
            self.handle_add_jump(block)?;
        }
        self.imp.valid_metadata &= !metadata::INSTR_INDEX;
        Ok(())
    }

    /// `add_defs_uses` (nir.c:1258-1262).
    fn add_defs_uses(&mut self, i: InstrId) {
        let mut s = self.instr(i).first_src;
        while !s.is_none() {
            self.srcs[s.ix()].parent = Parent::Instr(i);
            self.use_link(s);
            s = self.src(s).next_src;
        }
        let d = self.instr(i).def;
        if !d.is_none() && self.def(d).index == u32::MAX {
            self.defs[d.ix()].index = self.imp.ssa_alloc;
            self.imp.ssa_alloc += 1;
            self.imp.valid_metadata &= !metadata::LIVE_DEFS;
        }
    }

    /// `nir_instr_remove` (nir.c:1363-1376): unlink the sources and take
    /// the instruction out of its block's list. Its def keeps its index
    /// and its uses (the caller rewrites them first, as in Mesa). A jump's
    /// block takes the successors it has without one
    /// (`nir_handle_remove_jump`, nir_control_flow.c:532-538).
    pub fn instr_remove(&mut self, i: InstrId) {
        debug_assert!(self.instr(i).linked);
        if !self.instr(i).linked {
            return;
        }
        let mut s = self.instr(i).first_src;
        while !s.is_none() {
            if self.src(s).linked {
                self.use_unlink(s);
            }
            s = self.src(s).next_src;
        }
        let Instr { block, prev, next, .. } = *self.instr(i);
        if prev.is_none() {
            self.blocks[block.ix()].first = next;
        } else {
            self.instrs[prev.ix()].next = next;
        }
        if next.is_none() {
            self.blocks[block.ix()].last = prev;
        } else {
            self.instrs[next.ix()].prev = prev;
        }
        let ins = &mut self.instrs[i.ix()];
        ins.prev = InstrId::NONE;
        ins.next = InstrId::NONE;
        ins.linked = false;
        if matches!(self.instr(i).kind, Kind::Jump { .. }) {
            self.handle_remove_jump(block);
        }
    }

    /// `nir_instr_move` (nir.c:1312-1342): remove and insert again, so the
    /// sources go to their lists' tails; false when the cursor is already
    /// at the instruction.
    pub fn instr_move(&mut self, cursor: Cursor, i: InstrId) -> Result<bool, MaliError> {
        let same = match cursor {
            Cursor::BeforeInstr(c) => c == i || self.instr_prev(c) == i,
            Cursor::AfterInstr(c) => c == i || self.instr_next(c) == i,
            Cursor::BeforeBlock(b) => self.instr(i).block == b && self.instr_prev(i).is_none(),
            Cursor::AfterBlock(b) => self.instr(i).block == b && self.instr_next(i).is_none(),
        };
        if same {
            return Ok(false);
        }
        self.instr_remove(i);
        self.instr_insert(cursor, i)?;
        Ok(true)
    }

    /// `exec_node_remove` and `exec_node_insert_node_before` (or
    /// `exec_list_push_tail`) on the instruction list alone: the
    /// instruction moves within its block and its sources stay where they
    /// are in their use lists. `nir_opt_move` moves this way
    /// (nir_opt_move.c:96-114), not by `nir_instr_move`. The cursor is
    /// before an instruction or after the block, in the same block.
    pub fn exec_node_move(&mut self, cursor: Cursor, i: InstrId) -> Result<(), MaliError> {
        let block = self.instr(i).block;
        let (prev, next) = match cursor {
            Cursor::BeforeInstr(c) if self.instr(c).block == block && c != i => (self.instr(c).prev, c),
            Cursor::AfterBlock(b) if b == block => (self.block(b).last, InstrId::NONE),
            _ => return Err(MaliError::Defect(super::Defect::IrIndex)),
        };
        if prev == i {
            return Ok(());
        }
        let Instr { prev: old_prev, next: old_next, .. } = *self.instr(i);
        if old_prev.is_none() {
            self.blocks[block.ix()].first = old_next;
        } else {
            self.instrs[old_prev.ix()].next = old_next;
        }
        if old_next.is_none() {
            self.blocks[block.ix()].last = old_prev;
        } else {
            self.instrs[old_next.ix()].prev = old_prev;
        }
        /* The neighbours again, now that `i` is out of the list. */
        let (prev, next) = match cursor {
            Cursor::BeforeInstr(c) => (self.instr(c).prev, c),
            _ => (self.block(block).last, next),
        };
        self.instrs[i.ix()].prev = prev;
        self.instrs[i.ix()].next = next;
        if prev.is_none() {
            self.blocks[block.ix()].first = i;
        } else {
            self.instrs[prev.ix()].next = i;
        }
        if next.is_none() {
            self.blocks[block.ix()].last = i;
        } else {
            self.instrs[next.ix()].prev = i;
        }
        Ok(())
    }

    // ---- blocks ----

    /// `nir_metadata_preserve` (what `nir_progress(true, impl, preserved)`
    /// does): keep only the `preserved` metadata.
    pub fn metadata_preserve(&mut self, preserved: u32) {
        self.imp.valid_metadata &= preserved;
    }

    /// `nir_progress` (nir_metadata.c:72-96): on progress keep only the
    /// `preserved` metadata, else keep all; returns `progress`.
    pub fn progress(&mut self, progress: bool, preserved: u32) -> bool {
        if progress {
            self.metadata_preserve(preserved);
        }
        progress
    }

    // ---- what an instruction reads (nir.c) ----

    /// `nir_ssa_alu_instr_src_components` (nir.c:3277-3284): the lanes an
    /// ALU instruction reads of source `n`.
    pub fn ssa_alu_instr_src_components(&self, alu: InstrId, n: u32) -> u32 {
        let Kind::Alu { op, .. } = self.instr(alu).kind else { return 0 };
        match op.info().input_sizes[n as usize] {
            0 => self.def(self.instr(alu).def).comps as u32,
            size => size as u32,
        }
    }

    /// `nir_alu_instr_src_read_mask` (nir.c:3264-3275): the components of
    /// source `n`'s def that the used lanes read.
    pub fn alu_instr_src_read_mask(&self, alu: InstrId, n: u32) -> u32 {
        let swz = self.src(self.instr_src(alu, n)).swizzle;
        (0..self.ssa_alu_instr_src_components(alu, n) as usize).fold(0, |m, c| m | 1 << swz[c])
    }

    /// `nir_src_components_read` (nir.c:1837-1857) of an instruction's
    /// source: an ALU source's read mask, a store's write mask for the
    /// stored value (`get_store_value`, :1825-1835), else every component.
    pub fn src_components_read(&self, s: SrcId) -> u32 {
        let Parent::Instr(user) = self.src_parent(s) else { return 1 };
        let d = self.src_def(s);
        let full = (1u32 << self.def(d).comps) - 1;
        match self.instr(user).kind {
            Kind::Alu { .. } => {
                let n = self.instr_srcs(user).position(|x| x == s).unwrap_or(0) as u32;
                self.alu_instr_src_read_mask(user, n)
            }
            Kind::Intrinsic { op, .. } => match self.index(user, NirIndex::WriteMask) {
                Some(wrmask) => {
                    let value = if op == NirIntrinsic::StoreDeref { 1 } else { 0 };
                    if d == self.src_def(self.instr_src(user, value)) {
                        wrmask as u32
                    } else {
                        full
                    }
                }
                None => full,
            },
            _ => full,
        }
    }

    /// `nir_def_components_read` (nir.c:1859-1872): the components of `d`
    /// any use reads; an `if` reads the first.
    pub fn def_components_read(&self, d: DefId) -> u32 {
        let full = (1u32 << self.def(d).comps) - 1;
        let mut mask = 0;
        for s in self.foreach_use_including_if(d) {
            mask |= if self.src_is_if(s) { 1 } else { self.src_components_read(s) };
            if mask == full {
                return mask;
            }
        }
        mask
    }

    /// `nir_instr_free_and_dce` (nir.c:1412-1500): remove `i`, then every
    /// instruction whose defs that leaves unused (an intrinsic without
    /// `CAN_ELIMINATE` stays). Mesa removes them from a worklist; the order
    /// of the removals changes nothing a later pass reads, since removing a
    /// use does not reorder the others.
    pub fn instr_free_and_dce(&mut self, i: InstrId) {
        self.instr_remove(i);
        let n = self.instr_num_srcs(i);
        for k in 0..n {
            let d = self.src_def(self.instr_src(i, k));
            /* A def read twice is visited once. */
            if (0..k).any(|m| self.src_def(self.instr_src(i, m)) == d) {
                continue;
            }
            let di = self.def_instr(d);
            if !self.def_is_unused(d) {
                continue;
            }
            if let Kind::Intrinsic { op, .. } = self.instr(di).kind {
                if op.info().flags & intrinsics::flags::CAN_ELIMINATE == 0 {
                    continue;
                }
            }
            self.instr_free_and_dce(di);
        }
    }

    /// The impl's one block: a pass ported on step 1's shape
    /// (docs/notes/mali-shader-nir.md, section 2.3) refuses more blocks by
    /// name until it walks control flow (milestone M4).
    pub fn one_block(&self, pass: &'static str) -> Result<BlockId, PassError> {
        let body = self.imp.body;
        match self.cf(body.first).kind {
            CfKind::Block(b) if body.first == body.last => Ok(b),
            _ => Err(PassError::Refused { pass, shape: "control flow (more than one block)" }),
        }
    }

    /// The control flow `pan_nir_lower_vs_outputs` gives a vertex shader
    /// until its IDVS variants drop it (pan_nir_lower_vs_outputs.c:
    /// 316-340): the body's nodes are blocks and `if`s whose then and
    /// else lists are one block each, no loop, no `if` inside another.
    /// A pass ported on this shape walks the blocks in program order and
    /// takes dominance from [`Shader::flat_block_dominates`]; any other
    /// control flow is refused by name until milestone M4.
    pub fn flat_ifs(&self, pass: &'static str) -> Result<(), PassError> {
        let mut c = self.imp.body.first;
        while !c.is_none() {
            match self.cf(c).kind {
                CfKind::Block(_) => {}
                CfKind::If { then_list, else_list, .. } => {
                    for l in [then_list, else_list] {
                        if l.first != l.last || !matches!(self.cf(l.first).kind, CfKind::Block(_)) {
                            return Err(PassError::Refused { pass, shape: "an if with control flow inside" });
                        }
                    }
                }
                CfKind::Loop { .. } => return Err(PassError::Refused { pass, shape: "a loop" }),
            }
            c = self.cf(c).next;
        }
        Ok(())
    }

    /// `nir_block_dominates` on the shape of [`Shader::flat_ifs`], the
    /// block indices valid ([`Shader::index_blocks`]): a block dominates
    /// itself, and a block of the function body every block after it; a
    /// block inside an `if` dominates no other.
    pub fn flat_block_dominates(&self, a: BlockId, b: BlockId) -> bool {
        a == b || (self.cf(self.block(a).cf).parent.is_none() && self.block(a).index < self.block(b).index)
    }

    /// `nir_src_get_block` (nir.c:1653-1662): an instruction source's
    /// block, a phi source's predecessor, or for an `if` condition the
    /// block before the `if`.
    pub fn src_block(&self, s: SrcId) -> BlockId {
        match self.src(s).parent {
            Parent::Instr(i) if matches!(self.instr(i).kind, Kind::Phi) => self.src(s).pred,
            Parent::Instr(i) => self.instr(i).block,
            Parent::If(c) => match self.cf(self.cf(c).prev).kind {
                CfKind::Block(p) => p,
                _ => BlockId::NONE,
            },
        }
    }

    /// `nir_block_get_following_if`: the `if` right after a block.
    pub fn block_following_if(&self, b: BlockId) -> CfId {
        let next = self.cf(self.block(b).cf).next;
        if !next.is_none() && matches!(self.cf(next).kind, CfKind::If { .. }) {
            next
        } else {
            CfId::NONE
        }
    }

    /// Whether a block is inside an `if` (not in the function body).
    pub fn block_in_if(&self, b: BlockId) -> bool {
        !self.cf(self.block(b).cf).parent.is_none()
    }

    /// `nir_index_ssa_defs` (nir.c:2205-2219): number the defs top to
    /// bottom. `nir_print_shader` calls it before printing (nir_print.c:
    /// 3173-3178), so every NIR Mesa prints is numbered this way.
    pub fn index_ssa_defs(&mut self) {
        let mut index = 0;
        self.imp.valid_metadata &= !metadata::LIVE_DEFS;
        let mut b = self.start_block();
        while !b.is_none() {
            let mut i = self.block(b).first;
            while !i.is_none() {
                let d = self.instr(i).def;
                if !d.is_none() {
                    self.defs[d.ix()].index = index;
                    index += 1;
                }
                i = self.instr(i).next;
            }
            b = self.block_cf_tree_next(b);
        }
        self.imp.ssa_alloc = index;
    }

    /// The use lists `nir_shader_clone` (nir_clone.c) gives the copy: it
    /// clones the control-flow tree in order, inserting each instruction
    /// (its sources linked at their defs' tails, nir.c:1265-1310) and each
    /// `if` (its condition linked) before the nodes inside it, and the phi
    /// sources last (`fixup_phi_srcs`). So every list is in program order,
    /// whatever edits made the original's. Mesa compiles from a clone
    /// twice on panfrost (pan_shader.c:105, bifrost_compile.c:4379-4380);
    /// a pass that walks a use list sees this order there.
    pub fn clone_uses_order(&mut self) {
        let body = self.imp.body;
        let mut phis = AVec::new();
        self.relink_cf_list(body, &mut phis);
        for k in 0..phis.len() {
            let s = phis[k];
            self.use_unlink(s);
            self.use_link(s);
        }
    }

    fn relink_cf_list(&mut self, list: CfList, phis: &mut AVec<'a, SrcId>) {
        let mut c = list.first;
        while !c.is_none() {
            match self.cf(c).kind {
                CfKind::Block(b) => {
                    let mut i = self.block(b).first;
                    while !i.is_none() {
                        let is_phi = matches!(self.instr(i).kind, Kind::Phi);
                        let mut s = self.instr(i).first_src;
                        while !s.is_none() {
                            if self.srcs[s.ix()].linked {
                                if is_phi {
                                    /* an arena push fails only out of scratch; the
                                     * phi source then keeps its place */
                                    let _ = phis.push(self.arena, s);
                                } else {
                                    self.use_unlink(s);
                                    self.use_link(s);
                                }
                            }
                            s = self.srcs[s.ix()].next_src;
                        }
                        i = self.instr(i).next;
                    }
                }
                CfKind::If { cond, then_list, else_list, .. } => {
                    self.use_unlink(cond);
                    self.use_link(cond);
                    self.relink_cf_list(then_list, phis);
                    self.relink_cf_list(else_list, phis);
                }
                CfKind::Loop { body, cont, .. } => {
                    self.relink_cf_list(body, phis);
                    self.relink_cf_list(cont, phis);
                }
            }
            c = self.cf(c).next;
        }
    }

    /// `nir_cf_node_cf_tree_first`: the first block in a cf node.
    pub fn cf_tree_first(&self, c: CfId) -> BlockId {
        match self.cf(c).kind {
            CfKind::Block(b) => b,
            CfKind::If { then_list, .. } => self.cf_tree_first(then_list.first),
            CfKind::Loop { body, .. } => self.cf_tree_first(body.first),
        }
    }

    /// `nir_cf_node_cf_tree_last`: the last block in a cf node.
    pub fn cf_tree_last(&self, c: CfId) -> BlockId {
        match self.cf(c).kind {
            CfKind::Block(b) => b,
            CfKind::If { else_list, .. } => self.cf_tree_last(else_list.last),
            CfKind::Loop { body, cont, .. } => {
                self.cf_tree_last(if cont.last.is_none() { body.last } else { cont.last })
            }
        }
    }

    /// `nir_block_cf_tree_next` (nir.c:1948-1992): the next block in
    /// program order (`nir_foreach_block`), `NONE` after the last one; the
    /// end block is not in the walk.
    pub fn block_cf_tree_next(&self, b: BlockId) -> BlockId {
        let c = self.block(b).cf;
        let next = self.cf(c).next;
        if !next.is_none() {
            return self.cf_tree_first(next);
        }
        let parent = self.cf(c).parent;
        if parent.is_none() {
            return BlockId::NONE;
        }
        if b == self.cf_tree_last(parent) {
            return match self.cf(self.cf(parent).next).kind {
                CfKind::Block(n) => n,
                _ => BlockId::NONE,
            };
        }
        match self.cf(parent).kind {
            CfKind::If { else_list, .. } => self.cf_tree_first(else_list.first),
            CfKind::Loop { cont, .. } => self.cf_tree_first(cont.first),
            CfKind::Block(_) => BlockId::NONE,
        }
    }

    /// `nir_if_first_then_block` and the like: the blocks at the ends of
    /// an `if`'s two lists.
    pub fn if_blocks(&self, nif: CfId) -> IfBlocks {
        let CfKind::If { then_list, else_list, .. } = self.cf(nif).kind else {
            return IfBlocks {
                first_then: BlockId::NONE,
                last_then: BlockId::NONE,
                first_else: BlockId::NONE,
                last_else: BlockId::NONE,
            };
        };
        IfBlocks {
            first_then: self.cf_tree_first(then_list.first),
            last_then: self.cf_tree_last(then_list.last),
            first_else: self.cf_tree_first(else_list.first),
            last_else: self.cf_tree_last(else_list.last),
        }
    }

    /// `nir_block_ends_in_jump`.
    fn block_ends_in_jump(&self, b: BlockId) -> bool {
        let last = self.block(b).last;
        !last.is_none() && matches!(self.instr(last).kind, Kind::Jump { .. })
    }

    // ---- control-flow editing (nir_control_flow.c) ----

    /// `nir_if_create` (nir.c:756-776) with its condition (`nif->condition
    /// = nir_src_for_ssa(condition)`): an empty block in each list; the
    /// condition joins its def's use list when the `if` is inserted
    /// (`update_if_uses`).
    pub fn if_create(&mut self, condition: DefId) -> Result<CfId, MaliError> {
        let nif = CfId(self.cfs.len() as u32);
        let s = SrcId(self.srcs.len() as u32);
        self.srcs
            .push(
                self.arena,
                Src {
                    def: condition,
                    parent: Parent::If(nif),
                    prev_use: SrcId::NONE,
                    next_use: SrcId::NONE,
                    linked: false,
                    next_src: SrcId::NONE,
                    swizzle: IDENTITY,
                    pred: BlockId::NONE,
                    tex_src_type: TexSrcType::None,
                },
            )
            .map_err(oos)?;
        let empty = CfList { first: CfId::NONE, last: CfId::NONE };
        self.cfs
            .push(
                self.arena,
                Cf {
                    kind: CfKind::If { cond: s, then_list: empty, else_list: empty, control: 0 },
                    parent: CfId::NONE,
                    prev: CfId::NONE,
                    next: CfId::NONE,
                },
            )
            .map_err(oos)?;
        let then_block = self.block_create(nif)?;
        let else_block = self.block_create(nif)?;
        let (tc, ec) = (self.block(then_block).cf, self.block(else_block).cf);
        if let CfKind::If { ref mut then_list, ref mut else_list, .. } = self.cfs[nif.ix()].kind {
            *then_list = CfList { first: tc, last: tc };
            *else_list = CfList { first: ec, last: ec };
        }
        Ok(nif)
    }

    /// The list that holds `c`: the impl body, an `if` side or a loop part.
    fn cf_list_of(&mut self, c: CfId) -> &mut CfList {
        let parent = self.cf(c).parent;
        if parent.is_none() {
            return &mut self.imp.body;
        }
        let mut first = c;
        while !self.cf(first).prev.is_none() {
            first = self.cf(first).prev;
        }
        match self.cfs[parent.ix()].kind {
            CfKind::If { ref mut then_list, ref mut else_list, .. } => {
                if then_list.first == first {
                    then_list
                } else {
                    else_list
                }
            }
            CfKind::Loop { ref mut body, ref mut cont, .. } => {
                if body.first == first {
                    body
                } else {
                    cont
                }
            }
            CfKind::Block(_) => unreachable!("a block is no parent"),
        }
    }

    /// `exec_node_insert_after(&before->node, &node->node)` in the cf tree,
    /// with `node`'s parent set to `before`'s.
    fn cf_insert_after(&mut self, before: CfId, node: CfId) {
        let next = self.cf(before).next;
        let parent = self.cf(before).parent;
        let n = &mut self.cfs[node.ix()];
        n.parent = parent;
        n.prev = before;
        n.next = next;
        self.cfs[before.ix()].next = node;
        if next.is_none() {
            self.cf_list_of(before).last = node;
        } else {
            self.cfs[next.ix()].prev = node;
        }
    }

    /// `exec_node_insert_node_before(&after->node, &node->node)`.
    fn cf_insert_before(&mut self, after: CfId, node: CfId) {
        let prev = self.cf(after).prev;
        let parent = self.cf(after).parent;
        let n = &mut self.cfs[node.ix()];
        n.parent = parent;
        n.prev = prev;
        n.next = after;
        if prev.is_none() {
            /* The list's first node becomes `node`; find the list by
             * `after`, which is still linked as its first. */
            self.cf_list_of(after).first = node;
        } else {
            self.cfs[prev.ix()].next = node;
        }
        self.cfs[after.ix()].prev = node;
    }

    /// `link_blocks` (nir_control_flow.c:49-59).
    fn link_blocks(&mut self, pred: BlockId, succ1: BlockId, succ2: BlockId) -> Result<(), MaliError> {
        self.blocks[pred.ix()].succ = [succ1, succ2];
        if !succ1.is_none() {
            self.block_add_pred(succ1, pred)?;
        }
        if !succ2.is_none() {
            self.block_add_pred(succ2, pred)?;
        }
        Ok(())
    }

    /// `unlink_blocks` (:61-73).
    fn unlink_blocks(&mut self, pred: BlockId, succ: BlockId) {
        let p = &mut self.blocks[pred.ix()];
        if p.succ[0] == succ {
            p.succ[0] = p.succ[1];
            p.succ[1] = BlockId::NONE;
        } else {
            p.succ[1] = BlockId::NONE;
        }
        self.block_remove_pred(succ, pred);
    }

    /// `unlink_block_successors` (:75-82).
    fn unlink_block_successors(&mut self, b: BlockId) {
        let [s0, s1] = self.block(b).succ;
        if !s1.is_none() {
            self.unlink_blocks(b, s1);
        }
        if !s0.is_none() {
            self.unlink_blocks(b, s0);
        }
    }

    /// `rewrite_phi_preds` (:200-211): in each phi of `b`, the first source
    /// from `old_pred` now comes from `new_pred`.
    fn rewrite_phi_preds(&mut self, b: BlockId, old_pred: BlockId, new_pred: BlockId) {
        let mut phi = self.block(b).first;
        while !phi.is_none() && matches!(self.instr(phi).kind, Kind::Phi) {
            let mut s = self.instr(phi).first_src;
            while !s.is_none() {
                if self.src(s).pred == old_pred {
                    self.srcs[s.ix()].pred = new_pred;
                    break;
                }
                s = self.src(s).next_src;
            }
            phi = self.instr(phi).next;
        }
    }

    /// `remove_phi_src` (:452-464): every source from `pred` leaves the
    /// phis of `b` (its use list, then the phi's list).
    fn remove_phi_src(&mut self, b: BlockId, pred: BlockId) {
        let mut phi = self.block(b).first;
        while !phi.is_none() && matches!(self.instr(phi).kind, Kind::Phi) {
            let (mut prev, mut s) = (SrcId::NONE, self.instr(phi).first_src);
            while !s.is_none() {
                let next = self.src(s).next_src;
                if self.src(s).pred != pred {
                    prev = s;
                    s = next;
                    continue;
                }
                if self.src(s).linked {
                    self.use_unlink(s);
                }
                if prev.is_none() {
                    self.instrs[phi.ix()].first_src = next;
                } else {
                    self.srcs[prev.ix()].next_src = next;
                }
                if next.is_none() {
                    self.instrs[phi.ix()].last_src = prev;
                }
                self.instrs[phi.ix()].num_srcs -= 1;
                s = next;
            }
            phi = self.instr(phi).next;
        }
    }

    /// `move_successors` (:233-251): `source`'s successors become `dest`'s,
    /// their phis' sources from `source` now from `dest`.
    fn move_successors(&mut self, source: BlockId, dest: BlockId) -> Result<(), MaliError> {
        let [s1, s2] = self.block(source).succ;
        for s in [s1, s2] {
            if !s.is_none() {
                self.unlink_blocks(source, s);
                self.rewrite_phi_preds(s, source, dest);
            }
        }
        self.unlink_block_successors(dest);
        self.link_blocks(dest, s1, s2)
    }

    /// `split_block_end` (:307-324) of a block that does not end in a jump:
    /// a new block after it takes its successors (`move_successors`). A
    /// block that ends in a jump would take the successors it has without
    /// one (`block_add_normal_succs`, :253-305), which is not ported: it is
    /// refused.
    fn split_block_end(&mut self, b: BlockId) -> Result<BlockId, MaliError> {
        if self.block_ends_in_jump(b) {
            return Err(MaliError::ControlFlow);
        }
        let parent = self.cf(self.block(b).cf).parent;
        let new = self.block_create(parent)?;
        let (bc, nc) = (self.block(b).cf, self.block(new).cf);
        self.cf_insert_after(bc, nc);
        self.move_successors(b, new)?;
        Ok(new)
    }

    /// `split_block_beginning` (:179-198): a new empty block before `b`
    /// takes its predecessors (`replace_pred_succs`, :147-171) and its
    /// phis, which keep their sources.
    fn split_block_beginning(&mut self, b: BlockId) -> Result<BlockId, MaliError> {
        let parent = self.cf(self.block(b).cf).parent;
        let new = self.block_create(parent)?;
        let (bc, nc) = (self.block(b).cf, self.block(new).cf);
        self.cf_insert_before(bc, nc);
        let n = self.block(b).num_preds;
        for k in 0..n {
            let pred = self.preds[(self.block(b).preds_at + k) as usize];
            let p = &mut self.blocks[pred.ix()];
            if p.succ[0] == b {
                p.succ[0] = new;
            } else {
                p.succ[1] = new;
            }
            self.block_add_pred(new, pred)?;
        }
        self.blocks[b.ix()].num_preds = 0;
        /* nir_foreach_phi_safe: exec_node_remove, then
         * exec_list_push_tail on the new block */
        loop {
            let phi = self.block(b).first;
            if phi.is_none() || !matches!(self.instr(phi).kind, Kind::Phi) {
                break;
            }
            let next = self.instr(phi).next;
            self.blocks[b.ix()].first = next;
            if next.is_none() {
                self.blocks[b.ix()].last = InstrId::NONE;
            } else {
                self.instrs[next.ix()].prev = InstrId::NONE;
            }
            let last = self.block(new).last;
            {
                let c = &mut self.instrs[phi.ix()];
                c.block = new;
                c.prev = last;
                c.next = InstrId::NONE;
            }
            if last.is_none() {
                self.blocks[new.ix()].first = phi;
            } else {
                self.instrs[last.ix()].next = phi;
            }
            self.blocks[new.ix()].last = phi;
        }
        Ok(new)
    }

    /// `split_block_before_instr` (:326-343): the instructions before
    /// `i` move to a new block in front.
    fn split_block_before_instr(&mut self, i: InstrId) -> Result<BlockId, MaliError> {
        if matches!(self.instr(i).kind, Kind::Phi) {
            return Err(MaliError::ControlFlow);
        }
        let block = self.instr(i).block;
        let new = self.split_block_beginning(block)?;
        let mut cur = self.block(block).first;
        while cur != i {
            let next = self.instr(cur).next;
            /* exec_node_remove, then exec_list_push_tail on the new block */
            self.blocks[block.ix()].first = next;
            self.instrs[next.ix()].prev = InstrId::NONE;
            let last = self.block(new).last;
            {
                let c = &mut self.instrs[cur.ix()];
                c.block = new;
                c.prev = last;
                c.next = InstrId::NONE;
            }
            if last.is_none() {
                self.blocks[new.ix()].first = cur;
            } else {
                self.instrs[last.ix()].next = cur;
            }
            self.blocks[new.ix()].last = cur;
            cur = next;
        }
        Ok(new)
    }

    /// `split_block_cursor` (:351-397).
    fn split_block_cursor(&mut self, cursor: Cursor) -> Result<(BlockId, BlockId), MaliError> {
        Ok(match cursor {
            Cursor::BeforeBlock(b) => (self.split_block_beginning(b)?, b),
            Cursor::AfterBlock(b) => (b, self.split_block_end(b)?),
            Cursor::BeforeInstr(i) => {
                let after = self.instr(i).block;
                (self.split_block_before_instr(i)?, after)
            }
            Cursor::AfterInstr(i) => {
                let block = self.instr(i).block;
                let next = self.instr_next(i);
                if next.is_none() {
                    (block, self.split_block_end(block)?)
                } else {
                    (self.split_block_before_instr(next)?, block)
                }
            }
        })
    }

    /// `nir_cf_node_insert` (:603-627) of an `if` made by
    /// [`Shader::if_create`] or a loop made by [`Shader::loop_create`]:
    /// split the block at the cursor, link an `if`'s condition
    /// (`update_if_uses`, :546-557), put the node between the two halves
    /// and link the blocks (`insert_non_block`, :399-408, with
    /// `link_block_to_non_block` :112-145 and `link_non_block_to_block`
    /// :84-110: the block before enters the `if`'s two sides or the loop's
    /// header; the `if`'s sides that do not end in a jump enter the block
    /// after; a loop links nothing to the block after, its `break`s do).
    /// Inserting a block is not ported and refused.
    pub fn cf_node_insert(&mut self, cursor: Cursor, node: CfId) -> Result<(), MaliError> {
        let is_if = match self.cf(node).kind {
            CfKind::If { .. } => true,
            CfKind::Loop { .. } => false,
            CfKind::Block(_) => return Err(MaliError::ControlFlow),
        };
        let (before, after) = self.split_block_cursor(cursor)?;
        if let CfKind::If { cond, .. } = self.cf(node).kind {
            self.use_link(cond);
        }
        let bc = self.block(before).cf;
        self.cf_insert_after(bc, node);
        if is_if {
            let ib = self.if_blocks(node);
            if !self.block_ends_in_jump(before) {
                self.unlink_block_successors(before);
                self.link_blocks(before, ib.first_then, ib.first_else)?;
            }
            for last in [ib.last_then, ib.last_else] {
                if !self.block_ends_in_jump(last) {
                    self.unlink_block_successors(last);
                    self.link_blocks(last, after, BlockId::NONE)?;
                }
            }
        } else if !self.block_ends_in_jump(before) {
            let header = self.cf_tree_first(node);
            self.unlink_block_successors(before);
            self.link_blocks(before, header, BlockId::NONE)?;
        }
        Ok(())
    }

    /// `exec_node_remove` then `exec_list_push_tail` into `b` (with
    /// `instr->block = b`): the instruction goes to the end of another
    /// block, its sources unchanged in their use lists.
    pub fn instr_push_tail(&mut self, b: BlockId, i: InstrId) {
        let Instr { block, prev, next, .. } = *self.instr(i);
        if prev.is_none() {
            self.blocks[block.ix()].first = next;
        } else {
            self.instrs[prev.ix()].next = next;
        }
        if next.is_none() {
            self.blocks[block.ix()].last = prev;
        } else {
            self.instrs[next.ix()].prev = prev;
        }
        self.instr_append_to(b, i);
    }

    /// Moves an instruction already out of its block's list to the end of
    /// `b`, its sources unchanged.
    fn instr_append_to(&mut self, b: BlockId, i: InstrId) {
        let last = self.block(b).last;
        {
            let ins = &mut self.instrs[i.ix()];
            ins.block = b;
            ins.prev = last;
            ins.next = InstrId::NONE;
        }
        if last.is_none() {
            self.blocks[b.ix()].first = i;
        } else {
            self.instrs[last.ix()].next = i;
        }
        self.blocks[b.ix()].last = i;
    }

    /// `nir_loop_create` (nir.c:778-799): a loop of one empty body block
    /// that is its own successor and predecessor, no continue construct;
    /// assumed divergent until proven otherwise.
    pub fn loop_create(&mut self) -> Result<CfId, MaliError> {
        let lp = CfId(self.cfs.len() as u32);
        let empty = CfList { first: CfId::NONE, last: CfId::NONE };
        self.cfs
            .push(
                self.arena,
                Cf {
                    kind: CfKind::Loop {
                        body: empty,
                        cont: empty,
                        control: 0,
                        divergent_continue: true,
                        divergent_break: true,
                        do_while: false,
                        partially_unrolled: false,
                    },
                    parent: CfId::NONE,
                    prev: CfId::NONE,
                    next: CfId::NONE,
                },
            )
            .map_err(oos)?;
        let body = self.block_create(lp)?;
        let bc = self.block(body).cf;
        if let CfKind::Loop { body: ref mut l, .. } = self.cfs[lp.ix()].kind {
            *l = CfList { first: bc, last: bc };
        }
        self.blocks[body.ix()].succ[0] = body;
        self.block_add_pred(body, body)?;
        Ok(lp)
    }

    /// `nearest_loop` (:410-418): the innermost loop around `c`.
    fn nearest_loop(&self, mut c: CfId) -> Option<CfId> {
        while !c.is_none() {
            if let CfKind::Loop { .. } = self.cf(c).kind {
                return Some(c);
            }
            c = self.cf(c).parent;
        }
        None
    }

    /// `nir_handle_add_jump` (:467-517), after a jump became block `b`'s
    /// last instruction: `b` leaves its successors (and their phis), then
    /// enters the jump's target: the end block for a `return`, `halt` or
    /// `abort`, the block after the innermost loop for a `break`. A
    /// `continue` enters the loop's continue construct, which the core does
    /// not make (`nir_loop_add_continue_construct`), and a `goto` its
    /// target, which the core does not set: both are refused.
    fn handle_add_jump(&mut self, b: BlockId) -> Result<(), MaliError> {
        let Kind::Jump { kind, .. } = self.instr(self.block(b).last).kind else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let target = match kind {
            JumpKind::Return | JumpKind::Halt | JumpKind::Abort => self.imp.end_block,
            JumpKind::Break => {
                let lp = self.nearest_loop(self.block(b).cf).ok_or(MaliError::ControlFlow)?;
                match self.cf(self.cf(lp).next).kind {
                    CfKind::Block(after) => after,
                    _ => return Err(MaliError::Defect(super::Defect::IrIndex)),
                }
            }
            JumpKind::Continue | JumpKind::Goto | JumpKind::GotoIf => return Err(MaliError::ControlFlow),
        };
        for s in self.block(b).succ {
            if !s.is_none() {
                self.remove_phi_src(s, b);
            }
        }
        self.unlink_block_successors(b);
        self.metadata_preserve(metadata::NONE);
        self.link_blocks(b, target, BlockId::NONE)
    }

    /// `nir_handle_remove_jump` (nir_control_flow.c:519-538): the block
    /// leaves its successors (and their phis) and takes the ones it has
    /// without a jump. Out of scratch, the undef phi sources of
    /// `block_add_normal_succs` are not made; that cannot happen in a pass
    /// whose scratch held the jump.
    fn handle_remove_jump(&mut self, b: BlockId) {
        for s in self.block(b).succ {
            if !s.is_none() {
                self.remove_phi_src(s, b);
            }
        }
        self.unlink_block_successors(b);
        let _ = self.block_add_normal_succs(b);
        self.metadata_preserve(metadata::NONE);
    }

    /// `block_add_normal_succs` (nir_control_flow.c:253-305): the
    /// successors of a block that does not end in a jump, with undef phi
    /// sources for it there (`nir_insert_phi_undef`, :212-225).
    fn block_add_normal_succs(&mut self, b: BlockId) -> Result<(), MaliError> {
        let c = self.block(b).cf;
        let next = self.cf(c).next;
        let parent = self.cf(c).parent;
        if next.is_none() {
            if parent.is_none() {
                let end = self.imp.end_block;
                return self.link_blocks(b, end, BlockId::NONE);
            }
            let target = match self.cf(parent).kind {
                CfKind::If { .. } => match self.cf(self.cf(parent).next).kind {
                    CfKind::Block(n) => n,
                    _ => return Err(MaliError::ControlFlow),
                },
                CfKind::Loop { body, .. } => self.cf_tree_first(body.first),
                CfKind::Block(_) => return Err(MaliError::ControlFlow),
            };
            self.link_blocks(b, target, BlockId::NONE)?;
            return self.insert_phi_undef(target, b);
        }
        match self.cf(next).kind {
            CfKind::If { .. } => {
                let ib = self.if_blocks(next);
                self.link_blocks(b, ib.first_then, ib.first_else)?;
                self.insert_phi_undef(ib.first_then, b)?;
                self.insert_phi_undef(ib.first_else, b)
            }
            CfKind::Loop { .. } => {
                let first = self.cf_tree_first(next);
                self.link_blocks(b, first, BlockId::NONE)?;
                self.insert_phi_undef(first, b)
            }
            CfKind::Block(_) => Ok(()),
        }
    }

    /// `nir_insert_phi_undef` (nir_control_flow.c:212-225): each phi of
    /// `b` reads an undef (made at the top of the impl) from `pred`.
    fn insert_phi_undef(&mut self, b: BlockId, pred: BlockId) -> Result<(), MaliError> {
        let mut phi = self.block(b).first;
        while !phi.is_none() && matches!(self.instr(phi).kind, Kind::Phi) {
            let (comps, bits) = (self.def(self.instr(phi).def).comps, self.def(self.instr(phi).def).bits);
            let u = self.undef_create(comps, bits)?;
            let at = self.before_cf_list(self.imp.body);
            self.instr_insert(at, u)?;
            let ud = self.instr(u).def;
            self.phi_add_src(phi, pred, ud)?;
            phi = self.instr(phi).next;
        }
        Ok(())
    }

    /// `nir_index_blocks` (nir.c:2176-2190): blocks in program order, the
    /// end block last.
    pub fn index_blocks(&mut self) {
        if self.imp.valid_metadata & metadata::BLOCK_INDEX != 0 {
            return;
        }
        let mut index = 0;
        self.index_cf_list(self.imp.body, &mut index);
        let end = self.imp.end_block;
        self.blocks[end.ix()].index = index;
        self.imp.valid_metadata |= metadata::BLOCK_INDEX;
    }

    fn index_cf_list(&mut self, l: CfList, index: &mut u32) {
        let mut c = l.first;
        while !c.is_none() {
            match self.cf(c).kind {
                CfKind::Block(b) => {
                    self.blocks[b.ix()].index = *index;
                    *index += 1;
                }
                CfKind::If { then_list, else_list, .. } => {
                    self.index_cf_list(then_list, index);
                    self.index_cf_list(else_list, index);
                }
                CfKind::Loop { body, cont, .. } => {
                    self.index_cf_list(body, index);
                    self.index_cf_list(cont, index);
                }
            }
            c = self.cf(c).next;
        }
    }

    // ---- dominance (nir_dominance.c) ----

    /// `nir_calc_dominance_impl` (nir_dominance.c:169-200): the immediate
    /// dominator of every block (Cooper, Harvey and Kennedy's iteration,
    /// `calc_dominance` :72-90 with `intersect` :54-70) and the pre- and
    /// post-order indices of the dominance tree (`calc_dfs_indices`
    /// :155-167), the children in block order (`calc_dom_children`). The
    /// block indices are made first. Computed on every call: the core's
    /// edits do not all keep `valid_metadata` up to date. The frontiers are
    /// not made (no pass here reads them yet).
    pub fn calc_dominance(&mut self) {
        self.imp.valid_metadata &= !metadata::BLOCK_INDEX;
        self.index_blocks();
        let start = self.start_block();
        let mut b = start;
        while !b.is_none() {
            let m = &mut self.blocks[b.ix()];
            m.idom = if b == start { b } else { BlockId::NONE };
            m.dom_pre = u32::MAX;
            m.dom_post = 0;
            b = self.block_cf_tree_next(b);
        }
        let mut progress = true;
        while progress {
            progress = false;
            let mut b = self.block_cf_tree_next(start);
            while !b.is_none() {
                let mut new_idom = BlockId::NONE;
                for k in 0..self.block(b).num_preds {
                    let pred = self.preds[(self.block(b).preds_at + k) as usize];
                    if self.block(pred).idom.is_none() {
                        continue;
                    }
                    new_idom = if new_idom.is_none() { pred } else { self.dom_intersect(pred, new_idom) };
                }
                if self.block(b).idom != new_idom {
                    self.blocks[b.ix()].idom = new_idom;
                    progress = true;
                }
                b = self.block_cf_tree_next(b);
            }
        }
        self.blocks[start.ix()].idom = BlockId::NONE;
        let mut index = 1;
        self.dom_dfs(start, &mut index);
        self.imp.valid_metadata |= metadata::DOMINANCE;
    }

    /// `intersect` (nir_dominance.c:54-70): the blocks are indexed in
    /// reverse post-order, so the walk goes to the lower index.
    fn dom_intersect(&self, mut b1: BlockId, mut b2: BlockId) -> BlockId {
        while b1 != b2 {
            while self.block(b1).index > self.block(b2).index {
                b1 = self.block(b1).idom;
            }
            while self.block(b2).index > self.block(b1).index {
                b2 = self.block(b2).idom;
            }
        }
        b1
    }

    /// `calc_dfs_indices` (nir_dominance.c:155-167), the children in the
    /// order `calc_dom_children` gives them (block order).
    fn dom_dfs(&mut self, b: BlockId, index: &mut u32) {
        self.blocks[b.ix()].dom_pre = *index;
        *index += 1;
        let mut c = self.start_block();
        while !c.is_none() {
            if self.block(c).idom == b && c != b {
                self.dom_dfs(c, index);
            }
            c = self.block_cf_tree_next(c);
        }
        self.blocks[b.ix()].dom_post = *index;
        *index += 1;
    }

    /// `nir_block_dominates` (nir_dominance.c:222-235), after
    /// [`Shader::calc_dominance`]: an unreachable block is dominated by
    /// none and dominates none.
    pub fn block_dominates(&self, parent: BlockId, child: BlockId) -> bool {
        let (p, c) = (self.block(parent), self.block(child));
        c.dom_pre >= p.dom_pre && c.dom_post <= p.dom_post
    }

    /// `nir_block_is_reachable` (nir.h:3518-3523), after
    /// [`Shader::calc_dominance`]: the dominance walk reached the block.
    pub fn block_is_reachable(&self, b: BlockId) -> bool {
        self.block(b).dom_post != 0
    }

    /// `nir_dominance_lca` (nir_dominance_lca.c:153-176), after
    /// [`Shader::calc_dominance`]: the closest block that dominates both;
    /// an unreachable or `NONE` block gives the other one when that is
    /// reachable, else `NONE`. Mesa answers with a range-minimum table;
    /// the least common ancestor is one block, so the port climbs the
    /// immediate dominators.
    pub fn dominance_lca(&self, b1: BlockId, b2: BlockId) -> BlockId {
        let reachable = |b: BlockId| !b.is_none() && self.block_is_reachable(b);
        if !reachable(b1) {
            return if reachable(b2) { b2 } else { BlockId::NONE };
        }
        if !reachable(b2) {
            return b1;
        }
        let mut a = b1;
        while !self.block_dominates(a, b2) {
            a = self.block(a).idom;
        }
        a
    }

    /// `nir_loop_has_back_edge` (nir.c:4029-4039): the header has a
    /// predecessor other than the block before the loop.
    pub fn loop_has_back_edge(&self, lp: CfId) -> bool {
        let CfKind::Loop { body, .. } = self.cf(lp).kind else { return false };
        let header = self.cf_tree_first(body.first);
        let CfKind::Block(preheader) = self.cf(self.cf(lp).prev).kind else { return true };
        let preds = self.block_preds(header);
        let has_preheader = preds.contains(&preheader);
        preds.len() - has_preheader as usize > 0
    }

    /// `nir_block_is_unreachable` (nir_dominance.c:237-247), after
    /// [`Shader::calc_dominance`].
    pub fn block_is_unreachable(&self, b: BlockId) -> bool {
        self.block(b).index > 0 && self.block(b).idom.is_none()
    }

    // ---- moving control flow (nir_control_flow.c) ----

    /// `exec_node_remove` of a cf node: its list loses it.
    fn cf_unlink(&mut self, c: CfId) {
        let (prev, next) = (self.cf(c).prev, self.cf(c).next);
        if prev.is_none() || next.is_none() {
            /* one lookup: the list is found by its first node */
            let list = self.cf_list_of(c);
            if prev.is_none() {
                list.first = next;
            }
            if next.is_none() {
                list.last = prev;
            }
        }
        if !prev.is_none() {
            self.cfs[prev.ix()].next = next;
        }
        if !next.is_none() {
            self.cfs[next.ix()].prev = prev;
        }
        let n = &mut self.cfs[c.ix()];
        n.prev = CfId::NONE;
        n.next = CfId::NONE;
    }

    /// `stitch_blocks` (nir_control_flow.c:567-601): `after` goes, its
    /// instructions to the end of `before`, its successors to `before`
    /// (an `after` behind a jump must be empty and only leaves its
    /// successors). Returns the cursor between the two.
    fn stitch_blocks(&mut self, before: BlockId, after: BlockId) -> Result<Cursor, MaliError> {
        if self.block_ends_in_jump(before) {
            if !self.block(after).first.is_none() {
                return Err(MaliError::ControlFlow);
            }
            for s in self.block(after).succ {
                if !s.is_none() {
                    self.remove_phi_src(s, after);
                }
            }
            self.unlink_block_successors(after);
            self.cf_unlink(self.block(after).cf);
            return Ok(Cursor::AfterBlock(before));
        }
        let last_before = self.block(before).last;
        self.move_successors(after, before)?;
        let mut i = self.block(after).first;
        while !i.is_none() {
            let n = self.instr(i).next;
            self.instr_append_to(before, i);
            i = n;
        }
        self.blocks[after.ix()].first = InstrId::NONE;
        self.blocks[after.ix()].last = InstrId::NONE;
        self.cf_unlink(self.block(after).cf);
        Ok(if last_before.is_none() { Cursor::BeforeBlock(before) } else { Cursor::AfterInstr(last_before) })
    }

    /// `nir_cf_extract` (nir_control_flow.c:697-757): the nodes between the
    /// two cursors leave the tree (their parent unset, the list returned;
    /// their blocks keep their links to each other), and the blocks around
    /// them are stitched. Returns the list and the cursor where it was.
    pub fn cf_extract(&mut self, begin: Cursor, end: Cursor) -> Result<(CfList, Cursor), MaliError> {
        let empty = CfList { first: CfId::NONE, last: CfId::NONE };
        if self.cursors_equal(begin, end) {
            return Ok((empty, begin));
        }
        let (block_before, mut block_begin) = self.split_block_cursor(begin)?;
        let end = match end {
            Cursor::AfterBlock(b) if b == block_before => Cursor::AfterBlock(block_begin),
            e => e,
        };
        let (block_end, block_after) = self.split_block_cursor(end)?;
        if block_begin == block_after {
            block_begin = block_end;
        }
        self.imp.valid_metadata = metadata::NONE;
        let (first, last) = (self.block(block_begin).cf, self.block(block_end).cf);
        let (mut c, mut prev) = (first, CfId::NONE);
        loop {
            let next = self.cf(c).next;
            self.cf_unlink(c);
            self.cfs[c.ix()].parent = CfId::NONE;
            if !prev.is_none() {
                self.cfs[prev.ix()].next = c;
                self.cfs[c.ix()].prev = prev;
            }
            if c == last {
                break;
            }
            prev = c;
            c = next;
        }
        let at = self.stitch_blocks(block_before, block_after)?;
        Ok((CfList { first, last }, at))
    }

    /// `nir_cf_reinsert` (nir_control_flow.c:814-841) of a list from
    /// [`Shader::cf_extract`] of this impl: its nodes go between the two
    /// halves of the block split at the cursor, and its first and last
    /// blocks are stitched to them. Returns the cursor at the end of the
    /// inserted code.
    pub fn cf_reinsert(&mut self, list: CfList, cursor: Cursor) -> Result<Cursor, MaliError> {
        if list.first.is_none() {
            return Ok(cursor);
        }
        let (before, after) = self.split_block_cursor(cursor)?;
        let parent = self.cf(self.block(before).cf).parent;
        let ac = self.block(after).cf;
        let mut c = list.first;
        while !c.is_none() {
            let next = self.cf(c).next;
            self.cfs[c.ix()].next = CfId::NONE;
            self.cfs[c.ix()].prev = CfId::NONE;
            self.cf_insert_before(ac, c);
            self.cfs[c.ix()].parent = parent;
            c = next;
        }
        let CfKind::Block(first) = self.cf(self.cf(self.block(before).cf).next).kind else {
            return Err(MaliError::ControlFlow);
        };
        self.stitch_blocks(before, first)?;
        let CfKind::Block(last) = self.cf(self.cf(ac).prev).kind else {
            return Err(MaliError::ControlFlow);
        };
        self.stitch_blocks(last, after)
    }

    /// `nir_cf_delete` (nir_control_flow.c:843-849) with `cleanup_cf_node`
    /// (:642-695): the instructions of an extracted list go; a def they
    /// leave used takes an `undef` made at the top of the impl
    /// (`replace_ssa_def_uses`, :628-640: one per def, used or not), an
    /// `if` condition leaves its def's uses, a jump its successors
    /// (`unlink_jump`, without the successors it has without a jump).
    pub fn cf_delete(&mut self, list: CfList) -> Result<(), MaliError> {
        let mut c = list.first;
        while !c.is_none() {
            let next = self.cf(c).next;
            self.cleanup_cf_node(c)?;
            c = next;
        }
        Ok(())
    }

    fn cleanup_cf_node(&mut self, c: CfId) -> Result<(), MaliError> {
        match self.cf(c).kind {
            CfKind::Block(b) => {
                let mut i = self.block(b).first;
                while !i.is_none() {
                    let next = self.instr(i).next;
                    if let Kind::Jump { .. } = self.instr(i).kind {
                        for s in self.block(b).succ {
                            if !s.is_none() {
                                self.remove_phi_src(s, b);
                            }
                        }
                        self.unlink_block_successors(b);
                    } else {
                        let d = self.instr(i).def;
                        if !d.is_none() {
                            let (comps, bits) = (self.def(d).comps, self.def(d).bits);
                            let u = self.undef_create(comps, bits)?;
                            let at = self.before_cf_list(self.imp.body);
                            self.instr_insert(at, u)?;
                            let ud = self.instr(u).def;
                            self.def_rewrite_uses(d, ud);
                        }
                        self.instr_remove(i);
                    }
                    i = next;
                }
            }
            CfKind::If { cond, then_list, else_list, .. } => {
                for l in [then_list, else_list] {
                    let mut k = l.first;
                    while !k.is_none() {
                        let next = self.cf(k).next;
                        self.cleanup_cf_node(k)?;
                        k = next;
                    }
                }
                if self.srcs[cond.ix()].linked {
                    self.use_unlink(cond);
                }
            }
            CfKind::Loop { body, cont, .. } => {
                for l in [body, cont] {
                    let mut k = l.first;
                    while !k.is_none() {
                        let next = self.cf(k).next;
                        self.cleanup_cf_node(k)?;
                        k = next;
                    }
                }
            }
        }
        Ok(())
    }

    /// `nir_cf_node_remove` (nir_control_flow.h:167-174): extract the node
    /// and delete it.
    pub fn cf_node_remove(&mut self, c: CfId) -> Result<(), MaliError> {
        let (begin, end) = (self.before_cf_node(c), self.after_cf_node(c));
        let (list, _) = self.cf_extract(begin, end)?;
        self.cf_delete(list)
    }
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
        self.next = self.sh.src(s).next_src;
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

impl<'s, 'r, 'a> Builder<'s, 'r, 'a> {
    /// `nir_builder_at`.
    pub fn at(sh: &'s mut Shader<'r, 'a>, cursor: Cursor) -> Builder<'s, 'r, 'a> {
        Builder { sh, cursor, fp_math_ctrl: 0, constant_fold_alu: false }
    }

    /// `nir_builder_instr_insert`.
    pub fn insert(&mut self, i: InstrId) -> Result<(), MaliError> {
        self.sh.instr_insert(self.cursor, i)?;
        self.cursor = Cursor::AfterInstr(i);
        Ok(())
    }

    /// `nir_build_alu` and `nir_builder_alu_instr_finish_and_insert`
    /// (nir_builder.c:69-133): the def's components from the unsized
    /// inputs, its bit size from the output type or the first unsized
    /// input, 32 when neither says. With `constant_fold_alu` the new
    /// instruction is folded first (`nir_try_constant_fold_alu`,
    /// :125-131): when it folds, the fold's def (built at the cursor) is
    /// returned and the instruction is never inserted.
    pub fn alu(&mut self, op: NirOp, srcs: &[AluSrc]) -> Result<DefId, MaliError> {
        self.alu_comps(op, 0, srcs)
    }

    /// [`Builder::alu`] with the def's component count given (0: from the
    /// sources): what a pass that builds `nir_alu_instr` itself and reads
    /// through swizzles makes (a scalar `fmul` of `%1.x`, `%6`).
    pub fn alu_comps(&mut self, op: NirOp, comps: u8, srcs: &[AluSrc]) -> Result<DefId, MaliError> {
        let info = op.info();
        debug_assert_eq!(srcs.len(), info.num_inputs as usize);
        let mut comps = if comps != 0 { comps } else { info.output_size };
        if comps == 0 {
            for (k, s) in srcs.iter().enumerate() {
                if info.input_sizes[k] == 0 {
                    comps = comps.max(self.sh.def(s.def).comps);
                }
            }
        }
        let mut bits = AluType(info.output_type).size();
        if bits == 0 {
            for (k, s) in srcs.iter().enumerate() {
                if AluType(info.input_types[k]).size() == 0 {
                    bits = self.sh.def(s.def).bits;
                    break;
                }
            }
        }
        if bits == 0 {
            bits = 32;
        }
        let i = self.sh.alu_create(op, srcs, comps, bits)?;
        if let Kind::Alu { ref mut fp_math_ctrl, .. } = self.sh.instrs[i.ix()].kind {
            /* nir_op_valid_fp_math_ctrl */
            *fp_math_ctrl = self.fp_math_ctrl & info.valid_fp_math_ctrl;
        }
        if self.constant_fold_alu {
            if let Some(d) = opt_constant_folding::try_constant_fold_alu(self, i, op)? {
                return Ok(d);
            }
        }
        self.insert(i)?;
        Ok(self.sh.instr(i).def)
    }

    /// `nir_build_imm`: a load_const of `values`, one per component.
    pub fn load_const(&mut self, bits: u8, values: &[u64]) -> Result<DefId, MaliError> {
        let i = self.sh.load_const_create(bits, values)?;
        self.insert(i)?;
        Ok(self.sh.instr(i).def)
    }

    /// `nir_imm_int` / `nir_imm_intN_t` of one component.
    pub fn imm(&mut self, bits: u8, v: u64) -> Result<DefId, MaliError> {
        self.load_const(bits, &[v])
    }

    /// `nir_imm_float`.
    pub fn imm_f32(&mut self, v: f32) -> Result<DefId, MaliError> {
        self.load_const(32, &[v.to_bits() as u64])
    }

    /// `nir_undef` (nir_builder.h:359-370): the `undef` goes at the top of
    /// the impl, not at the cursor (`nir_builder_instr_insert_at_top`,
    /// nir_builder.c:514-525); the cursor moves after it only when it was
    /// at the top.
    pub fn undef(&mut self, comps: u8, bits: u8) -> Result<DefId, MaliError> {
        let i = self.sh.undef_create(comps, bits)?;
        let top = self.sh.before_impl();
        let at_top = self.sh.cursors_equal(self.cursor, top);
        self.sh.instr_insert(top, i)?;
        if at_top {
            self.cursor = Cursor::AfterInstr(i);
        }
        Ok(self.sh.instr(i).def)
    }

    /// An intrinsic with its sources and indices; the def (`NONE` without
    /// one) has `dest_components` components, or `num_components` when
    /// that is 0, of `bits`.
    pub fn intrinsic(
        &mut self,
        op: NirIntrinsic,
        num_components: u8,
        bits: u8,
        srcs: &[DefId],
        indices: &[Ix],
    ) -> Result<DefId, MaliError> {
        let info = op.info();
        let dest = if info.has_dest {
            let n = if info.dest_components == 0 { num_components } else { info.dest_components };
            Some((n, bits))
        } else {
            None
        };
        let i = self.sh.intrinsic_create(op, num_components, srcs, dest)?;
        for ix in indices {
            let ok = match *ix {
                Ix::Set(idx, v) => self.sh.set_index(i, idx, v),
                Ix::Io(io) => self.sh.set_io_semantics(i, io),
            };
            debug_assert!(ok, "{:?} has no index {:?}", op, ix);
        }
        self.insert(i)?;
        Ok(self.sh.instr(i).def)
    }

    /// `nir_build_deref_var`.
    pub fn deref_var(&mut self, var: VarId) -> Result<DefId, MaliError> {
        let i = self.sh.deref_var_create(var)?;
        self.insert(i)?;
        Ok(self.sh.instr(i).def)
    }

    /// `nir_push_if` (nir_builder.c:545-552): an `if` at the cursor, the
    /// cursor then at the start of its then list.
    pub fn push_if(&mut self, condition: DefId) -> Result<CfId, MaliError> {
        let nif = self.sh.if_create(condition)?;
        self.sh.cf_node_insert(self.cursor, nif)?;
        self.cursor = Cursor::BeforeBlock(self.sh.if_blocks(nif).first_then);
        Ok(nif)
    }

    /// `nir_push_else` (:555-565) of a given `if`.
    pub fn push_else(&mut self, nif: CfId) {
        self.cursor = Cursor::BeforeBlock(self.sh.if_blocks(nif).first_else);
    }

    /// `nir_pop_if` (:568-577) of a given `if`: the cursor after it.
    pub fn pop_if(&mut self, nif: CfId) {
        self.cursor = self.sh.after_cf_node(nif);
    }

    /// `nir_push_loop` (nir_builder.c:599-606): a loop at the cursor, the
    /// cursor at the start of its body.
    pub fn push_loop(&mut self) -> Result<CfId, MaliError> {
        let lp = self.sh.loop_create()?;
        self.sh.cf_node_insert(self.cursor, lp)?;
        let CfKind::Loop { body, .. } = self.sh.cf(lp).kind else { unreachable!("a loop") };
        self.cursor = self.sh.before_cf_list(body);
        Ok(lp)
    }

    /// `nir_pop_loop` (:623-633) of a given loop: the cursor after it.
    pub fn pop_loop(&mut self, lp: CfId) {
        self.cursor = self.sh.after_cf_node(lp);
    }

    /// `nir_jump` (nir_builder.h:2297-2303): a jump of `kind` at the
    /// cursor.
    pub fn jump(&mut self, kind: JumpKind) -> Result<(), MaliError> {
        let j = self.sh.jump_create(kind)?;
        self.insert(j)
    }
}
