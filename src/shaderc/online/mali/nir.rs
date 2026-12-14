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

use super::bir::{clamp, Cmpf, Swz, Sysval, MAX_BLOCKS};
/* the ALU ops the back half selects, defined in emit.rs */
pub use super::emit::Alu;
use super::fau;
use super::select::{self, generic_layout, VaryingAt, MAX_VARYINGS};
use super::{Defect, MaliError};
use crate::gl::consts::{
    GL_BOOL, GL_BOOL_VEC2, GL_BOOL_VEC3, GL_BOOL_VEC4, GL_FLOAT, GL_FLOAT_MAT2, GL_FLOAT_MAT3, GL_FLOAT_MAT4,
    GL_FLOAT_VEC2, GL_FLOAT_VEC3, GL_FLOAT_VEC4, GL_INT, GL_INT_VEC2, GL_INT_VEC3, GL_INT_VEC4, GL_UNSIGNED_INT,
    GL_UNSIGNED_INT_VEC2, GL_UNSIGNED_INT_VEC3, GL_UNSIGNED_INT_VEC4,
};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::fold;
use crate::shaderc::online::ir::{
    self, AluOp, IoKind, IoSlot, Module, Node as IrNode, Op as IrOp, Prec, ScalarType, TexDim, TexLod, ValueId,
};

/// The instructions one vertex shader may hold here (the fragment walk's
/// too). The largest measured, femtovg's filter_image (24 unrolled
/// passes), takes 1153; fill_color with 256 offset arms (case 194's
/// offarm256) 611 (docs/notes/mali-int-and-size.md).
pub const MAX_NODES: usize = 1536;
/// The IR values the walk keeps lanes for (the fragment walk's too).
/// offarm256 takes 1658, about six per arm; dEQP's uniform_api.random.79
/// vertex shader 3272 (plan #377 lower-irvalues). Every table of this
/// many entries is in the scratch arena or out of the walk's nesting
/// (`nir_fs.rs` `Fs::grafted`); `MaliError::TooManyValues`'s text keeps
/// 2048, the key of the board logs' refusals.
pub const MAX_VALUES: usize = 4608;
/// The local variables the walk keeps lanes for (the fragment walk's too).
/// Mesa has no such count (a local is SSA values by then); 256 holds
/// glmark2's terrain noise (fs 1637: 195 locals out of the front end, its
/// inlined calls' parameters among them) and dEQP tmp_array's 40-element
/// arrays (docs/notes/mali-local-arrays.md section 7); uniform_api.random.79
/// 391 (plan #377 lower-irvalues: the cap was 256). Each walk's table of
/// every local's lanes (16 KiB at 512) is in the scratch arena (`nir_fs.rs`
/// `local_table`); the copies the walk nests are `nir_fs.rs` `Fs::pool`'s,
/// in the scratch arena and as wide as the module's own count.
/// `MaliError::TooManyLocals`'s text keeps 256, the key of the board logs'
/// refusals.
pub const MAX_LOCALS: usize = 512;
/// The `if`s one shader may hold ([`IfRegion`]): gl_test's databreak (case
/// 87) has nine, the eight guarded passes of its unrolled loop and the
/// `continue` of one of them; femtovg's filter_image 27, the 24 guards of
/// its passes among them.
pub const MAX_IFS: usize = 32;
/// The loops Mesa keeps ([`LoopRegion`]) one shader may hold
/// (intloop_loop_nested holds nine).
pub const MAX_LOOPS: usize = 16;

/// `nir_opt_peephole_select`'s limit as bifrost calls it
/// (bifrost_nir.c:234-237: `.limit = 64, .expensive_alu_ok = true`).
pub const PEEPHOLE_LIMIT: u32 = 64;
/// The limit of the GL front end's own call (`gl_nir_opts`, gl_nir_linker.c;
/// the repository's oracle copy is pan_shc.c:156-161: `limit = 8,
/// indirect_load_ok, expensive_alu_ok`), which runs before the uniforms
/// become UBO loads.
pub const PEEPHOLE_LIMIT_GL: u32 = 8;

/// A source: a constant (32-bit, or a pair of fp16 halves for a 16-bit
/// two-lane node), lane `c` of node `n`, or the two 16-bit lanes of node
/// `n` through a swizzle (a two-lane node's source, nir_alu_src).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Val {
    Undef,
    Const(u32),
    Lane(u16, u8),
    Pair(u16, Swz),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// `load_input` of the attribute at this location, or (nir_fs.rs) the
    /// fragment input of the varying at this location or gl_PointCoord's
    /// (`nir_fs::POINT_COORD`); `comps` lanes.
    Input {
        loc: u8,
        comps: u8,
    },
    /// `load_ubo` of the uniform block: the front end's dword of the
    /// uniform's first component, or of a matrix column.
    Uniform {
        dword: u16,
        comps: u8,
    },
    /// The viewport scale or offset (a sysval UBO load, three lanes).
    Sysval(Sysval),
    Alu(Alu),
    /// `lea_buf_pan` of section `out` (0: gl_Position, 1: the generic
    /// varyings, 2: gl_PointSize at the output buffer index plus 4,
    /// pan_nir_lower_vs_outputs.c; NIR's CSE leaves one per section).
    Lea {
        out: u8,
    },
    /// The address of 32-bit word `word` of section `out`: the `iadd` of
    /// the section's address and `4 * word` that the store's split leaves
    /// (bifrost_nir.c:1009-1017). `swapped`: the constant is the second
    /// source, as in the `iadd` pan_nir_lower_vs_outputs.c:89 makes for an
    /// output at a non-zero offset (its first word, which no split adds to;
    /// measured: sel_v_color_uv).
    Addr {
        out: u8,
        word: u8,
        swapped: bool,
    },
    /// The store of `src[0]` to word `word` of section `out`, at
    /// `src[1]`'s address (an [`Kind::Addr`]) or, for word 0, at the
    /// section's. In a highp fragment shader (nir_fs.rs): colour lane
    /// `word`'s store, which the late fusion counts as a use.
    Store {
        out: u8,
        word: u8,
    },
    /// A fragment shader's texture look-up (nir_fs.rs): its four 16-bit
    /// lanes are the texels.
    Tex,
    /// A read of `sampler`'s texture descriptor for `textureSize`
    /// (nir_fs.rs `Fs::tex_size`; `pan_nir_load_va_desc` of
    /// `pan_nir_load_va_tex_size`, pan_nir.h:106-140: a `load_ssbo` of the
    /// descriptor table). `byte` 0: its first eight bytes (`(b, 4, 16,
    /// handle, 0)`, Mesa's `LD_PKA.i64`), two 32-bit lanes, the words, whose
    /// halves hold the null test and the width and height minus one; byte
    /// 28 (`7 * 4`): the depth minus one of a 3D texture, and byte 24 (`6 *
    /// 4`) the layer count minus one of an array, each one 16-bit lane
    /// (`LD_PKA.i16`).
    TexDesc {
        sampler: u8,
        byte: u8,
    },
    /// A fragment shader's read of one element of a uniform array at a
    /// run-time index (nir_fs.rs; `load_ubo(0, index * stride)`, Mesa's
    /// `LD_PKA`): `dword` the front end's first dword of the array, `comps`
    /// the element's components, `src[0]` the 32-bit integer index. Its
    /// lanes are the element's components, 16-bit in a mediump shader (two
    /// a word of the load).
    UniformIdx {
        dword: u16,
        comps: u8,
        /// A uniform struct array's member (glsl.rs `struct_array_reads`):
        /// the front-end dwords from one element's member to the next; 0
        /// for an array's own element.
        stride: u16,
    },
    /// A vertex shader's 2D or cube look-up (`txl`; a `tex` is one at 0
    /// there, `lower_invalid_implicit_lod`, pan_compiler.c:118-129):
    /// `src[0]` and `src[1]` the coordinate (a `cube`'s the S word with the
    /// face in its top bits and the T word, `build_cube_desc`), `src[2]`
    /// the level's signed 8.8 word when `explicit` (`EXPLICIT`), else level
    /// 0 (`ZERO_LOD`); four fp32 lanes, the texels
    /// (pan_nir_lower_tex.c:802-973). `sampler` is the GL sampler
    /// binding it reads, `index` its descriptor index in the vertex
    /// tables, set after DCE ([`Nir::bound_samplers`]). `medium`: the
    /// sampler is lowp or mediump, so a mediump operation reads the texels
    /// at 16 bits; a node of 16 bits ([`NirNode::bits`]) is the fp16
    /// look-up (`TEX_SINGLE.16`), its lanes two a register in lane order.
    /// `layers`: a cube read as the 2D array of its six faces (the
    /// `cube_noseam` read, docs/notes/mali-cube-noseam.md): `src[0]` and
    /// `src[1]` the face's S and T without the face bits, `src[2]` lane 0 of
    /// the [`Kind::VsTexLayer`] node that holds the layer and level words.
    VsTex {
        explicit: bool,
        cube: bool,
        layers: bool,
        sampler: u8,
        index: u8,
        medium: bool,
    },
    /// The layer and level staging words of a `layers` look-up
    /// ([`Kind::VsTex`]), which stages four (S, T, the layer, the level:
    /// `VA_TEX_SR_ARRAY` before `VA_TEX_SR_LOD`, pan_nir_lower_tex.c:
    /// 787-799) where a node has three sources: `src[0]` the layer as an
    /// fp32 value, `src[1]` the level's 8.8 word when `explicit`. It makes
    /// no code; its lanes are its sources.
    VsTexLayer {
        explicit: bool,
    },
    /// `load_pixel_coord` (nir_fs.rs): the pixel position the hardware
    /// preloads in r59 ([`super::ra::POSITION_XY`]), a 16-bit vec2, x in
    /// lane 0 (the low half) and y in lane 1.
    PixelCoord,
    /// A 32-bit word the hardware preloads in register `reg`
    /// (`bi_preload`, `bi_preload_reg` compiler.h): gl_VertexID's r60 and
    /// gl_InstanceID's r61 of an IDVS vertex shader (`load_vertex_id`,
    /// `load_instance_id`, bifrost_compile.c:2039-2051: a `MOV.i32` of the
    /// register, no base added on the malloc-IDVS flow), the primitive
    /// flags' r58 that gl_FrontFacing compares (:2017-2029; nir_fs.rs).
    Preload {
        reg: u8,
    },
    /// gl_FragCoord's z and w (`load_frag_coord_z`/`_w`, not lowered: a
    /// colour that reads one is refused, nir_fs.rs).
    FragCoordZw,
    /// A phi at the join of an `if` (`nir_lower_vars_to_ssa`'s, scalar
    /// after `nir_lower_phis_to_scalar`): `src[0]` the value from the then
    /// side, `src[1]` from the else side, in the join block's predecessor
    /// order (`bi_emit_phi_deferred`).
    Phi,
    /// A fragment shader's `demote_if` (nir_fs.rs): `src[0]` the
    /// comparison's 32-bit mask, the lane discarded where it is set. What
    /// GLSL's `if (c) discard;` becomes (`nir_discard_if`, glsl_to_nir.cpp:
    /// 812-825, under `discard_is_demote`; the GL front end's second
    /// `nir_opt_peephole_select` with `discard_ok`, gl_nir_linker.c:107-111,
    /// folds an `if` around a lone `demote` the same way). No value: a
    /// root for [`dce`], never speculated ([`Nir::allowed`]).
    Discard,
}

/// An `if` of the shader as a structured region (`nir_if`): its condition
/// (a comparison's 32-bit mask), the block before it, the first and last
/// blocks of each side (a side with a nested `if` has several) and the
/// join block after it, where its phis stand. `live` is false once the
/// region was flattened ([`Nir::peephole_select`]) or removed
/// ([`Nir::dead_cf`]). `guard` marks the `if` around a pass of a loop
/// `complex_unroll` unrolled (nir_opt_loop_unroll.c:338): its then side the
/// `break`'s, empty, its else side the rest of the loop
/// ([`Nir::invert_guards`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct IfRegion {
    pub cond: Val,
    pub before: u8,
    pub then_first: u8,
    pub then_last: u8,
    pub else_first: u8,
    pub else_last: u8,
    pub after: u8,
    pub live: bool,
    pub guard: bool,
    /// The kept loop ([`LoopRegion`], its index in [`Nir::loops`]) whose
    /// exit the then side's last block jumps to: a `break` ends the side
    /// (`bi_emit_jump`, bifrost_compile.c:85-100), so the side does not
    /// reach the join.
    pub brk: Option<u8>,
    /// The region's place among the regions in the order the walk closed
    /// them (an inner one first), which is the order `emit_if` and
    /// `emit_loop` add their blocks' edges in.
    pub seq: u8,
    /// A guard of a loop whose test and `break` NIR merged into one
    /// terminator (nir_fs.rs `merged_bound`), which
    /// `complex_unroll_single_terminator` unrolls ([`Nir::invert_ladder`]).
    pub single: bool,
    /// Mesa built the `if` on `inot` of a compare (`nir_push_if(b,
    /// nir_inot(b, is_null))`, `pan_nir_load_va_tex_size`, pan_nir.h:111):
    /// `cond` is the inverse compare already (`inot(ieq(a, b))` is `ine(a,
    /// b)`, nir_opt_algebraic.py, what a kept `if` tests: texmore_46's
    /// `ICMP_OR.v2u16.ne.m1` before its `BRANCHZ`); a flattened one's
    /// `bcsel(inot(c), then, else)` is `bcsel(c, else, then)`
    /// (nir_opt_algebraic.py:971), so the peephole flips the compare back
    /// and swaps the sides (texmore_46's `ICMP_OR.v2u16.eq.m1` then
    /// `CSEL.u32.eq r2, r0, 0x0, r2^, 0x0`).
    pub inot: bool,
}

impl IfRegion {
    pub const NONE: IfRegion = IfRegion {
        cond: Val::Undef,
        before: 0,
        then_first: 0,
        then_last: 0,
        else_first: 0,
        else_last: 0,
        after: 0,
        live: false,
        guard: false,
        brk: None,
        seq: 0,
        single: false,
        inot: false,
    };
}

/// A loop Mesa keeps (no limiting terminator, so `nir_opt_loop_unroll`
/// leaves it, nir_opt_loop_unroll.c:1112-1114), as `emit_loop`
/// (bifrost_compile.c:3738-3770) lays it out: the block before it
/// (`pre`), the header (`continue_block`, where the phis of the values the
/// body carries stand), the body's blocks up to the `latch`, which jumps
/// back to the header, and the `exit` (`break_block`), entered by the
/// `break`s alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LoopRegion {
    pub pre: u8,
    pub header: u8,
    pub latch: u8,
    pub exit: u8,
    /// See [`IfRegion::seq`].
    pub seq: u8,
}

impl LoopRegion {
    pub const NONE: LoopRegion = LoopRegion { pre: 0, header: 0, latch: 0, exit: 0, seq: 0 };
}

impl Kind {
    /// `nir_can_move_instr` for the move options bifrost_nir.c:375-378
    /// gives (`nir_move_load_ubo | nir_move_load_input | ...`).
    const fn movable(self) -> bool {
        matches!(self, Kind::Input { .. } | Kind::Uniform { .. } | Kind::Sysval(_))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NirNode {
    pub kind: Kind,
    pub src: [Val; 3],
    /// The value's bit size (`nir_def::bit_size`): 32, or 16 for `f2f16`
    /// and an `fmax` of two fp16 values.
    pub bits: u8,
    /// Its lanes (`nir_def::num_components`) for an ALU operation: 1, or 2
    /// for a 16-bit pair (`bi_vectorize_filter`'s width).
    pub width: u8,
}

/// What the builder's code can produce, one bit each: the population the
/// tests reference (tests.rs `the_uniform_population_is_referenced`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Prod {
    AttrLane,
    UniformFloat,
    UniformVec2,
    UniformVec3,
    UniformVec4,
    UniformMat4Column,
    /// A load that keeps fewer lanes than its uniform has.
    UniformShrunk,
    Fadd,
    /// An `fadd` with a constant source (`FADD_IMM`).
    FaddConst,
    Fmul,
    /// A front-end `ffma` of a matrix product.
    MatProduct,
    /// A dot product (`v * m`).
    Dot,
    /// The late fusion.
    Fused,
    /// The late fusion with a constant addend.
    FusedConstAddend,
    /// An instruction equal to an earlier one.
    Cse,
    /// `x + 0.0`, `x * 1.0`, `x * 0.0`.
    Identity,
    /// An operation on constants only.
    Folded,
    /// The viewport transform of a constant w (1/w folds).
    ViewportConstW,
    /// The viewport transform of a computed w.
    ViewportW,
    /// Two attribute loads whose first use is one instruction.
    SharedFirstUse,
    /// A varying: the copy of an attribute.
    Varying,
    /// A varying lane computed from an attribute (arithmetic).
    VaryingComputed,
    /// A varying lane that is an attribute's lane at another position
    /// (a swizzle, or a part of the attribute).
    VaryingSwizzle,
    /// A gl_PointSize write: its fp16 store after the position's.
    PointSize,
    /// A product with a constant other than 0.0, 1.0, -1.0 and 2.0 (`FMA
    /// a, c, -0.0`).
    FmulConst,
    /// A product with -1.0: an fneg.
    FmulMinusOne,
    /// A product with 2.0 left after the fusion: `fadd(a, a)`.
    FmulTwo,
    /// A product with a negated factor: `fneg(fmul(a, b))`.
    FnegProduct,
    /// The late fusion of a negated product: `ffma(fneg(a), b, c)`.
    FusedNegated,
    /// A varying stored in part or not at all: the program's fragment
    /// shader reads only those components (the link's compaction).
    VaryingCompacted,
    /// A varying lane that is convergent (a look-up at uniform
    /// coordinates; it reads no attribute): Mesa's link promotes it to flat
    /// and stores `ffma(x, 0.0, x)`, exact ([`build`]).
    VaryingConvergent,
}

impl Prod {
    pub const ALL: [Prod; 31] = [
        Prod::AttrLane,
        Prod::UniformFloat,
        Prod::UniformVec2,
        Prod::UniformVec3,
        Prod::UniformVec4,
        Prod::UniformMat4Column,
        Prod::UniformShrunk,
        Prod::Fadd,
        Prod::FaddConst,
        Prod::Fmul,
        Prod::MatProduct,
        Prod::Dot,
        Prod::Fused,
        Prod::FusedConstAddend,
        Prod::Cse,
        Prod::Identity,
        Prod::Folded,
        Prod::ViewportConstW,
        Prod::ViewportW,
        Prod::SharedFirstUse,
        Prod::Varying,
        Prod::VaryingComputed,
        Prod::VaryingSwizzle,
        Prod::PointSize,
        Prod::FmulConst,
        Prod::FmulMinusOne,
        Prod::FmulTwo,
        Prod::FnegProduct,
        Prod::FusedNegated,
        Prod::VaryingCompacted,
        Prod::VaryingConvergent,
    ];
}

/// A program as Mesa's NIR has it: the nodes (ids stable) and their order.
pub struct Nir<'s> {
    pub nodes: &'s mut [NirNode],
    pub n: usize,
    /// Node ids in program order; `len` of them.
    pub order: &'s mut [u16],
    pub len: usize,
    pub live: &'s mut [bool],
    pub prods: u32,
    /// The walk is in the shader's own code (not the viewport transform).
    user: bool,
    /// The nodes below this id are the shader's own code's.
    user_end: usize,
    /// The generic varyings, in Mesa's layout order, at their offsets in
    /// the (compacted) layout.
    pub varyings: [VaryingAt; MAX_VARYINGS],
    pub nvar: usize,
    /// Each varying's components stored (`varyings`' order): all of them,
    /// or the fragment shader's reads for a program's vertex shader.
    pub masks: [u8; MAX_VARYINGS],
    /// Each stored component's 32-bit word in the varying buffer
    /// (`varyings`' order; [`fill`]): the next words from its varying's
    /// offset, unless a convergent lane laid out before an interpolated one
    /// moves after it (deqp_varylink2_vec_uniform's `g` at word 3).
    pub lane_words: [[u8; 4]; MAX_VARYINGS],
    /// Each node's basic block (`nir_instr::block`); the entry block is 0.
    /// The order lists a block's nodes together, blocks in layout order
    /// (the then side, the else side, then the join; `emit_cf_list`).
    pub block: &'s mut [u8],
    /// The block the walk adds nodes to.
    pub cur: u8,
    pub nblocks: u8,
    /// Each block's immediate dominator (the block an `if`'s sides and join
    /// are entered from): what `nir_opt_cse` may reuse across blocks.
    pub dom: [u8; MAX_BLOCKS],
    pub ifs: [IfRegion; MAX_IFS],
    pub nifs: usize,
    pub loops: [LoopRegion; MAX_LOOPS],
    pub nloops: usize,
    /// The regions closed so far ([`IfRegion::seq`]).
    pub nseq: u8,
    /// A vertex shader's varying lanes that are constants ([`build`]): the
    /// ones Mesa's link propagates into the fragment shader.
    pub consts: super::link::VaryingConsts,
    /// A constant source of the operation being built differs between the
    /// lanes of its IR vector (nir_fs.rs `alu32`: femtovg-shaped
    /// `vec3(1.0, 2.0, 3.0) * u`). NIR's rules on one value (`fmul(a,
    /// 1.0)`, `fmul(a, 0.0)`, `fmul(a, -1.0)`, `fadd(a, 0.0)`) match the
    /// vector constant whole (nir_search.c `match_value`: a constant in a
    /// pattern must equal every lane read), so they do not fire on its
    /// lanes here; [`Nir::alu`] records it per node ([`Nir::nonuniform`]).
    pub(super) nonuniform_const: bool,
    /// Each node built under [`Nir::nonuniform_const`]: its constant
    /// source is one lane of a vector constant, and so are the constants
    /// folded from it (the reassociation nir_fs.rs `alu32` makes).
    pub nonuniform: &'s mut [bool],
    /// Each fp16 uniform lane's uniform (its first dword; `u16::MAX` for
    /// any other node): a mediump shader's components of one uniform are
    /// one `load_ubo` in NIR, however many lane nodes the walk makes of
    /// them (nir_fs.rs; [`Nir::load_read_above`]).
    pub(super) uniform_load: &'s mut [u16],
    /// The vertex walk models Mesa's IR where it numbers the attribute
    /// locations ([`build`]): a lane's fold that only the back end's
    /// scalarisation lets NIR make ([`vs_fmul`]) is not made.
    numbering_walk: bool,
    /// The nodes of the pass counters of the kept vertex loops with jumps
    /// ([`vs_kj_exit`]: each one's phi, its step and its compare with 0),
    /// `ncap` of them: the scheduler places Mesa's instructions as if they
    /// were not there (sched.rs `schedule_capped`, [`super::bir::Prog::cap`]).
    pub cap_nodes: [u16; 3 * MAX_LOOPS],
    pub ncap: u8,
    /// The same nodes of the kept vertex loops without jumps
    /// ([`vs_kept_head`]), `ncap_head` of them: the pre-RA scheduler takes
    /// them as Mesa's (their blocks match Mesa's schedule so), the iterator
    /// pass looks through them (sched.rs `iterator_schedule`,
    /// [`super::bir::Prog::cap_words`]).
    pub cap_head: [u16; 3 * MAX_LOOPS],
    pub ncap_head: u8,
    /// The walk made such a fold ([`vs_fmul`]).
    late_fold: bool,
    /// The nodes whose arithmetic is exact, one flag per node id: those an
    /// invariant output's value reads ([`Nir::mark_exact`], [`build`]); no
    /// late fusion of them ([`fuse`]).
    exact: &'s mut [bool],
    /// The IR value being built is one an invariant output reads
    /// ([`invariant_values`]): the inexact rules of [`Nir::alu`] are not
    /// applied to it.
    exact_build: bool,
    /// The IR value being built is exact ([`Nir::exact_build`]) and of
    /// `Prec::Medium`: Mesa narrows its products to 16 bits, which the fp32
    /// walk does not, so its constant products stay refused
    /// (deqp_vscprod_inv_cse2_mediump).
    exact_medium: bool,
    /// The vertex shader has a tree Mesa computes at 16 bits (a value of
    /// `Prec::Medium`): lower_precision narrows it before NIR's folds, so
    /// the fp32 fold of a constant times a product with a constant
    /// ([`Nir::alu`]) is not Mesa's in such a tree
    /// (deqp_vscprod_degrees_mediump_vec3, deqp_vscprod_inv_loop0_mediump),
    /// and a shader that has one beside the folded product compiles to
    /// other words than Mesa's once the fold lets it through
    /// (deqp_vscprod_rnd_expr24: its mediump products are fp16 pairs in
    /// Mesa). Both are refused as before.
    medium_build: bool,
    /// The vertex shader halves a scalar mediump local by a constant again
    /// and again (`coords = coords * 0.5` in a loop, [`vs_chain16_ok`]):
    /// Mesa computes the chain at 16 bits and folds each constant times a
    /// product with a constant there ([`vs_chain16`]).
    chain16: bool,
    /// The IR values no output of the vertex shader reads, one flag per
    /// value ([`vs_ir_dead`]; all false until the walk sets them): their
    /// precision class decides nothing ([`vs_class_of`]).
    ir_dead: &'s mut [bool],
    /// The attribute locations Mesa numbers, one bit each
    /// ([`Nir::attribute_record`]); set by [`build`].
    pub counted: u64,
    /// The attribute locations the values of the shader's output lanes
    /// read, every lane as if the fragment shader read it, one bit each;
    /// set by the walk that makes the late folds ([`build`]).
    output_inputs: u64,
    /// The attribute locations the value of each varying lane reads (lane
    /// `c` of location `l` at `4 * l + c`), one bit each; set by the
    /// numbering walk ([`build`]).
    lane_inputs: [u64; 4 * MAX_VARYINGS],
    /// The reads a shader alone is built for when it stores a constant
    /// lane: its lanes less the constant ones ([`walk`]). The numbering
    /// walk stores the same lanes ([`build`]).
    own_reads: Option<([(u8, u8); MAX_VARYINGS], usize)>,
    /// The expression products of float compares the walk made, latest
    /// last ([`ExprProd`]), and the worklist model a statement chain of
    /// them is joined by ([`vs_model_tree`]).
    exprs: &'s mut [ExprProd],
    nexpr: usize,
    /// The walk read a struct's mediump matrix member ([`member16`]).
    members16: bool,
    /// Bit n: node n is the load of a struct's mediump `float` / `vecN`
    /// member, by its declaration ([`vs_is_member32`]).
    member_f16: [u64; MAX_NODES / 64],
    /// Bit n: node n is the load of a column of a struct's mediump matrix
    /// member (also in `member_f16`), whose rebuilt 16-bit pairs stand
    /// together ([`rebuild_together`]).
    member_mat: [u64; MAX_NODES / 64],
    /* Bit n: node n is a 32-bit product the vertex walk built for an
     * operation the front end classed mediump (one Mesa computes at 16
     * bits, in a form this walk has no fp16 arm for): not a highp value a
     * mediump local narrows ([`vs_stored_sum`]). */
    medium32: [u64; MAX_NODES / 64],
    /// The nodes [`vs_model_mixed`] made for each statement chain's last
    /// value: [`MAX_BOOL_NODES`] a chain, by its place in the walk's
    /// chains.
    chain_emit: &'s mut [u16],
    model: super::andtree::Model<'s>,
}

/// An expression product of fp16 compares ([`vs_chain_step`]: `compare_vec4`'s
/// `compare_float(a.x, b.x) * ..`, `compare_mat4`'s product of those): the
/// root of its `fmax` tree and its factors' conditions in order, each a
/// compare's own (its `fabs` still to make) or another such product's.
#[derive(Clone, Copy)]
struct ExprProd {
    root: u16,
    n: u8,
    leaf: [Mask; 4],
}

impl ExprProd {
    const NONE: ExprProd = ExprProd { root: u16::MAX, n: 0, leaf: [Mask::Pos(Val::Undef); 4] };
}

/// The expression products [`Nir::exprs`] keeps.
const MAX_EXPRS: usize = 64;

const F32_ZERO: u32 = 0;
const F32_NEG_ZERO: u32 = 0x8000_0000;
const F32_ONE: u32 = 0x3f80_0000;
const F32_MINUS_ONE: u32 = 0xbf80_0000;
const F32_TWO: u32 = 0x4000_0000;
const F32_MINUS_TWO: u32 = 0xc000_0000;
const F32_THREE: u32 = 0x4040_0000;
/// `MAX_W_RECIP_ABS` (nir_lower_viewport_transform.c:33): 2^15.
const W_RECIP_MIN: u32 = 0xc700_0000;
const W_RECIP_MAX: u32 = 0x4700_0000;
/// 1.0 / 16.0 and 16.0 * 256.0, `build_sfixed_8_8`'s factors.
pub(super) const LOD_DIV16: u32 = 0x3d80_0000;
pub(super) const LOD_8_8: u32 = 0x4580_0000;
/// 0.5: `build_cube_coord2_face`'s `0.5 / max{x, y, z}` and its addend.
const F32_HALF: u32 = 0x3f00_0000;
/// `BITFIELD_MASK(29)`: the S coordinate's bits of the cube descriptor,
/// the face index above them (`build_cube_desc`).
pub(super) const CUBE_S_MASK: u32 = 0x1fff_ffff;
/// The face word's shift (`CUBEFACE2_V9`: the face index in bits 29-31,
/// above [`CUBE_S_MASK`]).
const CUBE_FACE_SHIFT: u32 = 29;
/// 1.0 in fp16: `nir_lower_point_size`'s minimum (bifrost_nir.c passes
/// 1.0 and no maximum).
const F16_ONE: u32 = 0x3c00;

/// Every store to an invariant output (`invariant`; to a non-invariant one
/// when false) is a copy: an attribute, a uniform or a constant, read
/// directly or through locals stored the same way (no ALU operation, no
/// look-up, no indexed read).
fn output_copies(m: &Module<'_>, invariant: bool) -> bool {
    fn copy(m: &Module<'_>, v: ValueId, depth: u8) -> bool {
        match m.def(v) {
            Some(IrOp::LoadInput { .. } | IrOp::LoadUniform { .. } | IrOp::ConstF32(_)) => true,
            Some(IrOp::LoadLocal { local, index: None, .. }) if depth < 8 => m.instrs.iter().all(|op| match op {
                IrOp::StoreLocal { local: l, index, src, .. } if l == local => {
                    index.is_none() && copy(m, src.val, depth + 1)
                }
                _ => true,
            }),
            _ => false,
        }
    }
    m.instrs.iter().all(|op| match op {
        IrOp::StoreOutput { slot, src }
            if m.outputs.iter().any(|o| o.is_invariant() == invariant && o.slot() == *slot) =>
        {
            copy(m, src.val, 0)
        }
        _ => true,
    })
}

fn is_zero(v: Val) -> bool {
    matches!(v, Val::Const(F32_ZERO | F32_NEG_ZERO))
}

/// A float constant the folding may compute with: finite, and normal or
/// zero (NIR folds subnormals under the shader's denorm mode, which is not
/// transcribed).
pub(super) fn plain(bits: u32) -> bool {
    let e = (bits >> 23) & 0xff;
    e != 0xff && (e != 0 || bits & 0x7f_ffff == 0)
}

/// `nir_opt_constant_folding` (`nir_constant_expressions.py`) of the
/// integer [`Alu`] operations on constant operands `k` whose folded shapes
/// a reference draws byte-equal, the result of `bits` bits: the explicit
/// level's `f2i16` of a finite float in range and its `u2u32`
/// (`build_sfixed_8_8` on a constant, [`Nir::sfixed_8_8`]:
/// `textureCubeLod(a, d, 6.5)`'s 8.8 level `0x680`,
/// deqp_constrnd_lod_const_vs's FAU word), and `ior` (deqp_cfold2_const_other_ior's
/// `!false || false`). The other integer and boolean folds (the compares, `inot`,
/// the 32-bit arithmetic and conversions) are as exact, but the shapes they
/// let through differ from Mesa's after the fold (the select chain of a
/// uniform array read at a constant index, light_amount_2_2 and
/// deqp_cfold2_zero_operand_icmp; a mediump `inot` of a bool,
/// deqp_cfold2_const_call_other_bvec): they keep the refusal. `None`: not
/// such an operation, or a conversion out of range.
fn fold_int_const(op: Alu, bits: u8, k: [u32; 3]) -> Option<u32> {
    let f = f32::from_bits(k[0]);
    match (op, bits) {
        (Alu::F2i, 16) if f > -32769.0 && f < 32768.0 => Some(u32::from(f as i16 as u16)),
        (Alu::U2u32, 32) => Some(k[0] & 0xffff),
        (Alu::Ior, 32) => Some(k[0] | k[1]),
        _ => None,
    }
}

/// [`fold_int`] of the walk's 32-bit integer or boolean [`Alu`] operation
/// `op` on the constant operands `x` and `y` (ConstantFold step A of
/// docs/notes/mali-deqp-cfold2.md): the compares (`>` and `>=` with the
/// operands swapped), the bitwise and arithmetic operations and the
/// conversions, each through the one fold the fragment walk uses. `iabs`
/// (`abs(9)`, deqp_cfold2_const_other_iabs) and `isub` are folded here as
/// `nir_constant_expressions.py` gives them. `None` for an operation that
/// is no integer one, and for `iand`: the one constant `iand` the measure
/// meets is the sign test of the front end's `atan` expansion
/// (deqp_cfold2_const_call_transcendental_atan), whose folded value is not
/// Mesa's `atanf` (step B of the note), so it stays refused.
fn fold_int_alu(op: Alu, x: u32, y: u32) -> Option<u32> {
    let (a, p, q) = match op {
        Alu::Icmp(Cmpf::Lt) => (AluOp::Ilt, x, y),
        Alu::Icmp(Cmpf::Le) => (AluOp::Ile, x, y),
        Alu::Icmp(Cmpf::Gt) => (AluOp::Ilt, y, x),
        Alu::Icmp(Cmpf::Ge) => (AluOp::Ile, y, x),
        Alu::Icmp(Cmpf::Eq) => (AluOp::Ieq, x, y),
        Alu::Icmp(Cmpf::Ne) => (AluOp::Ine, x, y),
        Alu::Inot => (AluOp::Inot, x, y),
        Alu::Ior => (AluOp::Ior, x, y),
        Alu::Ixor => (AluOp::Ixor, x, y),
        Alu::Iadd => (AluOp::Iadd, x, y),
        Alu::Imul => (AluOp::Imul, x, y),
        Alu::Ineg => (AluOp::Ineg, x, y),
        /* in an int's range: the cast of another value is not defined */
        Alu::F2i if f32::from_bits(x).abs() < 2_147_483_648.0 => (AluOp::F2i, x, y),
        Alu::I2f => (AluOp::I2f, x, y),
        Alu::B2i => (AluOp::B2i, x, y),
        Alu::U2f => return Some((x as f32).to_bits()),
        Alu::Isub => return Some(x.wrapping_sub(y)),
        Alu::Iabs => return Some((x as i32).wrapping_abs() as u32),
        _ => return None,
    };
    match fold_int(a, Val::Const(p), Val::Const(q)) {
        Some(Val::Const(r)) => Some(r),
        _ => None,
    }
}

/// `nir_opt_constant_folding` of one lane of the front end's integer and
/// boolean operation `a` (a boolean is NIR's 32-bit 0 / ~0 after
/// `pan_nir_lower_bool_to_bitsize`), and the rules of nir_opt_algebraic.py
/// that a constant or a repeated operand decides: `iadd(a, 0)`,
/// `imul(a, 1)`, `imul(a, 0)`, `iand(a, 0)`, `iand(a, ~0)`, `ior(a, 0)`,
/// `ior(a, ~0)`, `iand(a, a)`, `ior(a, a)`, `ixor(a, a)` (each a
/// commutative match). `None` when nothing folds. The integer arithmetic
/// an unrolled loop's counter leaves folds so (its step, its test, its
/// conversion), and so do the int and bool constants GLSL's front end does
/// not (case 72's `iv.x + iv.y == 3 && bv.x && !bv.y`).
pub(super) fn fold_int(a: AluOp, x: Val, y: Val) -> Option<Val> {
    let ci = |v: Val| match v {
        Val::Const(c) => Some(c),
        _ => None,
    };
    let mask = |t: bool| Val::Const(if t { u32::MAX } else { 0 });
    let k = |c: u32| Some(Val::Const(c));
    let f = f32::from_bits;
    match (a, ci(x), ci(y)) {
        (AluOp::Iadd, Some(p), Some(q)) => k(p.wrapping_add(q)),
        (AluOp::Imul, Some(p), Some(q)) => k(p.wrapping_mul(q)),
        (AluOp::Ineg, Some(p), _) => k(p.wrapping_neg()),
        (AluOp::Ishl, Some(p), Some(q)) => k(p << (q & 31)),
        (AluOp::Ishr, Some(p), Some(q)) => k(((p as i32) >> (q & 31)) as u32),
        (AluOp::Ushr, Some(p), Some(q)) => k(p >> (q & 31)),
        (AluOp::Iand, Some(p), Some(q)) => k(p & q),
        (AluOp::Ior, Some(p), Some(q)) => k(p | q),
        (AluOp::Ixor, Some(p), Some(q)) => k(p ^ q),
        (AluOp::Ilt, Some(p), Some(q)) => Some(mask((p as i32) < (q as i32))),
        (AluOp::Ile, Some(p), Some(q)) => Some(mask((p as i32) <= (q as i32))),
        (AluOp::Ult, Some(p), Some(q)) => Some(mask(p < q)),
        (AluOp::Ule, Some(p), Some(q)) => Some(mask(p <= q)),
        (AluOp::Ieq, Some(p), Some(q)) => Some(mask(p == q)),
        (AluOp::Ine, Some(p), Some(q)) => Some(mask(p != q)),
        (AluOp::I2f, Some(p), _) => k((p as i32 as f32).to_bits()),
        (AluOp::F2i, Some(p), _) => k(f(p) as i32 as u32),
        (AluOp::B2f, Some(p), _) => k(if p != 0 { F32_ONE } else { F32_ZERO }),
        (AluOp::B2i, Some(p), _) => k(u32::from(p != 0)),
        (AluOp::I2b, Some(p), _) => Some(mask(p != 0)),
        (AluOp::F2b, Some(p), _) => Some(mask(f(p) != 0.0)),
        (AluOp::Bnot | AluOp::Inot, Some(p), _) => k(!p),
        /* a float counter's test (`for (float i = 0.0; i < 8.0; ..)`) */
        (AluOp::Flt, Some(p), Some(q)) => Some(mask(f(p) < f(q))),
        (AluOp::Fle, Some(p), Some(q)) => Some(mask(f(p) <= f(q))),
        (AluOp::Feq, Some(p), Some(q)) => Some(mask(f(p) == f(q))),
        (AluOp::Iadd | AluOp::Ior | AluOp::Ixor, Some(0), _) | (AluOp::Imul, Some(1), _) => Some(y),
        (AluOp::Iadd | AluOp::Ior | AluOp::Ixor, _, Some(0)) | (AluOp::Imul, _, Some(1)) => Some(x),
        (AluOp::Iand | AluOp::Imul, Some(0), _) | (AluOp::Iand | AluOp::Imul, _, Some(0)) => k(0),
        (AluOp::Ior, Some(u32::MAX), _) | (AluOp::Ior, _, Some(u32::MAX)) => k(u32::MAX),
        (AluOp::Iand, Some(u32::MAX), _) => Some(y),
        (AluOp::Iand, _, Some(u32::MAX)) => Some(x),
        (AluOp::Iand | AluOp::Ior, _, _) if x == y => Some(x),
        (AluOp::Ixor, _, _) if x == y => k(0),
        _ => None,
    }
}

/// The order `nir_lower_vars_to_ssa` registers the shader's locals in
/// (`register_variable_uses`, nir_lower_vars_to_ssa.c:501-540: the first
/// `load_deref` or `store_deref` of each variable, in block order), which
/// decides where its phis stand: `nir_phi_builder_finish`
/// (nir_phi_builder.c:296) inserts each variable's phis at the start of
/// their block, variable after variable, so a block's phis are in the
/// **reverse** of this order. Measured on Mesa 26.2.1's per-pass NIR of
/// intloop_loop_nested (`NIR_DEBUG=print`) and the final NIR of
/// intloop_loop_exit, builtin_98, builtin_45, intloop_divnest,
/// intloop_contloops and intloop_loop_nested_vs:
///
/// * A local declared with a constant initialiser (`int i = 0`, `float s
///   = 0.0`, `vec4 c = vec4(0.0)`) is stored at the top of `main` by
///   glsl_to_nir (the GLSL IR `constant_initializer`), before any other
///   instruction, so these locals are registered first. Their order is
///   the GLSL IR's declaration list: each scope's declarations at the
///   scope's head in reverse declaration order (ast_to_hir pushes a
///   declaration at the head of its block), the scopes in program order
///   (main's body, then each nested body as it is entered). loop_nested's
///   nine counters and three vectors come out `i4, c, i3, b, i2, a, i1,
///   res, coords` then the inner `j`s loop by loop.
/// * Every other local is registered at its first reference in program
///   order.
///
/// The index of each local in that order (`u16::MAX` for one never
/// referenced). A loop header's or a join's phis are the referenced
/// locals' in descending index ([`super::nir_fs`] `walk_kept_loop`).
pub fn registration_order(m: &Module<'_>) -> [u16; MAX_LOCALS] {
    /* a constant expression: a constant, or an operation of constant
     * expressions (builtin_98's `int last = -1`, the negation of `1`);
     * ast_to_hir folds such an initialiser into the declaration's
     * `constant_initializer`, as it does a literal */
    fn const_expr(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
        match m.def(v) {
            Some(IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_)) => true,
            Some(&IrOp::Alu(a, s)) if depth < 16 => {
                s[..super::nir_fs::ir_arity(a)].iter().all(|x| const_expr(m, x.val, depth + 1))
            }
            _ => false,
        }
    }
    /* per local: the first reference's position in a pre-order walk, the
     * scope (a body's first node) of its first store, whether that store
     * is of a constant */
    let mut first_ref = [u32::MAX; MAX_LOCALS];
    let mut scope = [0u32; MAX_LOCALS];
    let mut konst = [false; MAX_LOCALS];
    /* the scopes in the order they are entered */
    let mut scopes = [u32::MAX; MAX_LOCALS];
    let mut nscopes = 0usize;
    struct Walk<'m, 'a> {
        m: &'m Module<'a>,
        pos: u32,
    }
    fn enter(scopes: &mut [u32; MAX_LOCALS], nscopes: &mut usize, r: ir::Range) -> u32 {
        if let Some(i) = scopes[..*nscopes].iter().position(|&s| s == r.first) {
            return i as u32;
        }
        if *nscopes < scopes.len() {
            scopes[*nscopes] = r.first;
            *nscopes += 1;
        }
        (*nscopes - 1) as u32
    }
    #[allow(clippy::too_many_arguments)]
    fn walk(
        w: &mut Walk<'_, '_>,
        r: ir::Range,
        first_ref: &mut [u32; MAX_LOCALS],
        scope: &mut [u32; MAX_LOCALS],
        konst: &mut [bool; MAX_LOCALS],
        scopes: &mut [u32; MAX_LOCALS],
        nscopes: &mut usize,
    ) {
        let s = enter(scopes, nscopes, r);
        for n in w.m.nodes_of(r) {
            match *n {
                IrNode::Instr(id) => {
                    w.pos += 1;
                    let local = match w.m.instr(id) {
                        Some(&IrOp::StoreLocal { local, src, .. }) => {
                            let l = local.0 as usize;
                            if l < MAX_LOCALS && first_ref[l] == u32::MAX {
                                scope[l] = s;
                                konst[l] = const_expr(w.m, src.val, 0);
                            }
                            Some(l)
                        }
                        Some(&IrOp::LoadLocal { local, .. }) => Some(local.0 as usize),
                        _ => None,
                    };
                    if let Some(l) = local.filter(|&l| l < MAX_LOCALS) {
                        if first_ref[l] == u32::MAX {
                            first_ref[l] = w.pos;
                        }
                    }
                }
                IrNode::If { then_, else_, .. } => {
                    walk(w, then_, first_ref, scope, konst, scopes, nscopes);
                    walk(w, else_, first_ref, scope, konst, scopes, nscopes);
                }
                IrNode::Loop { body, .. } => walk(w, body, first_ref, scope, konst, scopes, nscopes),
                IrNode::Break | IrNode::Continue | IrNode::Return => {}
            }
        }
    }
    let mut w = Walk { m, pos: 0 };
    walk(&mut w, m.body, &mut first_ref, &mut scope, &mut konst, &mut scopes, &mut nscopes);
    let n = m.locals.len().min(MAX_LOCALS);
    /* the constant-initialised locals: by scope, each scope's in reverse
     * declaration order (the declaration order is the front end's local
     * order, lower.rs `declare_var`) */
    let mut key = [(u32::MAX, u32::MAX); MAX_LOCALS];
    for (l, k) in key.iter_mut().enumerate().take(n) {
        if first_ref[l] == u32::MAX {
            continue;
        }
        /* a constant first store that is no declaration's initialiser
         * (`mediump int i; for (i = 0; ...)`, deqp_vsloop3_for_uni_sequence)
         * is a store like any other: no `constant_initializer`, the local
         * registered at its first reference (Mesa's header phis: the
         * counter's first, `%5 = phi b0: %0 (0x0)`) */
        let declared = m.local_init_of(ir::LocalId(l as u32));
        *k = if konst[l] && declared { (scope[l], u32::MAX - l as u32) } else { (u32::MAX - 1, first_ref[l]) };
    }
    let mut out = [u16::MAX; MAX_LOCALS];
    let mut rank = 0u16;
    loop {
        let next = (0..n).filter(|&l| out[l] == u16::MAX && key[l] != (u32::MAX, u32::MAX)).min_by_key(|&l| key[l]);
        let Some(l) = next else { break };
        out[l] = rank;
        rank += 1;
    }
    out
}

/// The uniform a front-end dword falls in, and its component count in
/// Mesa's packed block (one dword per component, `PackedDriverUniformStorage`):
/// the types the back end takes.
pub fn uniform_of<'m>(m: &Module<'m>, dword: u16) -> Result<(&'m ir::UniformDecl<'m>, u16), MaliError> {
    uniform_of_stage(m, dword, false)
}

/// [`uniform_of`] for the vertex stage (`vertex`), which also takes a
/// square matrix array, each column a load of its own ([`matrix_array`]).
pub fn uniform_of_stage<'m>(
    m: &Module<'m>,
    dword: u16,
    vertex: bool,
) -> Result<(&'m ir::UniformDecl<'m>, u16), MaliError> {
    let u = m
        .uniforms
        .iter()
        .find(|u| {
            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                && dword >= u.dword_off
                && dword < u.dword_off + u.dwords.max(1)
        })
        .ok_or(MaliError::Defect(Defect::IrIndex))?;
    if u.array_len > 1 {
        /* a float, vec2, vec3 or vec4 array, read element by element
         * ([`array_element`]; gl_test cases 149 and 150's shape,
         * uniarray_vsconst, deqp_uniarray_*_const_vs) */
        if array_element(u).is_some() || (vertex && matrix_array(u).is_some()) {
            return Ok((u, u.dwords));
        }
        return Err(MaliError::UniformArray);
    }
    let comps = match u.gl_type as u32 {
        GL_FLOAT => 1,
        GL_FLOAT_VEC2 => 2,
        GL_FLOAT_VEC3 => 3,
        GL_FLOAT_VEC4 => 4,
        GL_FLOAT_MAT4 => 16,
        /* a mat2 or mat3: Mesa's packed columns, no padding (4 and 9 words,
         * `glsl_count_dword_slots`; vsmat2_highp, vsmat3_highp), each
         * column its own load ([`matrix_cols`]) */
        GL_FLOAT_MAT2 => 4,
        GL_FLOAT_MAT3 => 9,
        /* a bvec's lanes are 32-bit words, as a bool's (vsbvec3) */
        GL_BOOL_VEC2 => 2,
        GL_BOOL_VEC3 => 3,
        GL_BOOL_VEC4 => 4,
        /* an int or a bool is one 32-bit word a component, raw bits
         * (docs/notes/mali-int-uniforms.md: Mesa's packed block, a word
         * per component; intuni_ishr's `ivec2 v` at `u2.w0`, `u2.w1`) */
        GL_INT | GL_UNSIGNED_INT | GL_BOOL => 1,
        GL_INT_VEC2 | GL_UNSIGNED_INT_VEC2 => 2,
        GL_INT_VEC3 | GL_UNSIGNED_INT_VEC3 => 3,
        /* intuni_intrt's `uvec4 u_v`, `.xyz` at `u2.w0` to `u3.w0` */
        GL_INT_VEC4 | GL_UNSIGNED_INT_VEC4 => 4,
        _ => return Err(MaliError::UniformType),
    };
    Ok((u, comps))
}

/// The element of a float, vec2, vec3 or vec4 array uniform `u`: (its
/// front-end dword stride, its components). The front end strides an
/// element to the alignment of its vector (reflect.rs `type_layout`: a vec3
/// takes 4 dwords); Mesa's block does not, and a mediump array is fp16
/// there, each element from a word of its own (docs/notes/mali-deqp-uniarray.md
/// sections 3 and 7: `u_arr[k]` of a `mediump float` at byte 4k, of a vec2
/// at 4k, of a vec3 and a vec4 at 8k; a struct member's array fp32, one word
/// a component, nothing aligned). None: not an array of those.
pub(super) fn array_element(u: &ir::UniformDecl<'_>) -> Option<(u16, u16)> {
    if u.array_len <= 1 {
        return None;
    }
    let (stride, comps) = match u.gl_type as u32 {
        GL_FLOAT => (1, 1),
        GL_FLOAT_VEC2 => (2, 2),
        GL_FLOAT_VEC3 => (4, 3),
        GL_FLOAT_VEC4 => (4, 4),
        /* an int or bool array: fp32 words, one a component, an element
         * at the vector's stride as a float array's (deqp_unif2_arr_int_array,
         * arr_bool_array: `u5.w1`, `u6.w0`, `u6.w1` each loaded alone;
         * Mesa narrows no integer, docs/notes/mali-unif2-lowering.md 6
         * step 3) */
        GL_INT | GL_UNSIGNED_INT | GL_BOOL => (1, 1),
        GL_INT_VEC2 | GL_UNSIGNED_INT_VEC2 | GL_BOOL_VEC2 => (2, 2),
        GL_INT_VEC3 | GL_UNSIGNED_INT_VEC3 | GL_BOOL_VEC3 => (4, 3),
        GL_INT_VEC4 | GL_UNSIGNED_INT_VEC4 | GL_BOOL_VEC4 => (4, 4),
        _ => return None,
    };
    /* in 32 bits: the products of an array that does not have this shape
     * can pass a u16 */
    let (n, dwords) = (u32::from(u.array_len), u32::from(u.dwords));
    let (s, c) = (u32::from(stride), u32::from(comps));
    (dwords == s * n || dwords == s * (n - 1) + c).then_some((stride, comps))
}

/// The load Mesa makes of front-end dword `dword` of array `u`
/// ([`array_element`]): its element's first dword and its components.
pub(super) fn element_load(u: &ir::UniformDecl<'_>, dword: u16) -> Option<(u16, u16)> {
    let (stride, comps) = array_element(u)?;
    Some((u.dword_off + (dword - u.dword_off) / stride * stride, comps))
}

/// A square float matrix's (columns, rows, front-end column stride): the
/// front end strides a column to the alignment of a vector of its rows
/// (reflect.rs `type_layout`: a mat2 column 2 dwords, a mat3's 4), Mesa's
/// packed block does not ([`select::UboLayout`] lays one row a column).
pub(super) fn matrix_cols(gl_type: u16) -> Option<(u16, u16, u16)> {
    match gl_type as u32 {
        GL_FLOAT_MAT2 => Some((2, 2, 2)),
        GL_FLOAT_MAT3 => Some((3, 3, 4)),
        GL_FLOAT_MAT4 => Some((4, 4, 4)),
        _ => None,
    }
}

/// A square float matrix array's (columns, rows, front-end column stride,
/// front-end element stride): the front end lays an element's columns as a
/// matrix's ([`matrix_cols`]) and the elements one after another, the last
/// one cut after its last row (reflect.rs `type_layout`). Mesa's block
/// holds a plain mediump one as fp16 halves, a column from a word of its
/// own (a mat2 element two words, a mat3 six, a mat4 eight:
/// deqp_vsuarr_init_mat4's 24 words, FAU 11 to 34), each column its own
/// load (the element's offset is no constant to
/// `nir_lower_uniforms_to_ubo`). None: not such an array.
pub(super) fn matrix_array(u: &ir::UniformDecl<'_>) -> Option<(u16, u16, u16, u16)> {
    if u.array_len <= 1 {
        return None;
    }
    let (cols, rows, stride) = matrix_cols(u.gl_type)?;
    let elem = cols * stride;
    /* in 32 bits, as [`array_element`] */
    let (n, dwords, e) = (u32::from(u.array_len), u32::from(u.dwords), u32::from(elem));
    (dwords == e * n || dwords == e * (n - 1) + u32::from((cols - 1) * stride + rows))
        .then_some((cols, rows, stride, elem))
}

/// Uniform `u` of a vertex shader is an fp16 uniform: a float, vec2, vec3,
/// vec4 or mat4 that is no array, declared mediump or lowp (`fp16` names
/// those). `lower_variables_visitor::visit(ir_variable)`
/// (lower_precision.cpp:1023-1060) retypes it to 16 bits when the stage
/// has `fp16_const_buffers`, which panfrost sets for every stage from v6
/// (pan_screen.c:588); the block holds it as halves, two a word
/// ([`select::UboLayout::vs`]). A struct's member stays fp32 there (the
/// base type must be a float; mod.rs gives `fp16` plain uniforms only).
/// Another type or an array of that precision has no reference: refused
/// (mod.rs, [`MaliError::UniformPrecision`]).
pub(super) fn fp16_uniform(u: &ir::UniformDecl<'_>, fp16: &dyn Fn(&str) -> bool) -> bool {
    let float = matches!(
        u.gl_type as u32,
        GL_FLOAT | GL_FLOAT_VEC2 | GL_FLOAT_VEC3 | GL_FLOAT_VEC4 | GL_FLOAT_MAT2 | GL_FLOAT_MAT3 | GL_FLOAT_MAT4
    );
    /* a float, vec2, vec3 or vec4 array too: each element fp16 from a word
     * of its own (deqp_uniarray_*_const_vs, [`array_element`]) */
    /* `fp16` names a struct's mediump members too ([`member16`]), whose
     * storage stays fp32 */
    float
        && !u.name.contains('.')
        && (u.array_len <= 1 || array_element(u).is_some() || matrix_array(u).is_some())
        && fp16(u.name)
}

/// `gl_type` is an integer uniform's (`int`, `ivec2/3/4`): one raw 32-bit
/// word a component whatever its precision (`caps->int16` is false,
/// pan_screen.c:591, so lower_precision narrows no integer;
/// docs/notes/mali-int-uniforms.md section 2), read by the walk's integer
/// arms as it is (deqp_loops_vs_for_uni's `ICMP_OR.s32.ge.m1 r1, r2, u5.w1`
/// of `uniform mediump int ui_three`).
pub(super) fn int_type(gl_type: u32) -> bool {
    matches!(gl_type, GL_INT | GL_INT_VEC2 | GL_INT_VEC3 | GL_INT_VEC4)
}

/// An fp32 read of a float array's element at an int uniform's index (the
/// vertex stage and a highp fragment shader; uniarray_vs, uniarray_highp):
/// Mesa's 32-bit `load_ubo(0, base + (index << 2))`, one dword an element
/// (docs/notes/mali-uniform-arrays.md), as a [`Kind::UniformIdx`] node of
/// the graph `g`, its one lane the element. Any other array or index form
/// has no reference ([`MaliError::UniformIndexed`]).
pub(super) fn uniform_idx(
    g: &mut Nir<'_>,
    m: &Module<'_>,
    base_dw: u16,
    comps: u8,
    idx: Val,
) -> Result<u16, MaliError> {
    uniform_idx_at(g, m, base_dw, 0, comps, idx)
}

/// [`uniform_idx`], or with `stride` > 0 a vertex shader's float or int
/// member of a uniform struct array at an int uniform's index (glsl.rs
/// `struct_array_reads`, `base_dw` element 0's member, `stride` the
/// front-end dwords to the next element's): Mesa's `load_ubo(0, base +
/// index * stride)`, `LSHIFT_OR.i32` of the index, `IADD_IMM.i32` of the
/// member's byte offset, `LD_PKA.i32` (deqp_vsunif_struct_dynidx).
pub(super) fn uniform_idx_at(
    g: &mut Nir<'_>,
    m: &Module<'_>,
    base_dw: u16,
    stride: u16,
    comps: u8,
    idx: Val,
) -> Result<u16, MaliError> {
    if stride > 0 {
        let (u, _) = uniform_of(m, base_dw)?;
        let int_word = matches!(idx, Val::Lane(n, 0) if matches!(g.nodes[n as usize],
            NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. }
                if uniform_of(m, dword).is_ok_and(|(i, _)| i.gl_type as u32 == GL_INT)));
        let shape = comps == 1 && matches!(u.gl_type as u32, GL_FLOAT | GL_INT);
        if !shape || u.array_len > 1 || u.dword_off != base_dw || !int_word {
            return Err(MaliError::UniformIndexed);
        }
        let src = [idx, Val::Undef, Val::Undef];
        return g.push_node(NirNode {
            kind: Kind::UniformIdx { dword: base_dw, comps, stride },
            src,
            bits: 32,
            width: 1,
        });
    }
    let (u, _) = super::nir_fs::uniform_extent(m, base_dw)?;
    let int_word = match idx {
        Val::Lane(n, 0) => match g.nodes[n as usize].kind {
            Kind::Uniform { dword, .. } => uniform_of(m, dword).is_ok_and(|(i, _)| i.gl_type as u32 == GL_INT),
            /* a vec4 array's element at an int sum (builtin_45's `cols[idx
             * + i]` in a kept loop: `IADD.s32 r5, u2.w0, r4`, then the
             * shift and `LD_PKA.i128`) */
            Kind::Alu(Alu::Iadd) => u.gl_type as u32 == GL_FLOAT_VEC4 && g.nodes[n as usize].bits == 32,
            _ => false,
        },
        _ => false,
    };
    /* a float array's element (one dword), or a vec4 array's (four: the
     * element's 16 bytes, which the selection loads from the lowest lane
     * read to the highest, `select::vec4_fetch`) */
    let shape = match u.gl_type as u32 {
        GL_FLOAT => comps == 1,
        GL_FLOAT_VEC4 => comps == 4,
        _ => false,
    };
    if !shape || u.array_len <= 1 || u.dword_off != base_dw || !int_word {
        return Err(MaliError::UniformIndexed);
    }
    let src = [idx, Val::Undef, Val::Undef];
    g.push_node(NirNode { kind: Kind::UniformIdx { dword: base_dw, comps, stride: 0 }, src, bits: 32, width: 1 })
}

/// The uniform at front-end dword `dword` is read by graph `g` only as the
/// int index of fp16 elements at a run-time index ([`uniform_idx16`]): each
/// live reader of its 32-bit node is such a read.
pub(super) fn index16_only(g: &Nir<'_>, dword: u16) -> bool {
    let mut any = false;
    for &id in &g.order[..g.len] {
        let nd = g.nodes[id as usize];
        if !g.live[id as usize] || !matches!(nd.kind, Kind::Uniform { dword: d, .. } if d == dword) {
            continue;
        }
        for (u, _) in g.uses(id).filter(|&(u, _)| g.live[u as usize]) {
            if !matches!(g.nodes[u as usize], NirNode { kind: Kind::UniformIdx { .. }, bits: 16, .. }) {
                return false;
            }
            any = true;
        }
    }
    any
}

/// A vertex shader's read of a mediump float, vec2, vec3 or vec4 array's
/// element at an int uniform's index ([`fp16_uniform`]: the block holds it
/// as fp16 halves, a word an element of one or two lanes, two of three or
/// four): Mesa's 16-bit `load_ubo(0, base + (index << 2 or 3))`,
/// `LSHIFT_OR.i32` by the byte table's 2 or 3, `IADD_IMM.i32` of the base,
/// `LD_PKA.i16` (a float's half), `.i32`, `.i48` or `.i64`
/// (deqp_res_runtime_index_float_dyn_vs, deqp_uniarray_dyn_vec{2,3,4}_vs,
/// the fragment walk's `ubo_offset` and `ubo_fetch` in nir_fs.rs), as a 16-bit
/// [`Kind::UniformIdx`] node whose lanes are the element's, two a register
/// ([`vs_is_word16`]). Any other array or index form has no reference
/// ([`MaliError::UniformIndexed`]).
pub(super) fn uniform_idx16(
    g: &mut Nir<'_>,
    m: &Module<'_>,
    base_dw: u16,
    comps: u8,
    idx: Val,
) -> Result<u16, MaliError> {
    let (u, _) = super::nir_fs::uniform_extent(m, base_dw)?;
    let int_word = matches!(idx, Val::Lane(n, 0) if matches!(g.nodes[n as usize],
        NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. }
            if uniform_of(m, dword).is_ok_and(|(i, _)| i.gl_type as u32 == GL_INT)));
    let shape = match u.gl_type as u32 {
        GL_FLOAT => comps == 1,
        GL_FLOAT_VEC2 => comps == 2,
        GL_FLOAT_VEC3 => comps == 3,
        GL_FLOAT_VEC4 => comps == 4,
        _ => false,
    };
    if !shape || u.array_len <= 1 || u.dword_off != base_dw || !int_word {
        return Err(MaliError::UniformIndexed);
    }
    let src = [idx, Val::Undef, Val::Undef];
    g.push_node(NirNode { kind: Kind::UniformIdx { dword: base_dw, comps, stride: 0 }, src, bits: 16, width: 1 })
}

impl<'s> Nir<'s> {
    pub(super) fn new(scratch: &Arena<'s>) -> Result<Nir<'s>, MaliError> {
        let oom = |_| MaliError::OutOfScratch;
        let none = NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Undef; 3], bits: 32, width: 1 };
        Ok(Nir {
            nodes: scratch.alloc_filled(MAX_NODES, none).map_err(oom)?,
            n: 0,
            order: scratch.alloc_filled(MAX_NODES, 0u16).map_err(oom)?,
            len: 0,
            live: scratch.alloc_filled(MAX_NODES, false).map_err(oom)?,
            prods: 0,
            user: true,
            user_end: 0,
            varyings: [VaryingAt { location: 0, comps: 0, offset: 0 }; MAX_VARYINGS],
            nvar: 0,
            masks: [0; MAX_VARYINGS],
            lane_words: [[0; 4]; MAX_VARYINGS],
            block: scratch.alloc_filled(MAX_NODES, 0u8).map_err(oom)?,
            cur: 0,
            nblocks: 1,
            dom: [0; MAX_BLOCKS],
            ifs: [IfRegion::NONE; MAX_IFS],
            nifs: 0,
            loops: [LoopRegion::NONE; MAX_LOOPS],
            nloops: 0,
            nseq: 0,
            consts: super::link::VaryingConsts::NONE,
            nonuniform_const: false,
            nonuniform: scratch.alloc_filled(MAX_NODES, false).map_err(oom)?,
            uniform_load: scratch.alloc_filled(MAX_NODES, u16::MAX).map_err(oom)?,
            numbering_walk: false,
            cap_nodes: [0; 3 * MAX_LOOPS],
            ncap: 0,
            cap_head: [0; 3 * MAX_LOOPS],
            ncap_head: 0,
            late_fold: false,
            exact: scratch.alloc_filled(MAX_NODES, false).map_err(oom)?,
            exact_build: false,
            exact_medium: false,
            medium_build: false,
            chain16: false,
            ir_dead: scratch.alloc_filled(MAX_VALUES, false).map_err(oom)?,
            counted: 0,
            output_inputs: 0,
            lane_inputs: [0; 4 * MAX_VARYINGS],
            own_reads: None,
            exprs: scratch.alloc_filled(MAX_EXPRS, ExprProd::NONE).map_err(oom)?,
            nexpr: 0,
            members16: false,
            member_f16: [0; MAX_NODES / 64],
            member_mat: [0; MAX_NODES / 64],
            medium32: [0; MAX_NODES / 64],
            chain_emit: scratch.alloc_filled(MAX_MASK_CHAINS * MAX_BOOL_NODES, 0u16).map_err(oom)?,
            model: super::andtree::Model::new(scratch)?,
        })
    }

    /// A new block dominated by `dom` (entered from it alone, or through
    /// an `if` it ends with); its index, after every block so far.
    pub(super) fn new_block(&mut self, dom: u8) -> Result<u8, MaliError> {
        if self.nblocks as usize >= MAX_BLOCKS {
            return Err(MaliError::BlockTableFull);
        }
        let b = self.nblocks;
        self.dom[b as usize] = dom;
        self.nblocks += 1;
        Ok(b)
    }

    /// Block `a` dominates block `b`: it is `b` or on `b`'s dominator chain.
    pub fn dominates(&self, a: u8, b: u8) -> bool {
        let mut x = b;
        loop {
            if x == a {
                return true;
            }
            if x == 0 {
                return false;
            }
            x = self.dom[x as usize];
        }
    }

    /// The nearest block dominating both `a` and `b`.
    pub fn lca(&self, a: u8, b: u8) -> u8 {
        let mut x = a;
        while !self.dominates(x, b) {
            x = self.dom[x as usize];
        }
        x
    }

    /// The `if` regions still standing.
    pub fn live_ifs(&self) -> impl Iterator<Item = &IfRegion> + '_ {
        self.ifs[..self.nifs].iter().filter(|r| r.live)
    }

    /// Block `b` is inside region `r`: one of its sides' blocks.
    fn inside(&self, r: &IfRegion, b: u8) -> bool {
        let mut x = b;
        loop {
            if x == r.then_first || x == r.else_first {
                return true;
            }
            if x == 0 || x == r.before {
                return false;
            }
            x = self.dom[x as usize];
        }
    }

    /// Block `from`'s nodes, dominator references and region references
    /// become block `into`'s (the blocks merge, `stitch_blocks`).
    fn merge_block(&mut self, from: u8, into: u8) {
        for k in 0..self.n {
            if self.block[k] == from {
                self.block[k] = into;
            }
        }
        for d in self.dom.iter_mut() {
            if *d == from {
                *d = into;
            }
        }
        for r in self.ifs[..self.nifs].iter_mut() {
            for b in
                [&mut r.before, &mut r.then_first, &mut r.then_last, &mut r.else_first, &mut r.else_last, &mut r.after]
            {
                if *b == from {
                    *b = into;
                }
            }
        }
        for r in self.loops[..self.nloops].iter_mut() {
            for b in [&mut r.pre, &mut r.header, &mut r.latch, &mut r.exit] {
                if *b == from {
                    *b = into;
                }
            }
        }
    }

    /// Region `r`'s blocks hold a jump out of it: its then side ends in a
    /// `break`, or a side holds an `if` whose does. NIR keeps such an `if`
    /// (`nir_opt_dead_cf` keeps a block that ends in a jump; the jump is no
    /// instruction `nir_opt_peephole_select` may move, :255).
    fn jumps(&self, r: &IfRegion) -> bool {
        r.brk.is_some() || self.live_ifs().any(|x| x.brk.is_some() && self.inside(r, x.before))
    }

    /// The `demote_if` nodes of the program, in order (nir_fs.rs).
    pub fn discards(&self) -> impl Iterator<Item = u16> + '_ {
        self.order[..self.len].iter().copied().filter(|&id| self.nodes[id as usize].kind == Kind::Discard)
    }

    /// `nir_opt_dead_cf` for an `if` whose sides hold no live node and whose
    /// phis are all dead (after [`dce`]): the region goes, its blocks
    /// become the block before it. The condition's nodes are then dead
    /// too (the next [`dce`]).
    pub fn dead_cf(&mut self) {
        for i in 0..self.nifs {
            let r = self.ifs[i];
            if !r.live || self.jumps(&r) {
                continue;
            }
            let dead = (0..self.len).all(|k| {
                let id = self.order[k];
                let b = self.block[id as usize];
                !(self.inside(&r, b) || b == r.after && self.nodes[id as usize].kind == Kind::Phi)
            });
            if !dead {
                continue;
            }
            self.ifs[i].live = false;
            for b in [r.then_first, r.then_last, r.else_first, r.else_last, r.after] {
                if b != r.before {
                    self.merge_block(b, r.before);
                }
            }
        }
    }

    /// `block_check_for_allowed_instrs` (nir_opt_peephole_select.c:60-325)
    /// with a non-zero limit (so ALU is allowed), expensive ALU allowed,
    /// discards not, over the nodes of block `b`: None when an
    /// instruction may not run speculatively, else the count of the ALU
    /// operations that are neither move-like (`fneg`, `fabs`, `vec2`) nor
    /// `fsat` nor an `fmul` only an `fadd` reads (:247-306). A texture
    /// look-up refuses the block (:319). A uniform read is allowed in the
    /// GL front end's call (`uniforms`: a `load_deref` of a uniform with no
    /// indirect, :110-124) and refused in bifrost's (a `load_ubo` by then,
    /// whose `nir_instr_can_speculate` is false without
    /// `ACCESS_CAN_SPECULATE`, :140); there a uniform lane the block alone
    /// reads is such a load, where a lane a dominating block reads too was
    /// one load there (`nir_opt_cse`). A varying is never a load in a side:
    /// Mesa's GL path loads every fragment input at the shader's start, so
    /// a side reads a value. Measured: fvgtest_cover's scissor `if` (29
    /// operations, `frag[0..2]` and `frag[8]` read in its sides alone)
    /// keeps its branches (tools/mali/testdata/fvgtest_cover.expect.json);
    /// an `if` of twelve operations over varyings first read in its sides
    /// is a `CSEL` (pan_shc-out/s5_peep_big.json), and so is one of one
    /// operation over uniforms read in its side (s5_peep_small's sibling
    /// in pan_shc-out, the first `if` of s5_if_nested).
    fn allowed(&self, b: u8, uniforms: bool, groups: Option<(&[u16], &[u8])>) -> Option<u32> {
        let mut count = 0u32;
        /* [`Nir::peephole_select`]'s `groups`: the counted operations'
         * (group, pass, operation) keys seen so far in the block, each
         * with its lanes counted */
        let mut seen = [((u16::MAX, 0u8, Kind::Phi), 0u8); 64];
        let mut nseen = 0usize;
        for k in 0..self.len {
            let id = self.order[k];
            if self.block[id as usize] != b {
                continue;
            }
            let nd = self.nodes[id as usize];
            match nd.kind {
                Kind::Alu(op) => {
                    for s in nd.src.iter().take(op.arity()) {
                        /* a word of an fp16 uniform's two lanes (the vertex
                         * walk's `vs_pair16`; [`super::nir::VsLadder`]):
                         * the load it is, as a lane's */
                        if let Val::Pair(u, _) = *s {
                            if !uniforms
                                && matches!(self.nodes[u as usize].kind, Kind::Uniform { .. })
                                && !self.load_read_above(u, b)
                            {
                                return None;
                            }
                            continue;
                        }
                        let Val::Lane(u, c) = *s else { continue };
                        let (ub, uk) = (self.block[u as usize], self.nodes[u as usize].kind);
                        if uk == Kind::Tex && ub == b {
                            return None;
                        }
                        if !uniforms
                            && matches!(uk, Kind::Uniform { .. })
                            && !self.lane_read_above(u, c, b)
                            && !self.load_read_above(u, b)
                        {
                            return None;
                        }
                    }
                    let free = match op {
                        Alu::Fneg | Alu::Fabs | Alu::Vec2 | Alu::Fclamp(super::bir::clamp::ZERO_ONE) => true,
                        Alu::Fmul => self.only_used_by_fadd_or_ffma(id),
                        _ => false,
                    };
                    /* a vector operation counts once a pair of fp16 lanes
                     * (`groups`): a pair is one vec2 instruction, whether
                     * one node of two lanes or two of one (the fragment
                     * walk's lanes; the vertex walk's `vec3` is a pair
                     * node and a lane node) */
                    let key = groups.and_then(|(o, p)| Some((*o.get(id as usize)?, *p.get(id as usize)?, nd.kind)));
                    let at = key.and_then(|k| seen[..nseen].iter().position(|s| s.0 == k));
                    let lanes = nd.width.max(1);
                    let paired = match (at, key) {
                        (Some(i), _) => {
                            let before = seen[i].1;
                            seen[i].1 += lanes;
                            seen[i].1.div_ceil(2) == before.div_ceil(2)
                        }
                        (None, Some(k)) if nseen < seen.len() => {
                            seen[nseen] = (k, lanes);
                            nseen += 1;
                            false
                        }
                        _ => false,
                    };
                    if !free && !paired {
                        count += 1;
                    }
                }
                /* `load_pixel_coord` is allowed and not counted (:170); an
                 * input's node stands where it was first read, its load at
                 * the start (the module text of `allowed`); a uniform's node
                 * is its lanes' FAU words, checked at their reads */
                Kind::PixelCoord | Kind::Input { .. } | Kind::Uniform { .. } => {}
                /* `load_front_face` and `load_instance_id` are allowed too
                 * (:166, :182); `load_vertex_id` is not in the list */
                Kind::Preload { reg } if reg != super::ra::VERTEX_ID => {}
                Kind::Preload { .. } => return None,
                Kind::Tex
                | Kind::TexDesc { .. }
                | Kind::UniformIdx { .. }
                | Kind::VsTex { .. }
                | Kind::VsTexLayer { .. }
                | Kind::FragCoordZw
                | Kind::Phi => return None,
                /* a `demote_if` (:227-232, `discard_ok` false in both calls
                 * that count ALU; the GL front end's third call,
                 * gl_nir_linker.c:107-111, is for a side of nothing but
                 * discards, which nir_fs.rs refuses by name) */
                Kind::Discard => return None,
                Kind::Sysval(_) | Kind::Lea { .. } | Kind::Addr { .. } | Kind::Store { .. } => return None,
            }
        }
        Some(count)
    }

    /// Lane `c` of load `u` is read by a node of a block that strictly
    /// dominates `b` (so NIR's load of it stood there).
    fn lane_read_above(&self, u: u16, c: u8, b: u8) -> bool {
        (0..self.len).any(|k| {
            let id = self.order[k];
            let nb = self.block[id as usize];
            let nd = self.nodes[id as usize];
            let arity = match nd.kind {
                Kind::Alu(op) => op.arity(),
                Kind::Phi => 2,
                Kind::Store { .. } | Kind::Discard => 1,
                _ => 0,
            };
            nb != b && self.dominates(nb, b) && nd.src[..arity].contains(&Val::Lane(u, c))
        })
    }

    /// A lane of the fp16 uniform `u` is a lane of ([`Nir::uniform_load`])
    /// is read by a node of a block that strictly dominates `b`: NIR's one
    /// `load_ubo` of the uniform stands there (cflow_71_deadloop: `u_k.x`
    /// read before the loop, `u_k.y` in its passes alone, every guard a
    /// select).
    fn load_read_above(&self, u: u16, b: u8) -> bool {
        let l = self.uniform_load[u as usize];
        l != u16::MAX
            && (0..self.len).any(|k| {
                let id = self.order[k];
                let nb = self.block[id as usize];
                let nd = self.nodes[id as usize];
                nb != b
                    && self.dominates(nb, b)
                    && nd.src[..nd.arity()]
                        .iter()
                        .any(|v| matches!(*v, Val::Lane(x, _) | Val::Pair(x, _) if self.uniform_load[x as usize] == l))
            })
    }

    /// `is_only_used_by_fadd` for the count: an `fadd` user, or the
    /// `ffma` the front end makes of a matrix product's `fadd(fmul)` (NIR
    /// holds that as the `fmul` and `fadd` the fusion joins later).
    fn only_used_by_fadd_or_ffma(&self, id: u16) -> bool {
        self.uses(id).all(|(u, _)| match self.nodes[u as usize].kind {
            Kind::Alu(Alu::Fadd | Alu::Ffma) => true,
            Kind::Alu(Alu::Fneg) => self.only_used_by_fadd_or_ffma(u),
            _ => false,
        })
    }

    /// `nir_opt_peephole_select` (nir_opt_peephole_select.c:504-601), to
    /// a fixed point as each optimisation loop runs it: an `if` whose sides
    /// are one block each (:536-538), whose instructions may all run
    /// speculatively ([`Nir::allowed`] with `uniforms`) and whose counted
    /// operations number at most `limit` (:543-549) loses its branches:
    /// the sides' nodes join the block before (where they already stand in
    /// the order, :561-573), each phi becomes `bcsel(cond, then, else)`
    /// (:575-597) and the join block merges too. Mesa runs it twice on the
    /// way to BIR: the GL front end's loop with [`PEEPHOLE_LIMIT_GL`] and
    /// uniform reads allowed, then bifrost's with [`PEEPHOLE_LIMIT`] and
    /// the uniforms' `load_ubo`s refused (docs/notes/mali-lowering-map.md,
    /// gap 6). `nir_opt_collapse_if` (:409-502, nested `if`s with empty
    /// else sides) is not transcribed: no femtovg program nests an `if`.
    /// `inots` are the guards the front end's `nir_opt_if` inverted before
    /// its call ([`Nir::inverted_guards`]): each one's `inot` stands in the
    /// block before it, one more counted operation of the side that holds
    /// it (:286-306, an `inot` is no move).
    pub fn peephole_select(
        &mut self,
        limit: u32,
        uniforms: bool,
        inots: &[bool; MAX_IFS],
        groups: Option<(&[u16], &[u8])>,
    ) {
        let mut progress = true;
        while progress {
            progress = false;
            for i in 0..self.nifs {
                let r = self.ifs[i];
                if !r.live || r.then_first != r.then_last || r.else_first != r.else_last || r.brk.is_some() {
                    continue;
                }
                let (Some(a), Some(b)) =
                    (self.allowed(r.then_first, uniforms, groups), self.allowed(r.else_first, uniforms, groups))
                else {
                    continue;
                };
                let held = (0..self.nifs)
                    .filter(|&j| inots[j] && [r.then_first, r.else_first].contains(&self.ifs[j].before))
                    .count() as u32;
                if a + b + held > limit {
                    continue;
                }
                /* an `if` on `inot` of a compare ([`IfRegion::inot`]):
                 * `bcsel(inot(c), then, else)` is `bcsel(c, else, then)`,
                 * the compare the one the `inot` was of */
                if r.inot {
                    let Val::Lane(c, _) = r.cond else { continue };
                    let flipped = match self.nodes[c as usize].kind {
                        Kind::Alu(Alu::Icmp(Cmpf::Ne)) => Kind::Alu(Alu::Icmp(Cmpf::Eq)),
                        Kind::Alu(Alu::Icmp(Cmpf::Eq)) => Kind::Alu(Alu::Icmp(Cmpf::Ne)),
                        _ => continue,
                    };
                    self.nodes[c as usize].kind = flipped;
                }
                for k in 0..self.len {
                    let id = self.order[k] as usize;
                    if self.block[id] == r.after && self.nodes[id].kind == Kind::Phi {
                        let nd = self.nodes[id];
                        let (t, e) = if r.inot { (nd.src[1], nd.src[0]) } else { (nd.src[0], nd.src[1]) };
                        self.nodes[id] = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [r.cond, t, e], ..nd };
                    }
                }
                self.ifs[i].live = false;
                for b in [r.then_first, r.else_first, r.after] {
                    self.merge_block(b, r.before);
                }
                progress = true;
            }
        }
    }

    /// Side `first` of region `r` (one of its first blocks) holds a node.
    fn side_holds(&self, r: &IfRegion, first: u8) -> bool {
        (0..self.len).any(|k| {
            let mut x = self.block[self.order[k] as usize];
            loop {
                if x == first {
                    return true;
                }
                if x == 0 || x == r.before {
                    return false;
                }
                x = self.dom[x as usize];
            }
        })
    }

    /// The guards ([`IfRegion::guard`]) `opt_if_simplification`
    /// (nir_opt_if.c:741-782) inverts: an `if` whose then side is empty and
    /// whose else side is not gets `inot` of its condition and its sides
    /// swapped. The GL front end's loop runs `nir_opt_if` before its
    /// `nir_opt_peephole_select` (gl_nir_linker.c:90-99), so a guard that
    /// call flattens becomes `bcsel(inot(c), rest, at_break)`, which
    /// `nir_opt_algebraic` turns back into `bcsel(c, at_break, rest)`
    /// (nir_opt_algebraic.py:971); one it leaves is `if (flt ..)` after
    /// `inot(fge(a, b))` is `flt(a, b)` (:739), and bifrost's call flattens
    /// it as `bcsel(flt, rest, at_break)` ([`Nir::invert_guards`]). Measured
    /// on case87_databreak.expect.json: of the eight guards the two
    /// innermost keep `fge` (their sides count 1 and 5 with the inner
    /// guard's `inot`, within [`PEEPHOLE_LIMIT_GL`]) and the six outer ones
    /// are `flt` (the next counts 9). Only the guards are inverted here: an
    /// `if` of the source with an empty then side has no reference.
    pub fn inverted_guards(&self) -> [bool; MAX_IFS] {
        let mut inv = [false; MAX_IFS];
        for (i, r) in self.ifs[..self.nifs].iter().enumerate() {
            inv[i] = r.live && r.guard && !self.side_holds(r, r.then_first) && self.side_holds(r, r.else_first);
        }
        inv
    }

    /// The inverted guards ([`Nir::inverted_guards`]) the front end's
    /// `nir_opt_peephole_select` left: the condition is the inverse
    /// comparison (`inot(fge(a, b))` is `flt(a, b)` and `inot(flt(a, b))`
    /// `fge(a, b)`, nir_opt_algebraic.py:738-739, the compare used once),
    /// the sides swapped and each phi's sources with them
    /// (`rewrite_phi_predecessor_blocks`, nir_opt_if.c:767-768). A compare
    /// read by anything else keeps its `inot`, a form no reference draws.
    pub fn invert_guards(&mut self, inv: &[bool; MAX_IFS]) -> Result<(), MaliError> {
        for i in 0..self.nifs {
            let r = self.ifs[i];
            if !inv[i] || !r.live {
                continue;
            }
            let Val::Lane(c, _) = r.cond else { return Err(MaliError::LoopForm) };
            if self.uses(c).next().is_some() {
                return Err(MaliError::LoopForm);
            }
            let flip = |k: Cmpf| match k {
                Cmpf::Ge => Some(Cmpf::Lt),
                Cmpf::Lt => Some(Cmpf::Ge),
                _ => None,
            };
            self.nodes[c as usize].kind = match self.nodes[c as usize].kind {
                Kind::Alu(Alu::Fcmp(k)) => Kind::Alu(Alu::Fcmp(flip(k).ok_or(MaliError::LoopForm)?)),
                Kind::Alu(Alu::Icmp(k)) => Kind::Alu(Alu::Icmp(flip(k).ok_or(MaliError::LoopForm)?)),
                _ => return Err(MaliError::LoopForm),
            };
            for k in 0..self.len {
                let id = self.order[k] as usize;
                if self.block[id] == r.after && self.nodes[id].kind == Kind::Phi {
                    self.nodes[id].src.swap(0, 1);
                }
            }
            let g = &mut self.ifs[i];
            (g.then_first, g.else_first) = (g.else_first, g.then_first);
            (g.then_last, g.else_last) = (g.else_last, g.then_last);
        }
        Ok(())
    }

    /// The guards of a loop whose test and `break` are one terminator
    /// ([`IfRegion::single`]): `complex_unroll_single_terminator`
    /// (nir_opt_loop_unroll.c:466-527) clones the values the loop leaves
    /// into both sides of its last pass's `if` (the "lcssa vars"), so that
    /// `if`'s then side is not empty and `opt_if_simplification`
    /// (nir_opt_if.c:741-782) leaves it, while every earlier pass's guard,
    /// its then side the empty `break`, is inverted and reaches the
    /// selects as `flt` ([`Nir::invert_guards`]). The front end's count
    /// ([`Nir::inverted_guards`]) does not apply to them: `inots` is
    /// cleared for each. Measured: cflow_71_deadloop.expect.json, whose
    /// ladder has `FCMP_OR.v2f16.ge` for the last pass and `.lt` for the
    /// seven before it (docs/notes/mali-control-flow.md).
    ///
    /// `partial`: the guards are those of a mediump loop unrolled by the
    /// local array it reads (nir_fs.rs `read_trips`). `partial_unroll`
    /// clones no lcssa values into the last pass's `if`, so every guard,
    /// the pass past the array's included, reaches the selects as `ilt`
    /// (deqp_loops2_fs_idx_tmp_float_dldl's five `ICMP_OR.s32.lt`).
    pub fn invert_ladder(&mut self, inots: &mut [bool; MAX_IFS], partial: bool) -> Result<(), MaliError> {
        let mut inv = [false; MAX_IFS];
        for i in 0..self.nifs {
            let r = self.ifs[i];
            if !r.live || !r.single {
                continue;
            }
            inots[i] = false;
            inv[i] = partial || self.ifs[..self.nifs].iter().any(|x| x.live && x.single && self.inside(&r, x.before));
        }
        self.invert_guards(&inv)
    }

    /// An inverted guard that stays a branch ([`Nir::invert_guards`]; femtovg's
    /// filter_image, whose 24 passes are too large for the peephole) is laid
    /// out as `emit_if` lays out the `if` `opt_if_simplification` made: the
    /// then side (the rest of the pass and the later ones) before the else
    /// side (the `break`'s block), so the blocks of the two sides are
    /// renumbered (fvg_filter_image.expect.json: each guard's `BRANCHZ.eq`
    /// skips the pass, the break's copies stand after it).
    pub fn lay_out_inverted_guards(&mut self) {
        loop {
            let r = self.live_ifs().find(|r| r.guard && r.else_first < r.then_first && r.else_last + 1 == r.then_first);
            let Some(r) = r.copied() else { return };
            let (lo, mid, hi) = (r.else_first, r.then_first, r.then_last);
            let map = |b: u8| match b {
                b if b >= lo && b < mid => b + (hi - mid + 1),
                b if b >= mid && b <= hi => b - (mid - lo),
                b => b,
            };
            for k in 0..self.n {
                self.block[k] = map(self.block[k]);
            }
            let old = self.dom;
            for b in 0..self.nblocks {
                self.dom[map(b) as usize] = map(old[b as usize]);
            }
            for r in self.ifs[..self.nifs].iter_mut() {
                for b in [
                    &mut r.before,
                    &mut r.then_first,
                    &mut r.then_last,
                    &mut r.else_first,
                    &mut r.else_last,
                    &mut r.after,
                ] {
                    *b = map(*b);
                }
            }
            for r in self.loops[..self.nloops].iter_mut() {
                for b in [&mut r.pre, &mut r.header, &mut r.latch, &mut r.exit] {
                    *b = map(*b);
                }
            }
        }
    }

    /// `nir_opt_constant_folding` of an operation whose sources are
    /// constants and `bcsel`s of two constants on one condition
    /// (nir_opt_constant_folding.c:59-140, `is_bcsel_with_two_constants`):
    /// the operation folds on each side and becomes a `bcsel` of the two
    /// results, where it stood. An fneg, a move and a conversion of the
    /// bit size are left (`should_fold_bcsel`); a 16-bit node too (no
    /// reference). Measured: case 87's count after the pass that may
    /// `continue`, `bcsel(c, 2.0, 3.0)`, plus 1.0 in each later pass, is
    /// `bcsel(c, 3.0, 4.0)` and so on (case87_databreak.expect.json, `%7`
    /// to `%17` of docs/notes/mali-loop-break.md).
    pub fn fold_const_selects(&mut self) {
        for k in 0..self.len {
            let id = self.order[k] as usize;
            let nd = self.nodes[id];
            let Kind::Alu(op) = nd.kind else { continue };
            if nd.bits != 32 || nd.width != 1 || matches!(op, Alu::Fneg | Alu::Vec2 | Alu::Bcsel) {
                continue;
            }
            let mut cond = None;
            let mut sides = [[Val::Undef; 3]; 2];
            let mut ok = true;
            for (s, v) in nd.src.iter().enumerate().take(op.arity()) {
                match *v {
                    Val::Const(_) => {
                        sides[0][s] = *v;
                        sides[1][s] = *v;
                    }
                    Val::Lane(n, 0) => match self.nodes[n as usize] {
                        NirNode {
                            kind: Kind::Alu(Alu::Bcsel),
                            src: [c, a @ Val::Const(_), b @ Val::Const(_)],
                            bits: 32,
                            width: 1,
                        } if cond.is_none_or(|x| x == c) => {
                            cond = Some(c);
                            sides[0][s] = a;
                            sides[1][s] = b;
                        }
                        _ => ok = false,
                    },
                    _ => ok = false,
                }
            }
            let Some(c) = cond.filter(|_| ok) else { continue };
            let fold = |nir: &mut Self, s: [Val; 3]| match nir.alu(op, s[0], s[1], s[2]) {
                Ok(v @ Val::Const(_)) => Some(v),
                _ => None,
            };
            let (Some(a), Some(b)) = (fold(self, sides[0]), fold(self, sides[1])) else { continue };
            self.nodes[id] = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, a, b], bits: 32, width: 1 };
        }
    }

    /// `nir_opt_cse` of the comparisons the flattening left equal in one
    /// block: the walk made each in its own side (neither dominating the
    /// other, so its eager CSE kept both, [`Nir::alu`]), and once the
    /// sides merged Mesa's next optimisation round keeps the first. Its
    /// readers read the first; the other dies (the next [`dce`]).
    /// Measured: case 87's `top > 0.5`, the `continue`'s test inside the
    /// loop and the colour's after it, one `FCMP_OR` in
    /// case87_databreak.expect.json.
    pub fn cse_compares(&mut self) {
        for k in 0..self.len {
            let id = self.order[k];
            let nd = self.nodes[id as usize];
            if !matches!(nd.kind, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_))) {
                continue;
            }
            let first = (0..k).map(|j| self.order[j]).find(|&j| {
                let e = self.nodes[j as usize];
                e.kind == nd.kind
                    && e.bits == nd.bits
                    && e.src == nd.src
                    && self.dominates(self.block[j as usize], self.block[id as usize])
            });
            let Some(first) = first else { continue };
            for j in 0..self.len {
                let u = self.order[j] as usize;
                for s in self.nodes[u].src.iter_mut() {
                    if let Val::Lane(n, c) = *s {
                        if n == id {
                            *s = Val::Lane(first, c);
                        }
                    }
                }
            }
            for r in self.ifs[..self.nifs].iter_mut() {
                if let Val::Lane(n, c) = r.cond {
                    if n == id {
                        r.cond = Val::Lane(first, c);
                    }
                }
            }
        }
    }

    fn note(&mut self, p: Prod) {
        self.prods |= 1 << p as u32;
    }

    /// A production of the shader's own code (the viewport transform's
    /// arithmetic is every program's and names none).
    fn note_user(&mut self, p: Prod) {
        if self.user {
            self.note(p);
        }
    }

    /// Node `n` reads an attribute or the vertex or instance ID, itself or
    /// through its sources (`nir_vertex_divergence_analysis`: the value is
    /// divergent).
    fn reads_attribute(&self, n: u16) -> bool {
        self.reads(n, |k| matches!(k, Kind::Input { .. } | Kind::Preload { .. }))
    }

    /// Node `n` reads a texture look-up, itself or through its sources: a
    /// value Mesa's link neither propagates into the fragment shader (a
    /// `tex` is no uniform expression, nir_opt_varyings.c:2846-2878) nor
    /// rewrites.
    fn reads_tex(&self, n: u16) -> bool {
        self.reads(n, |k| matches!(k, Kind::VsTex { .. }))
    }

    /// Node `n` reads a uniform array's element at a run-time index, itself
    /// or through its sources ([`Kind::UniformIdx`]).
    fn reads_indexed(&self, n: u16) -> bool {
        self.reads(n, |k| matches!(k, Kind::UniformIdx { .. }))
    }

    /// Node `n` is arithmetic on uniforms and constants alone: no
    /// attribute, look-up, run-time index or phi behind it (a lane Mesa's
    /// link promotes to flat, [`super::link::VaryingConsts::push_flat`]).
    fn uniform_only(&self, n: u16) -> bool {
        !self.reads(n, |k| !matches!(k, Kind::Uniform { .. } | Kind::Alu(_)))
    }

    /// Node `n` is convergent (`nir_vertex_divergence_analysis`): no
    /// attribute, vertex or instance ID or phi behind it. A run-time
    /// indexed read at an int uniform and a look-up at such values are,
    /// so Mesa's link promotes their lanes to flat as it does those of
    /// uniforms alone (nir_opt_varyings.c:4964-5002; measured:
    /// uniarray_vs.expect.json and unitype_116v.expect.json load
    /// `.src_flat32`).
    fn convergent(&self, n: u16) -> bool {
        /* a [`VsLadder`]'s join is as convergent as its sources: its `if`
         * tests a compare of a uniform */
        !self.reads_node(n, |x, k| {
            matches!(k, Kind::Input { .. } | Kind::Preload { .. }) || (k == Kind::Phi && !ladder_join(self, x))
        })
    }

    /// Node `n` is, or reads through its sources, a node of a kind `f`
    /// accepts.
    fn reads(&self, n: u16, f: impl Fn(Kind) -> bool) -> bool {
        self.reads_node(n, |_, k| f(k))
    }

    /// Node `n` is, or reads through its sources, a node `f` accepts by its
    /// index and kind.
    fn reads_node(&self, n: u16, f: impl Fn(u16, Kind) -> bool) -> bool {
        let mut seen = [0u64; MAX_NODES.div_ceil(64)];
        let mut stack = [0u16; MAX_NODES];
        let mut sp = 1;
        stack[0] = n;
        while sp > 0 {
            sp -= 1;
            let x = stack[sp] as usize;
            if seen[x / 64] & (1 << (x % 64)) != 0 {
                continue;
            }
            seen[x / 64] |= 1 << (x % 64);
            let nd = self.nodes[x];
            if f(x as u16, nd.kind) {
                return true;
            }
            for v in nd.src {
                /* each node is pushed at most once a source, at most three
                 * a node: the unvisited fit */
                if let Val::Lane(y, _) | Val::Pair(y, _) = v {
                    if seen[y as usize / 64] & (1 << (y % 64)) == 0 && sp < stack.len() {
                        stack[sp] = y;
                        sp += 1;
                    }
                }
            }
        }
        false
    }

    pub fn has(&self, p: Prod) -> bool {
        self.prods & (1 << p as u32) != 0
    }

    /// A vertex shader's live look-ups ([`Kind::VsTex`]) as (descriptor
    /// index, sampler binding), in program order: the bindings the stage
    /// reads at indices 0, 1, .. of its tables (one pair per look-up; a
    /// sampler read twice repeats).
    pub fn bound_samplers(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        self.order[..self.len].iter().filter_map(|&id| match self.nodes[id as usize].kind {
            Kind::VsTex { sampler, index, .. } => Some((index, sampler)),
            _ => None,
        })
    }

    /// The descriptor indices of the live cube look-ups ([`Kind::VsTex`]
    /// with `cube`), in program order ([`super::MaliShader::cube_samplers`]).
    pub fn cube_samplers(&self) -> impl Iterator<Item = u8> + '_ {
        self.order[..self.len].iter().filter_map(|&id| match self.nodes[id as usize].kind {
            Kind::VsTex { cube: true, index, .. } => Some(index),
            _ => None,
        })
    }

    /// The descriptor indices of the live cube look-ups read as six-layer
    /// 2D arrays ([`Kind::VsTex`] with `layers`, the `cube_noseam`
    /// read), in program order ([`super::MaliShader::cube_layers`]).
    pub fn cube_layers(&self) -> impl Iterator<Item = u8> + '_ {
        self.order[..self.len].iter().filter_map(|&id| match self.nodes[id as usize].kind {
            Kind::VsTex { cube: true, layers: true, index, .. } => Some(index),
            _ => None,
        })
    }

    /// The attribute record of location `loc`, which is its `LD_ATTR`
    /// index: how many of the locations Mesa numbers ([`Nir::counted`])
    /// are below `loc` (docs/notes/mali-builtin-inputs.md, "Attribute
    /// records").
    pub fn attribute_record(&self, loc: u8) -> Result<u8, MaliError> {
        let below = 1u64.checked_shl(u32::from(loc)).ok_or(MaliError::Defect(Defect::IrIndex))? - 1;
        Ok((self.counted & below).count_ones() as u8)
    }

    /// The attribute locations a load in the order reads, one bit each.
    pub(super) fn inputs_read(&self) -> Result<u64, MaliError> {
        let mut read = 0u64;
        for &id in &self.order[..self.len] {
            if let Kind::Input { loc, .. } = self.nodes[id as usize].kind {
                read |= 1u64.checked_shl(u32::from(loc)).ok_or(MaliError::Defect(Defect::IrIndex))?;
            }
        }
        Ok(read)
    }

    /// The attribute locations the values `roots` read, themselves or
    /// through their sources, one bit each.
    fn inputs_of(&self, roots: &[Val]) -> Result<u64, MaliError> {
        let mut seen = [0u64; MAX_NODES.div_ceil(64)];
        let mut stack = [0u16; MAX_NODES];
        let mut sp = 0;
        let mut read = 0u64;
        /* a node is marked when pushed, so each is pushed once: the stack
         * holds them all */
        let push = |v: Val, seen: &mut [u64], stack: &mut [u16], sp: &mut usize| {
            if let Val::Lane(y, _) | Val::Pair(y, _) = v {
                let y = y as usize;
                if seen[y / 64] & (1 << (y % 64)) == 0 {
                    seen[y / 64] |= 1 << (y % 64);
                    *stack.get_mut(*sp).ok_or(MaliError::Defect(Defect::IrIndex))? = y as u16;
                    *sp += 1;
                }
            }
            Ok::<(), MaliError>(())
        };
        for &v in roots {
            push(v, &mut seen, &mut stack, &mut sp)?;
        }
        while sp > 0 {
            sp -= 1;
            let nd = self.nodes[stack[sp] as usize];
            if let Kind::Input { loc, .. } = nd.kind {
                read |= 1u64.checked_shl(u32::from(loc)).ok_or(MaliError::Defect(Defect::IrIndex))?;
            }
            for v in nd.src {
                push(v, &mut seen, &mut stack, &mut sp)?;
            }
        }
        Ok(read)
    }

    fn push(&mut self, kind: Kind, src: [Val; 3]) -> Result<u16, MaliError> {
        self.push_sized(kind, src, 32)
    }

    fn push_sized(&mut self, kind: Kind, src: [Val; 3], bits: u8) -> Result<u16, MaliError> {
        self.push_node(NirNode { kind, src, bits, width: 1 })
    }

    /// Marks exact every node that the values `roots` read, through every
    /// source: glsl_to_nir makes an invariant output's assignment exact
    /// (with `propagate_invariance`, every temporary it reads), and
    /// `nir_opt_cse` keeps `exact` on the one instruction left of two equal
    /// ones (nir_instr_set.c: `exact` is or-ed in), so a term an invariant
    /// output shares with another output is exact in both
    /// (deqp_misc2_invariant_cse).
    pub(super) fn mark_exact(&mut self, roots: &[Val]) {
        let node = |v: Val| match v {
            Val::Lane(n, _) | Val::Pair(n, _) => Some(n as usize),
            _ => None,
        };
        for &v in roots {
            if let Some(n) = node(v).filter(|&n| n < self.n) {
                self.exact[n] = true;
            }
        }
        /* a fixpoint: a node rewritten in place may read a later one */
        loop {
            let mut changed = false;
            for x in (0..self.n).rev() {
                if !self.exact[x] {
                    continue;
                }
                for s in self.nodes[x].src {
                    if let Some(n) = node(s).filter(|&n| n < self.n && !self.exact[n]) {
                        self.exact[n] = true;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Node `nd`, appended to the program order.
    pub(super) fn push_node(&mut self, nd: NirNode) -> Result<u16, MaliError> {
        if self.n >= MAX_NODES {
            return Err(MaliError::TooManyValues);
        }
        let id = self.n as u16;
        self.nodes[self.n] = nd;
        /* a node of an invariant output's exact arithmetic is exact, every
         * lane of it: `propagate_invariance` makes the variable precise,
         * not only the lanes the output reads (deqp_cfold3_inv_highp_loop2's
         * lane w, [`fuse`]) */
        self.exact[self.n] = self.exact_build;
        self.block[self.n] = self.cur;
        self.order[self.len] = id;
        self.n += 1;
        self.len += 1;
        Ok(id)
    }

    /// The node of a load, CSE'd by what it loads; `comps` grows to the
    /// widest load of the same thing.
    pub(super) fn load(&mut self, kind: Kind) -> Result<u16, MaliError> {
        for i in 0..self.n {
            let k = self.nodes[i].kind;
            let hit = match (k, kind) {
                (Kind::Input { loc: a, .. }, Kind::Input { loc: b, .. }) => a == b,
                (Kind::Uniform { dword: a, .. }, Kind::Uniform { dword: b, .. }) => a == b,
                (Kind::Sysval(a), Kind::Sysval(b)) => a == b,
                (Kind::Preload { reg: a }, Kind::Preload { reg: b }) => a == b,
                _ => false,
            };
            if hit {
                self.nodes[i].kind = match (k, kind) {
                    (Kind::Input { loc, comps: a }, Kind::Input { comps: b, .. }) => {
                        Kind::Input { loc, comps: a.max(b) }
                    }
                    (Kind::Uniform { dword, comps: a }, Kind::Uniform { comps: b, .. }) => {
                        Kind::Uniform { dword, comps: a.max(b) }
                    }
                    (k, _) => k,
                };
                return Ok(i as u16);
            }
        }
        self.push(kind, [Val::Undef; 3])
    }

    /// [`Nir::load`] of 16-bit lanes (a vertex shader's fp16 uniform,
    /// [`fp16_uniform`]).
    pub(super) fn load16(&mut self, kind: Kind) -> Result<u16, MaliError> {
        let n = self.load(kind)?;
        self.nodes[n as usize].bits = 16;
        Ok(n)
    }

    /// One 32-bit scalar operation, folded, simplified and CSE'd as NIR
    /// would (a highp fragment shader's too, nir_fs.rs).
    pub(super) fn alu(&mut self, op: Alu, a: Val, b: Val, c: Val) -> Result<Val, MaliError> {
        let bits = if op == Alu::F2f16 { 16 } else { 32 };
        self.alu_sized(op, bits, a, b, c)
    }

    /// `build_cube_desc` (pan_nir_lower_tex.c:103-128) over
    /// `build_cube_coord2_face` (:68-100) of the direction `(x, y, z)`, in
    /// the builder's order: the face transform's two lanes, the face's S and
    /// T, `0.5 / max{x, y, z}` as `lower_fdiv` leaves it (`fmul(0.5,
    /// frcp(max))`), `fsat(ffma(s, k, 0.5))` for each, the face packed above
    /// S's bit 29. `va_lower_tex` makes it in either stage (it does not look
    /// at the stage): the two staging words S and T.
    pub(super) fn cube_desc(&mut self, x: Val, y: Val, z: Val) -> Result<(Val, Val), MaliError> {
        let (s, t, face) = self.cube_coord2_face(x, y, z)?;
        Ok((self.alu(Alu::BitfieldSelect, Val::Const(CUBE_S_MASK), s, face)?, t))
    }

    /// The `cube_noseam` form of [`Nir::cube_desc`]
    /// (docs/notes/mali-cube-noseam.md): the same face, S and T, and in
    /// place of the face bits above S the layer of the face in the cube's
    /// six-layer 2D array view, `u2f32(face >> 29)` (`CUBEFACE2_V9`'s face
    /// in bits 29-31; the layer of an array `TEX_SINGLE` is fp32, as
    /// `va_lower_tex` stages a `sampler2DArray` coordinate's third lane,
    /// pan_nir_lower_tex.c:835-849). The three words S, T and the layer.
    pub(super) fn cube_layer(&mut self, x: Val, y: Val, z: Val) -> Result<(Val, Val, Val), MaliError> {
        let (s, t, face) = self.cube_coord2_face(x, y, z)?;
        let index = self.alu(Alu::Ushr, face, Val::Const(CUBE_FACE_SHIFT), Val::Undef)?;
        Ok((s, t, self.alu(Alu::U2f, index, Val::Undef, Val::Undef)?))
    }

    /// `build_cube_coord2_face` (pan_nir_lower_tex.c:68-100): the face's S
    /// and T in [0, 1] and the face word (the index in bits 29-31).
    fn cube_coord2_face(&mut self, x: Val, y: Val, z: Val) -> Result<(Val, Val, Val), MaliError> {
        let max = self.alu(Alu::Cubeface1, x, y, z)?;
        let face = self.alu(Alu::Cubeface2, x, y, z)?;
        let s = self.alu(Alu::CubeSsel, z, x, face)?;
        let t = self.alu(Alu::CubeTsel, y, z, face)?;
        let r = self.alu(Alu::Frcp, max, Val::Undef, Val::Undef)?;
        let k = self.alu(Alu::Fmul, Val::Const(F32_HALF), r, Val::Undef)?;
        let s = self.alu(Alu::Ffma, s, k, Val::Const(F32_HALF))?;
        let s = self.alu(Alu::Fclamp(clamp::ZERO_ONE), s, Val::Undef, Val::Undef)?;
        let t = self.alu(Alu::Ffma, t, k, Val::Const(F32_HALF))?;
        let t = self.alu(Alu::Fclamp(clamp::ZERO_ONE), t, Val::Undef, Val::Undef)?;
        Ok((s, t, face))
    }

    /// An explicit level's staging word, `u2u32(build_sfixed_8_8(lod))`:
    /// f2i16(fsat_signed(lod * 1/16) * 4096) (pan_nir_lower_tex.c:136-141,
    /// :934-937).
    pub(super) fn sfixed_8_8(&mut self, level: Val) -> Result<Val, MaliError> {
        let x = self.alu(Alu::Fmul, level, Val::Const(LOD_DIV16), Val::Undef)?;
        let x = self.alu(Alu::Fclamp(clamp::M1_1), x, Val::Undef, Val::Undef)?;
        let x = self.alu(Alu::Fmul, x, Val::Const(LOD_8_8), Val::Undef)?;
        let x = self.alu_sized(Alu::F2i, 16, x, Val::Undef, Val::Undef)?;
        self.alu(Alu::U2u32, x, Val::Undef, Val::Undef)
    }

    /// The same at the value's bit size `bits`.
    fn alu_sized(&mut self, op: Alu, bits: u8, a: Val, b: Val, c: Val) -> Result<Val, MaliError> {
        /* a compare reads a -0.0 operand as +0.0: the rules of
         * nir_opt_algebraic.py:771-776 make a new 0.0 for the compare, and
         * the IR's sides are already where those rules put them
         * (glsl.rs `neg_zero_compares`) */
        let pz = |v: Val| if v == Val::Const(F32_NEG_ZERO) { Val::Const(F32_ZERO) } else { v };
        let (a, b) = if matches!(op, Alu::Fcmp(_)) && bits == 32 { (pz(a), pz(b)) } else { (a, b) };
        let srcs = [a, b, c];
        if srcs[..op.arity()].contains(&Val::Undef) {
            return Err(MaliError::PositionLane);
        }
        let consts: [Option<u32>; 3] = srcs.map(|v| match v {
            Val::Const(x) => Some(x),
            _ => None,
        });
        if consts[..op.arity()].iter().all(|c| c.is_some()) && !op.is_intrinsic() {
            /* the fp16 operations: `f2f16` of a value fp16 holds exactly
             * (then the rounding cannot matter), `fmax` of two fp16 */
            match (op, bits) {
                (Alu::F2f16, _) => {
                    let h = select::f16_exact(consts[0].unwrap_or(0)).ok_or(MaliError::Fp16Inexact)?;
                    return Ok(Val::Const(h as u32));
                }
                (Alu::Fmax, 16) => {
                    let f = |k: usize| f32::from_bits(fau::half_to_float(consts[k].unwrap_or(0) as u16));
                    return Ok(Val::Const(if f(0) >= f(1) { consts[0] } else { consts[1] }.unwrap_or(0)));
                }
                _ => {}
            }
            if op == Alu::Fneg {
                /* the sign bit, as NIR's constant folding flips it */
                return Ok(Val::Const(consts[0].unwrap_or(0) ^ F32_NEG_ZERO));
            }
            if op == Alu::Fabs {
                return Ok(Val::Const(consts[0].unwrap_or(0) & !F32_NEG_ZERO));
            }
            let k = |i: usize| consts[i].unwrap_or(0);
            /* the boolean operands (0 / ~0, a NaN pattern as a float):
             * `bcsel` of a constant condition is the arm it takes, `b2f`
             * is 1.0 or 0.0 (nir_opt_constant_folding; the GLSL front end
             * folds `c ? a : b` of constants the same) */
            match op {
                Alu::Bcsel => {
                    let r = if k(0) != 0 { k(1) } else { k(2) };
                    self.note_user(Prod::Folded);
                    return Ok(Val::Const(r));
                }
                Alu::B2f => {
                    self.note_user(Prod::Folded);
                    return Ok(Val::Const(if k(0) != 0 { F32_ONE } else { F32_ZERO }));
                }
                _ => {}
            }
            /* an integer operation of constants reads its operands as
             * ints, not float bits ([`fold_int_const`]: an explicit
             * level of a constant, an `ior` of bools) */
            if let Some(r) = fold_int_const(op, bits, [k(0), k(1), k(2)]) {
                self.note_user(Prod::Folded);
                return Ok(Val::Const(r));
            }
            /* the other integer and boolean operations of constants, which
             * `nir_opt_constant_folding` folds once a loop is unrolled or
             * a constant lane meets a compare (deqp_cfold2_zero_operand_icmp's
             * counter, deqp_cfold2_random_mixed_inot's `inot` of false): the
             * operands are ints (an int below 2^23 is a denormal as a
             * float, `~0` a NaN), so this stands before the float test */
            if bits == 32 {
                if let Some(r) = fold_int_alu(op, k(0), k(1)) {
                    self.note_user(Prod::Folded);
                    return Ok(Val::Const(r));
                }
            }
            let f = |k: usize| f32::from_bits(consts[k].unwrap_or(0));
            /* the viewport transform's clamp of `1/w`: `frcp` of a zero w
             * is the IEEE infinity of its sign, which `fmax` and `fmin`
             * with ±2^15 take to a bound (nir_lower_viewport_transform.c:
             * 83-88; deqp_cfold2_zero_operand_rcp_inf, `gl_Position =
             * vec4(0.0)`: w is 32768.0). The shader's own code still
             * refuses an infinity in or out */
            let clamp_inf = !self.user && bits == 32 && matches!(op, Alu::Fmax | Alu::Fmin);
            let ok = |c: u32| plain(c) || (clamp_inf && f32::from_bits(c).is_infinite());
            if consts[..op.arity()].iter().any(|c| !ok(c.unwrap_or(0))) {
                return Err(MaliError::ConstantFold);
            }
            /* exact, from the shared fold (no libm): what the GLSL front
             * end's `floorf`, `ceilf`, `truncf` and compares give
             * (ir_expression_operation.py:561-563, :642-645) */
            let exact = |a: AluOp| fold::fold_float(a, k(0), k(1), 0).ok_or(MaliError::ConstantFold);
            let r = match op {
                Alu::Fadd => f(0) + f(1),
                Alu::Fmul => f(0) * f(1),
                /* unfused, `a * b` then `+ c`: a constant `ffma` is the
                 * front end's expansion of a built-in on constants
                 * (`smoothstep`, `mod`, `dot`), which Mesa's GLSL front end
                 * folds as `a * b + c` with two roundings
                 * (ir_expression_operation.py:755; deqp_constop_ce_mod's
                 * 0x40233340 against the fused 0x40233335) */
                Alu::Ffma => f(0) * f(1) + f(2),
                Alu::Ffloor => f32::from_bits(exact(AluOp::Ffloor)?),
                Alu::Fceil => f32::from_bits(exact(AluOp::Fceil)?),
                Alu::Ftrunc => f32::from_bits(exact(AluOp::Ftrunc)?),
                /* `fmin(fmax(a, lo), hi)` of the clamp's bounds */
                Alu::Fclamp(m) => match m {
                    clamp::ZERO_INF => f(0).max(0.0),
                    clamp::M1_1 => f(0).clamp(-1.0, 1.0),
                    clamp::ZERO_ONE => f(0).clamp(0.0, 1.0),
                    _ => f(0),
                },
                Alu::Fcmp(c) => {
                    let (x, y) = (f(0), f(1));
                    let t = match c {
                        Cmpf::Eq => x == y,
                        Cmpf::Gt => x > y,
                        Cmpf::Ge => x >= y,
                        Cmpf::Ne => x != y,
                        Cmpf::Lt => x < y,
                        Cmpf::Le => x <= y,
                    };
                    self.note_user(Prod::Folded);
                    return Ok(Val::Const(if t { u32::MAX } else { 0 }));
                }
                Alu::Frcp => 1.0 / f(0),
                Alu::Fmax => f(0).max(f(1)),
                Alu::Fmin => f(0).min(f(1)),
                /* `1.0F / sqrtf(x)`, the GLSL front end's `rsq`
                 * (ir_expression_operation.py:453) and NIR's (:267), with
                 * the correctly rounded root: `normalize` of a constant
                 * (gm2_arithconst_3/4, [`const_dot`]) */
                Alu::Frsq => match fold::fold_float(AluOp::Frsq, consts[0].unwrap_or(0), 0, 0) {
                    Some(r) => f32::from_bits(r),
                    None => return Err(MaliError::ConstantFold),
                },
                /* the front end folds a constant expression: a constant
                 * operand here comes from a shape no reference draws */
                Alu::Icmp(_)
                | Alu::F2i
                | Alu::I2f
                | Alu::U2f32
                | Alu::U2u32
                | Alu::F2f32
                | Alu::Iadd
                | Alu::Ishl
                | Alu::BitfieldSelect
                | Alu::Iand
                | Alu::Ior
                | Alu::Imax
                | Alu::Imin
                | Alu::Umax
                | Alu::Umin
                | Alu::UaddSat
                | Alu::Iabs
                | Alu::Ushr
                | Alu::Imul
                | Alu::I2i32
                | Alu::F2i32
                | Alu::Inot
                | Alu::Ishr
                | Alu::U8f32(_)
                | Alu::Ixor
                | Alu::Isub
                | Alu::Ineg
                | Alu::U2f
                | Alu::F2u
                | Alu::Extract8(_)
                | Alu::Extract16(_)
                | Alu::Insert16(_)
                | Alu::B2i
                | Alu::Ucmp(_)
                | Alu::Fsin
                | Alu::Fcos
                | Alu::Flog2
                | Alu::Fexp2
                | Alu::Fpow
                | Alu::Ldexp
                | Alu::Fddx
                | Alu::Fddy => return Err(MaliError::ConstantFold),
                Alu::F2f16
                | Alu::Bcsel
                | Alu::B2f
                | Alu::Fneg
                | Alu::Fabs
                | Alu::Vec2
                | Alu::Mov
                | Alu::Cubeface1
                | Alu::Cubeface2
                | Alu::CubeSsel
                | Alu::CubeTsel => return Err(MaliError::Defect(Defect::IrIndex)),
            };
            /* an overflow to infinity or a denormal of `+`, `*`, `min`, `max`
             * stays as IEEE gives it: the GL path sets no float controls, so
             * `nir_eval_const_opcode` neither flushes nor rounds toward zero
             * (nir_constant_expressions.py:97-98; deqp_constop_cf_inf_fs's
             * 0x7f800000, cf_denorm_fs's 0x00000001). A NaN and the
             * reciprocals' (`rcp(0.0)`) have no reference */
            /* `frcp(±0.0)` is IEEE's `±inf` the same way: the arm of
             * the front end's `atan` a constant select drops (`u =
             * bcsel(|x| <= 1.0, x, rcp(x))`, deqp_constrnd_atan_zero_lanes_vs's
             * 0 lanes). An infinity that another fold reads is not
             * `plain` and stays refused there, but in the viewport
             * transform's clamp of `1/w` (`clamp_inf` above) */
            let ieee = (matches!(op, Alu::Fadd | Alu::Fmul | Alu::Fmin | Alu::Fmax) && !r.is_nan())
                || (op == Alu::Frcp && r.is_infinite());
            if !plain(r.to_bits()) && !ieee {
                return Err(MaliError::ConstantFold);
            }
            self.note_user(Prod::Folded);
            return Ok(Val::Const(r.to_bits()));
        }
        /* the rules on one constant value match the IR's vector constant
         * whole ([`Nir::nonuniform_const`]) */
        let uniform = !self.nonuniform_const;
        match op {
            /* `bcsel(true, b, c)` is `b`, `bcsel(false, b, c)` `c`
             * (nir_opt_algebraic.py): the select of an unrolled loop's
             * `arr[i]` once the counter's compare has folded
             * (deqp_cfold2_zero_operand_icmp: no `CSEL` is left) */
            Alu::Bcsel if bits == 32 && matches!(a, Val::Const(_)) => {
                self.note_user(Prod::Folded);
                return Ok(if a == Val::Const(0) { c } else { b });
            }
            /* `iadd(bcsel(c, #x, #y), #d)` is `bcsel(c, x + d, y + d)` in
             * Mesa (nir_opt_algebraic.py:3430-3433, `imul` too), and the
             * `i2f` of that select then reads two float constants
             * (deqp_constrnd_int_bits_vs: `CSEL.u32.eq` of two FAU floats, no
             * `IADD_IMM`, no `S32_TO_F32`). Not lowered: refused by name */
            Alu::Iadd | Alu::Imul
                if bits == 32
                    && [(a, b), (b, a)].iter().any(|&(k, s)| {
                        matches!(k, Val::Const(_))
                            && matches!(vs_alu_of(self, s), Some((Alu::Bcsel, [_, Val::Const(_), Val::Const(_)])))
                    }) =>
            {
                return Err(MaliError::AlgebraicForm);
            }
            Alu::Fadd if uniform && (is_zero(a) || is_zero(b)) => {
                self.note_user(Prod::Identity);
                return Ok(if is_zero(a) { b } else { a });
            }
            /* `fadd(fneg(a), fadd(a, b))` and `fadd(a, fadd(fneg(a), b))`
             * are `fcanonicalize(b)`, which is `b` (nir_opt_algebraic.py:271-272,
             * inexact `~fadd`: GLSL ES 1.00 has no `precise`; a commutative
             * match on both sums): the terrain noise's `abs(x2 - x1)` of
             * `x2 = x1 + x0` is `abs(x0)` (gm2_locals_noise,
             * docs/notes/mali-local-arrays.md section 7) */
            Alu::Fadd if bits == 32 => {
                /* `fadd(a, fneg(a))` is 0.0 (nir_opt_algebraic.py's inexact
                 * `~fadd(a, fneg(a))`; the eager CSE here made the two
                 * products of `a * b - a * b` one node,
                 * deqp_misc2_invariant_cse's `v_unrelated`) */
                let neg_of = |s: &Self, n: Val, x: Val| matches!(n, Val::Lane(id, 0) if s.is_alu(n, Alu::Fneg) && s.nodes[id as usize].src[0] == x);
                if !self.exact_build && (neg_of(self, a, b) || neg_of(self, b, a)) {
                    self.note_user(Prod::Identity);
                    return Ok(Val::Const(F32_ZERO));
                }
                /* `~fadd`: not in an invariant output's exact arithmetic
                 * (deqp_foldvs_exact_cancel) */
                if !self.exact_build {
                    if let Some(r) = self.cancelled_sum(a, b).or_else(|| self.cancelled_sum(b, a)) {
                        self.note_user(Prod::Identity);
                        return Ok(r);
                    }
                }
            }
            _ => {}
        }
        match op {
            /* `fmul(nsz,nnan)`: an invariant output's product keeps NaN and
             * is kept (deqp_foldvs_exact_mulzero) */
            Alu::Fmul if uniform && !self.exact_build && (is_zero(a) || is_zero(b)) => {
                self.note_user(Prod::Identity);
                /* the zero's own sign: GLSL's `-0.0` is `neg(0.0)`, and
                 * `fmul(a, fneg(b))` is `fneg(fmul(a, b))` before
                 * `fmul(a, 0.0)` is 0.0 (nir_opt_algebraic.py:277), so
                 * `a * -0.0` is -0.0 (deqp_constop_nz_shared_vs: Mesa's
                 * `bcsel(c, -0.0, ..)` of `a_position * z`) */
                return Ok(if is_zero(a) { a } else { b });
            }
            /* `ffma(0.0, a, b)` is `b` (nir_opt_algebraic.py:305-306). With
             * no `exact_build` guard: the walk's `ffma` of a zero is a
             * matrix product's term, which Mesa builds inexact
             * ([`is_mat_product_term`]; deqp_foldvs_exact_fmazero) */
            Alu::Ffma if uniform && (is_zero(a) || is_zero(b)) => {
                self.note_user(Prod::Identity);
                return Ok(c);
            }
            Alu::Fmul if uniform && (a == Val::Const(F32_ONE) || b == Val::Const(F32_ONE)) => {
                self.note_user(Prod::Identity);
                return Ok(if a == Val::Const(F32_ONE) { b } else { a });
            }
            /* `fadd(#a, fadd(b, #c))` is `fadd(fadd(a, c), b)`
             * (nir_opt_algebraic.py:2410, inexact, no use count), the two
             * constants folded: deqp_ctrlflow_vs_statement_side's `-11.5 +
             * g - 6.75 * -1.25` is `FADD_IMM.f32 r0, r0^, #0xC0440000`
             * (`g - 3.0625`, in a shader with a mediump varying:
             * the sum's nodes are 32-bit ones). As the product's rule
             * below, a sum that is not a plain float and exact arithmetic
             * stay refused */
            Alu::Fadd
                if self.user
                    && bits == 32
                    && consts[..2].iter().any(|c| c.is_some())
                    && (self.is_const_sum(a) || self.is_const_sum(b)) =>
            {
                if self.exact_build {
                    return Err(MaliError::ArithConstant);
                }
                let (Some(k), p) = (if consts[0].is_some() { (consts[0], b) } else { (consts[1], a) }) else {
                    return Err(MaliError::ArithConstant);
                };
                let Val::Lane(n, _) = p else { return Err(MaliError::ArithConstant) };
                let nd = self.nodes[n as usize];
                let (c, x) = match (nd.src[0], nd.src[1]) {
                    (Val::Const(c), x) | (x, Val::Const(c)) if !matches!(x, Val::Const(_)) => (c, x),
                    _ => return Err(MaliError::ArithConstant),
                };
                let r = f32::from_bits(k) + f32::from_bits(c);
                if !plain(r.to_bits()) {
                    return Err(MaliError::ArithConstant);
                }
                self.note_user(Prod::Folded);
                return self.alu(Alu::Fadd, Val::Const(r.to_bits()), x, Val::Undef);
            }
            /* `fadd(fmul(a, b), fmul(a, c))` is `fmul(a, fadd(b, c))`
             * (nir_opt_algebraic.py:246, the distributive law, a commutative
             * match on both products, no use count): the shared factor
             * first, then the sum, which folds when both are constants. An
             * unrolled loop's `acc += v * float(i + 1)` collapses into one
             * product by this (tools/mali/testdata/s6_discloop: Mesa's
             * `fmul %2.y, 10.0`); NIR saw the two products as distinct
             * instructions where this graph may hold one node (the CSE here
             * is eager), so `fadd(x, x)` of a product is the same rule, not
             * nir_opt_algebraic.py:274's `fmul(a, 2.0)`. The rule is
             * inexact (`~fadd`): not in an invariant output's exact
             * arithmetic (deqp_res_const_other_cse3_highp's `x * (a + b +
             * c)` of `a_input.xxyx * 0.7` and `a_input.yxyz * 0.7`: Mesa's
             * two products, then their sum) */
            Alu::Fadd if bits == 32 && self.user && !self.exact_build => {
                let product = |v: Val| match v {
                    Val::Lane(n, 0) => match self.nodes[n as usize] {
                        NirNode { kind: Kind::Alu(Alu::Fmul), src, bits: 32, width: 1 } => Some((n, [src[0], src[1]])),
                        _ => None,
                    },
                    _ => None,
                };
                /* an exact product is not matched through (nir_search: an
                 * inexact rule matches no exact instruction of its tree) */
                let product = |v: Val| product(v).filter(|&(n, _)| !self.exact[n as usize]);
                if let (Some((na, pa)), Some((nb, pb))) = (product(a), product(b)) {
                    /* the matcher binds `a` to the first product's first
                     * source, then the swapped order: a value before a
                     * constant here, since the product a distributive step
                     * made has the value first and the eager CSE may have
                     * folded it into an earlier constant-first node (lane 0
                     * of s6_discloop's third pass: `fadd(x, x)` of `fmul(3.0,
                     * u)`, which NIR held as `fmul(u, 3)` and `fmul(3, u)`) */
                    let shared = pa
                        .iter()
                        .copied()
                        .find(|x| pb.contains(x) && !matches!(x, Val::Const(_)))
                        .or_else(|| pa.iter().copied().find(|x| pb.contains(x)));
                    if let Some(x) = shared {
                        let other = |p: [Val; 2]| if p[0] == x { p[1] } else { p[0] };
                        let (y, z) = (other(pa), other(pb));
                        let nonuni = self.nonuniform[na as usize] || self.nonuniform[nb as usize];
                        let saved = self.nonuniform_const;
                        self.nonuniform_const |= nonuni;
                        let sum = self.alu(Alu::Fadd, y, z, Val::Undef);
                        let r = sum.and_then(|s| self.alu(Alu::Fmul, x, s, Val::Undef));
                        self.nonuniform_const = saved;
                        return r;
                    }
                }
            }
            /* a multiply by a constant keeps the source's order (Mesa's GLSL
             * path, measured on the board: `0.75 * x` is `FMA 0.75, x`, `x *
             * 0.75` is `FMA x, 0.75`; pan_shc's SPIR-V path puts a scalar
             * after a vector, 0dce654a8:tools/mali/board-ref/2026-10-19-const-order),
             * `-1.0` an fneg (nir_opt_algebraic.py:296), `2.0` turned into
             * `fadd(a, a)` after the fusion ([`late_rules`]) */
            Alu::Fmul if uniform && (a == Val::Const(F32_MINUS_ONE) || b == Val::Const(F32_MINUS_ONE)) => {
                let x = if a == Val::Const(F32_MINUS_ONE) { b } else { a };
                self.note_user(Prod::FmulMinusOne);
                return self.alu(Alu::Fneg, x, Val::Undef, Val::Undef);
            }
            /* `fmul(fneg(a), b)` is `fneg(fmul(a, b))`, `a` the fneg's source
             * on whichever side it stood (nir_opt_algebraic.py:2387, a
             * commutative match); the viewport transform's products too,
             * which bifrost's optimisation loop runs the rules on after
             * `nir_lower_viewport_transform` (a negated position lane,
             * `gl_Position = -a_position`, negmul_vs_neg: the fneg moves to
             * the transform's `ffma`, `FMA.f32 r0, r0^.neg, u0.w0, u0.w1`) */
            Alu::Fmul if self.is_alu(a, Alu::Fneg) && self.is_alu(b, Alu::Fneg) => {
                return Err(MaliError::ArithConstant);
            }
            Alu::Fmul if self.is_alu(a, Alu::Fneg) || self.is_alu(b, Alu::Fneg) => {
                let (n, other) = if self.is_alu(a, Alu::Fneg) { (a, b) } else { (b, a) };
                let Val::Lane(id, _) = n else { return Err(MaliError::Defect(Defect::IrIndex)) };
                let inner = self.nodes[id as usize].src[0];
                self.note_user(Prod::FnegProduct);
                let m = self.alu(Alu::Fmul, inner, other, Val::Undef)?;
                return self.alu(Alu::Fneg, m, Val::Undef, Val::Undef);
            }
            /* `fneg(fneg(a))` is `fcanonicalize(a)` (nir_opt_algebraic.py:230),
             * which is `a` when fp32 denormals are not flushed (:161-167):
             * no instruction (algfold_negneg.expect.json) */
            Alu::Fneg if self.is_alu(a, Alu::Fneg) => {
                let Val::Lane(id, _) = a else { return Err(MaliError::Defect(Defect::IrIndex)) };
                self.note_user(Prod::Identity);
                return Ok(self.nodes[id as usize].src[0]);
            }
            /* `fabs(fneg(a))` and `fabs(fabs(a))` are `fabs(a)` (nir_opt_algebraic.py) */
            Alu::Fabs if self.is_alu(a, Alu::Fneg) => {
                let Val::Lane(id, _) = a else { return Err(MaliError::Defect(Defect::IrIndex)) };
                let inner = self.nodes[id as usize].src[0];
                return self.alu(Alu::Fabs, inner, Val::Undef, Val::Undef);
            }
            Alu::Fabs if self.is_alu(a, Alu::Fabs) => return Ok(a),
            /* `fmul(#a, fmul(b, #c))` is `fmul(fmul(a, c), b)`
             * (nir_opt_algebraic.py:2406, inexact, no use count): the
             * constants folded at fp32 and the product with the value run
             * through the rules of a constant again, `* 1.0` the value
             * itself, `* -1.0` an fneg, `* 2.0` the late `fadd(b, b)`.
             * gm2_cprod_4 (jellyfish 08a2's `t / 15.0 * 15.0`: 1/15 at fp32
             * times 15.0 is 1.0, the sine's argument `FMA.f32 r3, r1,
             * 0x38000000.h1, u11.w0`, `t` itself) and gm2_cprod_5
             * (`t / 15.0 * 30.0` is `t * 2.0`, which the distributive rule
             * takes with `pos.y / 0.5`: `FADD.f32 r3, r1, u11.w0`, then
             * `FADD.f32 r3, r3^, r3^`). GLSL IR's `reassociate_constant`
             * (opt_algebraic.cpp:175-215) folds the same pair where the
             * tree is grafted, to the same constant. A product with a
             * value is left as written (panfrost runs no
             * nir_opt_algebraic_before_ffma; measured: `2.0 * x / u` is
             * `ffma(fadd(x, x), frcp(u), ...)`). A folded constant that is
             * not a plain normal float stays refused, and so does the fold
             * in an invariant output's exact arithmetic (the rule is
             * inexact) and in a shader with a tree Mesa computes at 16
             * bits ([`Nir::medium_build`]). An exact product that is not
             * mediump is built as written: `propagate_invariance` makes an
             * invariant output's variable precise, every store of it, so no
             * inexact rule matches (deqp_cfold3_inv_highp_loop2,
             * invariance.highp.loop_0: each `value *= 1.9` its own `FMA.f32
             * r, r, u3.w0, 0x0.neg`, `/ 1e2` a product by 0.01). An exact
             * mediump one stays refused: Mesa narrows it, the fp32 walk does
             * not ([`Nir::exact_medium`], deqp_vscprod_inv_cse2_mediump) */
            Alu::Fmul
                if self.user
                    && !(self.exact_build && !self.exact_medium)
                    && consts[..2].iter().any(|c| c.is_some())
                    && (self.is_const_product(a) || self.is_const_product(b)) =>
            {
                if self.exact_build || self.medium_build {
                    return Err(MaliError::ArithConstant);
                }
                let (k, p) = if consts[0].is_some() { (consts[0], b) } else { (consts[1], a) };
                let Val::Lane(n, _) = p else { return Err(MaliError::ArithConstant) };
                let nd = self.nodes[n as usize];
                let inner = |v: Val| match v {
                    Val::Const(c) => Some(c),
                    _ => None,
                };
                let (c, x) = match (inner(nd.src[0]), inner(nd.src[1])) {
                    (Some(c), None) => (c, nd.src[1]),
                    (None, Some(c)) => (c, nd.src[0]),
                    _ => return Err(MaliError::ArithConstant),
                };
                let (Some(k), true) = (k, bits == 32 && nd.bits == 32 && nd.width == 1) else {
                    return Err(MaliError::ArithConstant);
                };
                let r = f32::from_bits(k) * f32::from_bits(c);
                if !plain(r.to_bits()) {
                    return Err(MaliError::ArithConstant);
                }
                self.note_user(Prod::Folded);
                return self.alu(Alu::Fmul, Val::Const(r.to_bits()), x, Val::Undef);
            }
            /* `ffma(1.0, a, b)` is `fadd(a, b)` and `ffma(-1.0, a, b)` is
             * `fadd(fneg(a), b)` (nir_opt_algebraic.py:311-314, a
             * commutative match on the factors), which the late fusion may
             * fuse again: `dot(v, vec2(1.0, 2.0))` is `ffma(v.y, 2.0, v.x)`
             * and `dot(v, vec2(-1.0, 3.0))` `ffma(v.y, 3.0, fneg(v.x))`
             * (algfold_constfma.expect.json). Any other constant factor
             * keeps its FMA: a dot product by a constant vector,
             * `dot(v.xy, vec2(2.0, 3.0))`, is `FMA v.x, 2.0, t` after `FMA
             * t, v.y, 3.0, -0.0` (tools/mali/testdata/pan_shc-out/
             * s4_motion_dot.json, both stages) */
            Alu::Ffma if consts[..2].iter().any(|c| matches!(c, Some(F32_ONE | F32_MINUS_ONE))) => {
                let k = if matches!(consts[0], Some(F32_ONE | F32_MINUS_ONE)) { 0 } else { 1 };
                let x = if k == 0 { b } else { a };
                let x =
                    if consts[k] == Some(F32_MINUS_ONE) { self.alu(Alu::Fneg, x, Val::Undef, Val::Undef)? } else { x };
                self.note_user(Prod::Identity);
                return self.alu(Alu::Fadd, x, c, Val::Undef);
            }
            _ => {}
        }
        let kind = Kind::Alu(op);
        /* `nir_opt_cse`: an equal instruction in this block or a block that
         * dominates it */
        for k in 0..self.len {
            let i = self.order[k] as usize;
            let nd = self.nodes[i];
            if nd.kind != kind || nd.bits != bits || !self.dominates(self.block[i], self.cur) {
                continue;
            }
            let same = nd.src == srcs
                || (op.commutes() && nd.src[0] == srcs[1] && nd.src[1] == srcs[0] && nd.src[2] == srcs[2]);
            if same {
                self.note_user(Prod::Cse);
                return Ok(Val::Lane(i as u16, 0));
            }
        }
        self.note_user(match op {
            Alu::Fadd if consts[..2].iter().any(|c| c.is_some()) => Prod::FaddConst,
            Alu::Fadd => Prod::Fadd,
            Alu::Fmul if consts[..2].iter().any(|c| c.is_some()) => Prod::FmulConst,
            Alu::Fmul => Prod::Fmul,
            _ => {
                let id = self.push_sized(kind, srcs, bits)?;
                self.nonuniform[id as usize] = self.nonuniform_const;
                return Ok(Val::Lane(id, 0));
            }
        });
        let id = self.push_sized(kind, srcs, bits)?;
        self.nonuniform[id as usize] = self.nonuniform_const;
        Ok(Val::Lane(id, 0))
    }

    /// The `b` of `x + s` when `s` is the fp32 sum `fneg(x) + b` or `b +
    /// fneg(x)`, or when `x` is `fneg(a)` and `s` is `a + b` or `b + a`
    /// (nir_opt_algebraic.py:271-272).
    fn cancelled_sum(&self, x: Val, s: Val) -> Option<Val> {
        let Val::Lane(n, 0) = s else { return None };
        let NirNode { kind: Kind::Alu(Alu::Fadd), src, bits: 32, width: 1 } = self.nodes[n as usize] else {
            return None;
        };
        let neg_of = |v: Val| match v {
            Val::Lane(id, 0) if self.is_alu(v, Alu::Fneg) && self.nodes[id as usize].bits == 32 => {
                Some(self.nodes[id as usize].src[0])
            }
            _ => None,
        };
        for (p, q) in [(src[0], src[1]), (src[1], src[0])] {
            if neg_of(x) == Some(p) || neg_of(p) == Some(x) {
                return Some(q);
            }
        }
        None
    }

    /// `v` is a lane of an ALU operation `op`.
    fn is_alu(&self, v: Val, op: Alu) -> bool {
        matches!(v, Val::Lane(n, _) if self.nodes[n as usize].kind == Kind::Alu(op))
    }

    /// `v` is a product with a constant.
    fn is_const_product(&self, v: Val) -> bool {
        match v {
            Val::Lane(n, _) => {
                let nd = self.nodes[n as usize];
                nd.kind == Kind::Alu(Alu::Fmul) && nd.src[..2].iter().any(|v| matches!(v, Val::Const(_)))
            }
            _ => false,
        }
    }

    /// `v` is a 32-bit scalar sum with a constant.
    fn is_const_sum(&self, v: Val) -> bool {
        match v {
            Val::Lane(n, _) => {
                let nd = self.nodes[n as usize];
                nd.kind == Kind::Alu(Alu::Fadd)
                    && nd.bits == 32
                    && nd.width == 1
                    && nd.src[..2].iter().any(|v| matches!(v, Val::Const(_)))
            }
            _ => false,
        }
    }

    pub(super) fn uses(&self, id: u16) -> impl Iterator<Item = (u16, usize)> + '_ {
        (0..self.len).flat_map(move |k| {
            let u = self.order[k];
            let nd = self.nodes[u as usize];
            let arity = nd.arity();
            (0..arity)
                .filter(move |&s| matches!(nd.src[s], Val::Lane(n, _) | Val::Pair(n, _) if n == id))
                .map(move |s| (u, s))
        })
    }
}

impl NirNode {
    /// The sources the node reads (`nir_foreach_src`): an operation's
    /// arity, a phi's two, a store's or discard's one, a look-up's staging
    /// words. The `f2f16` of two 32-bit lanes (`V2F32_TO_V2F16`,
    /// nir_fs.rs `vectorise_int_sources`) reads both.
    pub fn arity(&self) -> usize {
        match self.kind {
            Kind::Alu(Alu::F2f16) if self.width == 2 => 2,
            Kind::Alu(a) => a.arity(),
            Kind::Store { .. } | Kind::UniformIdx { .. } | Kind::Discard => 1,
            /* a fragment look-up's computed coordinate (nir_fs.rs
             * `TexCoord::Computed`; undefined for the other forms) */
            Kind::Phi | Kind::VsTex { explicit: false, layers: false, .. } => 2,
            /* a cube's third staging source (nir_fs.rs); a layered vertex
             * look-up's layer and level node */
            Kind::Tex | Kind::VsTex { .. } => 3,
            Kind::VsTexLayer { explicit } => 1 + usize::from(explicit),
            _ => 0,
        }
    }
}

/// The front end's lanes of every IR value, as [`Val`]s. The values' table
/// is in the scratch arena: at [`MAX_VALUES`] it is too large for a
/// compiling thread's stack.
struct Walk<'s> {
    vals: &'s mut [[Val; 4]],
    /// Every local's lanes, in the scratch arena too: at [`MAX_LOCALS`]
    /// the table is 16 KiB.
    locals: &'s mut [[Val; 4]; MAX_LOCALS],
}

fn lane(w: &Walk<'_>, s: ir::Src, i: usize) -> Val {
    w.vals.get(s.val.0 as usize).map_or(Val::Undef, |v| v[s.swizzle[i] as usize & 3])
}

/// A front-end `ffma` is GLSL's `mod(x, y)`, of a constant `y` (gl_test
/// case 221) or of a value (gm2_fma_6's `mod(k, t)`): the front end writes
/// it `ffma(y, fneg(ffloor(fmul(x, frcp(y)))), x)`
/// (builtin_call.rs, "mod"), `srcs` `[y, fneg(..), x]`, the same `x` and
/// `y` (value and swizzle) inside as outside.
pub(super) fn is_fmod(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let alu = |src: ir::Src, op: AluOp| match m.def(src.val) {
        Some(IrOp::Alu(o, s)) if *o == op => Some(*s),
        _ => None,
    };
    let Some([q, ..]) = alu(srcs[1], AluOp::Fneg).and_then(|[f, ..]| alu(f, AluOp::Ffloor)) else {
        return false;
    };
    let Some([x, r, _]) = alu(q, AluOp::Fmul) else { return false };
    let Some([y, ..]) = alu(r, AluOp::Frcp) else { return false };
    x == srcs[2] && y == srcs[0]
}

/// A front-end `ffma` is GLSL's `mix(a, b, t)`: the front end writes it
/// `ffma(t, fadd(b, fneg(a)), a)` (builtin_call.rs, "mix"), `srcs` `[t,
/// fadd(..), a]`, the same `a` (value and swizzle) inside as outside.
fn is_mix(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let alu = |src: ir::Src, op: AluOp| match m.def(src.val) {
        Some(IrOp::Alu(o, s)) if *o == op => Some(*s),
        _ => None,
    };
    let Some([_, n, _]) = alu(srcs[1], AluOp::Fadd) else { return false };
    alu(n, AluOp::Fneg).is_some_and(|[a, ..]| a == srcs[2])
}

/// A front-end `ffma` is `smoothstep`'s `3.0 - 2.0 * t`: `ffma(-2.0, t,
/// 3.0)` of two constant splats (builtin_call.rs, "smoothstep").
fn is_smoothstep_inner(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let splat = |s: ir::Src, c: u32| match m.def(s.val) {
        Some(IrOp::ConstF32(v)) => s.swizzle.iter().all(|&k| v[k as usize & 3] == c),
        _ => false,
    };
    splat(srcs[0], F32_MINUS_TWO) && splat(srcs[2], F32_THREE)
}

/// A front-end `ffma` is GLSL's `reflect(I, N)`: the front end writes it
/// `ffma(fmul(dot(N, I), -2.0).xxxx, N, I)` (builtin_call.rs, "reflect"),
/// `srcs` the first three, the dot product's first operand `N`. `N` and `I`
/// are no constants (gm2_fma_8's uniform and attribute; a constant's dot
/// folds, which no reference draws).
fn is_reflect(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let Some(IrOp::Alu(AluOp::Fmul, [d, k, _])) = m.def(srcs[0].val) else { return false };
    if [srcs[1], srcs[2]].iter().any(|s| matches!(m.def(s.val), Some(IrOp::ConstF32(_)))) {
        return false;
    }
    let minus_two = matches!(m.def(k.val), Some(IrOp::ConstF32(v)) if v[k.swizzle[0] as usize & 3] == F32_MINUS_TWO);
    let dot = matches!(m.def(d.val),
        Some(IrOp::Alu(AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, [n, i, _])) if *n == srcs[1] && *i == srcs[2]);
    minus_two && dot && srcs[0].swizzle.iter().all(|&c| c == srcs[0].swizzle[0])
}

/// [`is_reflect`] of floats: the front end's one-lane dot product is the
/// product `fmul(N, I)` (builtin_call.rs `dot_of`), so its `ffma` is
/// `ffma(fmul(fmul(N, I), -2.0), N, I)`, every source one lane splat.
/// Mesa's rules make GLSL's `I - 2.0 * (dot(N, I) * N)` of floats
/// `ffma(-(N + N), I * N, I)` (deqp_fmavs_reflect_highp_float: `FADD.f32
/// r1, r0, r0`, `FMA.f32 r0, r4, r0^, 0x0.neg`, `FMA.f32 r0, r1^.neg, r0^,
/// r4^`).
fn is_reflect1(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let Some(IrOp::Alu(AluOp::Fmul, [d, k, _])) = m.def(srcs[0].val) else { return false };
    if [srcs[1], srcs[2]].iter().any(|s| matches!(m.def(s.val), Some(IrOp::ConstF32(_)))) {
        return false;
    }
    let minus_two = matches!(m.def(k.val), Some(IrOp::ConstF32(v)) if v[k.swizzle[0] as usize & 3] == F32_MINUS_TWO);
    let dot = matches!(m.def(d.val), Some(IrOp::Alu(AluOp::Fmul, [n, i, _])) if *n == srcs[1] && *i == srcs[2]);
    let splat = |s: &ir::Src| s.swizzle.iter().all(|&c| c == s.swizzle[0]);
    minus_two && dot && srcs.iter().all(splat)
}

/// Lane `v` is the vertex walk's [`is_reflect1`] form, `ffma(-(N + N), I *
/// N, I)`.
fn vs_is_reflect1(vs: &Nir<'_>, v: Val) -> bool {
    let Some((Alu::Ffma, [neg, p, i])) = vs_alu_of(vs, v) else { return false };
    let Some((Alu::Fneg, [n2, ..])) = vs_alu_of(vs, neg) else { return false };
    let Some((Alu::Fadd, [n, n_, _])) = vs_alu_of(vs, n2) else { return false };
    n == n_ && matches!(vs_alu_of(vs, p), Some((Alu::Fmul, [a, b, _])) if (a, b) == (i, n) || (a, b) == (n, i))
}

/// `x * y` is `smoothstep`'s last product as the front end writes it
/// (builtin_call.rs): `x` the product `t * t` and `y` `ffma(-2.0, t, 3.0)`
/// of the same `t` ([`is_smoothstep_inner`]). Some(`t`).
fn vs_smoothstep_tail(vs: &Nir<'_>, x: Val, y: Val) -> Option<Val> {
    let (Alu::Fmul, [t, t2, _]) = vs_alu_of(vs, x)? else { return None };
    let (Alu::Ffma, [Val::Const(F32_MINUS_TWO), t3, Val::Const(F32_THREE)]) = vs_alu_of(vs, y)? else { return None };
    (t == t2 && t == t3).then_some(t)
}

/// A front-end `ffma` is a step of `asin`'s or `acos`'s polynomial in
/// `|x|` (builtin_call.rs `asin`, Mesa's `build_asin`): `ffma(|x|, c0,
/// c1)`, `ffma(|x|, p, c2)`, `ffma(|x|, inner, c3)`, the constants Mesa's,
/// or the Taylor term `ffma(x * 1/6, x, 1.0)` of `asin`. Mesa builds them
/// at fp32 at every precision (deqp_fmavs_acos_highp_float: `FMA.f32 r0,
/// r2.abs, u5.w1, r0^`; deqp_fmavs_asin_highp_vec4: `FMA.f32 r6, r6^, r1,
/// 0x3F800000`).
fn is_asin_term(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    const C1: u32 = 0x3d98_1627; /* 0.074261 */
    const C2: u32 = 0xbe59_3484; /* -0.2121144 */
    const C3: u32 = 0x3fc9_0da4; /* 1.5707288 */
    const C0: u32 = 0xbc99_6e30; /* -0.0187293 */
    const SIXTH: u32 = 0x3e2a_aaab; /* 1/6 */
    let splat = |s: ir::Src, c: u32| match m.def(s.val) {
        Some(IrOp::ConstF32(v)) => s.swizzle.iter().all(|&k| v[k as usize & 3] == c),
        _ => false,
    };
    let def = |s: ir::Src| match m.def(s.val) {
        Some(IrOp::Alu(o, x)) => Some((*o, *x)),
        _ => None,
    };
    if let Some((AluOp::Fmul, [x, k, _])) = def(srcs[0]) {
        return x == srcs[1] && splat(k, SIXTH) && splat(srcs[2], F32_ONE);
    }
    let Some((AluOp::Fabs, [x, ..])) = def(srcs[0]) else { return false };
    let inner = |s: ir::Src| matches!(def(s), Some((AluOp::Ffma, [y, ..])) if matches!(def(y), Some((AluOp::Fabs, [z, ..])) if z == x));
    (splat(srcs[1], C0) && splat(srcs[2], C1)) || (inner(srcs[1]) && (splat(srcs[2], C2) || splat(srcs[2], C3)))
}

/// A front-end `ffma` is a step of `atan`'s (builtin_call.rs `atan`, Mesa's
/// `nir_atan`): the polynomial `ffma(res, u * u, c)` of its coefficients,
/// the bias step `ffma(fabs(u), res, bcsel(..))`, or atan2's `ffma(b2f(flip),
/// pi/2, atan)` (builtin_call.rs `atan2`).
fn is_atan_term(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    /* ATAN_COEFFS[1..] of builtin_call.rs */
    const COEFFS: [u32; 5] = [0x3d5b_e101, 0xbdf0_555d, 0x3e46_8bc1, 0xbeaa_5476, 0x3f7f_fea5];
    let splat = |s: ir::Src, c: u32| match m.def(s.val) {
        Some(IrOp::ConstF32(v)) => s.swizzle.iter().all(|&k| v[k as usize & 3] == c),
        _ => false,
    };
    let def = |s: ir::Src| match m.def(s.val) {
        Some(IrOp::Alu(o, x)) => Some((*o, *x)),
        _ => None,
    };
    let square = matches!(def(srcs[1]), Some((AluOp::Fmul, [p, q, _])) if p == q);
    let poly = square && COEFFS.iter().any(|&c| splat(srcs[2], c));
    let bias = matches!(def(srcs[0]), Some((AluOp::Fabs, _)))
        && matches!(def(srcs[1]), Some((AluOp::Ffma, _)))
        && matches!(def(srcs[2]), Some((AluOp::Bcsel, _)));
    let arc = matches!(def(srcs[0]), Some((AluOp::B2f, _))) && splat(srcs[1], core::f32::consts::FRAC_PI_2.to_bits());
    poly || bias || arc
}

/// IR value `v` is one lane wide (the front end's lane table): `refract`
/// of floats, whose steps are no splats of a dot product but the scalars
/// themselves (deqp_fmavs_refract_highp_float_float).
fn one_lane(m: &Module<'_>, v: ir::ValueId) -> bool {
    m.lanes_of(v) == Some(1)
}

/// [`super::nir_fs::refract_ffma`], or its form of floats ([`one_lane`]
/// steps): `ffma(fneg(fadd(fmul(eta, d), fsqrt(k))), N, fmul(eta, I))`.
fn is_refract(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    if super::nir_fs::refract_ffma(m, srcs) {
        return true;
    }
    let def = |s: ir::Src| match m.def(s.val) {
        Some(IrOp::Alu(o, x)) => Some((*o, *x)),
        _ => None,
    };
    let Some((AluOp::Fneg, [sum, ..])) = def(srcs[0]) else { return false };
    let Some((AluOp::Fadd, [ed, sk, _])) = def(sum) else { return false };
    one_lane(m, srcs[0].val)
        && matches!(def(ed), Some((AluOp::Fmul, _)))
        && matches!(def(sk), Some((AluOp::Fsqrt, _)))
        && matches!(def(srcs[2]), Some((AluOp::Fmul, _)))
}

/// The front end's `refract` product `(eta * eta) * b` of a run-time `eta`
/// (builtin_call.rs `refract`): `srcs[0]` the built-in's scalar step
/// `fmul(eta, eta)` of one non-constant source. Some(`eta`).
fn refract_eta_square(m: &Module<'_>, srcs: &[ir::Src; 3]) -> Option<ir::Src> {
    let Some(IrOp::Alu(AluOp::Fmul, [p, q, _])) = m.def(srcs[0].val) else { return None };
    let konst = |v: ir::ValueId| matches!(m.def(v), Some(IrOp::ConstF32(_)));
    let om = matches!(m.def(srcs[1].val), Some(IrOp::Alu(AluOp::Fadd, _)));
    let step = super::nir_fs::scalar_step(m, srcs[0].val, 0) || one_lane(m, srcs[0].val);
    (p == q && !konst(p.val) && om && step).then_some(ir::Src {
        val: p.val,
        swizzle: core::array::from_fn(|k| p.swizzle[srcs[0].swizzle[k] as usize & 3]),
    })
}

/// Lane `v` of the vertex walk is never negative nor -0.0, as the fragment
/// walk's `Fs::not_negative` (nir_range_analysis.c's `fp_class`, for the
/// shapes `atan2` makes): a constant without the sign bit, an `fabs`, a
/// clamp from 0.0, a product or a select of two such values, a reciprocal
/// of one.
fn vs_not_negative(vs: &Nir<'_>, v: Val) -> bool {
    match (v, vs_alu_of(vs, v)) {
        (Val::Const(c), _) => c & 0x8000_0000 == 0 && f32::from_bits(c) >= 0.0,
        (_, Some((Alu::Fabs | Alu::Fclamp(clamp::ZERO_ONE | clamp::ZERO_INF), ..))) => true,
        (_, Some((Alu::Fmul, [p, q, _]))) => vs_not_negative(vs, p) && vs_not_negative(vs, q),
        (_, Some((Alu::Bcsel, [_, p, q]))) => vs_not_negative(vs, p) && vs_not_negative(vs, q),
        (_, Some((Alu::Frcp, [p, ..]))) => vs_not_negative(vs, p),
        _ => false,
    }
}

/// Lane `v` of the vertex walk is the last value of a highp `atan`,
/// `atan(y, x)` or `refract`: `nir_copysign`'s `ior(iand(t, 0x7fffffff),
/// iand(x, 0x80000000))`, atan2's `bcsel(c, fneg(arc), arc)` of an `arc`
/// that is `ffma(b2f(flip), pi/2, atan)`, or refract's `bcsel(k < 0.0, 0.0,
/// eta * I - t * N)`.
fn vs_builtin_tail(vs: &Nir<'_>, v: Val) -> bool {
    match vs_alu_of(vs, v) {
        Some((Alu::Ior, [p, q, _])) => {
            matches!(vs_alu_of(vs, p), Some((Alu::Iand, [_, Val::Const(0x7fff_ffff), _])))
                && matches!(vs_alu_of(vs, q), Some((Alu::Iand, [_, Val::Const(0x8000_0000), _])))
        }
        /* `refract`'s `bcsel(k < 0.0, 0.0, eta * I - t * N)` */
        Some((Alu::Bcsel, [c, Val::Const(F32_ZERO), r])) => {
            matches!(vs_alu_of(vs, c), Some((Alu::Fcmp(Cmpf::Lt), [_, Val::Const(F32_ZERO), _])))
                && matches!(vs_alu_of(vs, r), Some((Alu::Fadd, [_, np, _]))
                    if matches!(vs_alu_of(vs, np), Some((Alu::Fneg, [p, ..])) if vs.is_alu(p, Alu::Fmul)))
        }
        Some((Alu::Bcsel, [_, n, arc])) => {
            matches!(vs_alu_of(vs, n), Some((Alu::Fneg, [a, ..])) if a == arc)
                && matches!(vs_alu_of(vs, arc), Some((Alu::Ffma, [_, Val::Const(k), _]))
                    if k == core::f32::consts::FRAC_PI_2.to_bits())
        }
        _ => false,
    }
}

/// A front-end `ffma` is GLSL's `cross(a, b)`: the front end writes it
/// `ffma(a.yzx, b.zxy, fneg(fmul(a.zxy, b.yzx)))` (builtin_call.rs,
/// "cross"), `srcs` the first three, the same `a` and `b` inside.
fn is_cross(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let alu = |src: ir::Src, op: AluOp| match m.def(src.val) {
        Some(IrOp::Alu(o, s)) if *o == op => Some(*s),
        _ => None,
    };
    let Some([p, q, _]) = alu(srcs[2], AluOp::Fneg).and_then(|[f, ..]| alu(f, AluOp::Fmul)) else {
        return false;
    };
    let sw = |s: ir::Src, k: [u8; 3]| s.swizzle[..3] == k;
    p.val == srcs[0].val
        && q.val == srcs[1].val
        && sw(srcs[0], [1, 2, 0])
        && sw(srcs[1], [2, 0, 1])
        && sw(p, [2, 0, 1])
        && sw(q, [1, 2, 0])
}

/// GLSL's `mod(x, y)` as Mesa lowers `fmod` (`lower_fmod`,
/// nir_opt_algebraic.py:2492): `fsub(x, fmul(y, ffloor(fdiv(x, y))))`, the
/// `fsub` an `fadd` of the `fneg` (`lower_fsub`). `neg_floor` is the walked
/// `fneg(ffloor(..))` of [`is_fmod`]'s shape, its `ffloor` the one
/// kept; the late fusion makes the sum `ffma(-y, floor, x)` ([`fuse`]).
/// Measured: case 221's `mod(id, 2.0) - 0.5` is `FMA.f32 r0,
/// 0x40000000.neg, r1, r0^` over `FADD_IMM.f32 r0, r0^, #0xBF000000`
/// (vsfma_221_instmix.expect.json, with [`vs_fadd`]'s reassociation); a
/// `y` of two uniforms' `mod(k, t)` is `FRCP.f32 r0, u6.w0`, `FMA.f32 r0,
/// u5.w1, r0^, 0x0.neg`, `FROUND.f32.rtn` and `FMA.f32 r0, u6.w0.neg, r0^,
/// r1^` (gm2_fma_6's varying program).
fn vs_fmod(vs: &mut Nir<'_>, x: Val, y: Val, neg_floor: Val) -> Result<Val, MaliError> {
    let floor = match vs_alu_of(vs, neg_floor) {
        Some((Alu::Fneg, [f, ..])) => f,
        /* `mod` of constants (kfold K4a): the GLSL front end folds `x - y *
         * floor(x / y)` unfused at fp32, which is `x + y * -floor` as
         * [`Nir::alu`] folds each step (deqp_kfold_k4_mod_vec4_vs: `mod(87.65,
         * 3.7)` is the mediump varying's `0x411A`) */
        _ if [x, y, neg_floor].iter().all(|v| matches!(v, Val::Const(_))) => {
            let p = vs.alu(Alu::Fmul, y, neg_floor, Val::Undef)?;
            return vs.alu(Alu::Fadd, x, p, Val::Undef);
        }
        _ => return Err(MaliError::FusedMultiplyAdd),
    };
    let p = vs.alu(Alu::Fmul, y, floor, Val::Undef)?;
    let n = vs.alu(Alu::Fneg, p, Val::Undef, Val::Undef)?;
    vs.alu(Alu::Fadd, x, n, Val::Undef)
}

/// A vertex `fadd` of the lanes `x` and `y` of the front end's sources
/// `srcs`: `fadd(fadd(a, b), #c)`, the inner sum used once and of no
/// constant, is `fadd(fadd(a, c), b)`, a product kept for `b`
/// (nir_opt_algebraic.py:2399-2400, "Prefer moving out a multiplication",
/// as nir_fs.rs's `lane32`). Measured: case 221's `mod(id, 2.0) - 0.5`,
/// `FADD_IMM.f32 r0, r0^, #0xBF000000` (`id - 0.5`) before the fused
/// product (vsfma_221_instmix.expect.json).
fn vs_fadd(vs: &mut Nir<'_>, m: &Module<'_>, srcs: &[ir::Src; 3], x: Val, y: Val) -> Result<Val, MaliError> {
    /* both rules are `~fadd`: an invariant output's sum stays as written
     * (deqp_foldvs_exact_addup) */
    if vs.exact_build {
        return vs.alu(Alu::Fadd, x, y, Val::Undef);
    }
    let once = |k: usize| super::nir_fs::ir_uses(m, srcs[k].val) == 1;
    let inner = match (x, y) {
        (o, Val::Const(_)) if once(0) => Some((o, y)),
        (Val::Const(_), o) if once(1) => Some((o, x)),
        _ => None,
    };
    let sum = inner.and_then(|(o, c)| match vs_alu_of(vs, o) {
        Some((Alu::Fadd, [p, q, _])) if !matches!(p, Val::Const(_)) && !matches!(q, Val::Const(_)) => Some((p, q, c)),
        _ => None,
    });
    if let Some((p, q, c)) = sum {
        let (a, b) = if !vs_is_fmul(vs, q) && vs_is_fmul(vs, p) { (q, p) } else { (p, q) };
        let s = vs.alu(Alu::Fadd, a, c, Val::Undef)?;
        return vs.alu(Alu::Fadd, s, b, Val::Undef);
    }
    /* "Try to reassociate fadd to make more adds have a fmul source"
     * (nir_opt_algebraic.py:4358-4359): `fadd(fadd(a, b), c)`, the inner
     * sum of two products read once and `c` no product, is `fadd(a,
     * fadd(b, c))`, which the late fusion makes `ffma(a, ffma(b, c))`. The
     * inner sum is a two-column matrix product's lane, `ffma(c0, x,
     * fmul(c1, y))` ([`vs_two_terms`]); deqp_fmares_k6_dyn_highp_mat2_mat2's
     * `res[0][1] + res[1][1]`: `FMA.f32 r3, r5^, u5.w1, r3^` over the second
     * lane's sum, then `FMA.f32 r1, r1^, u6.w0, r3^` */
    for (k, sum, c) in [(0, x, y), (1, y, x)] {
        let Some([c0, t0, c1, t1]) = vs_two_terms(vs, sum) else { continue };
        if !once(k) || matches!(c, Val::Const(_) | Val::Undef) || vs_is_fmul(vs, c) {
            continue;
        }
        if [c0, t0, c1, t1].iter().any(|v| !matches!(v, Val::Lane(..))) {
            continue;
        }
        let inner = vs.alu(Alu::Ffma, c0, t0, c)?;
        return vs.alu(Alu::Ffma, c1, t1, inner);
    }
    vs.alu(Alu::Fadd, x, y, Val::Undef)
}

/// Each source of an IR operation of `width` lanes that NIR's rules on one
/// value cannot match while the operation is a vector: a source with a
/// constant lane that is not the same constant in every lane read
/// (nir_search.c `match_value` needs a `load_const` and compares each
/// lane, the sign of a zero too). `d * vec4(0.0, -0.0, 0.0, 0.0)` is
/// neither `fmul(a, 0.0)` nor `fmul(a, -0.0)` until the back end
/// scalarises it.
fn split_const(w: &Walk<'_>, s: &[ir::Src; 3], width: usize) -> [bool; 2] {
    [0, 1].map(|k| {
        let first = lane(w, s[k], 0);
        let lanes = || (0..width).map(|i| lane(w, s[k], i));
        lanes().any(|v| matches!(v, Val::Const(_))) && !lanes().all(|v| v == first && matches!(v, Val::Const(_)))
    })
}

/// One lane of an IR `fmul`. A zero of a `split` source ([`split_const`])
/// folds the lane only in the back end (`bi_optimize_loop`'s
/// `nir_lower_alu_width`, then `nir_opt_algebraic`'s `fmul(a, 0.0)` and
/// `fmul(a, -0.0)`), after Mesa numbers the attribute locations: the walk
/// folds it as the back end does, and notes it ([`build`]); the numbering
/// walk keeps the other factor read, in a node nothing folds.
fn vs_fmul(vs: &mut Nir<'_>, split: [bool; 2], a: Val, b: Val) -> Result<Val, MaliError> {
    let ab = [a, b];
    /* `fmul(nsz,nnan)`: not on an invariant output's product
     * (deqp_foldvs_exact_mulzero_s) */
    let late = (0..2).find(|&k| !vs.exact_build && split[k] && is_zero(ab[k]) && !matches!(ab[1 - k], Val::Const(_)));
    if let Some(k) = late {
        if vs.numbering_walk {
            return Ok(Val::Lane(vs.push(Kind::Alu(Alu::Mov), [ab[1 - k], Val::Undef, Val::Undef])?, 0));
        }
        vs.late_fold = true;
    }
    let r = vs.alu(Alu::Fmul, a, b, Val::Undef)?;
    /* the back end's `fmul(a, 0.0)` and `fmul(a, -0.0)` on a lane of a
     * `load_const`: +0.0 either way (nir_opt_algebraic.py:277-278), not
     * the zero's sign the whole-vector rule keeps ([`Nir::alu`]) */
    Ok(if late.is_some() && matches!(r, Val::Const(_)) { Val::Const(F32_ZERO) } else { r })
}

/// "Propagate constants up multiplication chains" (nir_opt_algebraic.py:2393):
/// `fmul(fmul(a, b), #c)`, the inner product read once and of no constant,
/// is `fmul(fmul(a, c), b)`, the commutative operands tried in nir_search's
/// order (the outer `fmul` as written first, then the inner). Measured:
/// gm2_vsarith_4's `0.1 * (g * g)` (glmark2 function's `fract(3d) *
/// fract(3d)`, one `fract` after CSE) is `FMA.f32 r5, r4, 0x3DCCCCCD,
/// 0x0.neg` then `FMA.f32 r4, r5^, r4^, 0x0.neg`. None: not that shape.
fn vs_fmul_const_up(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    srcs: &[ir::Src; 3],
    x: Val,
    y: Val,
) -> Result<Option<Val>, MaliError> {
    for (k, inner, c) in [(0, x, y), (1, y, x)] {
        let Val::Const(_) = c else { continue };
        let Val::Lane(id, 0) = inner else { continue };
        let Some((Alu::Fmul, [a, b, _])) = vs_alu_of(vs, inner) else { continue };
        if matches!(a, Val::Const(_)) || matches!(b, Val::Const(_)) {
            continue;
        }
        if vs.uses(id).count() != 0 || !(ir_once(m, srcs[k].val) || ir_last_load(m, srcs[k])) {
            continue;
        }
        /* `~fmul`: not in an invariant output's tree, the product kept as
         * written (deqp_foldvs_exact_mulup). A mediump one is Mesa's fp16
         * product, which this fp32 arm does not make: refused by name, as
         * the rewrite's own exact product was (deqp_vscprod_inv_cse2_mediump) */
        if vs.exact_build {
            if vs_class_of(vs, m, srcs[k].val)? == Prec::Medium {
                return Err(MaliError::ArithConstant);
            }
            return Ok(None);
        }
        let ac = vs.alu(Alu::Fmul, a, c, Val::Undef)?;
        return vs.alu(Alu::Fmul, ac, b, Val::Undef).map(Some);
    }
    Ok(None)
}

/// `is_fmul` (nir_search_helpers.h:402-416): a product, or the `fneg` of
/// one.
fn vs_is_fmul(vs: &Nir<'_>, v: Val) -> bool {
    match vs_alu_of(vs, v) {
        Some((Alu::Fmul, _)) => true,
        Some((Alu::Fneg, [inner, ..])) => vs_is_fmul(vs, inner),
        _ => false,
    }
}

/// A front-end `ffma` is a matrix product's term (`mat_times_column` under
/// `gpu-mali`): the column a uniform load of a mat4, the scale a splat lane.
pub(super) fn is_mat_term(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let (col, comps) = match m.def(srcs[0].val) {
        Some(IrOp::LoadUniform { dword_off, comps }) => (*dword_off, u16::from(*comps)),
        _ => return false,
    };
    /* a mat2's or mat3's column too (vsmat3_highp's `u_in1 * vec3`: the
     * `FMA.f32` chain of each lane, the column's words in the FAU) */
    let is_mat = uniform_of(m, col)
        .is_ok_and(|(u, _)| matrix_cols(u.gl_type).is_some_and(|(_, rows, _)| rows == comps) && u.array_len <= 1);
    let splat = srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = matches!(m.def(srcs[2].val), Some(IrOp::Alu(AluOp::Fmul | AluOp::Ffma, _)));
    is_mat && splat && acc
}

/// The IR value `id` is a term of a matrix product the front end made
/// (`mat_times_column`): an `ffma` [`is_mat_term`] or
/// [`is_const_mat_term`], or the head `fmul` such a term adds to. The IR
/// spells the head as any product (`[col, scale, scale]`); its reader, the
/// next term, tells it apart from a source's own product.
fn is_mat_product_term(m: &Module<'_>, id: ValueId) -> bool {
    let term = |s: &[ir::Src; 3]| is_mat_term(m, s) || is_const_mat_term(m, s);
    match m.def(id) {
        Some(IrOp::Alu(AluOp::Ffma, s)) => term(s),
        Some(IrOp::Alu(AluOp::Fmul, _)) => {
            m.instrs.iter().any(|op| matches!(op, IrOp::Alu(AluOp::Ffma, s) if s[2].val == id && term(s)))
        }
        _ => false,
    }
}

/// A front-end `ffma` is a term of a `const` matrix's product with a
/// vector (K6a of docs/notes/mali-fmares-lowering.md): the column a load of
/// a local (the walk holds its constant lanes), the scale a splat lane of an
/// attribute's load, the addend the product's earlier terms. A scale that
/// is a local's lane (a `const` matrix times a matrix built of attribute
/// lanes, mali_draw_oom's `matrix_mixed_const_attribute_vertex`) has no
/// reference and stays refused.
fn is_const_mat_term(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let col = matches!(m.def(srcs[0].val), Some(IrOp::LoadLocal { .. }))
        && matches!(m.def(srcs[1].val), Some(IrOp::LoadInput { .. }));
    let splat = srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = matches!(m.def(srcs[2].val), Some(IrOp::Alu(AluOp::Fmul | AluOp::Ffma, _)));
    col && splat && acc
}

/// A front-end `ffma` is a term of an attribute matrix's product with a
/// uniform matrix (K6c of docs/notes/mali-fmares-lowering.md): the column
/// an attribute load (or a local's, `res = a_mat; res *= u`), the scale a
/// splat lane of a uniform, the addend the product's earlier terms. With an
/// attribute's lane for the scale (K6b) the term stays refused: its
/// references were drawn with the vector on a location of the matrix.
fn is_attr_mat_term(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let col = matches!(m.def(srcs[0].val), Some(IrOp::LoadInput { .. } | IrOp::LoadLocal { .. }))
        && matches!(m.def(srcs[1].val), Some(IrOp::LoadUniform { .. }));
    let splat = srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = matches!(m.def(srcs[2].val), Some(IrOp::Alu(AluOp::Fmul | AluOp::Ffma, _)));
    col && splat && acc
}

/// A front-end `fmul` / `ffma` is a term of an attribute matrix's product
/// with an attribute vector (`a_mat3 * a_coords`): the column a load of a
/// matrix attribute's location, the scale a splat lane of another
/// attribute's load, an `ffma`'s addend the product's earlier terms. Of
/// mediump operands Mesa computes it at 16 bits, each attribute narrowed
/// whole where the product reads it (deqp_fmavs_mat_dyn_lowp_mat3_vec3:
/// `V2F32_TO_V2F16` and `FADD.f32 r.h0` per column, the front end's `fmul`
/// of column 1, then `FMA.v2f16 r0, r0^, r6.h00, r2^` of column 0 and of
/// column 2, x and y paired, z alone), [`vs_uniform16`]'s form.
fn is_attr_vec_mat_term(m: &Module<'_>, a: AluOp, srcs: &[ir::Src; 3]) -> bool {
    let column = matches!(m.def(srcs[0].val), Some(IrOp::LoadInput { slot: IoSlot::Attrib(l), .. })
        if m.inputs.iter().any(|d| d.kind == IoKind::Attribute
            && matrix_cols(d.gl_type).is_some_and(|(cols, ..)| (u16::from(d.location)..u16::from(d.location) + cols).contains(&u16::from(*l)))));
    let scale = matches!(m.def(srcs[1].val), Some(IrOp::LoadInput { slot: IoSlot::Attrib(_), .. }))
        && srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = match a {
        AluOp::Fmul => true,
        AluOp::Ffma => matches!(m.def(srcs[2].val), Some(IrOp::Alu(AluOp::Fmul | AluOp::Ffma, _))),
        _ => false,
    };
    column && scale && acc
}

/// The attributes of an [`is_attr_vec_mat_term`] product read at 16 bits as
/// Mesa's NIR holds them: the matrix's columns loaded and narrowed whole in
/// location order, then the vector, before the first term's product
/// (deqp_fmavs_mat_dyn_lowp_mat3_vec3: `LD_ATTR_IMM.v3` of index 1, 2, 3, 4,
/// each followed by its `V2F32_TO_V2F16` and `FADD.f32 r.h0`, then the
/// `FMA.v2f16`s). The loads and narrowings are CSE'd ([`Nir::load`],
/// [`vs_narrow_input`]), so a later term finds them.
fn vs_mat16_inputs(vs: &mut Nir<'_>, m: &Module<'_>, srcs: &[ir::Src; 3]) -> Result<(), MaliError> {
    let (
        Some(IrOp::LoadInput { slot: IoSlot::Attrib(l), comps }),
        Some(IrOp::LoadInput { slot: IoSlot::Attrib(vl), comps: vc }),
    ) = (m.def(srcs[0].val), m.def(srcs[1].val))
    else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let (l, comps, vl, vc) = (*l, *comps, *vl, *vc);
    let Some((first, cols)) = m.inputs.iter().find_map(|d| {
        let (cols, ..) = matrix_cols(d.gl_type)?;
        (d.kind == IoKind::Attribute && (u16::from(d.location)..u16::from(d.location) + cols).contains(&u16::from(l)))
            .then_some((d.location, cols as u8))
    }) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    for k in 0..cols {
        let n = vs.load(Kind::Input { loc: first + k, comps })?;
        vs_narrow_input(vs, n, 0)?;
    }
    let n = vs.load(Kind::Input { loc: vl, comps: vc })?;
    vs_narrow_input(vs, n, 0)?;
    Ok(())
}

/// A matrix product's sum before its last term is one term over a
/// product, `ffma(c0, x, fmul(c1, y))` (`M * vec4(p.xy, 0.0, 1.0)`, the
/// `z` term gone), each read once (`is_used_once`: the sum has no user
/// yet, the product only the sum). Mesa moves the column 3 of a `w` of
/// 1.0 into it (S2 of docs/notes/mali-vs-constant-products.md:
/// `fadd(fadd(fmul, fmul), c3)` is `fadd(fmul(c1, y), fadd(fmul(c0, x),
/// c3))`, nir_opt_algebraic.py:4358-4360, then `ffma(c0, x, c3)` for every
/// lane before `ffma(c1, y, ..)`, gm2_arithconst_1.expect.json). Some:
/// the two terms `[c0, x, c1, y]`.
fn vs_two_terms(vs: &Nir<'_>, acc: Val) -> Option<[Val; 4]> {
    let users = |v: Val| match v {
        Val::Lane(n, 0) => vs.uses(n).count(),
        _ => usize::MAX,
    };
    let (Alu::Ffma, [c0, x, f]) = vs_alu_of(vs, acc)? else { return None };
    let (Alu::Fmul, [c1, y, _]) = vs_alu_of(vs, f)? else { return None };
    (users(acc) == 0 && users(f) == 1).then_some([c0, x, c1, y])
}

/// A dot product of `n` lanes of two constants, as Mesa's GLSL front end
/// folds the built-in call on constant expressions (ast_function.cpp:657-664,
/// `dot_f`, ir_constant_expression.cpp:45-54): `result += a[c] * b[c]` from
/// lane 0, each product and sum rounded on its own. NIR's `fdot3` folds the
/// same sum in the same order (nir_constant_expressions). `normalize` of a
/// constant (`normalize(LightDir.xyz)` of glmark2's `const vec4`,
/// gm2_arithconst_3/4) is this dot, then [`Nir::alu`]'s `frsq` and products
/// on constants. None: a lane is not a constant; a lane or the result that
/// is not a zero or a normal float is refused as the other folds are.
fn const_dot(n: usize, a: impl Fn(usize) -> Val, b: impl Fn(usize) -> Val) -> Result<Option<Val>, MaliError> {
    let mut sum = 0.0f32;
    for c in 0..n {
        let (Val::Const(x), Val::Const(y)) = (a(c), b(c)) else { return Ok(None) };
        if !plain(x) || !plain(y) {
            return Err(MaliError::ConstantFold);
        }
        sum += f32::from_bits(x) * f32::from_bits(y);
    }
    if !plain(sum.to_bits()) {
        return Err(MaliError::ConstantFold);
    }
    Ok(Some(Val::Const(sum.to_bits())))
}

/// IR value `v` is read once in the stage: by one instruction, or, a load
/// of a local, the only load of it (copy propagation hands Mesa's
/// `is_used_once` the value the local holds).
fn ir_once(m: &Module<'_>, v: ir::ValueId) -> bool {
    match m.def(v) {
        Some(IrOp::LoadLocal { local, .. }) => {
            let local = *local;
            super::nir_fs::ir_uses(m, v) == 1
                && m.instrs.iter().filter(|op| matches!(op, IrOp::LoadLocal { local: l, .. } if *l == local)).count()
                    == 1
        }
        _ => super::nir_fs::ir_uses(m, v) == 1,
    }
}

/// IR source `s` is a top-level load of a local read once, and no later
/// node reads the value it loads: the next top-level node that touches the
/// local is a store over every lane `s` reads (or there is none), with no
/// `if` or loop between (copy propagation hands Mesa's `is_used_once` the
/// value stored, which an earlier load of the local does not read:
/// gm2_vsarith_4's `d = process(d)` then `0.1 * d`). The walk's own count
/// of the value's earlier users is the caller's.
fn ir_last_load(m: &Module<'_>, s: ir::Src) -> bool {
    let Some(IrOp::LoadLocal { local, index: None, comps }) = m.def(s.val) else { return false };
    if super::nir_fs::ir_uses(m, s.val) != 1 {
        return false;
    }
    let read = s.swizzle[..usize::from((*comps).clamp(1, 4))].iter().fold(0u8, |a, &c| a | 1 << (c & 3));
    let top = m.nodes_of(m.body);
    let Some(at) = top.iter().position(|n| matches!(n, IrNode::Instr(id) if id.0 == s.val.0)) else { return false };
    for n in &top[at + 1..] {
        match *n {
            IrNode::Instr(id) => match m.instr(id) {
                Some(IrOp::LoadLocal { local: l, .. }) if l == local => return false,
                Some(IrOp::StoreLocal { local: l, index, write_mask, .. }) if l == local => {
                    return index.is_none() && write_mask & read == read
                }
                _ => {}
            },
            IrNode::Return => return true,
            _ => return false,
        }
    }
    true
}

/// A dot product of a vector `v * r` (`r` one value for every lane, as
/// `normalize`'s reciprocal square root) and a constant vector `L`
/// (gm2_arithconst_3/4: `dot(normalize(..), normalize(LightDir.xyz))` of
/// a `const` light): Mesa scalarises the dot into `fadd(fadd(fmul(N.z,
/// L.z), fmul(N.y, L.y)), fmul(N.x, L.x))` (nir_lower_alu_width.c
/// `lower_reduction`, the reverse order of an imprecise dot; the zero lanes
/// of `L` gone first, nir_opt_algebraic.py:559-581), turns each
/// `fmul(fmul(v, r), #L)` of a product read once into `fmul(fmul(v, L), r)`
/// (:2394) and takes `r` out of the sums (:246, `fmul(r, fadd(..))`), which
/// the late fusion makes `FMA v.z, L.z, -0.0`, `FMA v.y, L.y, ..`, `FMA
/// v.x, L.x, ..` and one product by `r` (gm2_arithconst_3.expect.json's
/// varying program). None: not that shape.
fn vs_dot_factored(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    n: usize,
) -> Result<Option<Val>, MaliError> {
    for k in 0..2 {
        let (pv, cv) = (|i| lane(w, s[k], i), |i| lane(w, s[1 - k], i));
        let mut lanes = [0usize; 4];
        let mut nl = 0;
        for i in 0..n {
            match cv(i) {
                Val::Const(c) if !plain(c) => return Ok(None),
                Val::Const(c) if c & !F32_NEG_ZERO == 0 => {}
                Val::Const(_) => {
                    lanes[nl] = i;
                    nl += 1;
                }
                _ => return Ok(None),
            }
        }
        if nl == 0 || !ir_once(m, s[k].val) {
            continue;
        }
        let mut terms = [(Val::Undef, Val::Undef); 4];
        let mut r = Val::Undef;
        for (t, &i) in terms.iter_mut().zip(&lanes[..nl]) {
            let p = pv(i);
            let Val::Lane(id, 0) = p else { return Ok(None) };
            let Some((Alu::Fmul, [x, y, _])) = vs_alu_of(vs, p) else { return Ok(None) };
            if vs.uses(id).count() != 0 || matches!(x, Val::Const(_)) || matches!(y, Val::Const(_)) {
                return Ok(None);
            }
            if r != Val::Undef && r != y {
                return Ok(None);
            }
            r = y;
            *t = (x, cv(i));
        }
        let (x, c) = terms[nl - 1];
        let mut acc = vs.alu(Alu::Fmul, x, c, Val::Undef)?;
        if nl == 1 {
            return vs.alu(Alu::Fmul, acc, r, Val::Undef).map(Some);
        }
        for &(x, c) in terms[..nl - 1].iter().rev() {
            acc = vs.alu(Alu::Ffma, x, c, acc)?;
        }
        return vs.alu(Alu::Fmul, r, acc, Val::Undef).map(Some);
    }
    Ok(None)
}

/// The column of the mat4 a matrix product's term ([`is_mat_term`]) reads,
/// 0 to 3.
fn mat_column(m: &Module<'_>, srcs: &[ir::Src; 3]) -> Option<u16> {
    match m.def(srcs[0].val) {
        Some(IrOp::LoadUniform { dword_off, .. }) => uniform_of(m, *dword_off)
            .ok()
            .and_then(|(u, _)| Some((*dword_off - u.dword_off) / matrix_cols(u.gl_type)?.2)),
        _ => None,
    }
}

/// The ALU node a vertex value is, with its sources.
fn vs_alu_of(vs: &Nir<'_>, v: Val) -> Option<(Alu, [Val; 3])> {
    match v {
        Val::Lane(n, 0) => match vs.nodes.get(n as usize) {
            Some(NirNode { kind: Kind::Alu(op), src, width: 1, .. }) => Some((*op, *src)),
            _ => None,
        },
        _ => None,
    }
}

/// `gl_type` is a `bool` or `bvecN` uniform's: a 32-bit word of 0 / ~0 in
/// Mesa's block (`UniformBooleanTrue`), with no precision.
pub(super) fn bool_type(gl_type: u32) -> bool {
    matches!(gl_type, GL_BOOL | GL_BOOL_VEC2 | GL_BOOL_VEC3 | GL_BOOL_VEC4)
}

/// The value is a lane of a uniform load as loaded (a FAU word): a `bool`
/// uniform's 0 / ~0 (`UniformBooleanTrue`, st_extensions.c:1356), which
/// `i2b` leaves as it is.
///
/// Only a `bool` / `bvecN` uniform's word ([`bool_type`]): an int uniform's
/// word is a number, whose `i2b` is `ine(w, 0)` and which `ieq(w, true)`
/// must not take for a boolean (nir_fs.rs `bool_dword`'s rule).
fn vs_is_uniform_word(vs: &Nir<'_>, m: &Module<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    match vs.nodes.get(n as usize) {
        Some(NirNode { kind: Kind::Uniform { dword, .. }, .. }) => {
            uniform_of(m, *dword).is_ok_and(|(u, _)| bool_type(u.gl_type as u32))
        }
        _ => false,
    }
}

/// The value is a boolean: a compare's mask, a logic operation or `inot`
/// of booleans, `i2b`'s word of a bool uniform (what [`vs_is_uniform_word`]
/// leaves as it is), or a constant 0 / ~0.
fn vs_is_bool(vs: &Nir<'_>, m: &Module<'_>, v: Val) -> bool {
    if vs_is_mask16(vs, v) {
        return true;
    }
    match vs_alu_of(vs, v) {
        Some((Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::Inot, _)) => true,
        Some((Alu::Iand | Alu::Ior | Alu::Ixor, [a, b, _])) => vs_is_bool(vs, m, a) && vs_is_bool(vs, m, b),
        Some((Alu::Bcsel, [_, a, b])) => vs_is_bool(vs, m, a) && vs_is_bool(vs, m, b),
        _ => matches!(v, Val::Const(0 | u32::MAX)) || vs_is_uniform_word(vs, m, v),
    }
}

/* ---- a mediump local's fp16 arithmetic in the vertex stage ------------ */

/// [`vs_pair_groups`]' answer: the pairs (low lane, high lane; the same
/// lane twice for a vec3's lone third lane, one 16-bit half), how many,
/// and whether they are an earlier kept loop's.
type PairGroups = ([(u8, u8); 2], usize, bool);

/// The 16-bit pairs a kept vertex loop carries a mediump local's lanes in
/// (`mask`, the lanes its body stores), as (the lane in the pair's low
/// half, the one in its high half), at most two, and whether they are an
/// earlier kept loop's pairs:
/// - lanes that are 32-bit values before the loop (or, `undef_read`, all
///   undefined there): each aligned pair the body stores whole
///   (deqp_loops_vs_for_uni: `V2F32_TO_V2F16` of `xy`, then of `zw`), and a
///   vec3's (`comps`) lone third lane as one 16-bit half
///   (deqp_vsloop4_idx_vec3_dl_direct: `FADD.f32 r1.h0, r2^, 0x0.neg`);
/// - lanes that are each a half of one of an earlier kept loop's 16-bit
///   phis (a `sequence`'s second loop): one pair per phi, its halves the
///   lanes they hold, in the order of the local's lanes. That is how
///   `nir_opt_vectorize` puts the scalar phis `lower_phis_to_scalar` left
///   back together: after `do { res = res.yzwx; } while (..)` `res` is
///   `(p.y, q.x, q.y, p.x)` of the first loop's pairs `p`, `q`, and the
///   second loop's pairs are `(w, x)` and `(y, z)` (NIR_DEBUG=print_vs of
///   deqp_vsloop3_do_uni_sequence: `%13 = phi b5: %5`, `%14 = phi b5: %6`).
///
/// None for any other form, which has no reference.
fn vs_pair_groups(vs: &Nir<'_>, lanes: &[Val; 4], mask: u8, comps: u8, undef_read: bool) -> Option<PairGroups> {
    let mut groups = [(0u8, 0u8); 2];
    let mut ng = 0;
    let half = |v: Val| match v {
        Val::Lane(n, k) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Phi, bits: 16, width: 2, .. }) => {
            Some((n, k))
        }
        _ => None,
    };
    if (0..4).filter(|&c| mask & (1 << c) != 0).all(|c| half(lanes[c]).is_some()) {
        let mut nodes = [u16::MAX; 2];
        let mut seen = [0u8; 2];
        for c in (0..4u8).filter(|&c| mask & (1 << c) != 0) {
            let (n, k) = half(lanes[usize::from(c)])?;
            let g = match nodes[..ng].iter().position(|&x| x == n) {
                Some(g) => g,
                None if ng < 2 => {
                    nodes[ng] = n;
                    ng += 1;
                    ng - 1
                }
                None => return None,
            };
            if k > 1 || seen[g] & (1 << k) != 0 {
                return None;
            }
            seen[g] |= 1 << k;
            if k == 0 {
                groups[g].0 = c;
            } else {
                groups[g].1 = c;
            }
        }
        return seen[..ng].iter().all(|&x| x == 3).then_some((groups, ng, true));
    }
    for c in (0..4u8).step_by(2) {
        let pm = (mask >> c) & 3;
        if pm == 0 {
            continue;
        }
        let whole = pm == 3 || (pm == 1 && c == 2 && comps == 3);
        let ok = whole
            && (0..if pm == 3 { 2usize } else { 1 }).all(|k| match lanes[usize::from(c) + k] {
                Val::Lane(n, _) => vs.nodes[n as usize].bits == 32,
                Val::Undef => undef_read,
                _ => false,
            });
        if !ok {
            return None;
        }
        groups[ng] = if pm == 3 { (c, c + 1) } else { (c, c) };
        ng += 1;
    }
    Some((groups, ng, false))
}

/// A [`KeptLoop`] phi's lane field for a 16-bit pair of lanes `a` (its
/// low half) and `b` (its high half).
fn vs_pair_code(a: usize, b: usize) -> u8 {
    VS_PAIR | a as u8 | (b as u8) << 2
}

/// The lanes of a pair's lane field ([`vs_pair_code`]).
fn vs_pair_lanes(c: u8) -> (usize, usize) {
    (usize::from(c & 3), usize::from((c >> 2) & 3))
}

/// The value is a lane of a 16-bit node (a mediump local's narrowed lane,
/// or a lane of a two-lane fp16 operation on such lanes).
fn vs_is_f16(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, _) if vs.nodes[n as usize].bits == 16) && !vs_is_mask16(vs, v)
}

/// The value is a lane of a 16-bit boolean: a mediump compare's mask
/// ([`vs_cmp16`]) or a logic operation of such masks ([`vs_mask_op16`]),
/// 0 / 0xffff in its half, as lower_precision and the bool lowering leave
/// a compare of fp16 operands (`FCMP_OR.v2f16.lt.m1`).
fn vs_is_mask16(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize],
        NirNode { kind: Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Iand | Alu::Ior | Alu::Ixor), bits: 16, .. }))
}

/// An fp32 constant as the fp16 half lower_precision makes of it
/// (`_mesa_float_to_half`, round to nearest even, lower_precision.cpp:
/// 739-746); one fp16 cannot hold is refused.
fn half(c: u32) -> Result<u32, MaliError> {
    select::f16_rtne(c).map(u32::from).ok_or(MaliError::Fp16Inexact)
}

/// The fp32 bits of the fp16 value `c` rounds to: how a 16-bit constant
/// is kept in the walk's [`Val::Const`] (every constant of the walk is fp32
/// bits; [`half`] of this value is exact).
fn as_f16(c: u32) -> Result<u32, MaliError> {
    half(c).map(|h| select::f16_bits(h as u16))
}

/// `fmul` or `fadd` of two constants at 16 bits (`nir_opt_constant_folding`
/// of the `vec2` of constants in a two-lane fp16 operation), each step
/// rounded to fp16, as fp32 bits.
fn fold16(a: AluOp, p: u32, q: u32) -> Result<u32, MaliError> {
    let h = |b: u32| -> Result<f32, MaliError> { as_f16(b).map(f32::from_bits) };
    let r = if a == AluOp::Fmul { h(p)? * h(q)? } else { h(p)? + h(q)? };
    as_f16(r.to_bits())
}

/// The narrowing (`f2f16`) a mediump local's store makes of an integer's
/// float: GLSL's `f2fmp(i2f32(a))` is one `i2fmp` (nir_opt_algebraic.py:
/// 1322) that lowers to the two instructions in place, so the `f2f16`
/// stands right after the conversion in the order (nir_fs.rs
/// `narrow_stored`; deqp_intval_opvs_mul_ivec3_mediump: `S32_TO_F32 r2`
/// then `FADD.f32 r2.h0` for each lane in turn). CSE'd.
fn vs_narrow_stored(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [v, u, u], bits: 16, width: 1 };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(Val::Lane(i as u16, 0));
    }
    let Val::Lane(n, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let after = vs.order[..vs.len].iter().position(|&x| x == n).map(|p| p + 1);
    let id = match after {
        Some(k) if k < vs.len => vs.insert_before(k, nd)?,
        _ => vs.push_node(nd)?,
    };
    Ok(Val::Lane(id, 0))
}

/// The narrowing a mediump local's assignment makes of a highp built-in's
/// result ([`vs_stored_sum`]): lower_precision's `f2fmp` of the vector
/// stands at the assignment, after the operations of all its lanes, so it
/// is made where the first fp16 reader stands. CSE'd.
fn vs_narrow_assigned(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [v, u, u], bits: 16, width: 1 };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(Val::Lane(i as u16, 0));
    }
    Ok(Val::Lane(vs.push_node(nd)?, 0))
}

/// A 16-bit lane read by a 32-bit operation, an output or a highp local is
/// widened first (`f2f32`, `F16_TO_F32 a.hN`), as GLSL's lower_precision
/// converts a mediump value where a highp expression reads it.
fn vs_widen(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    /* a 16-bit mask read by a 32-bit operation: `i2i32` (`S16_TO_S32 r,
     * m.h0`, deqp_intval_opvs_logical_and's before the colour's `CSEL`) */
    if vs_is_mask16(vs, v) {
        return vs.alu(Alu::I2i32, v, Val::Undef, Val::Undef);
    }
    if vs_is_f16(vs, v) {
        vs.alu(Alu::F2f32, v, Val::Undef, Val::Undef)
    } else {
        Ok(v)
    }
}

/// A lane of a mediump local's load that holds a highp `fadd` (32 bits):
/// lower_precision's `f2fmp` at the assignment, which stays where a 16-bit
/// operation reads it and folds away where a 32-bit one does (`f2f32(f2fmp(a))`
/// is `a`, nir_opt_algebraic.py; deqp_colourpair_ck_lane stores the sum as
/// it is). deqp_posvary_fract_highp_*: `color.yz = res` of `fract`'s `fadd`,
/// read by `color * 0.80`.
fn vs_stored_sum(vs: &Nir<'_>, m: &Module<'_>, s: ir::Src, v: Val) -> Result<bool, MaliError> {
    /* a built-in's fp32 kernel (arith step 2: `sin cos log2 exp2 pow`) */
    let kernel =
        |v: Val| matches!(vs_alu_of(vs, v), Some((Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2 | Alu::Fpow, _)));
    let sum = match (v, vs_alu_of(vs, v)) {
        (Val::Lane(n, 0), Some((op, src))) if vs.nodes[n as usize].bits == 32 && vs.nodes[n as usize].width == 1 => {
            match op {
                /* `ceil`, `min`, `max` of highp lanes (deqp_arith_op_common
                 * _{ceil,clamp}_vs_highp) and the kernels' results
                 * (deqp_arith_op_angle_sin_vs_highp) likewise */
                Alu::Fadd | Alu::Fceil | Alu::Fmax | Alu::Fmin => true,
                /* a product of a kernel's result: `tan`'s `sin(x) * (1.0 /
                 * cos(x))`, `log`'s `log2(x) * ln 2`
                 * (deqp_arith_op_angle_tan_vs_highp, op_exponential_log_vs
                 * _highp); a highp attribute's lane times a constant too
                 * (`radians`, `degrees`: deqp_vscprod_radians_highp_float's
                 * `color.x = res`, `FMA.f32 r0, r2^, u5.w1, 0x0.neg`, then
                 * `FADD.f32 r0.h0, r0^, 0x0.neg`, and the mediump `* 25.0 +
                 * 0.5` reads the half: the conversion stands between the two
                 * products, so no rule folds their constants). Any other
                 * product keeps its form */
                Alu::Fmul => {
                    let input = |v: Val| {
                        matches!(v, Val::Lane(n, _)
                            if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }))
                    };
                    let konst = |v: Val| matches!(v, Val::Const(_));
                    let highp = vs.medium32[n as usize / 64] & (1 << (n % 64)) == 0;
                    kernel(src[0])
                        || kernel(src[1])
                        || (highp && ((input(src[0]) && konst(src[1])) || (konst(src[0]) && input(src[1]))))
                }
                /* a highp `reflect` of floats ([`is_reflect1`]):
                 * deqp_fmavs_reflect_highp_float's `color.x = res`, `FMA.f32
                 * r0, r1^.neg, r0^, r4^`, then `FADD.f32 r0.h0, r0^, 0x0.neg`
                 * read by the mediump `* 0.50 + 0.50` */
                Alu::Ffma => vs.medium32[n as usize / 64] & (1 << (n % 64)) == 0 && vs_is_reflect1(vs, v),
                /* a highp `atan`'s copysign, `atan(y, x)`'s and `refract`'s
                 * last select ([`vs_builtin_tail`]): deqp_fmavs2_trig_atan_highp_float's
                 * `LSHIFT_OR.i32 r0, r0^, 0x0.b00, r1^`, then `FADD.f32
                 * r0.h0, r0^, 0x0.neg` read by the mediump `* 0.50 + 0.50` */
                Alu::Ior | Alu::Bcsel => vs.medium32[n as usize / 64] & (1 << (n % 64)) == 0 && vs_builtin_tail(vs, v),
                _ => kernel(v),
            }
        }
        _ => false,
    };
    /* the local's class is read only where it decides ([`local_class_of`]) */
    match m.def(s.val) {
        Some(IrOp::LoadLocal { local, .. }) if sum => Ok(local_class_of(m, *local)? == Prec::Medium),
        _ => Ok(false),
    }
}

/// The attribute lane a built-in's fp32 kernel `v` (`sin cos log2 exp2`)
/// reads: its load and its lane. None for any other value.
fn vs_kernel_lane(vs: &Nir<'_>, v: Val) -> Option<(Alu, u16, u8)> {
    match vs_alu_of(vs, v) {
        Some((op @ (Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2), [Val::Lane(n, c), ..]))
            if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) =>
        {
            Some((op, n, c))
        }
        _ => None,
    }
}

/// The order in which a mediump kernel `a` of the operand lanes `x` runs
/// its lanes: Mesa scalarises the vector's kernel, and `nir_opt_vectorize`
/// joins the narrowings of two results whose operands are the two lanes of
/// one aligned pair of the attribute's load, so the kernels run group by
/// group, a group where its first lane stands
/// (deqp_arithres_vswide_cos_vec4, `cos(a_in0.yzwx)`: the kernels of x and
/// w, lanes y and x of the load, one `V2F32_TO_V2F16`, then those of y and
/// z; vswide_sin_vec3, `sin(a_in0.zxy)`: x alone, then y and z). Lane
/// order for any other operation and for one or two lanes.
fn vs_kernel_groups(vs: &Nir<'_>, a: AluOp, x: &[Val; 4], lanes: usize) -> [usize; 4] {
    let mut ord = [0, 1, 2, 3];
    if !matches!(a, AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 | AluOp::Fexp2) || lanes < 3 {
        return ord;
    }
    let key = |i: usize| match x[i] {
        Val::Lane(n, c) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) => {
            Some((n, c / 2))
        }
        _ => None,
    };
    let mut n = 0;
    let mut done = [false; 4];
    for i in 0..lanes {
        if done[i] {
            continue;
        }
        (ord[n], done[i]) = (i, true);
        n += 1;
        for j in i + 1..lanes {
            if !done[j] && key(i).is_some() && key(j) == key(i) && x[j] != x[i] {
                (ord[n], done[j]) = (j, true);
                n += 1;
            }
        }
    }
    ord
}

/// The narrowings a mediump local's assignment makes of the kernels' results
/// `x` (`width` lanes, [`vs_stored_sum`]) when the vector has three lanes
/// or four: one two-lane `f2f16` for two results of one operation whose
/// operands are the lanes of one aligned pair of an attribute's load
/// ([`vs_kernel_groups`]: `V2F32_TO_V2F16 r0, r1^, r0^`, the vector's
/// earlier lane first), each lane the node's lane; any other lane is left
/// to [`vs_narrow_assigned`]. `done` marks the lanes narrowed here.
fn vs_narrow_kernels(vs: &mut Nir<'_>, x: &mut [Val; 4], width: usize, done: &mut [bool; 4]) -> Result<(), MaliError> {
    let u = Val::Undef;
    let distinct = (0..width).filter(|&i| vs_kernel_lane(vs, x[i]).is_some() && !x[..i].contains(&x[i])).count();
    if distinct < 3 {
        return Ok(());
    }
    for i in 0..width {
        let Some((op, n, c)) = vs_kernel_lane(vs, x[i]).filter(|_| !done[i]) else { continue };
        let mate = (i + 1..width).find(|&j| !done[j] && vs_kernel_lane(vs, x[j]) == Some((op, n, c ^ 1)));
        if let Some(j) = mate {
            /* after the pair's second kernel */
            let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [x[i], x[j], u], bits: 16, width: 2 };
            let at = |v: Val| match v {
                Val::Lane(n, _) => vs.order[..vs.len].iter().position(|&o| o == n),
                _ => None,
            };
            let f = match (vs.nodes[..vs.n].iter().position(|y| *y == nd), at(x[i]).max(at(x[j]))) {
                (Some(f), _) => f as u16,
                (None, Some(k)) if k + 1 < vs.len => vs.insert_before(k + 1, nd)?,
                _ => vs.push_node(nd)?,
            };
            (x[i], x[j]) = (Val::Lane(f, 0), Val::Lane(f, 1));
            (done[i], done[j]) = (true, true);
        }
    }
    Ok(())
}

/// A two-lane 16-bit node, CSE'd (`nir_opt_cse`).
fn vs_node16(vs: &mut Nir<'_>, op: Alu, src: [Val; 3]) -> Result<u16, MaliError> {
    let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width: 2 };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(i as u16);
    }
    vs.push_node(nd)
}

/// The halves `x` and `y` as one fp16 pair: the two-lane node they are
/// lanes 0 and 1 of, else their `vec2` (`MKVEC.v2i16 x.h0, y.h0`; with a
/// constant half, `MKVEC.v2i16 0x0.h0, x.h0` or `U16_TO_U32 x.h0` for
/// `vec2(x, 0.0)`, nir_fs.rs `vec16_of`). A constant is its fp16 half.
fn vs_vec16(vs: &mut Nir<'_>, x: Val, y: Val) -> Result<Val, MaliError> {
    if let (Val::Lane(n, 0), Val::Lane(m, 1)) = (x, y) {
        if n == m && vs.nodes[n as usize].width == 2 {
            return Ok(Val::Lane(n, 0));
        }
    }
    /* lanes c and c + 1 of an fp16 look-up are its register c / 2, read
     * whole by a two-lane operation ([`vs_tex16_word`]; gm2_texvert_3's
     * `FMA.v2f16 r0, r0^, ..` of the texels' x and y) */
    if let (Val::Lane(n, c), Val::Lane(m, d)) = (x, y) {
        if n == m && c % 2 == 0 && d == c + 1 && vs_is_word16(vs, n) {
            return Ok(Val::Lane(n, c));
        }
    }
    let h = |v: Val| match v {
        Val::Const(c) => half(c).map(Val::Const),
        v => Ok(v),
    };
    let (x, y) = (h(x)?, h(y)?);
    Ok(Val::Lane(vs_node16(vs, Alu::Vec2, [x, y, Val::Undef])?, 0))
}

/// The source (0 or 1) of an fp16 `fadd` whose every lane is 0.0: the
/// operation is its other source (`fadd(a, 0.0)`, nir_opt_algebraic.py,
/// which GLSL IR's `ir_algebraic` already folds in `res = vec4(0.0); res
/// += u_arr[0]`: deqp_uniarray_*_const_vs's first sum is `u_arr[0] +
/// u_arr[1]`, `FADD.v2f16 r0, u5.w1, r0^`). None for any other.
fn vs_identity16(op: Alu, x: &[[Val; 4]], width: usize) -> Option<usize> {
    if op != Alu::Fadd || width == 0 {
        return None;
    }
    (0..2).find(|&k| {
        x[k][..width].iter().all(|&v| v == Val::Const(F32_ZERO))
            && x[1 - k][..width].iter().all(|&v| !matches!(v, Val::Const(_)))
    })
}

/// Node `n` is the `f2f32` of a [`uniform_sum16`] that reads an fp16 array
/// element at a run-time index, or that is a [`VsLadder`]'s join
/// element at a run-time index ([`uniform_idx16`]): a varying lane of
/// uniforms alone, convergent, which Mesa's link makes flat.
fn widened_sum16(vs: &Nir<'_>, n: u16) -> bool {
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::F2f32), src: [Val::Lane(x, _), ..], .. } => {
            uniform_sum16(vs, x) && (vs.reads_indexed(x) || ladder_join(vs, x)) && !vs.reads_attribute(x)
        }
        _ => false,
    }
}

/// Node `n` is a phi in the join of a [`VsLadder`]'s `if` (a region with
/// no `break`; a kept loop's are a header's or have one).
fn ladder_join(vs: &Nir<'_>, n: u16) -> bool {
    vs.nodes[n as usize].kind == Kind::Phi
        && vs.ifs[..vs.nifs].iter().any(|r| r.live && r.brk.is_none() && r.after == vs.block[n as usize])
}

/// Node `n` is fp16 arithmetic of fp16 uniform loads alone (a mediump
/// array's `res += u_arr[k]`, deqp_uniarray_*_const_vs; a mediump matrix's
/// sums and products): its `f2f32` at the store
/// hides the constant lanes beside it from Mesa's link (`kept`, the
/// `StoreOutput` arm of [`walk`]).
fn uniform_sum16(vs: &Nir<'_>, n: u16) -> bool {
    let nd = vs.nodes[n as usize];
    if nd.bits != 16 {
        return false;
    }
    /* fp16 arithmetic of the uniforms alone: their sums, negations
     * (deqp_unitype_vsmat3_lowp's `u_in0 - u_in1`), products and fmas
     * (deqp_misc_spill_*'s `u_in0 * u_in1`), constants among the operands */
    let of = |v: &Val| match *v {
        Val::Lane(x, _) | Val::Pair(x, _) => uniform_sum16(vs, x),
        Val::Const(_) => true,
        _ => false,
    };
    match nd.kind {
        /* an fp16 array element read at a run-time index
         * (deqp_uniarray_dyn_vec*_vs's `res += u_arr[ui_one]`,
         * [`uniform_idx16`]) */
        Kind::Uniform { .. } | Kind::UniformIdx { .. } => true,
        /* a [`VsLadder`]'s join of such sums (the phi of an `if` with no
         * `break`, on a compare of a uniform: convergent) */
        Kind::Phi if ladder_join(vs, n) => nd.src[..2].iter().all(of),
        Kind::Alu(op @ (Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg | Alu::Vec2)) => {
            nd.src[..op.arity()].iter().all(of) && nd.src[..op.arity()].iter().any(|v| !matches!(v, Val::Const(_)))
        }
        _ => false,
    }
}

/// The lanes of a `fmul` / `fadd` the front end classed mediump are all
/// constants or 16-bit lanes, one at least a lane: the operation is fp16
/// ([`vs_alu16`]). Another operand (an fp32 lane: a highp value, a boolean's
/// float, which lower_precision does not narrow) keeps the fp32 walk.
fn vs_pairs16(vs: &Nir<'_>, m: &Module<'_>, w: &Walk<'_>, s: &[ir::Src; 3], width: usize) -> Result<bool, MaliError> {
    let mut any = false;
    for k in 0..2 {
        for i in 0..width {
            match lane(w, s[k], i) {
                Val::Const(_) => {}
                v if vs_is_f16(vs, v) => any = true,
                /* narrowed where read ([`vs_stored_sum`]) */
                v if vs_stored_sum(vs, m, s[k], v)? => any = true,
                _ => return Ok(false),
            }
        }
    }
    Ok(any && width.is_multiple_of(2))
}

/// `fmul` or `fadd` of a mediump local's lanes in the vertex stage, as
/// Mesa's NIR holds it: lower_precision computes the vector at 16 bits
/// (its constants fp16), `nir_lower_alu_width` with `bi_vectorize_filter`
/// cuts it into the operations of its aligned lane pairs (width two at 16
/// bits), and a pair whose four operands are constants folds, each step
/// rounded to fp16 (deqp_intval_opvs_add_int_highp: `vec4(float(res), 0.0,
/// 0.0, 1.0) * 0.1 + 0.5`, the pair x, y `U16_TO_U32 r0, r0^.h0` then
/// `FMA.v2f16 r0, r0^, 0x2E660000.h11, 0x38000000.h11` once [`fuse`] joins
/// the two, the pair z, w the constants 0.5 and 0x38cd). The constant side
/// is one fp16 in both halves; two different constants against a pair have
/// no reference. The late `fadd(fmul(a, b), c)` fusion is [`fuse`]'s; a
/// product's pair that `nir_lower_alu_width` cuts and nothing joins again
/// before it ([`vs_crossed_pair`]) is two one-lane products, which it
/// does not fuse. `at` is the instruction's IR index.
#[allow(clippy::too_many_arguments)]
fn vs_alu16(
    vs: &mut Nir<'_>,
    a: AluOp,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    at: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let mut x = [[u; 4]; 2];
    for k in 0..2 {
        for i in 0..width {
            x[k][i] = lane(w, s[k], i);
        }
        /* a vec3's or vec4's kernels: narrowed in pairs first */
        let mut paired = [false; 4];
        if (0..width).all(|i| matches!(x[k][i], Val::Const(_)) || vs_stored_sum(vs, m, s[k], x[k][i]).unwrap_or(false))
        {
            vs_narrow_kernels(vs, &mut x[k], width, &mut paired)?;
        }
        for i in (0..width).filter(|&i| !paired[i]) {
            /* the `f2f16` right after the sum ([`vs_narrow_stored`]); of
             * a built-in's result (`max`, `ceil`, a kernel: arith step 2)
             * the vector's conversion after every lane's operation, where
             * the assignment stands (`color.xy = res` of `max(in0, in1)`:
             * both `FMAX.f32`, then both `FADD.f32 r.h0`) */
            if vs_stored_sum(vs, m, s[k], x[k][i])? {
                /* `sign`'s `b2f(0 < x) - b2f(x < 0)` is a built-in's too */
                let sign = matches!(vs_alu_of(vs, x[k][i]), Some((Alu::Fadd, [p, ..])) if vs.is_alu(p, Alu::B2f));
                let sum = vs.is_alu(x[k][i], Alu::Fadd) && !sign;
                x[k][i] = if sum { vs_narrow_stored(vs, x[k][i])? } else { vs_narrow_assigned(vs, x[k][i])? };
            }
        }
    }
    let konst = |v: Val| matches!(v, Val::Const(_));
    /* the constant side second (both commute) */
    if x[0][..width].iter().all(|&v| konst(v)) && !x[1][..width].iter().all(|&v| konst(v)) {
        x.swap(0, 1);
    }
    let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
    /* a constant times a 16-bit product with a constant: Mesa folds the two
     * constants, the folded one first (nir_opt_algebraic.py:2406, an
     * inexact rule; deqp_vscprod_idx_tmp_vec4_staticloop's `FMA.v2f16 r2,
     * 0x34000000.h11, r0, r2^`), which is not lowered here: refused by
     * name. An invariant output's exact products are kept as written
     * (deqp_vscprod_inv_loop0_mediump: `value *= 1.9`, one `FMA.v2f16 r2,
     * r2^, u3.w0, 0x0.neg` per pass) */
    if op == Alu::Fmul && !vs.exact_build {
        let cprod = |v: Val| {
            matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize],
                NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, src: [Val::Const(_), ..] | [_, Val::Const(_), _], .. }))
        };
        /* the whole vector's lanes: one with a lane that is no such
         * product is a vector built of them, which no rule sees through
         * (deqp_vscprod_degrees_mediump_vec3's `color.xyz = res`) */
        if (0..2).any(|k| (0..width).all(|i| konst(x[k][i]) && cprod(x[1 - k][i]))) {
            return Err(MaliError::ArithConstant);
        }
    }
    if let Some(k) = vs_identity16(op, &x, width) {
        out[..width].copy_from_slice(&x[1 - k][..width]);
        vs.note_user(Prod::Identity);
        return Ok(());
    }
    if vs_alu16_by_source(vs, op, &x, width, out)? {
        return Ok(());
    }
    for k in (0..width).step_by(2) {
        let (p, q) = (x[0][k], x[0][k + 1]);
        let (c, d) = (x[1][k], x[1][k + 1]);
        let crossed = op == Alu::Fmul && vs_crossed_pair(m, s, &x, k, at);
        match (p, q, c, d) {
            (Val::Const(p), Val::Const(q), Val::Const(c), Val::Const(d)) => {
                out[k] = Val::Const(fold16(a, p, c)?);
                out[k + 1] = Val::Const(fold16(a, q, d)?);
                vs.note_user(Prod::Folded);
            }
            /* `fmul(a, 1.0)` is `a` (nir_opt_algebraic.py), on the pair
             * `nir_lower_alu_width` cut (gm2_texvert_4: `t * vec4(0.5, 1.0,
             * 1.0, 1.0)` leaves z and w the texels themselves) */
            (Val::Lane(..), Val::Lane(..), Val::Const(a), Val::Const(b))
                if a == F32_ONE && b == F32_ONE && op == Alu::Fmul =>
            {
                out[k] = p;
                out[k + 1] = q;
                vs.note_user(Prod::Identity);
            }
            /* a pair `nir_lower_alu_width` cuts into its lanes and
             * nothing joins again before the late fusion
             * ([`vs_crossed_pair`]): a one-lane product a lane, in the
             * source's operand order, which the sum reading the pair
             * reads as a `vec2` and so stays an `fadd` (fmafuse_vs_q's
             * `FMA.v2f16 r0, 0x40000000.neg.h11, r0^.h00, 0x0.neg`, `FMA.v2f16
             * r1, u5.w1, r1^.h00, 0x0.neg`, `MKVEC.v2i16 r0, r0^.h0,
             * r1^.h0`, then `FADD_IMM.v2f16 r0, r0^, #0x38003800`) */
            _ if crossed => {
                for i in [k, k + 1] {
                    let mut src = [x[0][i], x[1][i], u];
                    for v in &mut src[..2] {
                        if let Val::Const(c) = *v {
                            *v = Val::Const(half(c)?);
                        }
                    }
                    out[i] = Val::Lane(vs_node16w(vs, op, src, 1)?, 0);
                }
            }
            _ => {
                let v = vs_vec16(vs, p, q)?;
                let kk = match (c, d) {
                    (Val::Const(a), Val::Const(b)) if a == b => Val::Const(half(a)?),
                    /* two constants: one word, the halves in lane order
                     * (gm2_texvert_4's `FMA.v2f16 r0, r0^, u6.w0, 0x0.neg`,
                     * u6.w0 = 0x3C003800 for (0.5, 1.0)); a high half of 0
                     * would read as one half in both, which has no
                     * reference */
                    (Val::Const(a), Val::Const(b)) if half(b)? != 0 => Val::Const(half(a)? | (half(b)? << 16)),
                    (Val::Const(_), _) | (_, Val::Const(_)) => return Err(MaliError::Fp16Inexact),
                    _ => vs_vec16(vs, c, d)?,
                };
                let n = vs_node16(vs, op, [v, kk, u])?;
                out[k] = Val::Lane(n, 0);
                out[k + 1] = Val::Lane(n, 1);
            }
        }
    }
    Ok(())
}

/// The aligned lane pair `k` of a mediump vertex product ([`vs_alu16`])
/// is cut into its lanes and stays cut through the late fusion
/// (nir_opt_algebraic.py:3816-3820), as conditionals.fragment.2's is in
/// the fragment walk (nir_fs.rs `Fs::unfused`). GLSL packs a vector
/// constructor's constant arguments into one `ir_constant` in lane order
/// (ast_function.cpp `emit_inline_vector_constructor`), so `vec4(z, c0,
/// c1, c2)` of `const` floats is `vec4(z, k.x, k.y, k.z)`; after
/// `nir_opt_copy_prop` the z,w pair reads `k.yz`, a swizzle across two
/// 16-bit pairs, and `nir_lower_alu_width` cuts the product into two
/// one-lane products (`alu_is_swizzled_in_bounds`, nir_lower_alu_width.c:
/// 72-86), each folded with its constant. `nir_opt_vectorize` joins two
/// such lanes only when the other operand's lanes are one value's (a
/// texture result, measured on the shim but not pinned, as that shader
/// differs from Mesa elsewhere: `vec4(c0, t.x, c1, c2) * t + 0.5` keeps
/// `FMA.v2f16 r0, u6.w1, r1^, 0x38000000.h11`, `(-2.0, 9.0)` one word,
/// and the walk's fusion stands for it); two values'
/// lanes, as two narrowed sums are, stay apart, and the sum that reads
/// them is `fadd(vec2(fmul, fmul), c)`, which the fusion does not match.
/// Traced pass by pass on Mesa 26.2.1's drm-shim (`NIR_DEBUG=print_vs`):
/// `fmul %8 (-2.0), %5` and `fmul %9 (9.0), %6` up to the end
/// (fmafuse_vs_q, _r, _s). True when one side's two lanes are constants
/// of such a constructor that its packing puts in two 16-bit pairs and the
/// other side's two lanes are lanes of two values.
fn vs_crossed_pair(m: &Module<'_>, s: &[ir::Src; 3], x: &[[Val; 4]; 2], k: usize, at: usize) -> bool {
    (0..2).any(|j| {
        if !(matches!(x[j][k], Val::Const(_)) && matches!(x[j][k + 1], Val::Const(_))) {
            return false;
        }
        if !matches!((x[1 - j][k], x[1 - j][k + 1]), (Val::Lane(a, _), Val::Lane(b, _)) if a != b) {
            return false;
        }
        let src = s[j];
        /* a constructor: the front end's unnamed temporary */
        let Some(&IrOp::LoadLocal { local, index: None, .. }) = m.def(src.val) else { return false };
        if !m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()) {
            return false;
        }
        let comps = (m.comps_of(src.val) as usize).min(4);
        let mut konst = [None; 4];
        for (l, kc) in konst.iter_mut().enumerate().take(comps) {
            *kc = vs_glsl_constant(m, src.val, l, at, 0);
        }
        /* with no computed lane the constant is the constructor itself,
         * its pairs in bounds */
        if !konst[..comps].contains(&Some(false)) {
            return false;
        }
        let (a, b) = (src.swizzle[k] as usize & 3, src.swizzle[k + 1] as usize & 3);
        if a >= comps || b >= comps || konst[a] != Some(true) || konst[b] != Some(true) {
            return false;
        }
        /* each lane's place in the packed constant: the constant lanes
         * before it */
        let place = |l: usize| konst[..l].iter().try_fold(0usize, |n, c| c.map(|t| n + usize::from(t)));
        matches!((place(a), place(b)), (Some(pa), Some(pb)) if pa / 2 != pb / 2)
    })
}

/// Lane `lane` of IR value `v`, read before instruction `at`, is a constant
/// expression of GLSL (a literal, a `const` variable, an operation on
/// those), which a vector constructor packs with its other constant
/// arguments ([`vs_crossed_pair`]): `Some(true)`; `Some(false)` for any
/// other value, `None` where the IR does not tell. The vertex walk's
/// reading of nir_fs.rs `glsl_constant`: the IR keeps no `const`
/// qualifier, and the front end stores a `const` that folds at full width
/// ([`Prec::High`], precision.rs). In a mediump product, the only caller's
/// case, a highp float variable read is such a `const`: any other highp
/// operand would make the product highp. A mediump float variable is no
/// constant expression.
fn vs_glsl_constant(m: &Module<'_>, v: ValueId, lane: usize, at: usize, depth: u8) -> Option<bool> {
    if depth > 8 {
        return None;
    }
    match *m.def(v)? {
        IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_) => Some(true),
        IrOp::Alu(op, s) => {
            let mut all = Some(true);
            for x in &s[..super::nir_fs::ir_arity(op)] {
                match vs_glsl_constant(m, x.val, x.swizzle[lane] as usize & 3, at, depth + 1) {
                    Some(true) => {}
                    Some(false) => return Some(false),
                    None => all = None,
                }
            }
            all
        }
        IrOp::LoadLocal { local, index: None, .. } => {
            let decl = m.locals.get(local.0 as usize)?;
            if decl.name.is_empty() {
                /* a constructor's temporary: the store of this lane */
                for o in m.instrs[..at.min(v.0 as usize)].iter().rev() {
                    if let IrOp::StoreLocal { local: l, index: None, src, write_mask } = *o {
                        if l == local && write_mask >> lane & 1 != 0 {
                            return vs_glsl_constant(m, src.val, src.swizzle[lane] as usize & 3, at, depth + 1);
                        }
                    }
                }
                return None;
            }
            match (decl.ty.scalar, m.local_prec_of(local)) {
                (ir::ScalarType::F32, Prec::Medium) => Some(false),
                (ir::ScalarType::F32, Prec::High) => Some(true),
                _ => None,
            }
        }
        IrOp::LoadLocal { .. } => None,
        _ => Some(false),
    }
}

/// [`vs_alu16`] of a vec3 or vec4 whose lanes are the halves of carried
/// 16-bit values (a kept loop's pairs and a vec3's lone half,
/// [`vs_kept_begin`]) under a swizzle that crosses them, against one
/// constant: `nir_lower_alu_width` cuts an aligned pair whose two lanes are
/// not one two-lane value's into its lanes (`alu_is_swizzled_in_bounds`),
/// and `nir_opt_vectorize` joins two lanes of one value, the joined
/// operation where the earlier one stood, a lane alone its own 16-bit
/// operation (deqp_vsloop4_idx_vec4_dl_static's `coords.yzwx * 0.5`: Mesa's
/// NIR `fmul %9.yx`, then `fmul %10` of z, w; _vec3_dl_direct's
/// `coords.yzx`: `fmul %10.yx`, then z alone `fmul %11`). False for any other
/// operation, which [`vs_alu16`] builds by aligned pairs.
fn vs_alu16_by_source(
    vs: &mut Nir<'_>,
    op: Alu,
    x: &[[Val; 4]; 2],
    width: usize,
    out: &mut [Val; 4],
) -> Result<bool, MaliError> {
    let u = Val::Undef;
    if width < 3 {
        return Ok(false);
    }
    let Val::Const(c) = x[1][0] else { return Ok(false) };
    if (0..width).any(|i| x[1][i] != Val::Const(c)) {
        return Ok(false);
    }
    let mut node = [0u16; 4];
    for i in 0..width {
        match x[0][i] {
            Val::Lane(n, _) if vs_is_f16(vs, x[0][i]) && matches!(vs.nodes[n as usize].kind, Kind::Phi) => node[i] = n,
            _ => return Ok(false),
        }
    }
    /* only a swizzle that crosses: an aligned pair of two values' lanes */
    let crossed = (0..width / 2).any(|k| node[2 * k] != node[2 * k + 1] || x[0][2 * k] != Val::Lane(node[2 * k], 0));
    if !crossed {
        return Ok(false);
    }
    let kk = Val::Const(half(c)?);
    let mut done = [false; 4];
    for i in 0..width {
        if done[i] {
            continue;
        }
        /* the later lane of the same value joins lane `i`, the joined
         * operation where the earlier one stood (Mesa's NIR of
         * deqp_vsloop4_idx_vec4_dl_static: `fmul %9.yx` before `fmul %10`) */
        match (i + 1..width).find(|&j| node[j] == node[i]) {
            Some(j) => {
                let v = vs_vec16(vs, x[0][i], x[0][j])?;
                let n = vs_node16(vs, op, [v, kk, u])?;
                out[i] = Val::Lane(n, 0);
                out[j] = Val::Lane(n, 1);
                done[j] = true;
            }
            None => {
                let n = vs_node16w(vs, op, [x[0][i], kk, u], 1)?;
                out[i] = Val::Lane(n, 0);
            }
        }
        done[i] = true;
    }
    Ok(done[..width].iter().all(|&d| d))
}

/// The front end's run-time lane read of an fp16 vector (`lower.rs`
/// `vector_lane_select`: `bcsel(i == 0, v.x, bcsel(i == 1, v.y, ..))`,
/// whose outermost select this is: `c` the compare with 0, `t` lane 0, `e`
/// the rest of the chain) as Mesa's `nir_vector_extract` builds it,
/// `_nir_select_from_array_helper`'s bisection of the index with `ilt`
/// (nir_builder.c), the upper half first: deqp_vsloop4_idx_vec3_dl_dynsub's
/// `tmp[ui_zero]`, `ICMP_OR.s32.lt.m1 r1, u5.w1, 0x3020100.b2, r0` and
/// `MUX.v2i16 r1, r3.h00, r2.h11, r1^.h00`, then the compare with 1 and
/// `MUX.v2i16 r1, r1^.h00, r2.h00, r4^.h00`. None for any other select.
fn vs_bisect16(vs: &mut Nir<'_>, c: Val, t: Val, e: Val) -> Result<Option<Val>, MaliError> {
    let eq = |vs: &Nir<'_>, c: Val| match c {
        Val::Lane(n, 0) => match vs.nodes[n as usize] {
            NirNode {
                kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)),
                src: [i, Val::Const(k), Val::Undef],
                bits: 32,
                width: 1,
            } => Some((i, k)),
            _ => None,
        },
        _ => None,
    };
    let Some((i, 0)) = eq(vs, c) else { return Ok(None) };
    if matches!(i, Val::Const(_)) {
        return Ok(None);
    }
    let mut lanes = [Val::Undef; 4];
    lanes[0] = t;
    let mut n = 1;
    let mut rest = e;
    loop {
        let next = match rest {
            Val::Lane(m, 0) => match vs.nodes[m as usize] {
                NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, t, e], bits: 16, width: 1 } => match eq(vs, c) {
                    Some((j, k)) if j == i && k as usize == n => Some((t, e)),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        match next {
            Some((t, e)) if n < 3 => {
                lanes[n] = t;
                n += 1;
                rest = e;
            }
            _ => break,
        }
    }
    lanes[n] = rest;
    n += 1;
    /* lanes 0 .. n - 1 of one vector: its pairs' halves in order (a kept
     * loop's carried pairs and a vec3's lone half), so no other select
     * (a lane write's `bcsel(i == 0, x, v.x)`) is taken */
    let of_vector = (0..n).all(|j| match lanes[j] {
        Val::Lane(m, c) => {
            let first = if j < 2 { lanes[0] } else { lanes[2] };
            vs_is_f16(vs, lanes[j])
                && usize::from(c) == j % 2
                && matches!(first, Val::Lane(f, 0) if f == m)
                && (j % 2 == 0 || vs.nodes[m as usize].width == 2)
        }
        _ => false,
    });
    if n < 2 || !of_vector || (n > 2 && lanes[2] == lanes[0]) {
        return Ok(None);
    }
    fn half(vs: &mut Nir<'_>, i: Val, lanes: &[Val], start: usize, end: usize) -> Result<Val, MaliError> {
        if end - start == 1 {
            return Ok(lanes[start]);
        }
        let mid = start + (end - start) / 2;
        let hi = half(vs, i, lanes, mid, end)?;
        let lo = half(vs, i, lanes, start, mid)?;
        let c = vs.alu(Alu::Icmp(Cmpf::Lt), i, Val::Const(mid as u32), Val::Undef)?;
        let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, lo, hi], bits: 16, width: 1 };
        Ok(Val::Lane(vs.push_node(nd)?, 0))
    }
    Ok(Some(half(vs, i, &lanes, 0, n)?))
}

/// An fp16 value the vertex walk computed or carried ([`vs_is_f16`]), not
/// an fp16 uniform's lane, whose selects keep their own forms
/// (deqp_t3gap_vsunif_nested_struct_array_dynidx).
fn vs_is_f16_value(vs: &Nir<'_>, v: Val) -> bool {
    vs_is_f16(vs, v)
        && !matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. } | Kind::UniformIdx { .. }))
}

/// The 16-bit form of an operand lane of a mediump operation over fp16
/// uniforms ([`vs_uniform16`]): a 16-bit lane itself, an fp16 uniform's
/// lane under the `f2f32` its load gave it (the lane read at 16 bits, the
/// `f2f32` left to [`dce`]), or with `narrow` a 32-bit attribute lane,
/// narrowed (`f2fmp`, `FADD.f32 r0.h0, r0^, 0x0.neg`). None for any other.
fn vs_lane16(vs: &Nir<'_>, v: Val, narrow: bool) -> Option<Val> {
    if vs_is_f16(vs, v) {
        return Some(v);
    }
    let Val::Lane(n, c) = v else { return None };
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::F2f32), src: [s, ..], .. } if vs_is_f16(vs, s) => Some(s),
        NirNode { kind: Kind::Input { .. }, bits: 32, .. } if narrow => Some(Val::Lane(n, c)),
        /* a struct member's fp32 word under a mediump reader
         * ([`vs_is_member32`]), narrowed where read ([`vs_narrow_uniform`]) */
        NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }
            if narrow || vs.member_f16[n as usize / 64] & (1 << (n % 64)) != 0 =>
        {
            Some(Val::Lane(n, c))
        }
        _ => None,
    }
}

/// Lane `c` of the 32-bit uniform load `n` (a struct member's fp32 word,
/// [`vs_is_member32`]) narrowed for a 16-bit reader: the word's own
/// one-lane `f2f16` (`f2fmp` where lower_precision reads the member at its
/// mediump precision, `FADD.f32 r.h0, u.w, 0x0.neg`), CSE'd; two of one
/// joined load's aligned word pair are joined later ([`pair_narrowings`]:
/// deqp_unitype_vsapi_struct's `(m0, m1.x)`, `(m1.y, m1.z)`).
fn vs_narrow_uniform(vs: &mut Nir<'_>, n: u16, c: u8) -> Result<Val, MaliError> {
    let u = Val::Undef;
    Ok(Val::Lane(vs_node16w(vs, Alu::F2f16, [Val::Lane(n, c), u, u], 1)?, 0))
}

/// Lane `c` of a struct member's fp32 words `n` read at 16 bits as Mesa's
/// NIR holds it: lower_precision's `f2fmp` of the whole member vector,
/// cut into one-word narrowings ([`vs_narrow_uniform`]) that
/// [`pair_narrowings`] joins by the block's words, and the member's 16-bit
/// vector rebuilt from them (`vec4`, its aligned lane pairs `MKVEC.v2i16`:
/// deqp_unitype_vsapi_struct's `m1`, narrowed as `(m0, x)`, `(y, z)`, `w`,
/// rebuilt `MKVEC.v2i16 r0, r1.h1, r0^.h0` of `x, y`). A pair the joins
/// leave whole is no `MKVEC` ([`pair_narrowings`] reads it through).
fn vs_member_lane16(vs: &mut Nir<'_>, n: u16, c: u8) -> Result<Val, MaliError> {
    let Kind::Uniform { comps, .. } = vs.nodes[n as usize].kind else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let lo = c & !1;
    if lo + 1 >= comps {
        return vs_narrow_uniform(vs, n, c);
    }
    let a = vs_narrow_uniform(vs, n, lo)?;
    let b = vs_narrow_uniform(vs, n, lo + 1)?;
    let id = vs_node16(vs, Alu::Vec2, [a, b, Val::Undef])?;
    Ok(Val::Lane(id, c - lo))
}

/// [`vs_lane16`]'s 32-bit lane `l` narrowed: an attribute's through the
/// whole vector's narrowing ([`vs_narrow_input`]); a uniform word alone
/// ([`vs_narrow_uniform`]), or with `local` (read through a mediump local
/// that holds the member) as a lane of the member's rebuilt 16-bit vector
/// ([`vs_member_lane16`]).
fn vs_narrow32(vs: &mut Nir<'_>, l: Val, local: bool) -> Result<Val, MaliError> {
    let Val::Lane(n, c) = l else { return Err(MaliError::Defect(Defect::IrIndex)) };
    match vs.nodes[n as usize].kind {
        Kind::Uniform { .. } if local => vs_member_lane16(vs, n, c),
        Kind::Uniform { .. } => vs_narrow_uniform(vs, n, c),
        _ => vs_narrow_input(vs, n, c),
    }
}

/// Source `s` is a load of a local: lower_precision narrows a member
/// copied whole into a mediump variable (an inlined function's parameter,
/// deqp_unitype_vsapi_struct's `compare_vec4(u_var.m1, ..)`) at the copy,
/// the whole vector, where a swizzled read of the member itself
/// (deqp_unif2_arr_struct_array's `s[0].b[1].b[0].x`) narrows the lanes it
/// reads.
fn vs_local_read(m: &Module<'_>, s: ir::Src) -> bool {
    matches!(m.def(s.val), Some(IrOp::LoadLocal { .. }))
}

/// The lane `v` is a 32-bit uniform word read by a mediump operand
/// (`narrow`): a struct member's, which Mesa's block keeps fp32 while
/// lower_precision gives the read the member's own precision
/// (lower_precision.cpp:362-370), so a mediump expression narrows the word
/// where it reads it (`f2fmp`; deqp_unif2_arr_struct_array: `FADD.f32 r0.h0,
/// u7.w1, 0x0.neg`, two words of one load `V2F32_TO_V2F16`). A plain
/// mediump float uniform is fp16 in the block ([`fp16_uniform`]), so a
/// 32-bit float word under a mediump operand is a member's. A member the
/// struct declares mediump is narrowed whatever class the front end gave
/// the read (`compare_float(u_var[0].m0, -4.60)`: the argument is the
/// member's load itself, classed High, and Mesa's `f2fmp` stands where the
/// mediump parameter takes it; deqp_intvalvs_fv_sia6: `V2F32_TO_V2F16 r0,
/// u5.w1, r0^` of `m0` and `m1.x`).
pub(super) fn vs_is_member32(vs: &Nir<'_>, v: Val, narrow: bool) -> bool {
    matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. })
        && (narrow || vs.member_f16[n as usize / 64] & (1 << (n % 64)) != 0))
}

/// The lane is an fp16 uniform's ([`Kind::Uniform`] at 16 bits, or an
/// fp16 array element read at a run-time index, [`uniform_idx16`], or a
/// mediump matrix member's narrowed words, [`vs_is_member16`]), read
/// through its `f2f32` or not.
fn vs_is_uniform16(vs: &Nir<'_>, v: Val) -> bool {
    matches!(vs_lane16(vs, v, false), Some(Val::Lane(n, _))
        if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. } | Kind::UniformIdx { .. }, bits: 16, .. })
            || vs_is_member16(vs, n))
}

/// Node `n` is the `f2f16` of a struct's mediump matrix member's fp32
/// words (the walk's `LoadUniform` arm, [`member16`]): one or two lanes of
/// a 32-bit uniform load.
fn vs_is_member16(vs: &Nir<'_>, n: u16) -> bool {
    let nd = vs.nodes[n as usize];
    nd.kind == Kind::Alu(Alu::F2f16)
        && nd.bits == 16
        && matches!(nd.src[0], Val::Lane(x, _)
            if matches!(vs.nodes[x as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }))
}

/// IR value `v` (a highp matrix array's column) reaches mediump operations
/// only, through locals that copy it whole (the parameters dEQP's
/// `compare_mat4` and `compare_vec4` inline to): every reader is a store
/// of it whole into a local that nothing else writes, every load of that
/// local is such a value in turn, and every operation at the end of
/// those copies is classed mediump. Mesa narrows the column where it is
/// passed to the mediump parameter (lower_precision's `f2fmp`), a pair of
/// words at a time.
fn vs_copied_to_medium(vs: &Nir<'_>, m: &Module<'_>, v: ValueId) -> Result<bool, MaliError> {
    fn walk(vs: &Nir<'_>, m: &Module<'_>, v: ValueId, depth: u8) -> Result<bool, MaliError> {
        if depth > 4 {
            return Ok(false);
        }
        let mut readers = 0;
        for (j, op) in m.instrs.iter().enumerate() {
            let mut hit = false;
            op.for_each_src(|x| hit |= x.val == v);
            if !hit {
                continue;
            }
            readers += 1;
            let local = match *op {
                IrOp::StoreLocal { local, index: None, write_mask: 15, .. } if depth < 4 => local,
                IrOp::Alu(..) if depth > 0 && vs_class_of(vs, m, ValueId(j as u32))? == Prec::Medium => continue,
                _ => return Ok(false),
            };
            let mut loads = 0;
            for (i, o) in m.instrs.iter().enumerate() {
                match *o {
                    IrOp::LoadLocal { local: l, index: None, .. } if l == local => {
                        loads += 1;
                        if !walk(vs, m, ValueId(i as u32), depth + 1)? {
                            return Ok(false);
                        }
                    }
                    IrOp::LoadLocal { local: l, .. } | IrOp::StoreLocal { local: l, .. } if l == local && i != j => {
                        return Ok(false)
                    }
                    _ => {}
                }
            }
            if loads == 0 {
                return Ok(false);
            }
        }
        Ok(readers > 0)
    }
    walk(vs, m, v, 0)
}

/// Uniform `u`, read by instruction `id` of the vertex walk, is a struct's
/// mediump or lowp `mat2`, `mat3` or `mat4` member, one an array or not:
/// Mesa's block holds it as fp32 words (lower_precision.cpp:1029-1031 asks
/// for a float base type, so a struct keeps its members fp32), and the
/// mediump operations that read it narrow it (`f2fmp`, `V2F32_TO_V2F16` of
/// each aligned pair of a column: deqp_vsuniarr_struct_mat,
/// deqp_vsuarr_init_struct_mat). `fp16` answers for a member by its
/// declaration (mod.rs `compile_stage`).
fn member16(u: &ir::UniformDecl<'_>, fp16: &dyn Fn(&str) -> bool) -> bool {
    u.name.contains('.') && !u.name.starts_with("gl_") && matrix_cols(u.gl_type).is_some() && fp16(u.name)
}

/// The lanes of an `fmul` / `fadd` / `ffma` that are computed: those up to
/// the first one an operand leaves undefined (a mat3 or mat2 column in the
/// front end's four-lane matrix product, deqp_unitype_vsmat3_mediump).
fn vs_width16(w: &Walk<'_>, s: &[ir::Src; 3], n: usize, width: usize) -> usize {
    (0..width).take_while(|&i| (0..n).all(|k| lane(w, s[k], i) != Val::Undef)).count()
}

/// A `fmul` / `fadd` / `ffma` / `fneg` the front end classed mediump whose
/// operands are an fp16 uniform's lanes, mediump attributes' lanes, 16-bit
/// lanes and constants, one at least an fp16 uniform's, or 16-bit lanes and
/// constants alone at a width [`vs_pairs16`] does not take (an odd one):
/// Mesa computes it at 16 bits (lower_precision with `fp16_const_buffers`
/// keeps the uniform fp16 and narrows the attribute where the expression
/// reads it), [`vs_alu16u`].
fn vs_uniform16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<bool, MaliError> {
    let n = super::nir_fs::ir_arity(a);
    let wd = vs_width16(w, s, n, width);
    let (mut uni, mut half, mut any) = (false, true, false);
    for k in 0..n {
        let narrow = vs_class_of(vs, m, s[k].val)? == Prec::Medium;
        for i in 0..wd {
            let v = lane(w, s[k], i);
            match v {
                Val::Const(_) => {}
                /* a mediump struct member's fp32 word, narrowed where read */
                v if vs_is_member32(vs, v, narrow) => {
                    uni = true;
                    half = false;
                    any = true;
                }
                v if vs_lane16(vs, v, narrow).is_some() => {
                    /* an fp16 vertex look-up's texel under the `f2f32` the
                     * walk reads it through is fp16 like a uniform's lane
                     * (deqp_texmisc_tv_2d_compare's `texel.y - 0.12`) */
                    let tex = matches!(vs_lane16(vs, v, false), Some(Val::Lane(t, _)) if vs_is_tex16(vs, t));
                    uni |= vs_is_uniform16(vs, v) || tex;
                    half &= vs_is_f16(vs, v);
                    any = true;
                }
                _ => return Ok(false),
            }
        }
        /* a pair of an fp16 uniform's lanes is its first word or one of
         * its first two lanes twice ([`vs_pair16`]); a later word (a vec4's
         * or a mat4 column's z and w) has no form here and keeps the fp32
         * walk (deqp_misc_spill_*'s `u_in0 * u_in1` of two mat4) */
        for c in (0..wd.saturating_sub(1)).step_by(2) {
            let (p, q) = (lane(w, s[k], c), lane(w, s[k], c + 1));
            if !vs_is_uniform16(vs, p) && !vs_is_uniform16(vs, q) {
                continue;
            }
            let drawn = matches!((vs_lane16(vs, p, false), vs_lane16(vs, q, false)),
                (Some(Val::Lane(a, i)), Some(Val::Lane(b, j))) if a == b && i % 2 == 0 && (j == i + 1 || i == j)
                    || a == b && i == j);
            if !drawn {
                return Ok(false);
            }
        }
    }
    /* an attribute matrix's product with an attribute vector: the
     * attributes narrowed where the product reads them */
    let attr_mat = any && is_attr_vec_mat_term(m, a, s);
    Ok(wd > 0 && (uni || (half && any) || attr_mat))
}

/// The class of value `v` for a reader of precision (ir.rs `Prec`): a
/// value of no known class is refused ([`MaliError::PrecisionUnknown`]),
/// never read as "not Medium" and built at 32 bits.
pub(super) fn class_of(m: &Module<'_>, v: ValueId) -> Result<Prec, MaliError> {
    match m.prec_of(v) {
        Prec::Unknown => Err(MaliError::PrecisionUnknown),
        p => Ok(p),
    }
}

/// [`class_of`] for the vertex walk: a value no output reads
/// ([`Nir::ir_dead`]) and of no known class is read as High. What is built
/// for it is removed by [`dce`], so its width decides nothing, and Mesa
/// removes it too (deqp_constrnd_atan_zero_lanes_vs: `acos(atan(v_color))`
/// of a constant, stored to a local the shader overwrites). A live value of
/// no known class is still refused.
fn vs_class_of(vs: &Nir<'_>, m: &Module<'_>, v: ValueId) -> Result<Prec, MaliError> {
    match m.prec_of(v) {
        Prec::Unknown if vs.ir_dead.get(v.0 as usize).copied().unwrap_or(false) => Ok(Prec::High),
        _ => class_of(m, v),
    }
}

/// [`class_of`] of local `l`'s storage.
pub(super) fn local_class_of(m: &Module<'_>, l: ir::LocalId) -> Result<Prec, MaliError> {
    match m.local_prec_of(l) {
        Prec::Unknown => Err(MaliError::PrecisionUnknown),
        p => Ok(p),
    }
}

/// Source `s` is mediump: a mediump value, or a load of a mediump local
/// (`in0 = a_in0.wy` of a `mediump vec2`, whose load the front end leaves
/// unclassed).
fn medium_src(vs: &Nir<'_>, m: &Module<'_>, s: ir::Src) -> Result<bool, MaliError> {
    if vs_class_of(vs, m, s.val)? == Prec::Medium {
        return Ok(true);
    }
    match m.def(s.val) {
        Some(IrOp::LoadLocal { local, .. }) => Ok(local_class_of(m, *local)? == Prec::Medium),
        _ => Ok(false),
    }
}

/// An `abs` the front end classed mediump whose computed lanes are 16-bit
/// lanes or, through a mediump source, 32-bit attribute lanes: Mesa
/// computes it at 16 bits ([`vs_fabs16`]).
fn vs_abs16(vs: &Nir<'_>, m: &Module<'_>, w: &Walk<'_>, s: &[ir::Src; 3], width: usize) -> Result<bool, MaliError> {
    let narrow = medium_src(vs, m, s[0])?;
    let wd = vs_width16(w, s, 1, width);
    Ok(wd > 0 && (0..wd).all(|i| vs_lane16(vs, lane(w, s[0], i), narrow).is_some()))
}

/// [`vs_abs16`]'s `abs` as Mesa's NIR holds it: each lane narrowed alone
/// (`f2f16`, `FADD.f32 r0.h0, r3^, 0x0.neg`) and its `fabs` an operation of
/// one 16-bit lane, which the back end makes `FADD.v2f16 r0, r0^.abs.h00,
/// 0x0.neg` (deqp_varylink_op_abs_vec2: `abs(a_in0.wy)`, lane x then lane y,
/// each before the pair of the colour that reads it). CSE'd.
fn vs_fabs16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let narrow = medium_src(vs, m, s[0])?;
    let wd = vs_width16(w, s, 1, width);
    for (i, o) in out.iter_mut().enumerate().take(wd) {
        let x = match vs_lane16(vs, lane(w, s[0], i), narrow).ok_or(MaliError::Defect(Defect::IrIndex))? {
            l if vs_is_f16(vs, l) => l,
            l @ Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }) => {
                vs_narrow32(vs, l, vs_local_read(m, s[0]))?
            }
            l @ Val::Lane(..) => {
                let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [l, u, u], bits: 16, width: 1 };
                match vs.nodes[..vs.n].iter().position(|y| *y == nd) {
                    Some(k) => Val::Lane(k as u16, 0),
                    None => Val::Lane(vs.push_node(nd)?, 0),
                }
            }
            _ => return Err(MaliError::Defect(Defect::IrIndex)),
        };
        let nd = NirNode { kind: Kind::Alu(Alu::Fabs), src: [x, u, u], bits: 16, width: 1 };
        let id = match vs.nodes[..vs.n].iter().position(|y| *y == nd) {
            Some(k) => k as u16,
            None => vs.push_node(nd)?,
        };
        *o = Val::Lane(id, 0);
    }
    Ok(())
}

/// A mediump product of a vec3 or vec4 local's lanes, every one a lane of
/// one float attribute's 32-bit load through a mediump source, and one
/// constant in every lane (`degrees(in0)` of `mediump vec3 in0 =
/// a_in0.zxy`; `value *= 1.9` of `mediump vec4 value = a_input`): the side
/// of the constant. Mesa computes it at 16 bits ([`vs_fmul16_input`]). The
/// two-, three- and four-lane forms have a reference
/// (deqp_cfold3_op_degrees_vec2, deqp_vscprod_degrees_mediump_vec3,
/// deqp_vscprod_inv_loop0_mediump); None for any other, which keeps its
/// walk.
fn vs_fmul16_input_ok(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<Option<usize>, MaliError> {
    for k in 0..2 {
        let wd = vs_width16(w, s, 2, width);
        let Val::Const(c) = lane(w, s[k], 0) else { continue };
        if !(2..=4).contains(&wd) || !(0..wd).all(|i| lane(w, s[k], i) == Val::Const(c)) || half(c).is_err() {
            continue;
        }
        let load = |i: usize| match lane(w, s[1 - k], i) {
            Val::Lane(n, _) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) => {
                Some(n)
            }
            _ => None,
        };
        let distinct = (0..wd).all(|i| (0..i).all(|j| lane(w, s[1 - k], i) != lane(w, s[1 - k], j)));
        /* the attribute itself is mediump or lowp: the lanes of a highp
         * one a mediump local copies (`mediump vec3 coords =
         * vec3(a_coords)`, deqp_vscprod_idx_tmp_vec3_dynwrite) have no
         * byte-equal reference */
        let declared = load(0).is_some_and(|n| match vs.nodes[n as usize].kind {
            Kind::Input { loc, .. } => m.instrs.iter().enumerate().any(|(i, op)| {
                matches!(op, IrOp::LoadInput { slot: IoSlot::Attrib(l), .. } if *l == loc)
                    && m.prec_of(ValueId(i as u32)) == Prec::Medium
            }),
            _ => false,
        });
        if declared && (0..wd).all(|i| load(i) == load(0)) && distinct && medium_src(vs, m, s[1 - k])? {
            return Ok(Some(k));
        }
    }
    Ok(None)
}

/// [`vs_fmul16_input_ok`]'s product as Mesa's NIR holds it: lower_precision
/// narrows the attribute's vector (`f2fmp`, cut into the load's aligned
/// lane pairs of the lanes read: `V2F32_TO_V2F16 r0, r0^, r1^` and
/// `FADD.f32 r1.h0, r2^, 0x0.neg`), `nir_lower_alu_width` cuts the product
/// into its lanes and `nir_opt_vectorize` joins the two of one narrowed
/// pair (`FMA.v2f16 r0, r0^, u5.w1, 0x0.neg`), the third a one-lane
/// operation (`FMA.v2f16 r1, r1^.h00, u5.w1, 0x0.neg`). The value first, as
/// the built-in writes it. CSE'd.
fn vs_fmul16_input(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    k: usize,
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let wd = vs_width16(w, s, 2, width);
    let Val::Const(c) = lane(w, s[k], 0) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let c = Val::Const(half(c)?);
    /* the narrowings first, where the local's assignment stands: both
     * lanes of an aligned pair of the load read here, or a pair narrowed
     * before (deqp_vscprod_inv_loop0_mediump's `a_input.xyz * 0.1` after
     * `value = a_input`: z is the low half of the pair z, w), as one
     * two-lane node; any other lane alone */
    let pair_of = |n: u16, l: u8| NirNode {
        kind: Kind::Alu(Alu::F2f16),
        src: [Val::Lane(n, l & !1), Val::Lane(n, l | 1), u],
        bits: 16,
        width: 2,
    };
    let mut x = [u; 4];
    let mut whole = [false; 4];
    for (i, xi) in x.iter_mut().enumerate().take(wd) {
        let Val::Lane(n, l) = lane(w, s[1 - k], i) else { return Err(MaliError::Defect(Defect::IrIndex)) };
        whole[i] = (0..wd).any(|j| matches!(lane(w, s[1 - k], j), Val::Lane(n2, l2) if n2 == n && l2 == l ^ 1));
        let made = vs.nodes[..vs.n].iter().position(|y| *y == pair_of(n, l));
        *xi = match (whole[i], made) {
            (_, Some(f)) => Val::Lane(f as u16, l & 1),
            (true, None) => Val::Lane(vs.push_node(pair_of(n, l))?, l & 1),
            (false, None) => Val::Lane(vs_node16w(vs, Alu::F2f16, [Val::Lane(n, l), u, u], 1)?, 0),
        };
    }
    for (i, o) in out.iter_mut().enumerate().take(wd) {
        let Val::Lane(f, h) = x[i] else { return Err(MaliError::Defect(Defect::IrIndex)) };
        *o = if whole[i] {
            Val::Lane(vs_node16w(vs, Alu::Fmul, [Val::Lane(f, 0), c, u], 2)?, h)
        } else {
            Val::Lane(vs_node16w(vs, Alu::Fmul, [x[i], c, u], 1)?, 0)
        };
    }
    Ok(())
}

/// The operands of a mediump scalar sum `v` that Mesa computes at 16 bits
/// before an `int()`: lane `c` of the float attribute load `n` (a mediump
/// source, 32 bits) and the fp32 bits of the constant added to it, when
/// every reader of the sum is an `f2i`. lower_precision narrows the
/// attribute (`f2fmp`) and adds at 16 bits, and the conversion reads the
/// fp16 sum: the dEQP loop cases' `mediump int one = int(a_one + 0.5)`
/// (deqp_vsloop2_for_dyn_unconditional_continue: `FADD.f32 r0.h0, r0^,
/// 0x0.neg`, `FADD.v2f16 r0, r0^.h00, 0x38000000.h11`, `F16_TO_S32.rtz r0,
/// r0^.h0`; plan #402 lower-vsloop2). The constant must be exact at fp16.
/// None for any other sum, which keeps the fp32 walk.
fn vs_f2i_sum16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    v: ValueId,
    s: &[ir::Src; 3],
) -> Result<Option<(u16, u8, u32)>, MaliError> {
    let mut readers = 0;
    let mut only = true;
    for op in m.instrs.iter() {
        let f2i = matches!(op, IrOp::Alu(AluOp::F2i, _));
        op.for_each_src(|x| {
            if x.val == v {
                readers += 1;
                only &= f2i;
            }
        });
    }
    if readers == 0 || !only {
        return Ok(None);
    }
    for (a, b) in [(0, 1), (1, 0)] {
        let (Val::Lane(n, c), Val::Const(k)) = (lane(w, s[a], 0), lane(w, s[b], 0)) else { continue };
        if !matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { comps: 1, .. }, bits: 32, .. })
            || !medium_src(vs, m, s[a])?
        {
            continue;
        }
        let f = f32::from_bits(k);
        let h = crate::shaderc::online::mesa_fold::f32_to_f16(f);
        if h == 0 || crate::shaderc::online::mesa_fold::f16_to_f32(h).to_bits() != k {
            continue;
        }
        return Ok(Some((n, c, k)));
    }
    Ok(None)
}

/// The vertex shader stores into a scalar mediump local its own value
/// times a constant (`coords = coords * 0.5`, the dEQP `shaders.indexing`
/// loops: deqp_vscprod_idx_tmp_float_static, deqp_vsconst_mixloop_tmp_array,
/// deqp_idxloc_vs_var_float_dl_s). Each pass of the unrolled loop is a
/// constant times a product with a constant, which Mesa folds at 16 bits
/// (lower_precision narrows the local's tree before nir_opt_algebraic.py:
/// 2406 runs), where the fp32 walk's fold is refused ([`Nir::medium_build`]).
/// Such a shader's scalar mediump products and sums take [`vs_chain16`].
fn vs_chain16_ok(m: &Module<'_>) -> bool {
    m.instrs.iter().any(|op| {
        let IrOp::StoreLocal { local, index: None, src, .. } = op else { return false };
        if local_class_of(m, *local).ok() != Some(Prec::Medium) {
            return false;
        }
        let Some(IrOp::Alu(AluOp::Fmul, s)) = m.def(src.val) else { return false };
        let konst = |x: ir::Src| matches!(m.def(x.val), Some(IrOp::ConstF32(_)));
        let own = |x: ir::Src| {
            matches!(m.def(x.val), Some(IrOp::LoadLocal { local: l, index: None, comps: 1 }) if l == local)
        };
        (konst(s[0]) && own(s[1])) || (own(s[0]) && konst(s[1]))
    })
}

/// The operand lane `v` of a [`vs_chain16`] operation at 16 bits: a 16-bit
/// lane, the `f2f32` of one (a mediump array's element, widened at its
/// store, read back), or a 32-bit attribute lane read through a mediump
/// source, narrowed alone (`FADD.f32 r0.h0, r0^, 0x0.neg`; the load stays
/// one lane, `LD_ATTR_IMM.f32`: [`SCALAR_F2F16`]), CSE'd. A constant is its fp32 bits.
fn vs_chain16_lane(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    if matches!(v, Val::Const(_)) || vs_is_f16(vs, v) {
        return Ok(v);
    }
    let Val::Lane(n, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], .. } if vs_is_f16(vs, x) => Ok(x),
        NirNode { kind: Kind::Input { .. }, bits: 32, .. } => {
            Ok(Val::Lane(vs_node16w(vs, Alu::F2f16, [v, Val::Undef, SCALAR_F2F16], 1)?, 0))
        }
        _ => Err(MaliError::Defect(Defect::IrIndex)),
    }
}

/// The operands of a scalar `fmul` or `fadd` of a [`Nir::chain16`] shader
/// are each a constant fp16 holds, a 16-bit lane, the `f2f32` of one or,
/// through a mediump source, a 32-bit attribute lane ([`vs_chain16_lane`]),
/// one at least not a constant. Any other keeps its walk.
fn vs_chain16_operands(vs: &Nir<'_>, m: &Module<'_>, w: &Walk<'_>, s: &[ir::Src; 3]) -> Result<bool, MaliError> {
    let mut any = false;
    for &sk in &s[..2] {
        let v = lane(w, sk, 0);
        let ok = match v {
            Val::Const(c) => half(c).is_ok(),
            v if vs_is_f16(vs, v) => true,
            Val::Lane(n, _) => match vs.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], .. } => vs_is_f16(vs, x),
                NirNode { kind: Kind::Input { .. }, bits: 32, .. } => medium_src(vs, m, sk)?,
                _ => false,
            },
            _ => false,
        };
        if !ok {
            return Ok(false);
        }
        any |= !matches!(v, Val::Const(_));
    }
    Ok(any)
}

/// [`vs_chain16_operands`]' operation as Mesa's NIR holds it: at 16 bits,
/// one lane. `fadd(a, 0.0)` and `fmul(a, 1.0)` are `a`
/// (nir_opt_algebraic.py), the operand as it was read. A constant times a
/// 16-bit product with a constant is `fmul(fmul(a, c), b)`
/// (nir_opt_algebraic.py:2406, inexact), the constants folded at fp16
/// ([`fold16`]) and the folded one first: the second pass of `coords =
/// coords * 0.5` is `0.25 * coords` (deqp_vscprod_idx_tmp_float_static's
/// `FMA.v2f16 r1, 0x34000000.h11, r0.h00, r1^.h00` once [`fuse`] takes
/// the sum). An invariant output's exact product keeps both. Any other
/// keeps its operands' order, a constant as its fp16 half.
fn vs_chain16(vs: &mut Nir<'_>, a: AluOp, v: [Val; 2]) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
    let unit = if op == Alu::Fmul { F32_ONE } else { F32_ZERO };
    for k in 0..2 {
        if v[k] == Val::Const(unit) && !matches!(v[1 - k], Val::Const(_)) {
            vs.note_user(Prod::Identity);
            return Ok(v[1 - k]);
        }
    }
    let x = [vs_chain16_lane(vs, v[0])?, vs_chain16_lane(vs, v[1])?];
    if op == Alu::Fmul && !vs.exact_build {
        for k in 0..2 {
            let (Val::Const(c), Val::Lane(p, 0)) = (x[k], x[1 - k]) else { continue };
            let inner = match vs.nodes[p as usize] {
                NirNode { kind: Kind::Alu(Alu::Fmul), src: [Val::Const(h), y, Val::Undef], bits: 16, width: 1 }
                | NirNode { kind: Kind::Alu(Alu::Fmul), src: [y, Val::Const(h), Val::Undef], bits: 16, width: 1 }
                    if !matches!(y, Val::Const(_)) =>
                {
                    Some((h, y))
                }
                _ => None,
            };
            let Some((h, y)) = inner else { continue };
            let r = fold16(AluOp::Fmul, c, select::f16_bits(h as u16))?;
            vs.note_user(Prod::Folded);
            return Ok(Val::Lane(vs_node16w(vs, Alu::Fmul, [Val::Const(half(r)?), y, u], 1)?, 0));
        }
    }
    let h = |v: Val| match v {
        Val::Const(c) => half(c).map(Val::Const),
        v => Ok(v),
    };
    Ok(Val::Lane(vs_node16w(vs, op, [h(x[0])?, h(x[1])?, u], 1)?, 0))
}

/// `nir_opt_vectorize` of a [`vs_chain16`] shader: two one-lane fp16
/// products of one value by constants, left unfused, are one two-lane
/// product, the constants one word in lane order, where the later one
/// stood (deqp_idxloc_vs_var_float_dl_s: `var[2]` and `var[3]`, `0.25 *
/// coords` and `0.125 * coords`, are `FMA.v2f16 r0, u5.w1, r0^.h00, 0x0.neg`
/// with u5.w1 = 0x30003400, each lane widened at its store).
fn vectorize_cprod16(vs: &mut Nir<'_>) {
    let part = |vs: &Nir<'_>, id: u16| match vs.nodes[id as usize] {
        NirNode {
            kind: Kind::Alu(Alu::Fmul),
            src: [Val::Const(k), y @ Val::Lane(..), Val::Undef],
            bits: 16,
            width: 1,
        } if k <= 0xffff && vs_is_f16(vs, y) => Some((k, y)),
        _ => None,
    };
    let mut k = 0;
    while k < vs.len {
        let x = vs.order[k];
        k += 1;
        let Some((kx, yx)) = part(vs, x) else { continue };
        let found = (k..vs.len).find(|&j| {
            let y = vs.order[j];
            vs.block[y as usize] == vs.block[x as usize] && part(vs, y).is_some_and(|(ky, yy)| yy == yx && ky != kx)
        });
        let Some(j) = found else { continue };
        let y = vs.order[j];
        let Some((ky, _)) = part(vs, y) else { continue };
        vs.nodes[y as usize] = NirNode {
            kind: Kind::Alu(Alu::Fmul),
            src: [Val::Const(kx | (ky << 16)), yx, Val::Undef],
            bits: 16,
            width: 2,
        };
        for n in 0..vs.n {
            if n == usize::from(y) {
                continue;
            }
            for s in vs.nodes[n].src.iter_mut() {
                match *s {
                    Val::Lane(v, 0) if v == x => *s = Val::Lane(y, 0),
                    Val::Lane(v, 0) if v == y => *s = Val::Lane(y, 1),
                    Val::Pair(v, Swz::H00) if v == x => *s = Val::Pair(y, Swz::H00),
                    Val::Pair(v, Swz::H00) if v == y => *s = Val::Pair(y, Swz::H11),
                    _ => {}
                }
            }
        }
        /* what read the earlier one, and what reads that, stands after
         * the pair, in its order */
        let mut late = [0u64; MAX_NODES / 64];
        late[y as usize / 64] |= 1 << (y % 64);
        let mut to = j;
        let mut i = k;
        while i < to {
            let o = vs.order[i];
            let reads = vs.nodes[o as usize].src.iter().any(
                |s| matches!(*s, Val::Lane(v, _) | Val::Pair(v, _) if late[v as usize / 64] & (1 << (v % 64)) != 0),
            );
            if reads {
                late[o as usize / 64] |= 1 << (o % 64);
                vs.order[i..=to].rotate_left(1);
                to -= 1;
            } else {
                i += 1;
            }
        }
    }
    dce(vs, None);
}

/// A 16-bit node of one lane or two, CSE'd (`nir_opt_cse`).
fn vs_node16w(vs: &mut Nir<'_>, op: Alu, src: [Val; 3], width: u8) -> Result<u16, MaliError> {
    let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(i as u16);
    }
    vs.push_node(nd)
}

/// A mediump `fract` whose operand [`vs_abs16`] takes, as Mesa's NIR holds
/// it (deqp_posvary_fract_{mediump,lowp}_{vec2,vec3}: `res = fract(in0)` of
/// a `mediump vec2 in0 = a_in0.wy` or `vec3 in0 = a_in0.zxy`):
/// `lower_ffract`'s `fadd(a, fneg(ffloor(a)))`
/// on the vector at 16 bits, `a` the attribute's narrowed lanes
/// ([`vs_narrow_input`]). `nir_lower_alu_width` cuts each operation into its
/// aligned lane pairs, a pair whose two lanes are not one two-lane value's
/// (`alu_is_swizzled_in_bounds`) into its lanes, the cut pair's results a
/// `vec2`; `nir_opt_vectorize` then joins two `ffloor`s of one two-lane
/// value's lanes 0 and 1 (`FROUND.v2f16.rtn r3, r0` of `vec3`'s x and y).
/// The `fadd` of a cut pair reads the `ffloor` pair's `vec2` lane by lane
/// (`FADD.v2f16 r1, r1^.h00, r2.neg.h00`, `r0^.h00, r2^.neg.h11`).
fn vs_ffract16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let narrow = medium_src(vs, m, s[0])?;
    let wd = vs_width16(w, s, 1, width);
    let mut x = [u; 4];
    for (i, xi) in x.iter_mut().enumerate().take(wd) {
        *xi = match vs_lane16(vs, lane(w, s[0], i), narrow).ok_or(MaliError::Defect(Defect::IrIndex))? {
            /* a struct member's word: its own narrowing */
            Val::Lane(n, c)
                if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }) && !vs_is_f16(vs, Val::Lane(n, c)) =>
            {
                vs_narrow_uniform(vs, n, c)?
            }
            l => l,
        };
    }
    /* the attribute's lanes narrowed in lane order: an aligned pair both
     * lanes of which are read is one `V2F32_TO_V2F16`
     * ([`vs_narrow_input`]); a pair one lane of which is read is shrunk to
     * that lane (`nir_opt_shrink_vectors`, `FADD.f32 r0.h0, r1^, 0x0.neg`
     * of `a_in0.wy`'s y) */
    let mut read = [0u8; MAX_NODES];
    let mut inputs = [0u16; 4];
    let mut ni = 0;
    for &v in &x[..wd] {
        match v {
            Val::Lane(n, c) if !vs_is_f16(vs, v) => {
                if read[n as usize] == 0 {
                    inputs[ni] = n;
                    ni += 1;
                }
                read[n as usize] |= 1 << c;
            }
            v if vs_is_f16(vs, v) => {}
            _ => return Err(MaliError::Defect(Defect::IrIndex)),
        }
    }
    let mut narrowed = [[u; 4]; 4];
    for (k, &n) in inputs[..ni].iter().enumerate() {
        let mask = read[n as usize];
        for lo in (0..4u8).step_by(2) {
            let pair = mask >> lo & 3;
            if pair == 3 {
                narrowed[k][lo as usize] = vs_narrow_input(vs, n, lo)?;
                narrowed[k][lo as usize + 1] = vs_narrow_input(vs, n, lo + 1)?;
                continue;
            }
            for c in lo..lo + 2 {
                if pair >> (c - lo) & 1 != 0 {
                    let id = vs_node16w(vs, Alu::F2f16, [Val::Lane(n, c), u, u], 1)?;
                    narrowed[k][c as usize] = Val::Lane(id, 0);
                }
            }
        }
    }
    for xi in x[..wd].iter_mut() {
        if let Val::Lane(n, c) = *xi {
            if !vs_is_f16(vs, *xi) {
                let k = inputs[..ni].iter().position(|&i| i == n).ok_or(MaliError::Defect(Defect::IrIndex))?;
                *xi = narrowed[k][c as usize];
            }
        }
    }
    /* a pair of lanes is one two-lane value's lanes 0 and 1 */
    let whole = |vs: &Nir<'_>, p: Val, q: Val| matches!((p, q), (Val::Lane(a, 0), Val::Lane(b, 1)) if a == b && vs.nodes[a as usize].width == 2);
    /* the `ffloor`s: a whole pair one node, a cut pair's lanes alone; a
     * lane alone whose neighbour in its two-lane source is floored alone
     * too is joined with it (`nir_opt_vectorize`) */
    let mut fl = [u; 4];
    let mut cut = [false; 2];
    for k in (0..wd).step_by(2) {
        if k + 1 < wd && whole(vs, x[k], x[k + 1]) {
            let n = vs_node16w(vs, Alu::Ffloor, [x[k], u, u], 2)?;
            fl[k] = Val::Lane(n, 0);
            fl[k + 1] = Val::Lane(n, 1);
        } else {
            cut[k / 2] = k + 1 < wd;
            for i in k..(k + 2).min(wd) {
                fl[i] = u;
            }
        }
    }
    for i in 0..wd {
        if fl[i] != u {
            continue;
        }
        /* the lane's partner: lane 1 of the same two-lane value at another
         * lane of the vector, also cut */
        let partner = (0..wd).find(|&j| {
            j != i
                && fl[j] == u
                && matches!((x[i], x[j]), (Val::Lane(a, 0), Val::Lane(b, 1)) if a == b && vs.nodes[a as usize].width == 2)
        });
        match partner {
            Some(j) => {
                let n = vs_node16w(vs, Alu::Ffloor, [x[i], u, u], 2)?;
                fl[i] = Val::Lane(n, 0);
                fl[j] = Val::Lane(n, 1);
            }
            None => {
                let n = vs_node16w(vs, Alu::Ffloor, [x[i], u, u], 1)?;
                fl[i] = Val::Lane(n, 0);
            }
        }
    }
    /* the `fadd`s, pair by pair as the `ffloor`s were cut */
    for k in (0..wd).step_by(2) {
        if k + 1 < wd && !cut[k / 2] {
            let Val::Lane(f, _) = fl[k] else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let ng = vs_node16w(vs, Alu::Fneg, [Val::Lane(f, 0), u, u], 2)?;
            let n = vs_node16w(vs, Alu::Fadd, [x[k], Val::Lane(ng, 0), u], 2)?;
            out[k] = Val::Lane(n, 0);
            out[k + 1] = Val::Lane(n, 1);
        } else if k + 1 < wd {
            let v = vs_vec16(vs, fl[k], fl[k + 1])?;
            let Val::Lane(vn, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let ng = vs_node16w(vs, Alu::Fneg, [Val::Lane(vn, 0), u, u], 2)?;
            for i in 0..2 {
                let n = vs_node16w(vs, Alu::Fadd, [x[k + i], Val::Lane(ng, i as u8), u], 1)?;
                out[k + i] = Val::Lane(n, 0);
            }
        } else {
            let ng = vs_node16w(vs, Alu::Fneg, [fl[k], u, u], 1)?;
            let n = vs_node16w(vs, Alu::Fadd, [x[k], Val::Lane(ng, 0), u], 1)?;
            out[k] = Val::Lane(n, 0);
        }
    }
    Ok(())
}

/// Lane `c` of attribute load `n` narrowed for a 16-bit reader: the
/// `f2fmp` of the whole vector lower_precision makes at the first read,
/// cut by `nir_lower_alu_width` into its aligned pairs and an odd lane
/// alone, in lane order (deqp_unitype_vsmat3_mediump's `vec3`:
/// `V2F32_TO_V2F16 r0, r0^, r1^` for x and y, then `FADD.f32 r1.h0, r2^,
/// 0x0.neg` for z, both before the first product), CSE'd; the lanes no
/// 16-bit operation reads are left to [`dce`].
fn vs_narrow_input(vs: &mut Nir<'_>, n: u16, c: u8) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let Kind::Input { comps, .. } = vs.nodes[n as usize].kind else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let mut got = Val::Undef;
    for lo in (0..comps).step_by(2) {
        let (src, width) = if lo + 1 < comps {
            ([Val::Lane(n, lo), Val::Lane(n, lo + 1), u], 2)
        } else {
            ([Val::Lane(n, lo), u, u], 1)
        };
        let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src, bits: 16, width };
        let f = match vs.nodes[..vs.n].iter().position(|y| *y == nd) {
            Some(i) => i as u16,
            None => vs.push_node(nd)?,
        };
        if c & !1 == lo {
            got = Val::Lane(f, c - lo);
        }
    }
    Ok(got)
}

/// The third source of an attribute lane's `f2f16` that narrows the lane
/// alone (a compare's scalar operand, `f2f16(a_in0.z)`), not as lane `c` of
/// the whole vector's narrowing: the load is cut at the lane itself, not at
/// the end of its pair ([`shrink`]; deqp_intval_opvs_logical_and's
/// `LD_ATTR_IMM.v3` for `a_in0.z`, `.f32` for `a_in1.x`). The selector reads
/// one source of a one-lane `f2f16`.
const SCALAR_F2F16: Val = Val::Const(1);

/// The lanes of a mediump compare ([`vs_cmp16_ok`]): for each computed lane
/// the operand that is not the constant, and the constant (fp32 bits).
/// `k` is the side of the constant.
fn vs_cmp16_lanes(w: &Walk<'_>, s: &[ir::Src; 3], k: usize, width: usize) -> ([Val; 4], [u32; 4]) {
    let (mut x, mut c) = ([Val::Undef; 4], [0u32; 4]);
    for i in 0..width {
        x[i] = lane(w, s[1 - k], i);
        if let Val::Const(v) = lane(w, s[k], i) {
            c[i] = v;
        }
    }
    (x, c)
}

/// A `<` / `<=` (`flt`, `fge` swapped) of a mediump operand against one
/// constant, every computed lane a mediump attribute's lane on the one side and the constant on the other: lower_precision
/// computes it at 16 bits (`flt(0.0, f2f16(a))`, the constant's half); a
/// compare of two narrowed values is back at 32 bits (`flt(f2f16(a),
/// f2f16(b))` is `flt(a, b)`, nir_opt_algebraic.py;
/// deqp_vs16ref_lt_mediump_float's `FCMP_OR.f32.lt.f1`) and keeps the fp32
/// walk. The side of the constant and the width, or None.
fn vs_cmp16_ok(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<Option<(usize, usize)>, MaliError> {
    if !matches!(a, AluOp::Flt | AluOp::Fle) || width == 0 {
        return Ok(None);
    }
    let wd = vs_width16(w, s, 2, width);
    if wd == 0 {
        return Ok(None);
    }
    let Some(k) = (0..2).find(|&k| (0..wd).all(|i| matches!(lane(w, s[k], i), Val::Const(_)))) else {
        return Ok(None);
    };
    /* a source of no known class is not narrowed (the fp32 walk) */
    let narrow = medium_src(vs, m, s[1 - k]).unwrap_or(false);
    let (x, c) = vs_cmp16_lanes(w, s, k, wd);
    let c0 = c_first(&c[..wd]);
    if c[..wd].iter().any(|&v| v != c0 || half(v).is_err()) {
        return Ok(None);
    }
    /* a 16-bit lane (an fp16 uniform's, an `abs` of one) keeps the walk's
     * other forms: [`vs_cmp_and`] takes dEQP's `compare_float` products of
     * them (deqp_unitype_vsapi_mat2) */
    for &v in &x[..wd] {
        let ok = match v {
            Val::Lane(n, _) => {
                (narrow && matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }))
                    /* one lane of an fp16 uniform, read as it is in the
                     * block (deqp_vsunif_local_cond_assign's `uf_one >
                     * 0.0`: `FCMP_OR.v2f16.lt.m1 r0, 0x0, u6.w1.h00, 0x0`
                     * and the mask's `S16_TO_S32`; lower_precision keeps
                     * the compare of a 16-bit variable at 16 bits) */
                    || (wd == 1 && vs_uniform16_lane(vs, v).is_some())
            }
            _ => false,
        };
        if !ok {
            return Ok(None);
        }
    }
    Ok(Some((k, wd)))
}

/// The 16-bit lane of an fp16 uniform under the `f2f32` its load gave it
/// (`v`), or None.
fn vs_uniform16_lane(vs: &Nir<'_>, v: Val) -> Option<Val> {
    let (Alu::F2f32, [x @ Val::Lane(u, _), ..]) = vs_alu_of(vs, v)? else { return None };
    matches!(vs.nodes[u as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }).then_some(x)
}

/// The first of the constants (all equal, [`vs_cmp16_ok`]).
fn c_first(c: &[u32]) -> u32 {
    c.first().copied().unwrap_or(0)
}

/// [`vs_cmp16_ok`]'s compare as Mesa's NIR holds it: each attribute lane
/// narrowed where the compare reads it, an aligned pair of lanes the
/// compare reads both of in one `V2F32_TO_V2F16` and compared in one
/// two-lane `FCMP_OR.v2f16` (`bi_vectorize_filter`), a lane alone `FADD.f32
/// r.h0, x, -0.0` and its own one-lane compare, the constant's half
/// against it; the result's lanes are the compares' halves, 16-bit masks
/// (deqp_intval_opvs_not_equal_bvec3's `greaterThan(a_in0.zxy, vec3(0.0))`:
/// `V2F32_TO_V2F16 r0, r0^, r1^` of x and y, `FADD.f32 r1.h0, r2^, 0x0.neg`
/// of z, `FCMP_OR.v2f16.lt.m1 r0, 0x0, r0^, 0x0` of the pair and
/// `FCMP_OR.v2f16.lt.m1 r1, 0x0, r1^.h00, 0x0` of z; opvs_logical_and's lone
/// `a_in0.z > 0.0`).
#[allow(clippy::too_many_arguments)]
fn vs_cmp16(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    k: usize,
    wd: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let (x, c) = vs_cmp16_lanes(w, s, k, wd);
    let h = Val::Const(half(c_first(&c[..wd]))?);
    /* `flt(a, b)` as it is, GLSL's `a <= b` `fge(b, a)` (glsl_to_nir.cpp:
     * 2488): the constant's side after the swap */
    let (op, kc) = if a == AluOp::Flt { (Cmpf::Lt, k) } else { (Cmpf::Ge, 1 - k) };
    let srcs = |v: Val| if kc == 0 { [h, v, u] } else { [v, h, u] };
    /* the lanes of each attribute the compare reads */
    let read = |n: u16, l: u8| x[..wd].contains(&Val::Lane(n, l));
    /* the narrowings first, in the attribute's lane order (the `f2fmp` of
     * the vector, cut into its pairs: `V2F32_TO_V2F16` of x and y before
     * z's `FADD.f32 r.h0` whatever the swizzle, opvs_not_equal_bvec3's
     * `a_in0.zxy`) */
    let mut lanes = [(u16::MAX, 0u8); 4];
    for i in 0..wd {
        if let Val::Lane(n, l) = x[i] {
            if matches!(vs.nodes[n as usize].kind, Kind::Input { .. }) {
                lanes[i] = (n, l);
            }
        }
    }
    let mut sorted = lanes;
    sorted[..wd].sort_unstable();
    for &(n, l) in sorted[..wd].iter().filter(|p| p.0 != u16::MAX) {
        let Kind::Input { comps, .. } = vs.nodes[n as usize].kind else {
            return Err(MaliError::Defect(Defect::IrIndex));
        };
        let lo = l & !1;
        if lo + 1 < comps && read(n, lo) && read(n, lo + 1) {
            vs_node16w(vs, Alu::F2f16, [Val::Lane(n, lo), Val::Lane(n, lo + 1), u], 2)?;
        } else {
            vs_node16w(vs, Alu::F2f16, [Val::Lane(n, l), u, SCALAR_F2F16], 1)?;
        }
    }
    for i in 0..wd {
        out[i] = match x[i] {
            v if vs_uniform16_lane(vs, v).is_some() => {
                let lane16 = vs_uniform16_lane(vs, v).ok_or(MaliError::Defect(Defect::IrIndex))?;
                Val::Lane(vs_node16w(vs, Alu::Fcmp(op), srcs(lane16), 1)?, 0)
            }
            Val::Lane(n, l) if matches!(vs.nodes[n as usize].kind, Kind::Input { .. }) => {
                let lo = l & !1;
                let Kind::Input { comps, .. } = vs.nodes[n as usize].kind else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                if lo + 1 < comps && read(n, lo) && read(n, lo + 1) {
                    let f = vs_node16w(vs, Alu::F2f16, [Val::Lane(n, lo), Val::Lane(n, lo + 1), u], 2)?;
                    let cmp = vs_node16w(vs, Alu::Fcmp(op), srcs(Val::Lane(f, 0)), 2)?;
                    Val::Lane(cmp, l - lo)
                } else {
                    let f = vs_node16w(vs, Alu::F2f16, [Val::Lane(n, l), u, SCALAR_F2F16], 1)?;
                    Val::Lane(vs_node16w(vs, Alu::Fcmp(op), srcs(Val::Lane(f, 0)), 1)?, 0)
                }
            }
            _ => return Err(MaliError::Defect(Defect::IrIndex)),
        };
    }
    Ok(())
}

/// The compare and the sources of lane `v` of a 16-bit mask that is a
/// one-lane compare, or a lane of a two-lane one read as one lane (its
/// operand's lane, the constant's half).
fn vs_cmp16_of(vs: &Nir<'_>, v: Val) -> Option<(Cmpf, [Val; 2])> {
    let Val::Lane(n, l) = v else { return None };
    let NirNode { kind: Kind::Alu(Alu::Fcmp(c)), src, bits: 16, width } = vs.nodes[n as usize] else {
        return None;
    };
    if width == 1 {
        return Some((c, [src[0], src[1]]));
    }
    let one = |x: Val| match x {
        Val::Const(k) if k <= 0xffff => Some(Val::Const(k)),
        Val::Lane(m, 0) if vs.nodes[m as usize].width == 2 => Some(Val::Lane(m, l)),
        _ => None,
    };
    Some((c, [one(src[0])?, one(src[1])?]))
}

/// `iand` / `ior` / `ixor` / `ieq` / `ine` of two 16-bit masks
/// ([`vs_is_mask16`]): one 16-bit operation of one lane (`LSHIFT_AND.v2i16`,
/// `ICMP_OR.v2u16.ne.m1`), except the `fmin` / `fmax` rules of two compares
/// that share a source (nir_opt_algebraic.py, the family of `iand(flt(a,
/// b), flt(a, c))` -> `flt(a, fmin(b, c))`): deqp_intval_opvs_logical_and's
/// `a_in0.z > 0.0 && a_in1.x > 0.0` is `FMIN.v2f16 r0, r0^.h00, r1^.h00`
/// then `FCMP_OR.v2f16.lt.m1 r0, 0x0, r0^.h00, 0x0`;
/// deqp_vs16ref_or_bool's `||` the `FMAX.v2f16`.
fn vs_mask_op16(vs: &mut Nir<'_>, a: AluOp, p: Val, q: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    if matches!(a, AluOp::Iand | AluOp::Ior) {
        if let (Some((c, [p0, p1])), Some((d, [q0, q1]))) = (vs_cmp16_of(vs, p), vs_cmp16_of(vs, q)) {
            let and = a == AluOp::Iand;
            if c == d && matches!(c, Cmpf::Lt | Cmpf::Ge) {
                /* the shared source on the left: `a < b && a < c` is
                 * `a < min(b, c)`, `a >= b && a >= c` is `a >= max(b, c)`;
                 * on the right the mirror */
                let lt = c == Cmpf::Lt;
                if p0 == q0 && p1 != q1 {
                    let op = if and == lt { Alu::Fmin } else { Alu::Fmax };
                    let mm = vs_node16w(vs, op, [p1, q1, u], 1)?;
                    return Ok(Val::Lane(vs_node16w(vs, Alu::Fcmp(c), [p0, Val::Lane(mm, 0), u], 1)?, 0));
                }
                if p1 == q1 && p0 != q0 {
                    let op = if and == lt { Alu::Fmax } else { Alu::Fmin };
                    let mm = vs_node16w(vs, op, [p0, q0, u], 1)?;
                    return Ok(Val::Lane(vs_node16w(vs, Alu::Fcmp(c), [Val::Lane(mm, 0), p1, u], 1)?, 0));
                }
            }
        }
    }
    let op = match a {
        AluOp::Iand => Alu::Iand,
        AluOp::Ior => Alu::Ior,
        AluOp::Ixor => Alu::Ixor,
        AluOp::Ieq => Alu::Icmp(Cmpf::Eq),
        AluOp::Ine => Alu::Icmp(Cmpf::Ne),
        _ => return Err(MaliError::Defect(Defect::IrIndex)),
    };
    Ok(Val::Lane(vs_node16w(vs, op, [p, q, u], 1)?, 0))
}

/// [`vs_uniform16`]'s operation as Mesa's NIR holds it: the vector at 16
/// bits cut into its aligned lane pairs and an odd lane alone
/// (`nir_lower_alu_width` with `bi_vectorize_filter`), each pair's
/// operand an fp16 uniform's word read whole (`u5.w1`), one 16-bit lane in
/// both halves (`r0.h00`, the narrowed attribute of `u_in0 + a_coords`), a
/// two-lane node read whole, a constant's half, or else the `vec2` of its
/// two lanes; a lane alone reads its half (`r1.h11`, `u7.w0.h00`).
/// deqp_unitype_vsmat2_mediump: `FADD.v2f16 r1, u5.w1, r0.h00` per column,
/// `FADD.v2f16 r2, r1.h11, r0.h11` for `res[0][1] + res[1][1]`;
/// deqp_unitype_vsmat3_mediump: the front end's `fmul` of column 1 and
/// `ffma`s of columns 0 and 2, each `FMA.v2f16` of x, y then of z alone;
/// deqp_unitype_vsmat3_lowp: the `fneg` of `u_in0 - u_in1`, the `.neg` of
/// the sum's source.
fn vs_alu16u(
    vs: &mut Nir<'_>,
    a: AluOp,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let n = super::nir_fs::ir_arity(a);
    let width = vs_width16(w, s, n, width);
    let mut x = [[u; 4]; 3];
    for k in 0..n {
        let narrow = vs_class_of(vs, m, s[k].val)? == Prec::Medium;
        for i in 0..width {
            x[k][i] = match lane(w, s[k], i) {
                c @ Val::Const(_) => c,
                /* a mediump struct member's fp32 word: its own `f2f16`
                 * (`FADD.f32 r.h0, u.w, 0x0.neg`), paired later
                 * ([`pair_narrowings`]); an attribute's lanes the whole
                 * vector's narrowing */
                v => match vs_lane16(vs, v, narrow).ok_or(MaliError::Defect(Defect::IrIndex))? {
                    l if vs_is_f16(vs, l) => l,
                    l => vs_narrow32(vs, l, vs_local_read(m, s[k]))?,
                },
            };
        }
    }
    let op = match a {
        AluOp::Fmul => Alu::Fmul,
        AluOp::Ffma => Alu::Ffma,
        AluOp::Fneg => Alu::Fneg,
        _ => Alu::Fadd,
    };
    let one = |v: Val| match v {
        Val::Const(c) => half(c).map(Val::Const),
        v => Ok(v),
    };
    if let Some(k) = vs_identity16(op, &x, width) {
        out[..width].copy_from_slice(&x[1 - k][..width]);
        vs.note_user(Prod::Identity);
        return Ok(());
    }
    if matches!(op, Alu::Fmul | Alu::Fadd) && vs_alu16_by_source(vs, op, &[x[0], x[1]], width, out)? {
        return Ok(());
    }
    /* a struct member's narrowed word less 0.0 is the word (the identity
     * at the link, as [`vs_cmp_side`] reads it): the `abs` that reads it
     * is made here, where the narrowing stands, and the narrowing keeps
     * its place before the other members' (deqp_unitype_vsapi_struct:
     * `compare_float(u_var.m0, 0.00)`, `V2F32_TO_V2F16 r1, u5.w1, r1^` of
     * `m0` and `m1.x` in that order) */
    if let (Alu::Fadd, 1, Val::Lane(n, 0), Val::Const(F32_NEG_ZERO)) = (op, width, x[0][0], x[1][0]) {
        if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::F2f16), src: [l, ..], bits: 16, width: 1 }
            if vs_is_member32(vs, l, true))
        {
            out[0] = x[0][0];
            vs.note_user(Prod::Identity);
            return Ok(());
        }
    }
    for k in (0..width).step_by(2) {
        if k + 1 == width {
            let mut src = [u; 3];
            for (j, sj) in src.iter_mut().enumerate().take(n) {
                *sj = one(x[j][k])?;
            }
            let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width: 1 };
            let id = match vs.nodes[..vs.n].iter().position(|y| *y == nd) {
                Some(i) => i as u16,
                None => vs.push_node(nd)?,
            };
            out[k] = Val::Lane(id, 0);
            continue;
        }
        let mut src = [u; 3];
        for (j, sj) in src.iter_mut().enumerate().take(n) {
            *sj = vs_pair16(vs, x[j][k], x[j][k + 1])?;
        }
        if src[..n].iter().all(|v| matches!(v, Val::Const(_))) {
            return Err(MaliError::Defect(Defect::IrIndex));
        }
        let n = vs_node16(vs, op, src)?;
        out[k] = Val::Lane(n, 0);
        out[k + 1] = Val::Lane(n, 1);
    }
    Ok(())
}

/// Two 16-bit lanes as one operand of a two-lane fp16 operation
/// ([`vs_alu16u`]): an fp16 uniform's lanes 0 and 1 are its first word
/// ([`Val::Pair`] `H01`), one lane twice its half in both
/// ([`Val::Pair`] `H00` / `H11`), a constant twice its half; anything else
/// [`vs_vec16`].
fn vs_pair16(vs: &mut Nir<'_>, p: Val, q: Val) -> Result<Val, MaliError> {
    match (p, q) {
        (Val::Const(a), Val::Const(b)) if a == b => Ok(Val::Const(half(a)?)),
        /* a later word of an fp16 uniform (a vec4's or a mat4 column's z
         * and w): that word's own node, read as a first word is
         * (deqp_unitype_fsivec4's `vMatrix * vTest`: `FMA.v2f16 r2, u7.w0,
         * r0.h11, 0x0.neg` of column 1's zw, `MOV.i32 r2, u5.w0` of
         * `vTest.zw` read by its halves) */
        (Val::Lane(n, c), Val::Lane(m, d))
            if n == m
                && c >= 2
                && (d == c + 1 && c % 2 == 0 || c == d)
                && matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }) =>
        {
            let Kind::Uniform { dword, comps } = vs.nodes[n as usize].kind else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let w = c & !1;
            let k = vs.load16(Kind::Uniform { dword: dword + u16::from(w), comps: (comps - w).min(2) })?;
            vs_pair16(vs, Val::Lane(k, c - w), Val::Lane(k, d - w))
        }
        (Val::Lane(n, c), Val::Lane(m, d)) if n == m => {
            let nd = vs.nodes[n as usize];
            let uniform = matches!(nd.kind, Kind::Uniform { .. });
            match (c, d) {
                (0, 1) if uniform => Ok(Val::Pair(n, Swz::H01)),
                (c, d) if c == d && c < 2 && (uniform || nd.width <= 2) => {
                    Ok(Val::Pair(n, if c == 0 { Swz::H00 } else { Swz::H11 }))
                }
                _ => vs_vec16(vs, p, q),
            }
        }
        _ => vs_vec16(vs, p, q),
    }
}

/// Node `n` is an fp16 vertex look-up ([`Kind::VsTex`] at 16 bits).
pub(super) fn vs_is_tex16(vs: &Nir<'_>, n: u16) -> bool {
    matches!(vs.nodes[n as usize], NirNode { kind: Kind::VsTex { .. }, bits: 16, .. })
}

/// Node `n` loads its 16-bit lanes two a register in lane order: an fp16
/// vertex look-up ([`vs_is_tex16`]) or an fp16 array element read at a
/// run-time index ([`uniform_idx16`], the `LD_PKA` words).
pub(super) fn vs_is_word16(vs: &Nir<'_>, n: u16) -> bool {
    vs_is_tex16(vs, n) || matches!(vs.nodes[n as usize], NirNode { kind: Kind::UniformIdx { .. }, bits: 16, .. })
}

/// Source `v` of a two-lane fp16 operation `nd` is a whole register of an
/// fp16 look-up or indexed element ([`vs_is_word16`]): lane `c` (even) for
/// its lanes `c` and `c + 1` ([`vs_vec16`]). A `vec2` reads its sources one
/// half each.
pub(super) fn vs_tex16_word(vs: &Nir<'_>, nd: &NirNode, v: Val) -> bool {
    matches!(v, Val::Lane(n, c) if c % 2 == 0 && vs_is_word16(vs, n))
        && nd.bits == 16
        && nd.width == 2
        && nd.kind != Kind::Alu(Alu::Vec2)
}

/// The IR values `a` and `b` compute the same thing by their instructions
/// (an input, a constant, a uniform, or the same operation over such),
/// the shape `nir_opt_cse` merges; `depth` bounds the walk. Anything else
/// (a local's read, an indexed uniform) is not compared: false.
fn ir_same(m: &Module<'_>, a: ValueId, b: ValueId, depth: u8) -> bool {
    if a == b {
        return true;
    }
    let same = |x: ir::Src, y: ir::Src| x.swizzle == y.swizzle && ir_same(m, x.val, y.val, depth - 1);
    match (m.def(a), m.def(b)) {
        _ if depth == 0 => false,
        (Some(x @ (IrOp::LoadInput { .. } | IrOp::ConstF32(_) | IrOp::LoadUniform { .. })), Some(y)) => x == y,
        (Some(IrOp::Alu(p, s)), Some(IrOp::Alu(q, t))) => {
            p == q && (0..super::nir_fs::ir_arity(*p)).all(|k| same(s[k], t[k]))
        }
        (
            Some(&IrOp::Tex { dim, shadow, proj, ret, sampler, coord, lod, offset }),
            Some(&IrOp::Tex {
                dim: dim2,
                shadow: shadow2,
                proj: proj2,
                ret: ret2,
                sampler: sampler2,
                coord: coord2,
                lod: lod2,
                offset: offset2,
            }),
        ) => {
            (dim, shadow, proj, ret, sampler, offset) == (dim2, shadow2, proj2, ret2, sampler2, offset2)
                && same(coord, coord2)
                && match (lod, lod2) {
                    (TexLod::Lod(x), TexLod::Lod(y)) => same(x, y),
                    (x, y) => x == y,
                }
        }
        _ => false,
    }
}

/// The vertex look-up `id` of a lowp or mediump sampler is fp16 in
/// Mesa's code ([`Kind::VsTex`]`::medium`): a mediump `fmul`, `fadd`,
/// `ffma` or `fneg` reads it, or reads a look-up `nir_opt_cse` makes one
/// with it ([`ir_same`]; gm2_texvert_4's `v_a` beside `v_b`).
fn vs_tex_read16(vs: &Nir<'_>, m: &Module<'_>, id: ir::InstrId) -> Result<bool, MaliError> {
    let me = ValueId(id.0);
    let is_tex = |v: ValueId| v == me || (matches!(m.def(v), Some(IrOp::Tex { .. })) && ir_same(m, v, me, 8));
    /* or the load of a local only the look-up is stored to: the mediump
     * parameter of an inlined function (`compare_float(texture2D(..).x,
     * ..)` of dEQP's `compare_vec4`, deqp_texmisc_tv_2d_compare; a cube's
     * at its constant direction, whose sequence the look-up arm builds
     * unfolded: deqp_texmisc_tv_cube_compare's `CUBEFACE1 r0, 0x0, 0x0,
     * 0x0` .. `TEX_SINGLE...16.cube.zero`) */
    let tex = |v: ValueId| {
        is_tex(v)
            || match m.def(v) {
                Some(&IrOp::LoadLocal { local, index: None, .. }) => {
                    let mut stores = m.instrs.iter().filter_map(|op| match *op {
                        IrOp::StoreLocal { local: l, index, src, .. } if l == local => Some((index, src)),
                        _ => None,
                    });
                    let first = stores.next();
                    matches!(first, Some((None, src)) if is_tex(src.val)) && stores.next().is_none()
                }
                _ => false,
            }
    };
    for (i, op) in m.instrs.iter().enumerate() {
        if let IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd | AluOp::Ffma | AluOp::Fneg), s) = op {
            if vs_class_of(vs, m, ValueId(i as u32))? == Prec::Medium
                && s[..super::nir_fs::ir_arity(*a)].iter().any(|x| tex(x.val))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The vertex look-up `id` reads a sampler that is a struct member, which
/// the front end classes High (the look-up reads the struct's variable,
/// which has no precision), and its value is stored whole to locals and
/// read nowhere else: the mediump parameter of an inlined function (dEQP's
/// `compare_vec4`). Mesa narrows the value at that store and
/// `nir_fold_16bit_tex_image` folds the conversion into the look-up: Mesa
/// 26.2.1's `TEX_SINGLE...16` for `compare_vec4(texture2D(u_var[0].m0,
/// ..), ..)` (deqp_ivtex_structinarr, deqp_ivtex_arrinstruct,
/// deqp_ivtex_nested; INTVAL I1). [`vs_tex_read16`] still asks for a
/// mediump reader of the local. A plain sampler declared highp keeps its
/// fp32 look-up (no reference of one read through a mediump parameter).
fn vs_tex_to_medium_local(m: &Module<'_>, id: ir::InstrId) -> bool {
    let me = ValueId(id.0);
    let member = match m.instrs.get(id.0 as usize) {
        Some(&IrOp::Tex { sampler, .. }) => vs_sampler_uniform(m, sampler).is_some_and(|(u, _)| u.name.contains('.')),
        _ => false,
    };
    let mut stores = 0usize;
    for op in m.instrs.iter() {
        let mut read = false;
        op.for_each_src(|s| read |= s.val == me);
        if !read {
            continue;
        }
        match *op {
            IrOp::StoreLocal { index: None, src, write_mask: 0xf, .. } if src.val == me => stores += 1,
            _ => return false,
        }
    }
    member && stores > 0
}

/// The sampler uniform that holds binding `b`, and `b`'s element in it.
fn vs_sampler_uniform<'m>(m: &Module<'m>, b: u8) -> Option<(&'m ir::UniformDecl<'m>, u16)> {
    m.uniforms.iter().filter(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK).find_map(|u| {
        let e = u16::from(b).checked_sub(u16::from(u.binding))?;
        (e < u.array_len.max(1)).then_some((u, e))
    })
}

/// `name` without the indices of its arrays of structs (`u_var[1].m0` is
/// `u_var.m0`), compared with `other` so.
fn struct_path_eq(name: &str, other: &str) -> bool {
    fn path(s: &str) -> impl Iterator<Item = u8> + '_ {
        let b = s.as_bytes();
        let mut skip_to = 0usize;
        b.iter().enumerate().filter_map(move |(i, &c)| {
            if i < skip_to {
                return None;
            }
            if c == b'[' {
                let close = b[i..].iter().position(|&x| x == b']').map_or(b.len(), |k| i + k);
                if b.get(close + 1) == Some(&b'.') {
                    skip_to = close + 1;
                    return None;
                }
            }
            Some(c)
        })
    }
    path(name).eq(path(other))
}

/// The order Mesa's linker gives sampler binding `b` among the program's
/// samplers when a sampler is a member of an array of structs, or None
/// when none is (the binding's own order holds). Mesa numbers each such
/// member as one array over the struct array's elements (`u_var.m0[3]`,
/// then `u_var.m1[3]`), in the order the members are first declared, as
/// its references show: Mesa 26.2.1's handles 0, 3, 1, 4, 2, 5 for
/// deqp_ivtex_structinarr's look-ups of `u_var[0].m0`, `u_var[0].m1`, ..,
/// and 4, 6, 5, 7 for deqp_ivtex_nested's `m1.ms2[0].mss0`,
/// `m1.ms2[0].mss1`, `m1.ms2[1].mss0`, `m1.ms2[1].mss1`. The key orders
/// by (the path's first sampler, the uniform, the element).
fn vs_sampler_key(m: &Module<'_>, b: u8) -> Option<u32> {
    let samplers = || m.uniforms.iter().filter(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK);
    if !samplers().any(|u| u.name.contains("].")) {
        return None;
    }
    let (u, e) = vs_sampler_uniform(m, b)?;
    let at = samplers().position(|v| core::ptr::eq(v, u))?;
    let first = samplers().position(|v| struct_path_eq(v.name, u.name))?;
    Some((first as u32) << 20 | (at as u32) << 10 | u32::from(e))
}

/// `n / d` of two 32-bit signed integers in the vertex stage: the
/// `nir_lower_idiv` sequence node for node as nir_fs.rs `Fs::idiv` builds
/// it (`emit_udiv` under `nir_lower_idiv_fast`'s absence: the reciprocal
/// estimate by `frcp` scaled by `0x4f7ffffe`, refined once by the 16-bit
/// halves' `umul_high`, the quotient by another, two corrections and the
/// sign; deqp_intval_opvs_div_ivec2_highp, the sequence twice). Both
/// operands are run-time values here (two constants are folded): none of the folds of the fragment
/// walk's `iop` applies, except `extract_u16(extract_u16(a, 1), 0)` as its
/// source.
fn vs_idiv(vs: &mut Nir<'_>, n: Val, d: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    /* of two constants, the quotient the GLSL front end folds (`9 / 3`,
     * deqp_cfold2_const_other_iabs; a zero divisor has no reference) */
    if let (Val::Const(a), Val::Const(b)) = (n, d) {
        if b != 0 {
            return Ok(Val::Const((a as i32).wrapping_div(b as i32) as u32));
        }
    }
    let op = |vs: &mut Nir<'_>, op: Alu, a: Val, b: Val, c: Val| -> Result<Val, MaliError> {
        if let (Alu::Extract16(0), Some((Alu::Extract16(1), _))) = (op, vs_alu_of(vs, a)) {
            return Ok(a);
        }
        vs.alu(op, a, b, c)
    };
    let umul_high = |vs: &mut Nir<'_>, x: Val, y: Val| -> Result<Val, MaliError> {
        let x0 = op(vs, Alu::Extract16(0), x, u, u)?;
        let y0 = op(vs, Alu::Extract16(0), y, u, u)?;
        let x1 = op(vs, Alu::Extract16(1), x, u, u)?;
        let y1 = op(vs, Alu::Extract16(1), y, u, u)?;
        let p00 = op(vs, Alu::Imul, x0, y0, u)?;
        let p01 = op(vs, Alu::Imul, x0, y1, u)?;
        let p10 = op(vs, Alu::Imul, x1, y0, u)?;
        let p11 = op(vs, Alu::Imul, x1, y1, u)?;
        let carry = op(vs, Alu::Extract16(1), p00, u, u)?;
        let s1 = op(vs, Alu::Iadd, p10, carry, u)?;
        let s1l = op(vs, Alu::Extract16(0), s1, u, u)?;
        let s1h = op(vs, Alu::Extract16(1), s1, u, u)?;
        let s2 = op(vs, Alu::Iadd, p01, s1l, u)?;
        let s2h = op(vs, Alu::Extract16(1), s2, u, u)?;
        let t = op(vs, Alu::Iadd, s2h, s1h, u)?;
        op(vs, Alu::Iadd, p11, t, u)
    };
    let a = op(vs, Alu::Iabs, n, u, u)?;
    let b = op(vs, Alu::Iabs, d, u, u)?;
    let sign = op(vs, Alu::Ixor, n, d, u)?;
    let f = op(vs, Alu::U2f, b, u, u)?;
    let r = op(vs, Alu::Frcp, f, u, u)?;
    let m = op(vs, Alu::Fmul, r, Val::Const(IDIV_RCP_SCALE), u)?;
    let e = op(vs, Alu::F2u, m, u, u)?;
    let t = op(vs, Alu::Imul, b, e, u)?;
    let neg = op(vs, Alu::Ineg, t, u, u)?;
    let hi = umul_high(vs, e, neg)?;
    let e = op(vs, Alu::Iadd, e, hi, u)?;
    let q = umul_high(vs, a, e)?;
    let qd = op(vs, Alu::Imul, q, b, u)?;
    let rem = op(vs, Alu::Isub, a, qd, u)?;
    let c1 = op(vs, Alu::Ucmp(Cmpf::Ge), rem, b, u)?;
    let i1 = op(vs, Alu::B2i, c1, u, u)?;
    let q = op(vs, Alu::Iadd, q, i1, u)?;
    let rs = op(vs, Alu::Isub, rem, b, u)?;
    let rem = op(vs, Alu::Bcsel, c1, rs, rem)?;
    let c2 = op(vs, Alu::Ucmp(Cmpf::Ge), rem, b, u)?;
    let i2 = op(vs, Alu::B2i, c2, u, u)?;
    let q = op(vs, Alu::Iadd, q, i2, u)?;
    let nq = op(vs, Alu::Ineg, q, u, u)?;
    let neg_sign = op(vs, Alu::Icmp(Cmpf::Lt), sign, Val::Const(0), u)?;
    op(vs, Alu::Bcsel, neg_sign, nq, q)
}

/// `nir_lower_idiv`'s scale of the divisor's reciprocal, 4294966784.0 (the
/// largest float below 2^32: the estimate never overshoots;
/// intbig_case79.stderr's `fmul %17, %18 (4.294967e+09)`); the fragment
/// walk's too.
pub(super) const IDIV_RCP_SCALE: u32 = 0x4f7f_fffe;

/// A constant in [0, 1] (`is_zero_to_one`).
fn zero_to_one(v: Val) -> bool {
    matches!(v, Val::Const(c) if (0.0..=1.0).contains(&f32::from_bits(c)))
}

/// A vertex `fmax(p, q)` or `fmin(p, q)` as NIR's rules leave it
/// (docs/notes/mali-vs-compare-clamp.md section 3, vsarith_182_fsat and
/// _fsatfolded): `fmax(a, 0.0)` is `fclamp_pos(a)` (bifrost_nir_algebraic.py:34),
/// `fmin(fclamp_pos(a), 1.0)` and `fmax(fmin(a, 1.0), 0.0)` are `fsat(a)`
/// (nir_opt_algebraic.py:1088, :1091); with a bound `b` in [0, 1] on the
/// other side, `fmin(fmax(a, 0.0), b)` is `fsat(fmin(a, b))` and
/// `fmin(fmax(a, b), 1.0)` `fsat(fmax(a, b))` (the `FMIN.f32.clamp_0_1` and
/// `FMAX.f32.clamp_0_1` of the reference: opt.rs folds the saturate into
/// its producer). The node an outer rule replaces is left to [`dce`]. A
/// bound is a constant: two computed operands are a plain `FMAX`/`FMIN`
/// no vertex reference draws.
fn vs_clamp(vs: &mut Nir<'_>, a: AluOp, p: Val, q: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let (x, k) = match (p, q) {
        (_, Val::Const(_)) => (p, q),
        (Val::Const(_), _) => (q, p),
        _ => return Err(MaliError::Arithmetic),
    };
    let inner = vs_alu_of(vs, x);
    if a == AluOp::Fmax {
        if k == Val::Const(F32_ZERO) {
            return match inner {
                Some((Alu::Fmin, [b, Val::Const(F32_ONE), _])) => vs.alu(Alu::Fclamp(clamp::ZERO_ONE), b, u, u),
                Some((Alu::Fmin, [_, c, _])) if zero_to_one(c) => vs.alu(Alu::Fclamp(clamp::ZERO_ONE), x, u, u),
                _ => vs.alu(Alu::Fclamp(clamp::ZERO_INF), x, u, u),
            };
        }
        /* `fmax(fmin(a, 1.0), b)`, a clamp to [b, 1]: no reference */
        return match inner {
            Some((Alu::Fmin, [_, Val::Const(F32_ONE), _])) if zero_to_one(k) => Err(MaliError::Arithmetic),
            _ => vs.alu(Alu::Fmax, x, k, u),
        };
    }
    match inner {
        Some((Alu::Fclamp(clamp::ZERO_INF), [b, ..])) if k == Val::Const(F32_ONE) => {
            vs.alu(Alu::Fclamp(clamp::ZERO_ONE), b, u, u)
        }
        Some((Alu::Fclamp(clamp::ZERO_INF), [b, ..])) if zero_to_one(k) => {
            let n = vs.alu(Alu::Fmin, b, k, u)?;
            vs.alu(Alu::Fclamp(clamp::ZERO_ONE), n, u, u)
        }
        Some((Alu::Fclamp(clamp::ZERO_INF), _)) => Err(MaliError::Arithmetic),
        Some((Alu::Fmax, [_, c, _])) if k == Val::Const(F32_ONE) && zero_to_one(c) => {
            vs.alu(Alu::Fclamp(clamp::ZERO_ONE), x, u, u)
        }
        _ => vs.alu(Alu::Fmin, x, k, u),
    }
}

/// One side of a product of dEQP's mediump `compare_float` results
/// (`abs(a - b) < c ? 1.0 : 0.0`, uniform_api's `compare_vec2`,
/// `compare_mat2`): the walk's `b2f(flt(fabs(f2f32(x)), c))` of a 16-bit
/// lane `x`, `x - 0.0` read as `x` (`fadd(a, -0.0)` is `a`,
/// nir_opt_algebraic.py), or a product already folded
/// ([`vs_cmp_and`]): (the fp16 value compared, true for a leaf whose
/// `fabs` is still to make, `c` as an fp16 half).
fn vs_cmp_side(vs: &Nir<'_>, v: Val) -> Option<(Val, bool, u16)> {
    let (Alu::B2f, [m, ..]) = vs_alu_of(vs, v)? else { return None };
    match vs_alu_of(vs, m)? {
        (Alu::Fcmp(Cmpf::Lt), [a, Val::Const(c), _]) if vs.nodes[lane_node(m)? as usize].bits == 32 => {
            /* `fabs(f2f32(x))`, or `f2f32(fabs(x))` of the 16-bit `fabs`
             * the walk makes of a mediump `abs` ([`vs_fabs16`]) */
            let x = match vs_alu_of(vs, a)? {
                (Alu::Fabs, [w, ..]) => {
                    let (Alu::F2f32, [x, ..]) = vs_alu_of(vs, w)? else { return None };
                    x
                }
                (Alu::F2f32, [w, ..]) if vs_is_f16(vs, w) => {
                    let (Alu::Fabs, [x, ..]) = vs_alu_of(vs, w)? else { return None };
                    x
                }
                _ => return None,
            };
            if !vs_is_f16(vs, x) {
                return None;
            }
            /* `x - 0.0`: the identity at the link */
            let x = match vs_alu_of(vs, x) {
                Some((Alu::Fadd, [y, Val::Const(0 | 0x8000 | F32_NEG_ZERO), _])) if vs_is_f16(vs, y) => y,
                _ => x,
            };
            Some((x, true, select::f16_rtne(c)?))
        }
        (Alu::I2i32, [k, ..]) => {
            let (Alu::Fcmp(Cmpf::Lt), [mx, Val::Const(c16), _]) = vs_alu_of(vs, k)? else { return None };
            Some((mx, false, (c16 & 0xffff) as u16))
        }
        _ => None,
    }
}

/// The 32-bit word `x` of `b2f(ieq(x, 0))` (a lane `v` of the walk's
/// `B2f` of a 32-bit `Icmp(Eq)` against the constant 0, the constant on
/// either side), not a 16-bit mask's.
fn vs_zero_test(vs: &Nir<'_>, v: Val) -> Option<Val> {
    let (Alu::B2f, [c, ..]) = vs_alu_of(vs, v)? else { return None };
    let Val::Lane(n, 0) = c else { return None };
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)), src: [x, Val::Const(0), _], bits: 32, width: 1 }
        | NirNode { kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)), src: [Val::Const(0), x, _], bits: 32, width: 1 }
            if !matches!(x, Val::Const(_)) =>
        {
            Some(x)
        }
        _ => None,
    }
}

/// `fmul(b2f(ieq(x, 0)), b2f(ieq(y, 0)))` of [`vs_zero_test`]s:
/// `b2f(iand(..))` (nir_opt_algebraic.py:1679) and `iand(ieq(x, 0), ieq(y,
/// 0))` is `ieq(umax(x, y), 0)`, one `CSEL.u32.gt` per further word and one
/// `ICMP_OR.u32.eq.m1` (deqp_vs16ref_uapi_ivec3: `compare_ivec3(u_var,
/// ivec3(0))` is `CSEL.u32.gt r0, u5.w1, r0^, u5.w1, r0^` of x and y, then
/// of z, `ICMP_OR.u32.eq.m1 r0, r0^, 0x0` and the colour's `CSEL.u32.eq`).
fn vs_zero_and(vs: &mut Nir<'_>, p: Val, q: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let (Some(x), Some(y)) = (vs_zero_test(vs, p), vs_zero_test(vs, q)) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    /* a fourth word: Mesa's passes rebalance the chain into a tree
     * (deqp_vs16ref_uapi_struct_int_ivec4: `umax(umax(a, b.x), umax(b.y,
     * b.z))`, then `b.w`), which this left-to-right chain does not build */
    let deep = |v: Val| {
        matches!(vs_alu_of(vs, v), Some((Alu::Umax, [a, b, _]))
        if [a, b].iter().any(|&s| matches!(vs_alu_of(vs, s), Some((Alu::Umax, _)))))
    };
    if deep(x) || deep(y) {
        return Err(MaliError::IntValue);
    }
    /* a uniform's word before a computed one (the second `CSEL.u32.gt r0,
     * u6.w1, r0^` of the reference: z, then the max so far) */
    let word = |v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }));
    let (x, y) = if !word(x) && word(y) { (y, x) } else { (x, y) };
    /* two words of two loads (an int array's elements): the later load
     * first, as `ior` of two bool elements ([`vs_b2f_and`];
     * deqp_vsuarr_init_int: `MOV.i32 r0, u5.w1` of `u_var[0]`, then
     * `CSEL.u32.gt r0, u6.w0, r0^, u6.w0, r0^` of `u_var[1]`). Lanes of
     * one load keep theirs (deqp_vs16ref_uapi_ivec3: x first) */
    let (x, y) = match (x, y) {
        (Val::Lane(a, _), Val::Lane(b, _)) if word(x) && word(y) && a < b => (y, x),
        _ => (x, y),
    };
    let mx = vs.alu(Alu::Umax, x, y, u)?;
    let c = vs.alu(Alu::Icmp(Cmpf::Eq), mx, Val::Const(0), u)?;
    vs.alu(Alu::B2f, c, u, u)
}

/// The 32-bit boolean `a` of a lane `v` that is `b2f(a)`: the walk's
/// `B2f` of a boolean ([`vs_is_bool`]), or the `bcsel(c, 0.0, 1.0)` the
/// walk makes of `bcsel(inot(c), 1.0, 0.0)`, whose boolean is `inot(c)`
/// (`(false, c)`: the `inot` is still to make). None: not such a lane.
fn vs_b2f_mask(vs: &Nir<'_>, m: &Module<'_>, v: Val) -> Option<(bool, Val)> {
    match vs_alu_of(vs, v)? {
        (Alu::B2f, [a, ..]) if vs_is_bool(vs, m, a) && !vs_is_mask16(vs, a) => Some((true, a)),
        (Alu::Bcsel, [c, Val::Const(F32_ZERO), Val::Const(F32_ONE)])
            if vs_is_bool(vs, m, c) && !vs_is_mask16(vs, c) =>
        {
            Some((false, c))
        }
        _ => None,
    }
}

/// `fmul(b2f(a), b2f(b))` of two [`vs_b2f_mask`]s: `b2f(iand(a, b))`
/// (nir_opt_algebraic.py:1679).
fn vs_b2f_and(vs: &mut Nir<'_>, m: &Module<'_>, p: Val, q: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    /* both booleans negated: `iand(inot(a), inot(b))` is `inot(ior(a,
     * b))` (nir_opt_algebraic.py's De Morgan rule) and its `b2f` the
     * `bcsel(ior, 0.0, 1.0)` the next product reads as negated again
     * (deqp_vsuarr_init_bool's three `== false`: `MOV.i32 r0, u5.w1`,
     * `LSHIFT_OR.i32 r0, u6.w0, 0x0.b00, r0^`, `LSHIFT_OR.i32 r0, r0^,
     * 0x0.b00, u6.w1`, then `CSEL.u32.eq r0, r0^, 0x0, 0x3F800000, 0x0`):
     * two words the later first, a computed value before a word */
    if let (Some((false, a)), Some((false, b))) = (vs_b2f_mask(vs, m, p), vs_b2f_mask(vs, m, q)) {
        let word = |v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }));
        let (x, y) = if word(a) { (b, a) } else { (a, b) };
        let o = vs.alu(Alu::Ior, x, y, u)?;
        return vs.alu(Alu::Bcsel, o, Val::Const(F32_ZERO), Val::Const(F32_ONE));
    }
    let mask = |vs: &mut Nir<'_>, v: Val| -> Result<Val, MaliError> {
        match vs_b2f_mask(vs, m, v) {
            Some((true, a)) => Ok(a),
            Some((false, c)) => vs.alu(Alu::Inot, c, u, u),
            None => Err(MaliError::Defect(Defect::IrIndex)),
        }
    };
    let a = mask(vs, p)?;
    let b = mask(vs, q)?;
    /* the later boolean first: Mesa's `LSHIFT_AND.i32 r0, u6.w0, 0x0.b00,
     * r0^` and `ICMP_AND.u32.eq.m1 r0, u6.w0, 0x7060504.b0, r0^` read the
     * mask so far last */
    let c = vs.alu(Alu::Iand, b, a, u)?;
    vs.alu(Alu::B2f, c, u, u)
}

/// A factor's condition in a product of dEQP's compare results that
/// separate statements build (`v = 1.0; v *= compare_a(..); v *=
/// compare_b(..)`, uniform_api's vertex shaders), as [`vs_mask_tree`] joins
/// them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mask {
    /// `flt(fabs(x), c)` at 16 bits ([`vs_cmp_side`]): the fp16 value, true
    /// while its `fabs` is still to make, `c` as a half.
    Cmp16(Val, bool, u16),
    /// `ieq(x, 0)` of a 32-bit word ([`vs_zero_test`]).
    Zero(Val),
    /// `inot(a)` of a 32-bit boolean, the `inot` still to make.
    Neg(Val),
    /// A 32-bit boolean.
    Pos(Val),
}

/// The most factors of one product [`MaskChain`] holds.
const MAX_MASK_CHAIN: usize = 32;

/// The products the walk holds at once ([`vs_chain_step`]): a statement
/// chain, `compare_mat4`'s product and the `compare_vec4` product under
/// it, and what a struct's compares nest beside them.
const MAX_MASK_CHAINS: usize = 8;

/// A product of compare results the walk is in ([`vs_chain_step`]): what
/// names it (the local a statement chain `v *= ..` carries it in, or the IR
/// value of an expression product's last `fmul`), the value it has so far
/// and each factor's condition in order.
#[derive(Clone, Copy)]
struct MaskChain {
    live: bool,
    stmt: bool,
    key: u32,
    block: u8,
    root: Val,
    n: usize,
    leaf: [Mask; MAX_MASK_CHAIN],
    /// Bit k: factor k is a compare's own select (`a == b ? 1.0 : 0.0`),
    /// a `b2f` when Mesa's first nir_opt_algebraic run visits the product.
    simple: u32,
    /// Bit k: factor k is itself a product (another chain's value), which
    /// is a `b2f` only some runs later.
    nested: u32,
    /// A factor [`vs_mask_tree`]'s models do not hold: a scalar `bool ==
    /// false`, or a factor of neither kind.
    odd: bool,
    /// A factor is odd for another reason than a uniform word's `==
    /// false` (which [`vs_model_tree`] takes).
    odd_other: bool,
    /// A factor is a vector's `==`.
    vector: bool,
    /// Bit k: factor k is a vector's `==`.
    vecs: u32,
    /// How many nodes [`vs_model_mixed`] made for the chain's last value
    /// ([`Nir::chain_emit`] holds them, by the chain's place).
    nemit: usize,
    /// `root` is not [`vs_mask_tree`]'s (the pairwise arms made it).
    pairwise: bool,
    /// The nodes that made `root` the float of its condition
    /// ([`vs_mask_value`]), and of an expression's product the nodes of its
    /// joins too: Mesa has them once, after the last factor (a function's
    /// calls all stand before the product of their results), so the next
    /// reader of the chain takes them out of the order again.
    prov: [u16; MAX_CHAIN_NODES],
    nprov: usize,
    /// How many of `prov`, from its end, are the value's own nodes: all
    /// that goes when the chain is read as one factor of another product
    /// (its joins are that factor's condition).
    nvalue: usize,
    /// Per factor of a statement chain, the node that stood last when its
    /// statement was reached.
    anchor: [u16; MAX_MASK_CHAIN],
}

/// The nodes [`vs_model_mixed`] makes for one chain: the joins and the
/// `inot`s of 32 factors.
const MAX_BOOL_NODES: usize = 128;

/// The nodes [`MaskChain::prov`] holds: the three of a value and the joins
/// of four factors (two `fabs` and an `fmax` each).
const MAX_CHAIN_NODES: usize = 16;

impl MaskChain {
    const NONE: MaskChain = MaskChain {
        live: false,
        stmt: false,
        key: 0,
        block: 0,
        root: Val::Undef,
        n: 0,
        leaf: [Mask::Pos(Val::Undef); MAX_MASK_CHAIN],
        simple: 0,
        nested: 0,
        odd: false,
        odd_other: false,
        vector: false,
        vecs: 0,
        nemit: 0,
        pairwise: false,
        prov: [0; MAX_CHAIN_NODES],
        nprov: 0,
        nvalue: 0,
        anchor: [u16::MAX; MAX_MASK_CHAIN],
    };

    fn push(&mut self, vs: &Nir<'_>, k: Mask, f: Factor) -> Result<(), MaliError> {
        if self.n == MAX_MASK_CHAIN {
            return Err(MaliError::IntValue);
        }
        self.leaf[self.n] = k;
        self.anchor[self.n] = if vs.len == 0 { u16::MAX } else { vs.order[vs.len - 1] };
        self.simple |= u32::from(f.simple) << self.n;
        self.nested |= u32::from(f.nested) << self.n;
        self.odd |= f.odd;
        self.odd_other |= f.odd && !f.neg_word;
        self.vector |= f.vector;
        self.vecs |= u32::from(f.vector) << self.n;
        self.n += 1;
        Ok(())
    }

    /// The chain is read as one factor: only its value's nodes are left
    /// to drop.
    fn as_factor(&mut self) {
        let keep = self.nprov - self.nvalue;
        self.prov.copy_within(keep..self.nprov, 0);
        self.nprov = self.nvalue;
    }

    /// The nodes of `prov` no other node reads leave the order.
    fn drop_prov(&mut self, vs: &mut Nir<'_>) {
        let prov = self.prov;
        let np = self.nprov;
        self.nprov = 0;
        self.nvalue = 0;
        if prov[..np].iter().any(|&id| vs.uses(id).any(|(u, _)| !prov[..np].contains(&u))) {
            return;
        }
        for &id in &prov[..np] {
            if let Some(at) = vs.order[..vs.len].iter().position(|&x| x == id) {
                vs.order.copy_within(at + 1..vs.len, at);
                vs.len -= 1;
            }
        }
    }
}

/// What a factor of a product is to [`MaskChain`].
#[derive(Clone, Copy, Default)]
struct Factor {
    simple: bool,
    nested: bool,
    odd: bool,
    /// Odd for nothing but a uniform word's `== false` ([`Mask::Neg`]).
    neg_word: bool,
    vector: bool,
}

/// The condition of a lane `v` that is the float of a compare, or None:
/// [`vs_cmp_side`]'s, [`vs_zero_test`]'s or [`vs_b2f_mask`]'s, in the order
/// the product arms of the walk try them.
fn vs_mask_of(vs: &Nir<'_>, m: &Module<'_>, v: Val) -> Option<Mask> {
    if let Some((x, leaf, c)) = vs_cmp_side(vs, v) {
        return Some(Mask::Cmp16(x, leaf, c));
    }
    if let Some(x) = vs_zero_test(vs, v) {
        return Some(Mask::Zero(x));
    }
    match vs_b2f_mask(vs, m, v)? {
        (true, a) => Some(Mask::Pos(a)),
        (false, a) => Some(Mask::Neg(a)),
    }
}

/// The 32-bit boolean of a condition: a 16-bit compare's mask widened
/// (`S16_TO_S32`, as `pan_nir_lower_bool_to_bitsize` converts it where a
/// 32-bit `iand` reads it), a zero test's `ieq`, a negation's `inot`.
fn vs_mask32(vs: &mut Nir<'_>, k: Mask) -> Result<Val, MaliError> {
    let u = Val::Undef;
    match k {
        Mask::Cmp16(x, leaf, c) => {
            let x = if leaf { vs.alu_sized(Alu::Fabs, 16, x, u, u)? } else { x };
            let k = vs.alu_sized(Alu::Fcmp(Cmpf::Lt), 16, x, Val::Const(u32::from(c) * 0x1_0001), u)?;
            vs.alu(Alu::I2i32, k, u, u)
        }
        Mask::Zero(x) => vs.alu(Alu::Icmp(Cmpf::Eq), x, Val::Const(0), u),
        Mask::Neg(a) => vs.alu(Alu::Inot, a, u, u),
        Mask::Pos(a) => Ok(a),
    }
}

/// `nir_opt_vectorize` (bifrost_nir.c, `bi_vectorize_filter`: two lanes at
/// 16 bits) on the two fp16 values `x` and `y` of a join: two scalar
/// `fadd`s of the two halves of one fp16 uniform word, each with a
/// constant (dEQP's `abs(a.x - b.x)` and `abs(a.y - b.y)` of an assigned
/// value), are one two-lane `fadd` of the word and the constants' pair,
/// which stands where the later of the two stood (deqp_vsuniarr_mat4:
/// `FADD_IMM.v2f16 r0, u5.w1, #0x467B3E8F` then `FMAX.v2f16 r0,
/// r0^.abs.h00, r0^.abs.h11`). Any other pair is returned as it is.
fn vs_vectorize16(vs: &mut Nir<'_>, x: Val, y: Val) -> Result<(Val, Val), MaliError> {
    let u = Val::Undef;
    /* (the `fadd`, the node its lane is of, the lane, the constant, and for
     * a struct member's word narrowed alone its narrowing and its load) */
    let part = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(id, 0) => match vs.nodes[id as usize] {
            NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(n, c), Val::Const(k), _], bits: 16, width: 1 }
                if (matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })
                    || vs_is_member16(vs, n) && vs.nodes[n as usize].width == 2
                    || vs_is_tex16(vs, n))
                    && k <= 0xffff =>
            {
                Some((id, n, c, k, None))
            }
            /* a lane of the member's rebuilt 16-bit vector
             * ([`vs_member_lane16`]): the narrowing under it */
            NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(v, l), Val::Const(k), _], bits: 16, width: 1 }
                if k <= 0xffff && l < 2 && matches!(vs.nodes[v as usize].kind, Kind::Alu(Alu::Vec2)) =>
            {
                match vs.nodes[v as usize] {
                    NirNode { kind: Kind::Alu(Alu::Vec2), src: [a, b, Val::Undef], bits: 16, width: 2 } => {
                        match if l == 0 { a } else { b } {
                            Val::Lane(n, 0) => match vs.nodes[n as usize] {
                                NirNode {
                                    kind: Kind::Alu(Alu::F2f16),
                                    src: [Val::Lane(w, c), Val::Undef, Val::Undef],
                                    bits: 16,
                                    width: 1,
                                } if vs_is_member32(vs, Val::Lane(w, c), false) => Some((id, w, c, k, Some(n))),
                                _ => None,
                            },
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(n, 0), Val::Const(k), _], bits: 16, width: 1 }
                if k <= 0xffff =>
            {
                match vs.nodes[n as usize] {
                    NirNode {
                        kind: Kind::Alu(Alu::F2f16),
                        src: [Val::Lane(w, c), Val::Undef, Val::Undef],
                        bits: 16,
                        width: 1,
                    } if vs_is_member32(vs, Val::Lane(w, c), false) => Some((id, w, c, k, Some(n))),
                    _ => None,
                }
            }
            _ => None,
        },
        _ => None,
    };
    let (Some((ix, n, a, ka, sa)), Some((iy, m, b, kb, sb))) = (part(vs, x), part(vs, y)) else { return Ok((x, y)) };
    if n != m || a / 2 != b / 2 || a == b {
        return Ok((x, y));
    }
    let lo = a & !1;
    let n0 = vs.n;
    let at = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    let (klo, khi) = if a < b { (ka, kb) } else { (kb, ka) };
    /* two words of one mediump struct member, each narrowed alone until
     * the block's loads are known ([`pair_narrowings`]): the `vec2` of the
     * two halves, which is the narrowed pair itself when the two words are
     * one aligned pair ([`pair_vec2`]; deqp_intvalvs_fv_sia6: `MKVEC.v2i16
     * r0, r0^.h1, r2.h0` of `m1.x` and `m1.y`, then `FADD_IMM.v2f16 r0,
     * r0^, #0xBA143D66`, and `FADD_IMM.v2f16 r1, r1^, #0x48C9C7F6` of the
     * next struct's, whose words are aligned) */
    if let (Some(na), Some(nb)) = (sa, sb) {
        let (nlo, nhi) = if a < b { (na, nb) } else { (nb, na) };
        let vec =
            NirNode { kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(nlo, 0), Val::Lane(nhi, 0), u], bits: 16, width: 2 };
        let (Some(px), Some(py)) = (at(vs, ix), at(vs, iy)) else {
            return Err(MaliError::Defect(Defect::IrIndex));
        };
        /* the member is narrowed whole where it is first read (`f2fmp` of
         * the vector), so the pair stands after the last of its
         * narrowings, the pairs of one member in lane order */
        let mut k = px.max(py) + 1;
        for j in 0..vs.len {
            let o = vs.order[j];
            let nd = vs.nodes[o as usize];
            let narrowing = matches!(nd, NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(w, _), ..], bits: 16, width: 1 } if w == n);
            let earlier = matches!(nd, NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(v, 0), ..], bits: 16, width: 2 }
                if matches!(vs.nodes[v as usize], NirNode { kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(p, 0), ..], .. }
                    if matches!(vs.nodes[p as usize], NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(w, c), ..], .. } if w == n && c < lo)));
            if narrowing || earlier {
                k = k.max(j + 1);
            }
        }
        let v = match vs.order[..vs.len].iter().copied().find(|&o| vs.nodes[o as usize] == vec) {
            Some(v) => v,
            None if k < vs.len => vs.insert_before(k, vec)?,
            None => vs.push_node(vec)?,
        };
        let nd = NirNode {
            kind: Kind::Alu(Alu::Fadd),
            src: [Val::Lane(v, 0), Val::Const(klo | (khi << 16)), u],
            bits: 16,
            width: 2,
        };
        let f = match vs.order[..vs.len].iter().copied().find(|&o| vs.nodes[o as usize] == nd) {
            Some(f) => f,
            None => {
                let k = at(vs, v).ok_or(MaliError::Defect(Defect::IrIndex))? + 1;
                if k < vs.len {
                    vs.insert_before(k, nd)?
                } else {
                    vs.push_node(nd)?
                }
            }
        };
        /* a pair made at an earlier join of the product stands after the
         * narrowings the walk made since */
        if let (Some(pv), Some(pf)) = (at(vs, v), at(vs, f)) {
            let k = k.min(vs.len);
            if pf == pv + 1 && pf + 1 < k {
                vs.order[pv..k].rotate_left(2);
            }
        }
        return Ok((Val::Lane(f, a - lo), Val::Lane(f, b - lo)));
    }
    if sa.is_some() || sb.is_some() {
        return Ok((x, y));
    }
    /* a mediump matrix member's narrowed pair is one register whole
     * (`FADD_IMM.v2f16 r0, r0^, #0xC666C898`, deqp_vsuniarr_unused_mat2) */
    let word = if vs_is_member16(vs, n) {
        Val::Pair(n, Swz::H01)
    } else {
        vs_pair16(vs, Val::Lane(n, lo), Val::Lane(n, lo + 1))?
    };
    /* the word's own load, when this made it: beside the uniform's (a
     * load moves to its first reader, [`opt_move`]) */
    if let Val::Lane(w, _) | Val::Pair(w, _) = word {
        if usize::from(w) >= n0 && vs.order[vs.len - 1] == w {
            if let Some(pn) = vs.order[..vs.len].iter().position(|&o| o == n) {
                vs.order[pn + 1..vs.len].rotate_right(1);
            }
        }
    }
    let nd = NirNode { kind: Kind::Alu(Alu::Fadd), src: [word, Val::Const(klo | (khi << 16)), u], bits: 16, width: 2 };
    let v = match vs.order[..vs.len].iter().copied().find(|&o| vs.nodes[o as usize] == nd) {
        Some(v) => v,
        None => {
            let (Some(px), Some(py)) = (at(vs, ix), at(vs, iy)) else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let k = px.max(py) + 1;
            if k < vs.len {
                vs.insert_before(k, nd)?
            } else {
                vs.push_node(nd)?
            }
        }
    };
    Ok((Val::Lane(v, a - lo), Val::Lane(v, b - lo)))
}

/// `iand(outer, inner)` of two conditions as nir_opt_algebraic.py leaves
/// it: two 16-bit `flt`s of one constant are `flt(fmax(a, b), c)` (:1159),
/// two zero tests `ieq(umax(a, b), 0)` (:1381), two negations the `inot`
/// of their `ior` (De Morgan), anything else the `iand` of the two 32-bit
/// booleans. Mesa makes the `iand` where the outer factor's product
/// stood: `floor` is the node that stood last before it (the nodes made
/// here go after it and after the last value they read), or None for the
/// end of the order.
fn vs_mask_join(vs: &mut Nir<'_>, outer: Mask, inner: Mask, floor: Option<u16>) -> Result<Mask, MaliError> {
    let u = Val::Undef;
    let (outer, inner) = match (outer, inner) {
        (Mask::Cmp16(x, true, c), Mask::Cmp16(y, true, d)) if c == d => {
            let (x, y) = vs_vectorize16(vs, x, y)?;
            (Mask::Cmp16(x, true, c), Mask::Cmp16(y, true, d))
        }
        k => k,
    };
    let len0 = vs.len;
    let joined = match (outer, inner) {
        (Mask::Cmp16(x, xl, c), Mask::Cmp16(y, yl, d)) if c == d => {
            let x = if xl { vs.alu_sized(Alu::Fabs, 16, x, u, u)? } else { x };
            let y = if yl { vs.alu_sized(Alu::Fabs, 16, y, u, u)? } else { y };
            Mask::Cmp16(vs.alu_sized(Alu::Fmax, 16, x, y, u)?, false, c)
        }
        (Mask::Zero(x), Mask::Zero(y)) => Mask::Zero(vs.alu(Alu::Umax, x, y, u)?),
        (Mask::Neg(a), Mask::Neg(b)) => Mask::Neg(vs.alu(Alu::Ior, a, b, u)?),
        _ => {
            let a = vs_mask32(vs, outer)?;
            let b = vs_mask32(vs, inner)?;
            Mask::Pos(vs.alu(Alu::Iand, a, b, u)?)
        }
    };
    vs_place_after(vs, len0, floor);
    Ok(joined)
}

/// The nodes made since the order held `len0` go after `floor` (and after
/// the last value they read), or stay at the end for None: Mesa makes a
/// join where the product it replaces stood ([`vs_mask_join`]).
fn vs_place_after(vs: &mut Nir<'_>, len0: usize, floor: Option<u16>) {
    let new = vs.len - len0;
    let Some(floor) = floor else { return };
    if new != 0 {
        let fresh = |vs: &Nir<'_>, id: u16| vs.order[len0..vs.len].contains(&id);
        let mut last = vs.order[..len0].iter().position(|&x| x == floor);
        for k in len0..vs.len {
            for v in vs.nodes[vs.order[k] as usize].src {
                if let Val::Lane(id, _) | Val::Pair(id, _) = v {
                    if !fresh(vs, id) {
                        let at = vs.order[..len0].iter().position(|&x| x == id);
                        last = last.max(at);
                    }
                }
            }
        }
        if let Some(at) = last.filter(|&at| at + 1 < len0) {
            vs.order[at + 1..vs.len].rotate_right(new);
        }
    }
}

/// The float of a condition (what the product's next reader takes): the
/// forms [`vs_mask_of`] reads back.
fn vs_mask_value(vs: &mut Nir<'_>, k: Mask) -> Result<Val, MaliError> {
    let u = Val::Undef;
    match k {
        Mask::Neg(a) => vs.alu(Alu::Bcsel, a, Val::Const(F32_ZERO), Val::Const(F32_ONE)),
        _ => {
            let c = vs_mask32(vs, k)?;
            vs.alu(Alu::B2f, c, u, u)
        }
    }
}

/// The condition of a product of compare results that separate statements
/// build, `leaf` its factors' conditions in statement order, as Mesa's
/// passes leave it. Each `fmul(v, b2f(c))` is `bcsel(c, v, 0.0)`
/// (nir_opt_algebraic.py), so the product is a nest of selects, the last
/// statement's outermost, and `bcsel(a, bcsel(b, x, 0.0), 0.0)` is
/// `bcsel(iand(a, b), x, 0.0)`. nir_opt_algebraic visits the last
/// instruction first (nir_search.c `nir_algebraic_impl`) and does not
/// visit a select it has just made again, so one run joins the selects in
/// pairs from the outermost, and the next run the pairs. In the first run
/// the second factor's select joins the first's at once (nothing stands
/// between them), and the third then joins that pair when the factors are
/// an odd number; every later select waits for the `fcanonicalize` under
/// it to go. Measured on Mesa 26.2.1's drm-shim with `NIR_DEBUG=print`
/// (deqp_vsuarr_init_multi, nine factors: `iand(iand(iand(c9, c8),
/// iand(c7, c6)), iand(iand(c5, c4), iand(c3, iand(c2, c1))))`).
///
/// `natural`: the first two factors are both a `b2f` when the product is
/// first visited (an expression `a * b * ..`, whose first `fmul(b2f(a),
/// b2f(b))` is `b2f(iand(a, b))` in the factors' order, where a statement
/// chain's first value stands under the `fcanonicalize` that `1.0 * a`
/// left and joins as a select, the later factor first):
/// deqp_vsuarr_init_mat4's `compare_vec4`, `fmax(fmax(w, z), fmax(x, y))`,
/// and `compare_mat4`, `fmax(fmax(c3, c2), fmax(c0, c1))`.
fn vs_mask_tree(vs: &mut Nir<'_>, leaf: &[Mask], natural: bool, anchor: Option<&[u16]>) -> Result<Mask, MaliError> {
    let n = leaf.len();
    if n == 0 || n > MAX_MASK_CHAIN || anchor.is_some_and(|a| a.len() != n) {
        return Err(MaliError::Defect(Defect::IrIndex));
    }
    if n == 1 {
        return Ok(leaf[0]);
    }
    /* where the product of factor `h` (the highest of a join) stood */
    let at = |h: usize| anchor.map(|a| a[h]);
    /* the groups, innermost first, each with its highest factor */
    let mut g = [(leaf[0], 0usize); MAX_MASK_CHAIN];
    let mut ng = 0;
    let first =
        if natural { vs_mask_join(vs, leaf[0], leaf[1], at(1))? } else { vs_mask_join(vs, leaf[1], leaf[0], at(1))? };
    let mut k = if n % 2 == 1 {
        g[0] = (vs_mask_join(vs, leaf[2], first, at(2))?, 2);
        3
    } else {
        g[0] = (first, 1);
        2
    };
    ng += 1;
    while k + 1 < n {
        g[ng] = (vs_mask_join(vs, leaf[k + 1], leaf[k], at(k + 1))?, k + 1);
        ng += 1;
        k += 2;
    }
    while ng > 1 {
        /* pairs from the outermost; an odd one out is the innermost */
        let mut h = [(leaf[0], 0usize); MAX_MASK_CHAIN];
        let odd = ng % 2;
        if odd == 1 {
            h[0] = g[0];
        }
        let np = ng / 2;
        for j in 0..np {
            let (o, i) = (g[ng - 1 - 2 * j], g[ng - 2 - 2 * j]);
            h[odd + np - 1 - j] = (vs_mask_join(vs, o.0, i.0, at(o.1))?, o.1);
        }
        g = h;
        ng = odd + np;
    }
    Ok(g[0].0)
}

/// A product `p * f` of the walk whose operands are the floats of compare
/// results (dEQP's `v_vtxOut *= compare_ivec4(..)`, and `compare_vec4`'s
/// `compare_float(a.x, b.x) * compare_float(a.y, b.y) * ..`): the chain it
/// continues or starts, and the product's value by [`vs_mask_tree`], or
/// None for the walk's other product arms.
///
/// A statement chain starts at `1.0 * f` and is named by its local; an
/// expression's product is named by its last `fmul`. A factor that is a
/// compare's own select joins the chain of the product on its left; a
/// factor that is itself a product is one condition (Mesa's first run sees
/// no `b2f` there and leaves the `fmul` until both sides are one), so it
/// starts a chain of two unless the left side is a chain of such factors.
///
/// The models held, each measured on Mesa 26.2.1's drm-shim:
/// * a statement chain of compares' own selects, any length
///   (deqp_vsuarr_init_multi, deqp_vsuniarr_multi);
/// * an expression or a statement chain of up to four factors, all
///   compares' own selects or all products, the first two in their order
///   (deqp_vsuarr_init_mat4; deqp_vs16ref_uapi_struct_int_ivec4's
///   `compare_ivec4`);
/// * two factors, the second a product (deqp_vs16ref_uapi_struct_int_ivec4's
///   `compare_int(..)` then `compare_ivec4(..)`: `umax(a, ..)` last).
/// * a statement chain of fp16 compares and products of them, any mix
///   ([`vs_model_tree`], the worklist model: deqp_vsuniarr_unused_mat2,
///   deqp_intvalvs_fv_sia6's scalar and `compare_vec4` in turn).
///
/// Any other statement chain whose factors are compares' own selects of
/// booleans and integers and fp16 compares or products of them goes to
/// the worklist model with every kind of leaf ([`vs_model_mixed`]: a
/// scalar `bool == false`, whose `inot` is there before the product is a
/// select; a vector's `==`; a mix of selects and products;
/// deqp_intvalvs_multi_nsa27 has them all).
///
/// What is left is poisoned: an expression's product of mixed kinds, a
/// factor that is neither, a chain beside a struct's matrix member. A
/// poisoned chain of up to three factors keeps the pairwise arms; a longer
/// one, or one with a vector's `==`, has no reference and is refused.
fn vs_chain_step(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    chains: &mut [MaskChain; MAX_MASK_CHAINS],
    id: u32,
    s: &[ir::Src; 3],
    x0: Val,
    x1: Val,
) -> Result<Option<Val>, MaliError> {
    let cur = vs.cur;
    let expr_at = |chains: &[MaskChain; MAX_MASK_CHAINS], v: ir::ValueId, x: Val| {
        chains.iter().position(|c| c.live && !c.stmt && c.block == cur && c.key == v.0 && (c.pairwise || c.root == x))
    };
    /* a place for a new chain: a free one, or that of the expression
     * product made longest ago (one nothing multiplied again: its value
     * went to a sum or a store) */
    let place = |chains: &[MaskChain; MAX_MASK_CHAINS]| {
        chains
            .iter()
            .position(|c| !c.live)
            .or_else(|| (0..MAX_MASK_CHAINS).filter(|&i| !chains[i].stmt).min_by_key(|&i| chains[i].key))
    };
    let word = |vs: &Nir<'_>, v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }));
    /* what an operand is as a factor */
    let factor = |vs: &Nir<'_>, chains: &[MaskChain; MAX_MASK_CHAINS], src: ir::Src, x: Val, k: Mask| {
        let simple = matches!(m.def(src.val), Some(IrOp::Alu(AluOp::Bcsel, _)));
        let nested = expr_at(chains, src.val, x).is_some();
        let vector = matches!(m.def(src.val), Some(IrOp::Alu(AluOp::Bcsel, c))
            if matches!(m.def(c[0].val), Some(IrOp::Alu(AluOp::Ball | AluOp::Bany, _))));
        let neg_word = matches!(k, Mask::Neg(a) if word(vs, a));
        let odd = !(simple || nested) || neg_word;
        Factor { simple, nested, odd, neg_word: neg_word && (simple || nested), vector }
    };
    let statement = match m.def(s[0].val) {
        Some(&IrOp::LoadLocal { local, index: None, .. }) => Some(local.0),
        _ => None,
    };
    let Some(k1) = vs_mask_of(vs, m, x1) else {
        if let Some(l) = statement {
            chains.iter_mut().filter(|c| c.stmt && c.key == l).for_each(|c| c.live = false);
        }
        return Ok(None);
    };
    let f1 = factor(vs, chains, s[1], x1, k1);
    /* the chain the product continues, or the one it starts */
    let at = if let Some(l) = statement {
        if x0 == Val::Const(F32_ONE) {
            chains.iter_mut().filter(|c| c.stmt && c.key == l).for_each(|c| c.live = false);
            let Some(free) = place(chains) else { return Err(MaliError::IntValue) };
            /* the product on the right, before its place can be taken */
            let right = expr_at(chains, s[1].val, x1).map(|c| {
                chains[c].as_factor();
                chains[c].live = false;
                chains[c]
            });
            chains[free] = MaskChain { live: true, stmt: true, key: l, block: vs.cur, root: x1, ..MaskChain::NONE };
            chains[free].push(vs, k1, f1)?;
            /* a product's own value nodes are this chain's now */
            if let Some(r) = right {
                chains[free].prov = r.prov;
                chains[free].nprov = r.nprov;
                chains[free].nvalue = r.nvalue;
            }
            return Ok(None);
        }
        let Some(c) = chains.iter().position(|c| c.live && c.stmt && c.key == l) else { return Ok(None) };
        if chains[c].block != vs.cur || (!chains[c].pairwise && chains[c].root != x0) {
            chains[c].live = false;
            return Ok(None);
        }
        c
    } else {
        let Some(k0) = vs_mask_of(vs, m, x0) else { return Ok(None) };
        let left = expr_at(chains, s[0].val, x0);
        /* a product on the right is one factor beside the whole left
         * side, unless the left side is a chain of products */
        let extend = left.filter(|&c| !f1.nested || chains[c].nested == chain_all(chains[c].n));
        match extend {
            Some(c) => c,
            None => {
                let f0 = factor(vs, chains, s[0], x0, k0);
                let mut c = MaskChain { live: true, key: id, block: vs.cur, root: x0, ..MaskChain::NONE };
                c.push(vs, k0, f0)?;
                if let Some(l) = left {
                    chains[l].as_factor();
                    c.prov = chains[l].prov;
                    c.nprov = chains[l].nprov;
                    c.nvalue = chains[l].nvalue;
                    chains[l].live = false;
                }
                /* not the place of the product on the right, which is read
                 * below */
                let right = expr_at(chains, s[1].val, x1);
                let free = chains.iter().position(|c| !c.live).or_else(|| {
                    (0..MAX_MASK_CHAINS).filter(|&i| !chains[i].stmt && Some(i) != right).min_by_key(|&i| chains[i].key)
                });
                let Some(free) = free else { return Err(MaliError::IntValue) };
                chains[free] = c;
                free
            }
        }
    };
    /* the right side's own value nodes go with it */
    if let Some(r) = expr_at(chains, s[1].val, x1) {
        let mut right = chains[r];
        chains[r].live = false;
        right.as_factor();
        right.drop_prov(vs);
    }
    let mut c = chains[at];
    /* the chain's last value is read here alone */
    c.drop_prov(vs);
    c.push(vs, k1, f1)?;
    if !c.stmt {
        c.key = id;
    }
    let n = c.n;
    let all = chain_all(n);
    let (simple, nested) = (c.simple == all, c.nested == all);
    let second_nested = n == 2 && c.nested & 2 != 0;
    /* a statement chain of fp16 compares with a product among its factors
     * (`v *= compare_mat4(..)`, `v *= compare_mat2(..)`): the worklist
     * model's tree ([`vs_model_tree`]), which takes the products apart */
    let modelled = c.stmt && !c.odd_other && !c.pairwise && c.nested != 0 && vs_model_ok(vs, &c.leaf[..n]);
    let model = match (c.odd, c.stmt) {
        _ if modelled => Some(true),
        (true, _) => None,
        (false, true) if simple => Some(false),
        (false, _) if (simple || nested) && n <= 4 => Some(true),
        (false, _) if second_nested => Some(true),
        _ => None,
    };
    /* a statement chain no model above holds, each factor a compare's own
     * select or a product of fp16 compares: the worklist model with every
     * kind of leaf ([`vs_model_mixed`]) */
    /* not beside a struct's mediump matrix member ([`member16`]): its
     * words are narrowed and paired by load pieces ([`pair_narrowings`]),
     * and this model's order of them beside the boolean leaves has one
     * reference only, the arrangement [`vs_member16_measured`] names */
    let boolean = model.is_none()
        && c.stmt
        && !c.pairwise
        && (!vs.members16 || vs_member16_measured(vs, &c.leaf[..n], c.simple, c.nested))
        && (0..n).all(|k| match c.leaf[k] {
            Mask::Cmp16(..) => vs_model_ok(vs, &c.leaf[k..k + 1]),
            Mask::Zero(_) => c.simple & (1 << k) != 0,
            /* a boolean the model does not look into: a bool uniform's
             * word, an integer compare, or a vector's `==` of such (a
             * 32-bit float compare would merge with its like by `fmax` in
             * Mesa, which this model has only at 16 bits) */
            Mask::Pos(v) | Mask::Neg(v) => {
                c.simple & (1 << k) != 0
                    && (word(vs, v)
                        || matches!(vs_alu_of(vs, v), Some((Alu::Icmp(_) | Alu::Iand | Alu::Ior | Alu::Inot, _)))
                            && vs_bool_tree(vs, v, 0))
            }
        });
    let Some(natural) = model.or(boolean.then_some(false)) else {
        /* beside a vector's `==` the pairwise arms have no reference
         * either (deqp_vsuniarr2_bvec3_part's `compare_vec3` and two
         * `compare_bvec3`) */
        c.pairwise = true;
        c.nprov = 0;
        c.nvalue = 0;
        chains[at] = c;
        return if n > 3 || c.vector { Err(MaliError::IntValue) } else { Ok(None) };
    };
    if c.pairwise {
        chains[at].live = false;
        return Err(MaliError::IntValue);
    }
    let (leaf, anchor) = (c.leaf, c.anchor);
    let n0 = vs.n;
    let t = if boolean {
        vs_model_mixed(vs, &leaf[..n], c.vecs, at, &mut c.nemit)?
    } else if modelled {
        vs_model_tree(vs, &leaf[..n])?
    } else {
        vs_mask_tree(vs, &leaf[..n], natural, c.stmt.then_some(&anchor[..n]))?
    };
    if !c.stmt {
        vs_note_expr(vs, t, &leaf[..n]);
    }
    /* a statement chain's joins stay where they are; its value's nodes
     * and all of an expression's go when the chain is read again (not a
     * word's load or the two-lane `fadd` of [`vs_vectorize16`], which
     * stand with the factors) */
    let keep = if c.stmt { vs.n } else { n0 };
    let value0 = vs.n;
    let v = vs_mask_value(vs, t)?;
    c.nvalue = vs.n - value0;
    for id in keep..vs.n {
        let nd = vs.nodes[id];
        let factor = matches!(nd, NirNode { kind: Kind::Uniform { .. }, .. })
            || matches!(nd, NirNode { kind: Kind::Alu(Alu::Fadd | Alu::Vec2), bits: 16, width: 2, .. });
        if factor {
            continue;
        }
        if c.nprov == c.prov.len() {
            return Err(MaliError::IntValue);
        }
        c.prov[c.nprov] = id as u16;
        c.nprov += 1;
    }
    c.root = v;
    chains[at] = c;
    Ok(Some(v))
}

/// The bits of a [`MaskChain`]'s `n` factors, all set: up to
/// [`MAX_MASK_CHAIN`] (32) of them, which a chain of texel compares reaches
/// (`(1 << 32) - 1` does not fit a shift of a `u32`).
fn chain_all(n: usize) -> u32 {
    ((1u64 << n) - 1) as u32
}

/// Records expression product `t` of factors `leaf` ([`Nir::exprs`]) when
/// they are all fp16 compares of one constant: a product that only grew
/// by its last factor takes the place of its shorter self.
fn vs_note_expr(vs: &mut Nir<'_>, t: Mask, leaf: &[Mask]) {
    let n = leaf.len();
    let Mask::Cmp16(Val::Lane(root, _), false, c) = t else { return };
    if n > 4 || !leaf.iter().all(|k| matches!(*k, Mask::Cmp16(_, _, d) if d == c)) {
        return;
    }
    let mut e = ExprProd { root, n: n as u8, ..ExprProd::NONE };
    e.leaf[..n].copy_from_slice(leaf);
    if vs.nexpr > 0 {
        let last = &mut vs.exprs[(vs.nexpr - 1) % MAX_EXPRS];
        if usize::from(last.n) + 1 == n && mask_eq(&last.leaf[..n - 1], &leaf[..n - 1]) {
            *last = e;
            return;
        }
    }
    vs.exprs[vs.nexpr % MAX_EXPRS] = e;
    vs.nexpr += 1;
}

/// Two lists of conditions are the same.
fn mask_eq(a: &[Mask], b: &[Mask]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y)
}

/// The expression product whose `fmax` tree has root `root`, the latest.
fn vs_expr_of(vs: &Nir<'_>, root: u16) -> Option<ExprProd> {
    (0..vs.nexpr.min(MAX_EXPRS)).map(|k| vs.exprs[(vs.nexpr - 1 - k) % MAX_EXPRS]).find(|e| e.root == root)
}

/// The one statement chain beside a struct's mediump matrix member
/// ([`member16`]) that [`vs_model_mixed`] is measured on, byte-equal to
/// Mesa 26.2.1's words (deqp_vsuniarr2_struct_nested, dEQP's
/// uniform_api.random.74; docs/notes/mali-deqp-intval.md section 12): a
/// float's compare, a bool word's `== false`, the product of the member's
/// compares and an integer vector's `== 0`, in this order. Any other
/// arrangement beside such a member has no reference and stays refused.
fn vs_member16_measured(vs: &Nir<'_>, leaf: &[Mask], simple: u32, nested: u32) -> bool {
    let word = |v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }));
    simple == 0b1011
        && nested == 0b0100
        && matches!(*leaf, [Mask::Cmp16(_, true, a), Mask::Neg(w), Mask::Cmp16(_, false, b), Mask::Zero(_)]
            if a == b && word(w))
}

/// The leaves [`vs_model_tree`] takes: those of `compare_mat4` products in
/// a chain of eight and more (deqp_vsuniarr_nested_mat: 96).
const MAX_MODEL_LEAVES: usize = 160;

/// The factors `leaf` of a statement chain are fp16 compares of one
/// constant or the [`ExprProd`]s of such, down to the compares, at most
/// [`MAX_MODEL_LEAVES`] of them: [`vs_model_tree`] takes them.
fn vs_model_ok(vs: &Nir<'_>, leaf: &[Mask]) -> bool {
    fn count(vs: &Nir<'_>, k: Mask, c: u16, depth: u8) -> Option<usize> {
        match k {
            Mask::Cmp16(_, true, d) if d == c => Some(1),
            Mask::Cmp16(Val::Lane(r, _), false, d) if d == c && depth < 4 => {
                let e = vs_expr_of(vs, r)?;
                e.leaf[..usize::from(e.n)].iter().try_fold(0, |s, &k| Some(s + count(vs, k, c, depth + 1)?))
            }
            /* a uniform word's `== false` ([`vs_model_tree`]'s boolean
             * leaf), a factor of the statement chain itself */
            Mask::Neg(Val::Lane(n, _))
                if depth == 0
                    && matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }) =>
            {
                Some(1)
            }
            _ => None,
        }
    }
    let Some(c) = leaf.iter().find_map(|k| match *k {
        Mask::Cmp16(_, _, c) => Some(c),
        _ => None,
    }) else {
        return false;
    };
    leaf.iter().try_fold(0, |s, &k| Some(s + count(vs, k, c, 0)?)).is_some_and(|t| t <= MAX_MODEL_LEAVES)
}

/// The condition of a statement chain [`vs_model_ok`] takes, as Mesa's
/// nir_opt_algebraic leaves it (super::andtree, the worklist model): its
/// products taken apart down to the compares (`compare_mat4`'s columns,
/// their lanes), the `fmax` joins built in the order the model's program
/// holds them among the compares, each after the one before it
/// (deqp_vsuniarr_unused_mat2's `FMAX(c0, c1)` and `FMAX(c2, ..)` after
/// column 3). The joins the expression products made already are the same
/// nodes (CSE'd).
fn vs_model_tree(vs: &mut Nir<'_>, leaf: &[Mask]) -> Result<Mask, MaliError> {
    use super::andtree::Ref;
    fn emit(vs: &mut Nir<'_>, k: Mask, leaves: &mut [Mask], nl: &mut usize) -> Result<u16, MaliError> {
        match k {
            Mask::Cmp16(_, true, _) => {
                let i = *nl;
                *leaves.get_mut(i).ok_or(MaliError::IntValue)? = k;
                *nl += 1;
                vs.model.leaf(i as u16)
            }
            Mask::Cmp16(Val::Lane(r, _), false, _) => {
                let e = vs_expr_of(vs, r).ok_or(MaliError::IntValue)?;
                let mut ids = [0u16; 4];
                for j in 0..usize::from(e.n) {
                    ids[j] = emit(vs, e.leaf[j], leaves, nl)?;
                }
                let mut v = ids[0];
                for &f in &ids[1..usize::from(e.n)] {
                    v = vs.model.fmul(v, f)?;
                }
                Ok(v)
            }
            Mask::Neg(_) => {
                let i = *nl;
                *leaves.get_mut(i).ok_or(MaliError::IntValue)? = k;
                *nl += 1;
                vs.model.bool_neg(i as u16)
            }
            _ => Err(MaliError::IntValue),
        }
    }
    let Some(c) = leaf.iter().find_map(|k| match *k {
        Mask::Cmp16(_, _, c) => Some(c),
        _ => None,
    }) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let mut leaves = [Mask::Pos(Val::Undef); MAX_MODEL_LEAVES];
    let mut nl = 0usize;
    vs.model.clear();
    let mut v = vs.model.one();
    for &k in leaf {
        let e = emit(vs, k, &mut leaves, &mut nl)?;
        v = vs.model.fmul(v, e)?;
    }
    vs.model.out(v)?;
    if leaf.iter().any(|k| matches!(k, Mask::Neg(_))) {
        return vs_model_mask(vs, &leaves[..nl], c);
    }
    let root = vs.model.solve()?;
    /* the program's leaves and joins, in its order */
    let mut items = [(0u16, None::<(Ref, Ref)>, 0u16); 2 * MAX_MODEL_LEAVES];
    let mut ni = 0;
    for (id, r, ops) in vs.model.items() {
        let slot = items.get_mut(ni).ok_or(MaliError::IntValue)?;
        *slot = (id, ops, if let Ref::Leaf(k) = r { k } else { u16::MAX });
        ni += 1;
    }
    let mask = |vs: &Nir<'_>, r: Ref| -> Result<Mask, MaliError> {
        match r {
            Ref::Leaf(k) => leaves.get(usize::from(k)).copied().ok_or(MaliError::Defect(Defect::IrIndex)),
            Ref::Max(id) => {
                let t = vs.model.tag[usize::from(id)];
                Ok(Mask::Cmp16(Val::Lane((t >> 8) as u16, t as u8), false, c))
            }
        }
    };
    let mut floor: Option<u16> = None;
    for &(id, ops, k) in &items[..ni] {
        match ops {
            None => {
                if let Some(&Mask::Cmp16(x, ..)) = leaves.get(usize::from(k)) {
                    floor = lane_node(x).or(floor);
                }
            }
            Some((a, b)) => {
                let (ma, mb) = (mask(vs, a)?, mask(vs, b)?);
                let Mask::Cmp16(Val::Lane(n, l), ..) = vs_mask_join(vs, ma, mb, floor)? else {
                    return Err(MaliError::IntValue);
                };
                vs.model.tag[usize::from(id)] = u32::from(n) << 8 | u32::from(l);
                floor = Some(n);
            }
        }
    }
    mask(vs, root)
}

/// [`vs_model_tree`] of a chain with a uniform word's `== false` among its
/// factors ([`super::andtree::Model::bool_neg`]): Mesa leaves an `iand`
/// tree of 16-bit compares of `fmax` trees and of the word's `inot`
/// (`i2i16` of it, which reads its low half), widened once at the end
/// (deqp_vsuniarr3_r99, random.99's `compare_bool(u_var0[0], false)`
/// before two `compare_mat4`s: `LSHIFT_OR.i32 r1, 0x0, 0x0.b00, u5.w1.not`,
/// `FCMP_OR.v2f16.lt.m1 r2, r3^.h00, u14.w0, 0x0`, `LSHIFT_AND.v2i16 r1,
/// r2^.h00, 0x0.b00, r1^`, then `S16_TO_S32` of the last `iand`). Each node
/// goes where the model's program holds it among the leaves, as the
/// `fmax` joins do. `leaves` are the compares' and words' conditions,
/// `c` the compares' constant.
fn vs_model_mask(vs: &mut Nir<'_>, leaves: &[Mask], c: u16) -> Result<Mask, MaliError> {
    use super::andtree::{Op, Ref};
    let u = Val::Undef;
    let root = vs.model.solve_mask()?;
    let tagged = |vs: &Nir<'_>, id: u16| {
        let t = vs.model.tag[usize::from(id)];
        Val::Lane((t >> 8) as u16, t as u8)
    };
    let mask = |vs: &Nir<'_>, r: Ref| -> Result<Mask, MaliError> {
        match r {
            Ref::Leaf(k) => leaves.get(usize::from(k)).copied().ok_or(MaliError::Defect(Defect::IrIndex)),
            Ref::Max(id) => Ok(Mask::Cmp16(tagged(vs, id), false, c)),
        }
    };
    let mut floor: Option<u16> = None;
    let mut k = 0;
    while let Some((id, ins)) = vs.model.at(k) {
        k += 1;
        let mut len0 = vs.len;
        let made = match ins.op {
            Op::Leaf => {
                if let Some(&Mask::Cmp16(x, ..)) = leaves.get(usize::from(ins.src[0])) {
                    floor = lane_node(x).or(floor);
                }
                continue;
            }
            Op::Fmax => {
                let refs = (vs.model.ref_of(ins.src[0]), vs.model.ref_of(ins.src[1]));
                let (Some(a), Some(b)) = refs else { return Err(MaliError::IntValue) };
                let (ma, mb) = (mask(vs, a)?, mask(vs, b)?);
                let Mask::Cmp16(v, ..) = vs_mask_join(vs, ma, mb, floor)? else { return Err(MaliError::IntValue) };
                v
            }
            /* a compare goes right before its first user
             * (bifrost_nir.c's `nir_opt_move` of `nir_move_comparisons`):
             * made with its `iand` below */
            Op::Flt => continue,
            /* made with its `iand` below */
            Op::Inot => continue,
            Op::Iand => {
                let mut x = [u; 2];
                /* a word's `inot` first, then a compare
                 * ([`move_before_users_by`]'s note) */
                for (j, o) in x.iter_mut().enumerate() {
                    let src = ins.src[j];
                    if vs.model.ins(src).op == Op::Inot {
                        let w = vs.model.ins(vs.model.ins(src).src[0]);
                        let Some(&Mask::Neg(a)) = leaves.get(usize::from(w.src[0])) else {
                            return Err(MaliError::IntValue);
                        };
                        *o = vs.alu(Alu::Inot, a, u, u)?;
                        /* one the walk made already, read by nothing in the
                         * order: here */
                        if let Val::Lane(id, _) = *o {
                            let at = vs.order[..len0].iter().position(|&y| y == id);
                            let read = vs.uses(id).any(|(r, _)| vs.order[..vs.len].contains(&r));
                            if let (Some(at), false) = (at, read) {
                                vs.order.copy_within(at + 1..vs.len, at);
                                vs.order[vs.len - 1] = id;
                                len0 -= 1;
                            }
                        }
                    }
                }
                for (j, o) in x.iter_mut().enumerate() {
                    let src = ins.src[j];
                    if vs.model.ins(src).op == Op::Inot {
                        continue;
                    }
                    *o = if vs.model.ins(src).op == Op::Flt {
                        let r = vs.model.ref_of(vs.model.ins(src).src[0]).ok_or(MaliError::IntValue)?;
                        let Mask::Cmp16(x, leaf, d) = mask(vs, r)? else { return Err(MaliError::IntValue) };
                        let x = if leaf { vs.alu_sized(Alu::Fabs, 16, x, u, u)? } else { x };
                        vs.alu_sized(Alu::Fcmp(Cmpf::Lt), 16, x, Val::Const(u32::from(d) * 0x1_0001), u)?
                    } else {
                        tagged(vs, src)
                    };
                }
                let v = vs.alu_sized(Alu::Iand, 16, x[0], x[1], u)?;
                vs_place_after(vs, len0, floor);
                v
            }
            _ => continue,
        };
        let Val::Lane(n, l) = made else { return Err(MaliError::IntValue) };
        vs.model.tag[usize::from(id)] = u32::from(n) << 8 | u32::from(l);
        /* a node the walk made before (the word's `inot`, a join CSE'd
         * with the expression's) does not move the place back */
        let at = |vs: &Nir<'_>, x: u16| vs.order[..vs.len].iter().position(|&y| y == x);
        if floor.is_none_or(|f| at(vs, n) > at(vs, f)) {
            floor = Some(n);
        }
    }
    let t = tagged(vs, root);
    Ok(Mask::Pos(vs.alu(Alu::I2i32, t, u, u)?))
}

/// The 32-bit boolean `v` is built of bool uniforms' words and integer
/// compares alone (`iand`, `ior`, `inot` over them): what [`vs_reduce`]
/// makes of a `bvecN ==` or an `ivecN ==`.
fn vs_bool_tree(vs: &Nir<'_>, v: Val, depth: u8) -> bool {
    let word = |v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }));
    if word(v) {
        return true;
    }
    match vs_alu_of(vs, v) {
        Some((Alu::Icmp(_), _)) => matches!(v, Val::Lane(n, _) if vs.nodes[n as usize].bits == 32),
        Some((Alu::Iand | Alu::Ior, [a, b, _])) if depth < 8 => {
            vs_bool_tree(vs, a, depth + 1) && vs_bool_tree(vs, b, depth + 1)
        }
        Some((Alu::Inot, [a, ..])) if depth < 8 => vs_bool_tree(vs, a, depth + 1),
        _ => false,
    }
}

/// What a value of [`vs_model_mixed`]'s program is while its tree is
/// built (kept in the model's per-instruction word, [`Ev::pack`]).
#[derive(Clone, Copy)]
enum Ev {
    None,
    /// `flt(x, c)` at 16 bits, the compare (and with `true` the `fabs`)
    /// still to make.
    Cmp(Val, bool),
    /// A 32-bit boolean, with `true` its `inot` still to make.
    Bool(Val, bool),
    /// `ieq(x, 0)` of a 32-bit word, the compare still to make.
    Zero(Val),
    /// A 32-bit word a zero test reads.
    Word(Val),
    /// A 16-bit mask.
    M16(Val),
}

impl Ev {
    fn pack(self) -> Result<u32, MaliError> {
        let (kind, v, flag) = match self {
            Ev::None => return Ok(0),
            Ev::Cmp(v, f) => (1, v, f),
            Ev::Bool(v, f) => (2, v, f),
            Ev::Zero(v) => (3, v, false),
            Ev::Word(v) => (4, v, false),
            Ev::M16(v) => (5, v, false),
        };
        match v {
            Val::Lane(n, l) => Ok(kind << 29 | u32::from(flag) << 28 | u32::from(n) << 8 | u32::from(l)),
            _ => Err(MaliError::IntValue),
        }
    }

    fn unpack(t: u32) -> Ev {
        let v = Val::Lane((t >> 8) as u16, t as u8);
        let flag = t & 1 << 28 != 0;
        match t >> 29 {
            1 => Ev::Cmp(v, flag),
            2 => Ev::Bool(v, flag),
            3 => Ev::Zero(v),
            4 => Ev::Word(v),
            5 => Ev::M16(v),
            _ => Ev::None,
        }
    }
}

/// The condition of a statement chain no other model of [`vs_chain_step`]
/// holds, as Mesa's passes leave it (super::andtree, the worklist model
/// with every kind of leaf): fp16 compares and the products of them
/// ([`vs_model_tree`]'s leaves), a bool's word, a scalar `bool == false`
/// (its `inot`), a scalar `int == 0`, and a vector's `==`, which is one
/// boolean to the optimisation loop (`ball_iequal`). The model gives the
/// tree and its order: fp16 compares of one constant merge by `fmax` only
/// where an `iand` holds two of them (deqp_intvalvs_rnd90: `iand(iand(V,
/// flt(c2)), flt(fmax(c0, c1)))`, two `FCMP_OR`).
///
/// The vector's `==` is lowered after the loop, where the walk made it
/// ([`vs_reduce`]), and the runs after that leave two rules to apply up
/// the tree: an `iand` of two `inot`s is the `inot` of their `ior`
/// (nir_opt_algebraic.py:1783; deqp_intvalvs_bb_struct2: one `ior` chain
/// of the five words and a select with swapped arms), and an `iand` of two
/// zero tests the zero test of their `umax` (:1383). An `inot` or a
/// compare that stays is made where its reader stands.
///
/// `pan_nir_lower_bool_to_bitsize` gives an `iand` the size of its first
/// source: a 16-bit compare first makes it 16 bits wide, reading the low
/// half of a 32-bit second source (deqp_intvalvs_rnd76: `LSHIFT_AND.v2i16
/// r0, r0^.h00, 0x0.b00, r1^`); a 32-bit first source widens a 16-bit
/// second (`S16_TO_S32`, deqp_intvalvs_rnd90).
///
/// `emit` holds the nodes made for the chain's last value, which go
/// first: each statement's tree is another.
fn vs_model_mixed(
    vs: &mut Nir<'_>,
    leaf: &[Mask],
    vecs: u32,
    slot: usize,
    nemit: &mut usize,
) -> Result<Mask, MaliError> {
    use super::andtree::Op;
    let u = Val::Undef;
    let e0 = slot * MAX_BOOL_NODES;
    if e0 + MAX_BOOL_NODES > vs.chain_emit.len() || *nemit > MAX_BOOL_NODES {
        return Err(MaliError::Defect(Defect::IrIndex));
    }
    /* an fp16 compare or a product of them, down to the compares */
    fn fp16(vs: &mut Nir<'_>, k: Mask, leaves: &mut [Mask], nl: &mut usize) -> Result<u16, MaliError> {
        match k {
            Mask::Cmp16(_, true, _) => {
                let i = *nl;
                *leaves.get_mut(i).ok_or(MaliError::IntValue)? = k;
                *nl += 1;
                vs.model.leaf(i as u16)
            }
            Mask::Cmp16(Val::Lane(r, _), false, _) => {
                let e = vs_expr_of(vs, r).ok_or(MaliError::IntValue)?;
                let mut ids = [0u16; 4];
                for j in 0..usize::from(e.n) {
                    ids[j] = fp16(vs, e.leaf[j], leaves, nl)?;
                }
                let mut v = ids[0];
                for &f in &ids[1..usize::from(e.n)] {
                    v = vs.model.fmul(v, f)?;
                }
                Ok(v)
            }
            _ => Err(MaliError::IntValue),
        }
    }
    /* the last value's nodes, when nothing else reads them */
    let old = |vs: &Nir<'_>, id: u16| vs.chain_emit[e0..e0 + *nemit].contains(&id);
    if !(0..*nemit).any(|k| vs.uses(vs.chain_emit[e0 + k]).any(|(r, _)| !old(vs, r))) {
        for k in 0..*nemit {
            let id = vs.chain_emit[e0 + k];
            if let Some(at) = vs.order[..vs.len].iter().position(|&x| x == id) {
                vs.order.copy_within(at + 1..vs.len, at);
                vs.len -= 1;
            }
        }
    }
    *nemit = 0;
    let c = leaf.iter().find_map(|k| match *k {
        Mask::Cmp16(_, _, c) => Some(c),
        _ => None,
    });
    let mut leaves = [Mask::Pos(Val::Undef); MAX_MODEL_LEAVES];
    let mut nl = 0usize;
    vs.model.clear();
    let mut v = vs.model.one();
    for (k, &m) in leaf.iter().enumerate() {
        let vector = vecs & (1 << k) != 0;
        let e = match m {
            Mask::Cmp16(_, _, d) if Some(d) == c => fp16(vs, m, &mut leaves, &mut nl)?,
            Mask::Cmp16(..) => return Err(MaliError::IntValue),
            Mask::Zero(_) if !vector => vs.model.zero_leaf(k as u16)?,
            Mask::Neg(_) if !vector => vs.model.bool_leaf(k as u16, true)?,
            Mask::Zero(_) | Mask::Neg(_) | Mask::Pos(_) => vs.model.bool_leaf(k as u16, false)?,
        };
        v = vs.model.fmul(v, e)?;
    }
    vs.model.out(v)?;
    let root = vs.model.solve_bool()?;
    /* which values are negated, and which of those have a reader that
     * takes the `inot` itself (bit 0, bit 1): Mesa's `inot` stands where
     * the model has it, before the compare of the reader's other side,
     * which `nir_opt_move` puts last (deqp_vsuniarr3_r99: `LSHIFT_OR.i32
     * r1, 0x0, 0x0.b00, u5.w1.not`, then the `FCMP_OR.v2f16`, then their
     * `LSHIFT_AND.v2i16`) */
    let mut k = 0;
    while let Some((id, ins)) = vs.model.at(k) {
        k += 1;
        let neg = |vs: &Nir<'_>, s: u16| vs.model.tag.get(usize::from(s)).is_some_and(|t| t & 1 != 0);
        let t = match ins.op {
            Op::BoolLeaf => {
                let j = usize::from(ins.src[0]);
                u32::from(vecs & (1 << j) != 0 && matches!(leaf.get(j), Some(Mask::Neg(_))))
            }
            Op::Inot => u32::from(!neg(vs, ins.src[0])),
            Op::Iand | Op::Ior => {
                let both = neg(vs, ins.src[0]) && neg(vs, ins.src[1]);
                if !both {
                    for s in &ins.src[..2] {
                        if let Some(t) = vs.model.tag.get_mut(usize::from(*s)) {
                            *t |= 2;
                        }
                    }
                }
                u32::from(both)
            }
            _ => 0,
        };
        vs.model.tag[usize::from(id)] = t;
    }
    let at = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&x| x == id);
    /* a node after `floor` and after what it reads; one that stands
     * unread from an earlier statement's tree is made again */
    let mut made = |vs: &mut Nir<'_>, nd: NirNode, floor: &mut Option<u16>| -> Result<Val, MaliError> {
        if let Some(n) = vs.order[..vs.len].iter().copied().find(|&o| vs.nodes[o as usize] == nd) {
            if vs.uses(n).next().is_some() || floor.and_then(|f| at(vs, f)) < at(vs, n) {
                if floor.and_then(|f| at(vs, f)) < at(vs, n) {
                    *floor = Some(n);
                }
                return Ok(Val::Lane(n, 0));
            }
            if let Some(p) = at(vs, n) {
                vs.order.copy_within(p + 1..vs.len, p);
                vs.len -= 1;
            }
        }
        let mut last = floor.and_then(|f| at(vs, f));
        for s in nd.src {
            if let Val::Lane(id, _) | Val::Pair(id, _) = s {
                last = last.max(at(vs, id));
            }
        }
        let n = match last {
            Some(p) if p + 1 < vs.len => vs.insert_before(p + 1, nd)?,
            _ => vs.push_node(nd)?,
        };
        if *nemit == MAX_BOOL_NODES {
            return Err(MaliError::IntValue);
        }
        vs.chain_emit[e0 + *nemit] = n;
        *nemit += 1;
        *floor = Some(n);
        Ok(Val::Lane(n, 0))
    };
    let n32 = |op: Alu, a: Val, b: Val| NirNode { kind: Kind::Alu(op), src: [a, b, Val::Undef], bits: 32, width: 1 };
    let n16 = |op: Alu, a: Val, b: Val| NirNode { kind: Kind::Alu(op), src: [a, b, Val::Undef], bits: 16, width: 1 };
    let half = Val::Const(u32::from(c.unwrap_or(0)) * 0x1_0001);
    let mut floor: Option<u16> = None;
    let mut k = 0;
    while let Some((id, ins)) = vs.model.at(k) {
        k += 1;
        let (op, src) = (ins.op, ins.src);
        let inot_here = vs.model.tag[usize::from(id)] & 3 == 3;
        let of = |vs: &Nir<'_>, s: u16| Ev::unpack(vs.model.tag.get(usize::from(s)).copied().unwrap_or(0));
        let e = match op {
            Op::Leaf => {
                let Some(&Mask::Cmp16(x, ..)) = leaves.get(usize::from(src[0])) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                floor = lane_node(x).or(floor);
                Ev::Cmp(x, true)
            }
            Op::Flt => of(vs, src[0]),
            Op::Fmax => {
                let (Ev::Cmp(a, al), Ev::Cmp(b, bl), Some(c)) = (of(vs, src[0]), of(vs, src[1]), c) else {
                    return Err(MaliError::IntValue);
                };
                let Mask::Cmp16(m @ Val::Lane(n, _), ..) =
                    vs_mask_join(vs, Mask::Cmp16(a, al, c), Mask::Cmp16(b, bl, c), floor)?
                else {
                    return Err(MaliError::IntValue);
                };
                floor = Some(n);
                Ev::Cmp(m, false)
            }
            Op::BoolLeaf => {
                let j = usize::from(src[0]);
                let vector = vecs & (1 << j) != 0;
                let (e, v) = match leaf.get(j) {
                    Some(&Mask::Pos(v)) => (Ev::Bool(v, false), v),
                    Some(&Mask::Neg(v)) => (Ev::Bool(v, vector), v),
                    Some(&Mask::Zero(v)) if vector => (Ev::Zero(v), v),
                    Some(&Mask::Zero(v)) => (Ev::Word(v), v),
                    _ => return Err(MaliError::IntValue),
                };
                /* the vector's own nodes stand at its statement */
                if let (true, Val::Lane(n, _)) = (vector, v) {
                    floor = Some(n);
                }
                e
            }
            Op::Ieq0 => match of(vs, src[0]) {
                Ev::Word(x) => Ev::Zero(x),
                _ => return Err(MaliError::IntValue),
            },
            Op::Umax => match (of(vs, src[0]), of(vs, src[1])) {
                (Ev::Word(a), Ev::Word(b)) => Ev::Word(made(vs, n32(Alu::Umax, a, b), &mut floor)?),
                _ => return Err(MaliError::IntValue),
            },
            Op::Inot => match of(vs, src[0]) {
                Ev::Bool(v, neg) => Ev::Bool(v, !neg),
                _ => return Err(MaliError::IntValue),
            },
            Op::Iand | Op::Ior => {
                let and = op == Op::Iand;
                match (of(vs, src[0]), of(vs, src[1])) {
                    (Ev::Bool(a, true), Ev::Bool(b, true)) => {
                        Ev::Bool(made(vs, n32(if and { Alu::Ior } else { Alu::Iand }, a, b), &mut floor)?, true)
                    }
                    (Ev::Zero(a), Ev::Zero(b)) if and => Ev::Zero(made(vs, n32(Alu::Umax, a, b), &mut floor)?),
                    (a, b) => {
                        /* each side as a mask: its value and its width */
                        let mut side =
                            |vs: &mut Nir<'_>, e: Ev, floor: &mut Option<u16>| -> Result<(Val, u8), MaliError> {
                                Ok(match e {
                                    Ev::Cmp(x, leaf) => {
                                        let x = if leaf { made(vs, n16(Alu::Fabs, x, u), floor)? } else { x };
                                        (made(vs, n16(Alu::Fcmp(Cmpf::Lt), x, half), floor)?, 16)
                                    }
                                    Ev::Bool(v, true) => (made(vs, n32(Alu::Inot, v, u), floor)?, 32),
                                    Ev::Bool(v, false) => (v, 32),
                                    Ev::Zero(x) => (made(vs, n32(Alu::Icmp(Cmpf::Eq), x, Val::Const(0)), floor)?, 32),
                                    Ev::M16(v) => (v, 16),
                                    Ev::Word(_) | Ev::None => return Err(MaliError::IntValue),
                                })
                            };
                        let (a, ab) = side(vs, a, &mut floor)?;
                        let (b, bb) = side(vs, b, &mut floor)?;
                        let alu = if and { Alu::Iand } else { Alu::Ior };
                        if ab == 16 {
                            Ev::M16(made(vs, n16(alu, a, b), &mut floor)?)
                        } else {
                            let b = if bb == 16 { made(vs, n32(Alu::I2i32, b, u), &mut floor)? } else { b };
                            Ev::Bool(made(vs, n32(alu, a, b), &mut floor)?, false)
                        }
                    }
                }
            }
            Op::B2f | Op::Out => {
                vs.model.tag[usize::from(id)] = 0;
                continue;
            }
            _ => return Err(MaliError::IntValue),
        };
        let e = match e {
            Ev::Bool(v, true) if inot_here => Ev::Bool(made(vs, n32(Alu::Inot, v, u), &mut floor)?, false),
            e => e,
        };
        vs.model.tag[usize::from(id)] = e.pack()?;
    }
    match (Ev::unpack(vs.model.tag[usize::from(root)]), c) {
        (Ev::Cmp(x, leaf), Some(c)) => Ok(Mask::Cmp16(x, leaf, c)),
        (Ev::Bool(v, true), _) => Ok(Mask::Neg(v)),
        (Ev::Bool(v, false), _) => Ok(Mask::Pos(v)),
        (Ev::Zero(x), _) => Ok(Mask::Zero(x)),
        (Ev::M16(v), _) => Ok(Mask::Pos(made(vs, n32(Alu::I2i32, v, u), &mut floor)?)),
        _ => Err(MaliError::IntValue),
    }
}

/// The node a lane `v` is of.
fn lane_node(v: Val) -> Option<u16> {
    match v {
        Val::Lane(n, _) => Some(n),
        _ => None,
    }
}

/// `fmul(b2f(a), b2f(b))` of two [`vs_cmp_side`]s of one constant `c`:
/// `b2f(iand(a, b))` (nir_opt_algebraic.py:1679), `iand(flt(x, c), flt(y,
/// c))` is `flt(fmax(x, y), c)` (:1159), all at 16 bits as lower_precision
/// leaves the mediump compares; the `b2f32` of the 16-bit mask is
/// `S16_TO_S32` then `CSEL.u32.eq` (deqp_unitype_vsapi_mat2: `FMAX.v2f16 r0,
/// u5.w1.abs.h00, u5.w1.abs.h11` per column, their `FMAX.v2f16`, then
/// `FCMP_OR.v2f16.lt.m1 r0, r0^.h00, u6.w1, 0x0` of the fp16 0.05 pair).
fn vs_cmp_and(vs: &mut Nir<'_>, p: Val, q: Val) -> Result<Option<Val>, MaliError> {
    let (Some((x, xl, c)), Some((y, yl, d))) = (vs_cmp_side(vs, p), vs_cmp_side(vs, q)) else {
        return Ok(None);
    };
    if c != d {
        return Ok(None);
    }
    let h = c;
    let u = Val::Undef;
    let x = if xl { vs.alu_sized(Alu::Fabs, 16, x, u, u)? } else { x };
    let y = if yl { vs.alu_sized(Alu::Fabs, 16, y, u, u)? } else { y };
    let mx = vs.alu_sized(Alu::Fmax, 16, x, y, u)?;
    let k = vs.alu_sized(Alu::Fcmp(Cmpf::Lt), 16, mx, Val::Const(u32::from(h) * 0x1_0001), u)?;
    let m = vs.alu(Alu::I2i32, k, u, u)?;
    Ok(Some(vs.alu(Alu::B2f, m, u, u)?))
}

/// `inot(p)` where a reduction's chain reads it: the lane's own `ieq(b,
/// false)` the walk made in lane order is this node, unread until now, and
/// Mesa's stands where `lower_reduction` cuts the lane out (after the
/// lanes above it): an unread one moves to the end of the order.
fn vs_inot_here(vs: &mut Nir<'_>, p: Val) -> Result<Val, MaliError> {
    let v = vs.alu(Alu::Inot, p, Val::Undef, Val::Undef)?;
    if let Val::Lane(id, 0) = v {
        if vs.is_alu(v, Alu::Inot) && vs.uses(id).next().is_none() {
            if let Some(k) = vs.order[..vs.len].iter().position(|&x| x == id) {
                vs.order.copy_within(k + 1..vs.len, k);
                vs.order[vs.len - 1] = id;
            }
        }
    }
    Ok(v)
}

/// A vertex `any` / `all` of a compare vector, as Mesa's passes leave the
/// reduction (docs/notes/mali-vs-compare-clamp.md section 2,
/// vsarith_86_anyall): `all(equal(v.xy, 0.0))` is `feq(fadd(fabs(y),
/// fabs(x)), 0.0)` (nir_opt_algebraic.py:1213) and `any(lessThan(c,
/// v.xyz))` of a constant `c` is `flt(c, fmax(fmax(z, x), y))` (:1178,
/// then :1150). The compare's sources are read here; its own nodes are
/// left to [`dce`]. Other widths, compares and lane orders are shapes no
/// vertex reference draws.
fn vs_reduce(vs: &mut Nir<'_>, m: &Module<'_>, w: &Walk<'_>, a: AluOp, s: ir::Src) -> Result<Val, MaliError> {
    let u = Val::Undef;
    /* the front end repeats the last lane read into the spare ones */
    let n = (1..=4).find(|&n| s.swizzle[n - 1..].iter().all(|&c| c == s.swizzle[3])).unwrap_or(4);
    let (op, cs) = match m.def(s.val) {
        Some(&IrOp::Alu(op, cs)) => (op, cs),
        _ => return Err(MaliError::Arithmetic),
    };
    /* a compare of two constant vectors folds, lane by lane, then the
     * reduction (`nir_opt_constant_folding` of the `ball_fequal3` GLSL's
     * `==` of vectors makes; deqp_constop_struct_param_out_vs: `s.red ==
     * vec3(1.0, 0.0, 0.0)` of an `out` struct's constant members, no
     * instruction left) */
    let konst = |k: usize, i: usize| match lane(w, cs[k], s.swizzle[i] as usize) {
        Val::Const(c) => Some(f32::from_bits(c)),
        _ => None,
    };
    if (0..n).all(|i| konst(0, i).is_some() && konst(1, i).is_some()) {
        let t = |i: usize| {
            let (x, y) = (konst(0, i).unwrap_or(0.0), konst(1, i).unwrap_or(0.0));
            match op {
                AluOp::Feq => Some(x == y),
                AluOp::Fne => Some(x != y),
                AluOp::Flt => Some(x < y),
                AluOp::Fle => Some(x <= y),
                _ => None,
            }
        };
        let r = match a {
            AluOp::Ball => (0..n).try_fold(true, |acc, i| t(i).map(|b| acc && b)),
            AluOp::Bany => (0..n).try_fold(false, |acc, i| t(i).map(|b| acc || b)),
            _ => None,
        };
        if let Some(r) = r {
            return Ok(Val::Const(if r { u32::MAX } else { 0 }));
        }
    }
    /* `bvec != bvec` / `bvec == bvec` of 16-bit masks (mediump compares,
     * [`vs_cmp16`]): `bany_inequal` / `ball_iequal`, each lane's 16-bit
     * `ine` / `ieq` and the `ior` / `iand` chain of them at 16 bits
     * ([`vs_mask_op16`]), in the order Mesa's passes leave it
     * (deqp_intval_opvs_not_equal_bvec3: `ICMP_OR.v2u16.ne.m1` of lane 2,
     * of lane 1, `LSHIFT_OR.v2i16` of the two, then lane 0 and its
     * `LSHIFT_OR.v2i16`). Other widths have their own orders, which this
     * arm does not take yet */
    let mask = |k: usize, i: usize| vs_is_mask16(vs, lane(w, cs[k], s.swizzle[i] as usize));
    if matches!((a, op), (AluOp::Bany, AluOp::Ine) | (AluOp::Ball, AluOp::Ieq))
        && n == 3
        && (0..n).all(|i| mask(0, i) && mask(1, i))
    {
        let l = |vs: &mut Nir<'_>, i: usize| {
            let j = s.swizzle[i] as usize;
            vs_mask_op16(vs, op, lane(w, cs[0], j), lane(w, cs[1], j))
        };
        let join = if a == AluOp::Bany { AluOp::Ior } else { AluOp::Iand };
        let l2 = l(vs, 2)?;
        let l1 = l(vs, 1)?;
        let acc = vs_mask_op16(vs, join, l2, l1)?;
        let l0 = l(vs, 0)?;
        return vs_mask_op16(vs, join, acc, l0);
    }
    /* lane i of the reduction: the compare's lane, of one vector's lane i
     * against a constant on the side `side` */
    let side = |k: usize| -> Option<[Val; 4]> {
        let mut v = [u; 4];
        let mut c = None;
        let mut node = None;
        for (i, o) in v.iter_mut().enumerate().take(n) {
            let j = s.swizzle[i] as usize;
            let (p, q) = (lane(w, cs[k], j), lane(w, cs[1 - k], j));
            match (p, q) {
                (Val::Lane(nd, l), Val::Const(_)) if l as usize == i && node.is_none_or(|x| x == nd) => {
                    if c.is_some_and(|c| c != q) {
                        return None;
                    }
                    (node, c, *o) = (Some(nd), Some(q), p);
                }
                _ => return None,
            }
        }
        c.map(|c| {
            v[3] = c;
            v
        })
    };
    /* `b == bvecN(c0, ..)` of booleans (a bool uniform's words, 0 / ~0)
     * against a constant of true and false lanes: `ball_iequalN` is cut
     * into its lanes last lane first (`lower_reduction`'s reverse order,
     * nir_lower_alu_width.c:228), `iand(iand(iand(w, z), y), x)`; a lane's
     * `ieq(b, true)` is `b` and `ieq(b, false)` `inot(b)`, and an `iand`
     * of two `inot`s is the `inot` of their `ior` (nir_opt_algebraic.py's
     * De Morgan rule), so a run of false lanes from the last one is one
     * `ior` chain negated once. deqp_unitype_vsbvec3's `bvec3(false)`:
     * `LSHIFT_OR.i32 r0, u6.w0, 0x0.b00, r0^`, then the third word, then
     * `CSEL.u32.eq r0, r0^, 0x0, 0x3F800000, 0x0` (the words' FAU slots are
     * `bi_opt_reorder_push`'s: the pair one instruction reads first);
     * deqp_unif2_vs_bool_uniform's `bvec2(false, true)`: `LSHIFT_OR.i32 r0,
     * 0x0, 0x0.b00, u5.w1.not`, `LSHIFT_AND.i32 r0, u6.w0, 0x0.b00, r0^`;
     * deqp_vsuniarr_bvec4's `bvec4(false, true, true, false)`: `.not` of
     * w, `LSHIFT_AND.i32` of z and of y, `.not` of x and its
     * `LSHIFT_AND.i32`. A true of 1 or ~0 is the same bytes */
    let bool_lane = |i: usize| -> Option<(Val, bool)> {
        let j = s.swizzle[i] as usize;
        match (lane(w, cs[0], j), lane(w, cs[1], j)) {
            (p, Val::Const(c @ (0 | u32::MAX))) | (Val::Const(c @ (0 | u32::MAX)), p)
                if vs_is_bool(vs, m, p) && !matches!(p, Val::Const(_)) && !vs_is_mask16(vs, p) =>
            {
                Some((p, c == u32::MAX))
            }
            _ => None,
        }
    };
    let mut bools = [None; 4];
    for (i, b) in bools.iter_mut().enumerate().take(n) {
        *b = bool_lane(i);
    }
    if a == AluOp::Ball && op == AluOp::Ieq && (2..=4).contains(&n) && bools[..n].iter().all(|b| b.is_some()) {
        /* `acc`: the chain so far; `neg`: it is the `inot`, still to make,
         * of this `ior` chain */
        let (mut acc, mut neg) = (u, None);
        for i in (0..n).rev() {
            let (p, tr) = bools[i].ok_or(MaliError::Defect(Defect::IrIndex))?;
            if i == n - 1 {
                if tr {
                    acc = p;
                } else {
                    neg = Some(p);
                }
                continue;
            }
            match (neg, tr) {
                (Some(x), false) => neg = Some(vs.alu(Alu::Ior, x, p, u)?),
                (Some(x), true) => {
                    let nx = vs_inot_here(vs, x)?;
                    acc = vs.alu(Alu::Iand, nx, p, u)?;
                    neg = None;
                }
                (None, true) => acc = vs.alu(Alu::Iand, acc, p, u)?,
                (None, false) => {
                    let np = vs_inot_here(vs, p)?;
                    acc = vs.alu(Alu::Iand, acc, np, u)?;
                }
            }
        }
        return match neg {
            Some(x) => vs_inot_here(vs, x),
            None => Ok(acc),
        };
    }
    /* `i == ivecN(c0, ..)` of 32-bit integers (an int uniform's words)
     * against a constant: the same lanes, last first. Against zeros each
     * `iand(ieq(a, 0), ieq(b, 0))` is `ieq(umax(a, b), 0)`
     * (nir_opt_algebraic.py:1381), one `umax` chain and one compare
     * (deqp_vsuarr_init_ivec4: `CSEL.u32.gt r0, u6.w0, r0^, u6.w0, r0^` of
     * w and z, then y, then x); against non-zero constants the `ieq`s'
     * `iand` chain (deqp_vsuniarr_ivec4: `ICMP_OR.u32.eq.m1` of z,
     * `ICMP_AND.u32.eq.m1` of w, then y's and x's compares and their
     * `LSHIFT_AND.i32`). One zero lane beside non-zero ones is in that
     * chain as any other lane, its `ieq(x, 0)` in its place: a lone zero
     * compare meets no second one in an `iand`, so no `umax` is made
     * (deqp_arithres_vsmixz_struct_ivec4's `ivec4(0, 3, 7, 8)`:
     * `ICMP_OR.u32.eq.m1 r2, u6.w0, 0x0, 0x0` after y's compare;
     * deqp_arithres_vsmixz_random77's `ivec3(2, -9, 0)`). Two or three
     * zero lanes beside a non-zero one have no reference: whether a pair
     * of them folds into a `umax` depends on where they sit in the chain */
    let int_lane = |i: usize| -> Option<(Val, u32)> {
        let j = s.swizzle[i] as usize;
        match (lane(w, cs[0], j), lane(w, cs[1], j)) {
            (p @ Val::Lane(nd, _), Val::Const(c)) | (Val::Const(c), p @ Val::Lane(nd, _))
                if vs.nodes[nd as usize].bits == 32 && !vs_is_bool(vs, m, p) =>
            {
                Some((p, c))
            }
            _ => None,
        }
    };
    let mut ints = [None; 4];
    for (i, b) in ints.iter_mut().enumerate().take(n) {
        *b = int_lane(i);
    }
    if a == AluOp::Ball && op == AluOp::Ieq && (2..=4).contains(&n) && ints[..n].iter().all(|b| b.is_some()) {
        let l = |i: usize| ints[i].ok_or(MaliError::Defect(Defect::IrIndex));
        let zeros = ints[..n].iter().filter(|b| matches!(b, Some((_, 0)))).count();
        if zeros == n {
            let mut mx = l(n - 1)?.0;
            for i in (0..n - 1).rev() {
                mx = vs.alu(Alu::Umax, mx, l(i)?.0, u)?;
            }
            return vs.alu(Alu::Icmp(Cmpf::Eq), mx, Val::Const(0), u);
        }
        if zeros > 1 {
            return Err(MaliError::Arithmetic);
        }
        let (p, c) = l(n - 1)?;
        let mut acc = vs.alu(Alu::Icmp(Cmpf::Eq), p, Val::Const(c), u)?;
        for i in (0..n - 1).rev() {
            let (p, c) = l(i)?;
            let e = vs.alu(Alu::Icmp(Cmpf::Eq), p, Val::Const(c), u)?;
            acc = vs.alu(Alu::Iand, acc, e, u)?;
        }
        return Ok(acc);
    }
    match (a, op, n) {
        (AluOp::Ball, AluOp::Feq, 2) => {
            let v = side(0).or_else(|| side(1)).ok_or(MaliError::Arithmetic)?;
            if v[3] != Val::Const(F32_ZERO) {
                return Err(MaliError::Arithmetic);
            }
            let y = vs.alu(Alu::Fabs, v[1], u, u)?;
            let x = vs.alu(Alu::Fabs, v[0], u, u)?;
            let sum = vs.alu(Alu::Fadd, y, x, u)?;
            vs.alu(Alu::Fcmp(Cmpf::Eq), sum, Val::Const(F32_ZERO), u)
        }
        (AluOp::Bany, AluOp::Flt, 3) => {
            /* `c < v`: the vector on the right */
            let v = side(1).ok_or(MaliError::Arithmetic)?;
            let mx = vs.alu(Alu::Fmax, v[2], v[0], u)?;
            let mx = vs.alu(Alu::Fmax, mx, v[1], u)?;
            vs.alu(Alu::Fcmp(Cmpf::Lt), v[3], mx, u)
        }
        _ => Err(MaliError::Arithmetic),
    }
}

/// One step of the vertex walk: an instruction, or the bounds of an `if`
/// whose sides [`vs_steps`] flattens.
#[derive(Clone, Copy)]
enum Step {
    Instr(ir::InstrId),
    If(ir::Src),
    Else,
    EndIf,
    /* a node the walk refuses, where it stands */
    Refuse(MaliError),
    /// A top-level loop of [`vs_loop_shape`]'s form: its body, and the index
    /// of its [`Step::LoopEnd`]. The body's steps follow: its instructions
    /// and its head test ([`Step::Head`]).
    LoopBegin(ir::Range, u32),
    /// The loop's head test, `if (c) {} else break;` (`Lower::break_unless`).
    Head(ir::Src),
    /// The end of a loop's body: the index of its [`Step::LoopBegin`] or
    /// [`Step::JLoop`].
    LoopEnd(u32),
    /// A loop of [`vs_put_jloop`]'s form, unrolled with its jumps: the
    /// index of its [`Step::LoopEnd`], and its body (what a loop Mesa keeps
    /// carries, [`vs_kept_begin`]). Its body's steps follow.
    JLoop(u32, ir::Range),
    /// An `if` holding a `break` or `continue` in a [`Step::JLoop`] body,
    /// whose condition folds in each pass of an unrolled loop (in a kept
    /// one it is an exit test or a `continue`'s `if`, [`Kj`]): the index of
    /// its else side's first step. Its then side follows, ended by a
    /// [`Step::JElse`].
    JIf(ir::Src, u32),
    /// The end of a [`Step::JIf`]'s then side: the index after its else
    /// side.
    JElse(u32),
    /// A `break` of the innermost unrolled loop.
    Brk,
    /// A `continue` of the innermost unrolled loop.
    Cont,
}

/// A loop body the vertex walk takes (plan #367 lower-int-loops,
/// docs/notes/mali-int-loops.md): instructions and one head test `if (c)
/// {} else break;` (`Lower::break_unless`), the first control-flow node,
/// nothing else. A `for` of a constant bound is unrolled ([`walk`]), one of
/// a run-time bound kept (gm2_cf_loop_uni_vs, glmark2 loop's vs 3cb0); an
/// `if`, a `continue` or a second `break` has no vertex reference. A loop
/// of this form after the head test nests (deqp_loops_vs_nested_const:
/// counted loops in a counted loop, all unrolled, the inner ones first as
/// `nir_opt_loop_unroll` takes them); a kept one nested in another, or
/// around one, is refused when it is walked (`intloop_loop_nested_vs`).
fn vs_loop_shape(m: &Module<'_>, body: ir::Range) -> bool {
    let mut head = false;
    for nd in m.nodes_of(body) {
        match *nd {
            IrNode::Instr(_) => {}
            IrNode::If { then_, else_, .. } if !head && then_.is_empty() && m.nodes_of(else_) == [IrNode::Break] => {
                head = true
            }
            IrNode::Loop { body, .. } if head && vs_loop_shape(m, body) => {}
            _ => return false,
        }
    }
    head
}

/// The body of a loop as [`vs_loop_shape`] takes it: `body`, or `body` up to
/// a `continue` that stands in it outside any `if` when that part has the
/// form (plan #402 lower-vsloop2, docs/notes/mali-deqp-vsloop2.md S2-0).
/// The front end lowers `continue` as a copy of the loop's step and the
/// jump, so what follows the jump (the loop's own step) never runs, and a
/// `continue` that ends a pass is no jump at all:
/// deqp_vsloop2_for_dyn_unconditional_continue's `{ res = res.yzwx;
/// continue; }` is Mesa's plain kept loop.
fn vs_shape_body(m: &Module<'_>, body: ir::Range) -> Option<ir::Range> {
    if vs_loop_shape(m, body) {
        return Some(body);
    }
    let at = m.nodes_of(body).iter().position(|nd| *nd == IrNode::Continue)?;
    let cut = ir::Range { first: body.first, len: at as u32 };
    vs_loop_shape(m, cut).then_some(cut)
}

/// The steps [`vs_steps`] makes of a loop of [`vs_loop_shape`]'s form.
fn vs_loop_steps(m: &Module<'_>, body: ir::Range) -> usize {
    2 + m
        .nodes_of(body)
        .iter()
        .map(|nd| match *nd {
            IrNode::Loop { body, .. } => vs_loop_steps(m, body),
            _ => 1,
        })
        .sum::<usize>()
}

/// The steps of loop `body` ([`vs_loop_shape`]) into `steps` from `k`:
/// [`Step::LoopBegin`], the body's instructions, its head test and its
/// nested loops, then [`Step::LoopEnd`].
fn put_loop(m: &Module<'_>, body: ir::Range, steps: &mut [Step], k: &mut usize) {
    let begin = *k;
    steps[*k] = Step::LoopBegin(body, (begin + vs_loop_steps(m, body) - 1) as u32);
    *k += 1;
    for nd in m.nodes_of(body) {
        match *nd {
            IrNode::Instr(id) => {
                steps[*k] = Step::Instr(id);
                *k += 1;
            }
            IrNode::If { cond, .. } => {
                steps[*k] = Step::Head(cond);
                *k += 1;
            }
            IrNode::Loop { body, .. } => put_loop(m, body, steps, k),
            _ => {
                steps[*k] = Step::Refuse(MaliError::LoopVertex);
                *k += 1;
            }
        }
    }
    steps[*k] = Step::LoopEnd(begin as u32);
    *k += 1;
}

/// Node list `nodes` jumps in the loop it is in: a `break` or a `continue`
/// outside a nested loop.
fn vs_jumps(m: &Module<'_>, nodes: &[IrNode]) -> bool {
    nodes.iter().any(|nd| match *nd {
        IrNode::Break | IrNode::Continue => true,
        IrNode::If { then_, else_, .. } => vs_jumps(m, m.nodes_of(then_)) || vs_jumps(m, m.nodes_of(else_)),
        _ => false,
    })
}

/// How many `if`s deep the deepest jump of `nodes` stands ([`vs_jumps`]),
/// `None` with no jump.
fn vs_jump_depth(m: &Module<'_>, nodes: &[IrNode]) -> Option<usize> {
    nodes
        .iter()
        .filter_map(|nd| match *nd {
            IrNode::Break | IrNode::Continue => Some(0),
            IrNode::If { then_, else_, .. } => {
                vs_jump_depth(m, m.nodes_of(then_)).max(vs_jump_depth(m, m.nodes_of(else_))).map(|d| d + 1)
            }
            _ => None,
        })
        .max()
}

/// Calls `f` on each node of `nodes` and of the lists under it, but the
/// body `skip` of a loop.
fn vs_visit(m: &Module<'_>, nodes: &[IrNode], skip: Option<ir::Range>, f: &mut dyn FnMut(&IrNode)) {
    for nd in nodes {
        f(nd);
        match *nd {
            IrNode::If { then_, else_, .. } => {
                vs_visit(m, m.nodes_of(then_), skip, f);
                vs_visit(m, m.nodes_of(else_), skip, f);
            }
            IrNode::Loop { body, .. } if Some(body) != skip => vs_visit(m, m.nodes_of(body), skip, f),
            _ => {}
        }
    }
}

/// A loop `nir_opt_dead_cf` removes (nir_opt_dead_cf.c:172-240,
/// `node_is_dead`): its body stores no output, discards nothing and holds
/// no `return`, and nothing after it reads a value it makes or a local it
/// stores (no phi follows it). deqp_vsloop_uni_only_continue's `do {
/// continue; } while (++i < ui_three);`: the bound is never read. A local
/// read anywhere outside the body counts as read after it.
fn vs_dead_loop(m: &Module<'_>, body: ir::Range) -> bool {
    let mut effect = false;
    let (mut lo, mut hi) = (u32::MAX, 0u32);
    vs_visit(m, m.nodes_of(body), None, &mut |nd| match *nd {
        IrNode::Instr(id) => {
            (lo, hi) = (lo.min(id.0), hi.max(id.0));
            effect |= matches!(m.instr(id), Some(IrOp::StoreOutput { .. } | IrOp::Discard) | None);
        }
        IrNode::Return => effect = true,
        _ => {}
    });
    if effect {
        return false;
    }
    let inside = |v: ir::ValueId| -> bool {
        if v.0 < lo || v.0 > hi {
            return false;
        }
        let mut found = false;
        vs_visit(m, m.nodes_of(body), None, &mut |nd| found |= *nd == IrNode::Instr(ir::InstrId(v.0)));
        found
    };
    let stored = |l: ir::LocalId| -> bool {
        let mut found = false;
        vs_visit(m, m.nodes_of(body), None, &mut |nd| {
            if let IrNode::Instr(id) = *nd {
                found |= matches!(m.instr(id), Some(IrOp::StoreLocal { local, .. }) if *local == l);
            }
        });
        found
    };
    let mut read = false;
    vs_visit(m, m.nodes_of(m.body), Some(body), &mut |nd| match *nd {
        IrNode::Instr(id) => {
            if let Some(op) = m.instr(id) {
                op.for_each_src(|s| read |= inside(s.val));
                if let IrOp::LoadLocal { local, .. } = *op {
                    read |= stored(local);
                }
            }
        }
        IrNode::If { cond, .. } => read |= inside(cond.val),
        _ => {}
    });
    !read
}

/// The locals IR value `v` reads, through the operations it is made of,
/// set in `out`.
fn vs_cond_locals(m: &Module<'_>, v: ir::ValueId, depth: u32, out: &mut dyn FnMut(ir::LocalId)) {
    match m.def(v) {
        Some(&IrOp::LoadLocal { local, .. }) => out(local),
        Some(&IrOp::Alu(a, s)) if depth < 16 => {
            for x in s.iter().take(super::nir_fs::ir_arity(a)) {
                vs_cond_locals(m, x.val, depth + 1, out);
            }
        }
        _ => {}
    }
}

/// A loop whose jumps' conditions read a local an earlier loop of the same
/// list stores (deqp_loops3_vs_fn_after_seq: `for (; i < 10; i++)` after
/// `for (i = 0; i < 6; i++)`): Mesa's loop analysis finds no constant start
/// for its counter before the first loop is unrolled, so it keeps the
/// second (fitted to that reference, not derived from a Mesa pass).
fn vs_counter_after_loop(m: &Module<'_>, before: &[IrNode], body: ir::Range) -> bool {
    let mut after = false;
    for nd in m.nodes_of(body) {
        let IrNode::If { cond, then_, else_ } = *nd else { continue };
        if !vs_jumps(m, m.nodes_of(then_)) && !vs_jumps(m, m.nodes_of(else_)) {
            continue;
        }
        vs_cond_locals(m, cond.val, 0, &mut |l| {
            for b in before {
                let IrNode::Loop { body: earlier, .. } = *b else { continue };
                vs_visit(m, m.nodes_of(earlier), None, &mut |n| {
                    if let IrNode::Instr(id) = *n {
                        after |= matches!(m.instr(id), Some(IrOp::StoreLocal { local, .. }) if *local == l);
                    }
                });
            }
        });
    }
    after
}

/// Writes `s` at `steps[*k]` when `steps` has room (an empty `steps`
/// counts), and moves `k` on.
fn vs_put(steps: &mut [Step], k: &mut usize, s: Step) {
    if let Some(x) = steps.get_mut(*k) {
        *x = s;
    }
    *k += 1;
}

/// The steps of a vertex loop [`vs_loop_shape`] does not take, at
/// `steps[*k..]` (with an empty `steps`, only counted in `k`): unrolled
/// with its jumps, as `simple_unroll` and `complex_unroll` leave it once
/// every jump's condition has folded (nir_opt_loop_unroll.c; plan #402
/// lower-vsloop, docs/notes/mali-deqp-vsloop.md). Its body holds
/// instructions, `break`, `continue`, `if`s and nested loops; an `if` that
/// holds a jump is a [`Step::JIf`], whose condition must fold in each pass
/// (one that does not is a loop Mesa keeps, which the walk takes as one
/// when its first jump is such, [`vs_jloop_kept`], and refuses else where it
/// meets the `if`); another `if` is flattened as at the top ([`vs_side`]). `before`
/// is the list's nodes before the loop ([`vs_counter_after_loop`]).
///
/// Two forms are refused here as loops Mesa keeps: a `return` in the body,
/// and a jump three or more `if`s deep (deqp_loops3_vs_fn_mixed's `if ..
/// continue; else if .. {} else if .. break; else return`; fitted to that
/// reference). A body whose first jump is its head test `if (c) {} else
/// break;` and whose next one an unconditional `break` is one pass
/// (`wrapper_unroll`, then `nir_opt_if` and `nir_opt_peephole_select`):
/// `if (c) { .. }`, flattened ([`vs_side`]; deqp_vsmix_dyn_unconditional_break).
fn vs_put_jloop(m: &Module<'_>, before: &[IrNode], body: ir::Range, steps: &mut [Step], k: &mut usize) {
    let nodes = m.nodes_of(body);
    let mut ret = false;
    vs_visit(m, nodes, None, &mut |nd| ret |= *nd == IrNode::Return);
    if ret || vs_jump_depth(m, nodes).is_some_and(|d| d >= 3) || vs_counter_after_loop(m, before, body) {
        return vs_put(steps, k, Step::Refuse(MaliError::LoopVertex));
    }
    /* the one guarded pass */
    let jump = |nd: &IrNode| match *nd {
        IrNode::Break | IrNode::Continue => true,
        IrNode::If { then_, else_, .. } => vs_jumps(m, m.nodes_of(then_)) || vs_jumps(m, m.nodes_of(else_)),
        _ => false,
    };
    let mut js = nodes.iter().enumerate().filter(|(_, nd)| jump(nd)).map(|(j, _)| j);
    if let (Some(h), Some(b)) = (js.next(), js.next()) {
        let head = match nodes[h] {
            IrNode::If { cond, then_, else_ } if then_.is_empty() && m.nodes_of(else_) == [IrNode::Break] => Some(cond),
            _ => None,
        };
        if let (Some(cond), IrNode::Break) = (head, nodes[b]) {
            if nodes[..h].iter().all(|nd| matches!(nd, IrNode::Instr(_))) {
                let rest = ir::Range { first: body.first + h as u32 + 1, len: (b - h - 1) as u32 };
                for nd in &nodes[..h] {
                    if let IrNode::Instr(id) = *nd {
                        vs_put(steps, k, Step::Instr(id));
                    }
                }
                match vs_side(m, rest, 1) {
                    Ok(n) if steps.is_empty() => *k += n + 3,
                    Ok(_) => {
                        vs_put(steps, k, Step::If(cond));
                        vs_put_side(m, rest, steps, k);
                        vs_put(steps, k, Step::Else);
                        vs_put(steps, k, Step::EndIf);
                    }
                    Err(e) => vs_put(steps, k, Step::Refuse(e)),
                }
                return;
            }
        }
    }
    let begin = *k;
    vs_put(steps, k, Step::JLoop(0, body));
    vs_put_jnodes(m, nodes, steps, k);
    vs_put(steps, k, Step::LoopEnd(begin as u32));
    if let Some(x) = steps.get_mut(begin) {
        *x = Step::JLoop((*k - 1) as u32, body);
    }
}

/// The steps of node list `nodes` of a [`vs_put_jloop`] body.
fn vs_put_jnodes(m: &Module<'_>, nodes: &[IrNode], steps: &mut [Step], k: &mut usize) {
    for (j, nd) in nodes.iter().enumerate() {
        match *nd {
            IrNode::Instr(id) => vs_put(steps, k, Step::Instr(id)),
            IrNode::Break => vs_put(steps, k, Step::Brk),
            IrNode::Continue => vs_put(steps, k, Step::Cont),
            IrNode::Return => vs_put(steps, k, Step::Refuse(MaliError::LoopVertex)),
            IrNode::Loop { body, .. } if vs_dead_loop(m, body) => {}
            IrNode::Loop { body, .. } if vs_shape_body(m, body).is_some() => {
                let body = vs_shape_body(m, body).unwrap_or(body);
                if steps.is_empty() {
                    *k += vs_loop_steps(m, body);
                } else {
                    put_loop(m, body, steps, k);
                }
            }
            IrNode::Loop { body, .. } => vs_put_jloop(m, &nodes[..j], body, steps, k),
            IrNode::If { cond, then_, else_ } => {
                let jumps = vs_jumps(m, m.nodes_of(then_)) || vs_jumps(m, m.nodes_of(else_));
                match vs_const_cond(m, cond) {
                    Some(t) => vs_put_jnodes(m, m.nodes_of(if t { then_ } else { else_ }), steps, k),
                    None if jumps => {
                        let at = *k;
                        vs_put(steps, k, Step::JIf(cond, 0));
                        vs_put_jnodes(m, m.nodes_of(then_), steps, k);
                        let e = *k;
                        vs_put(steps, k, Step::JElse(0));
                        vs_put_jnodes(m, m.nodes_of(else_), steps, k);
                        if let Some(x) = steps.get_mut(at) {
                            *x = Step::JIf(cond, (e + 1) as u32);
                        }
                        if let Some(x) = steps.get_mut(e) {
                            *x = Step::JElse(*k as u32);
                        }
                    }
                    None => match (vs_side(m, then_, 1), vs_side(m, else_, 1)) {
                        (Ok(a), Ok(b)) if steps.is_empty() => *k += a + b + 3,
                        (Ok(_), Ok(_)) => {
                            vs_put(steps, k, Step::If(cond));
                            vs_put_side(m, then_, steps, k);
                            vs_put(steps, k, Step::Else);
                            vs_put_side(m, else_, steps, k);
                            vs_put(steps, k, Step::EndIf);
                        }
                        (Err(e), _) | (_, Err(e)) => vs_put(steps, k, Step::Refuse(e)),
                    },
                }
            }
        }
    }
}

/// How deep the vertex walk nests `if`s ([`vs_side`]): ideas vs 51b2's
/// inlined `unitvec` is three.
const VS_IF_DEPTH: usize = 4;

/// The value of an `if`'s condition that is a boolean constant: GLSL's
/// `if (false)` and `if (true)`, which Mesa's GLSL optimizer removes
/// before NIR (`opt_if_simplification.cpp`: the taken side replaces the
/// `if`), so `nir_opt_peephole_select` never sees it
/// (deqp_ctrlflow_vs_nested's `if (false)` under an `if` of a compare,
/// byte-equal).
fn vs_const_cond(m: &Module<'_>, cond: ir::Src) -> Option<bool> {
    ir_const_lane(m, cond.val, usize::from(cond.swizzle[0] & 3), 0).map(|c| c != 0)
}

/// Lane `l` of IR value `v` when it is a constant expression of ints,
/// bools and fp32 sums and products: a constant, a `ball` / `bany` of
/// constant lanes, or an operation [`fold_f32`] or [`fold_int`] folds on
/// constant lanes
/// (deqp_constrnd_int_bits_vs's `const bool l = int(1) * 1 ==
/// int(int(1.0))`, which Mesa's GLSL front end makes a constant). `None`
/// for anything else.
pub(super) fn ir_const_lane(m: &Module<'_>, v: ir::ValueId, l: usize, depth: u32) -> Option<u32> {
    match m.def(v)? {
        IrOp::ConstF32(c) => c.get(l).copied(),
        IrOp::ConstI32(c) => c.get(l).map(|&x| x as u32),
        IrOp::ConstBool(c) => c.get(l).map(|&b| if b { u32::MAX } else { 0 }),
        /* a local whose lane is stored once in the stage (a global
         * `const`, which the front end stores at the top of `main`, and a
         * constructor's temporary, one store per lane: .37's `vec2(3.0,
         * l)`): the stored lane */
        &IrOp::LoadLocal { local, index: None, .. } if depth < 16 => {
            let mut stores = m.instrs.iter().filter_map(|op| match op {
                IrOp::StoreLocal { local: s, index, src, write_mask }
                    if *s == local && (index.is_some() || write_mask & (1 << l) != 0) =>
                {
                    Some((*index, *src, *write_mask))
                }
                _ => None,
            });
            match (stores.next(), stores.next()) {
                (Some((None, src, mask)), None) if mask & (1 << l) != 0 => {
                    ir_const_lane(m, src.val, usize::from(src.swizzle[l] & 3), depth + 1)
                }
                _ => None,
            }
        }
        /* GLSL's vector `==` / `!=` and `all` / `any`: the reduction of
         * all four lanes of its source, the spare ones repeating the last
         * real lane (lower.rs `compare_vector`); conditionals.fragment.37's
         * `const bool e = vec3(..).zx == vec2(3.0, l) - vec2(-0.75, 6)` */
        &IrOp::Alu(a @ (AluOp::Ball | AluOp::Bany), s) if depth < 16 => {
            let all = a == AluOp::Ball;
            let mut acc = all;
            for k in 0..4 {
                let b = ir_const_lane(m, s[0].val, usize::from(s[0].swizzle[k] & 3), depth + 1)? != 0;
                acc = if all { acc && b } else { acc || b };
            }
            Some(if acc { u32::MAX } else { 0 })
        }
        &IrOp::Alu(a, s) if depth < 16 => {
            let n = super::nir_fs::ir_arity(a);
            if n > 2 {
                return None;
            }
            let mut x = [Val::Undef; 2];
            for (i, xi) in x.iter_mut().enumerate().take(n) {
                let lane = usize::from(s[i].swizzle[l] & 3);
                *xi = Val::Const(ir_const_lane(m, s[i].val, lane, depth + 1)?);
            }
            /* GLSL folds an expression whose operands are whole constants
             * (`ir_constant_expression.cpp`), not a lane of a vector that
             * is not one: route_if_condition's `(vec4(w.x, 2.0, 1.0, 1.0)
             * * vec4(2.0, 3.0, 1.0, 1.0)).y > 6.5` stays an `if` at Mesa's
             * link, `w` stored */
            if matches!(a, AluOp::Fadd | AluOp::Fmul | AluOp::Fneg | AluOp::Fne) {
                return if ir_const_whole(m, v, depth) { fold_f32(a, x[0], x[1]) } else { None };
            }
            match fold_int(a, x[0], x[1])? {
                Val::Const(c) => Some(c),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The fp32 `fadd`, `fmul`, `fneg` and `fne` of the constant lanes `x` and `y`
/// (the IR has no `fsub`: GLSL's `a - b` is `fadd(a, fneg(b))`), rounded to
/// nearest even as IEEE 754 single precision. GLSL's front end folds a
/// constant expression so (`ir_constant_expression.cpp`, C `float`
/// arithmetic, whatever the declared precision), before NIR and before the
/// link: conditionals.fragment.37's and .75's `const bool i =
/// float(-1.25) * float(-1.75) <= float(-1) - float(-3) + 0.001` is the
/// constant `false`, its `if (i)` is gone and the varyings only its side
/// reads are dead (issue #11309). Only of whole constants
/// ([`ir_const_whole`]). `None` for any other operation or operand.
fn fold_f32(a: AluOp, x: Val, y: Val) -> Option<u32> {
    let (Val::Const(p), q) = (x, y) else { return None };
    let f = f32::from_bits;
    match (a, q) {
        (AluOp::Fneg, _) => Some(p ^ 0x8000_0000),
        (AluOp::Fadd, Val::Const(q)) => Some((f(p) + f(q)).to_bits()),
        (AluOp::Fmul, Val::Const(q)) => Some((f(p) * f(q)).to_bits()),
        /* the compare `fold_int` leaves out (`Flt`, `Fle` and `Feq` are
         * its own) */
        (AluOp::Fne, Val::Const(q)) => Some(if f(p) != f(q) { u32::MAX } else { 0 }),
        _ => None,
    }
}

/// Whether every lane of IR value `v` is a constant GLSL's front end makes
/// (`ir_constant_expression.cpp`): a constant, an operation of such
/// values, or a local each of whose read lanes is stored once, by such a
/// value (a `const` global, a constructor's temporary). The gate of
/// [`fold_f32`] in [`ir_const_lane`].
fn ir_const_whole(m: &Module<'_>, v: ir::ValueId, depth: u32) -> bool {
    if depth >= 16 {
        return false;
    }
    match m.def(v) {
        Some(IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_)) => true,
        Some(&IrOp::LoadLocal { local, index: None, comps }) => {
            let want = (1u8 << comps.min(4)) - 1;
            let mut seen = 0u8;
            for op in m.instrs {
                if let &IrOp::StoreLocal { local: s, index, src, write_mask } = op {
                    if s != local {
                        continue;
                    }
                    if index.is_some() || write_mask & seen & want != 0 {
                        return false;
                    }
                    if write_mask & want != 0 && !ir_const_whole(m, src.val, depth + 1) {
                        return false;
                    }
                    seen |= write_mask;
                }
            }
            seen & want == want
        }
        Some(&IrOp::Alu(a, s)) => {
            let n = super::nir_fs::ir_arity(a);
            n <= 3 && s[..n].iter().all(|x| ir_const_whole(m, x.val, depth + 1))
        }
        _ => false,
    }
}

/// Whether side `r` holds an `if` whose condition is not a constant
/// ([`vs_const_cond`]), also under the taken side of a constant one.
fn vs_kept_if(m: &Module<'_>, r: ir::Range) -> bool {
    m.nodes_of(r).iter().any(|nd| match *nd {
        IrNode::If { cond, then_, else_ } => match vs_const_cond(m, cond) {
            Some(t) => vs_kept_if(m, if t { then_ } else { else_ }),
            None => true,
        },
        _ => false,
    })
}

/// The steps of one side of a flattened vertex `if` ([`vs_steps`]), or
/// its refusal. A side of straight code holds at most
/// [`PEEPHOLE_LIMIT_GL`] operations (the GL front end's peephole limit),
/// counted as the IR's ALU instructions. A side holding an `if` (the early
/// returns of an inlined function, ideas vs 51b2's `unitvec`:
/// docs/notes/mali-control-flow.md) is counted by the walk instead, on the
/// sides its folded conditions leave ([`VsIf`]); its `if`s nest at most
/// [`VS_IF_DEPTH`] deep. An `if` of a constant condition is its taken
/// side ([`vs_const_cond`]).
fn vs_side(m: &Module<'_>, r: ir::Range, depth: usize) -> Result<usize, MaliError> {
    let kept = vs_kept_if(m, r);
    if kept && depth >= VS_IF_DEPTH {
        return Err(MaliError::ControlFlow);
    }
    vs_side_at(m, r, &mut 0, Some((!kept, depth)))
}

/// The steps of side `r` ([`vs_side`]). `side` is `Some((cap, depth))`
/// for a side of a flattened `if` at `depth`: a look-up refuses, and with
/// `cap` so do more than [`PEEPHOLE_LIMIT_GL`] ALU instructions (counted
/// in `alu`), as `nir_opt_peephole_select` keeps such an `if`. `None` is
/// the taken side of a top-level `if` of a constant condition, which is
/// no `if` in Mesa's NIR: only control flow refuses there.
fn vs_side_at(m: &Module<'_>, r: ir::Range, alu: &mut u32, side: Option<(bool, usize)>) -> Result<usize, MaliError> {
    let mut n = 0;
    for nd in m.nodes_of(r) {
        match *nd {
            IrNode::Instr(id) => {
                match (m.instr(id), side) {
                    (Some(IrOp::Tex { .. } | IrOp::TexSize { .. } | IrOp::LoadUniformIdx { .. }), Some(_)) => {
                        return Err(MaliError::ControlFlow)
                    }
                    (Some(IrOp::Alu(..)), Some((true, _))) if *alu == PEEPHOLE_LIMIT_GL => {
                        return Err(MaliError::ControlFlow)
                    }
                    (Some(IrOp::Alu(..)), _) => *alu += 1,
                    _ => {}
                }
                n += 1;
            }
            IrNode::If { cond, then_, else_ } => match (vs_const_cond(m, cond), side) {
                (Some(t), _) => n += vs_side_at(m, if t { then_ } else { else_ }, alu, side)?,
                (None, Some((_, depth))) => n += vs_side(m, then_, depth + 1)? + vs_side(m, else_, depth + 1)? + 3,
                (None, None) => return Err(MaliError::ControlFlow),
            },
            IrNode::Loop { .. } => return Err(MaliError::LoopVertex),
            _ => return Err(MaliError::ControlFlow),
        }
    }
    Ok(n)
}

/// The steps of a side [`vs_side`] took, put at `steps[*k..]`: the taken
/// side of an `if` of a constant condition inline, another `if` as its
/// [`Step::If`], [`Step::Else`] and [`Step::EndIf`].
fn vs_put_side(m: &Module<'_>, r: ir::Range, steps: &mut [Step], k: &mut usize) {
    for nd in m.nodes_of(r) {
        match *nd {
            IrNode::Instr(id) => {
                steps[*k] = Step::Instr(id);
                *k += 1;
            }
            IrNode::If { cond, then_, else_ } => match vs_const_cond(m, cond) {
                Some(t) => vs_put_side(m, if t { then_ } else { else_ }, steps, k),
                None => {
                    steps[*k] = Step::If(cond);
                    *k += 1;
                    vs_put_side(m, then_, steps, k);
                    steps[*k] = Step::Else;
                    *k += 1;
                    vs_put_side(m, else_, steps, k);
                    steps[*k] = Step::EndIf;
                    *k += 1;
                }
            },
            _ => {}
        }
    }
}

/// The vertex shader's body as [`Step`]s. An `if` is flattened when each
/// side is straight code without a look-up, or holds `if`s of the same
/// kind ([`vs_side`]): `nir_opt_peephole_select` turns it into selects,
/// vsarith_188_predif: docs/notes/mali-vs-abs-if.md; one whose condition
/// folds in the walk is the side it picks (`nir_opt_dead_cf`), and one of
/// a constant condition is its taken side, inline ([`vs_const_cond`]). A
/// loop, a jump, a look-up or more than [`PEEPHOLE_LIMIT_GL`] operations
/// under it stays refused, at the `if`'s place in the walk (an earlier
/// refusal comes first).
fn vs_steps<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<&'s mut [Step], MaliError> {
    let nodes = m.nodes_of(m.body);
    let flat = |then_: ir::Range, else_: ir::Range| -> Result<usize, MaliError> {
        Ok(vs_side(m, then_, 1)? + vs_side(m, else_, 1)?)
    };
    /* the taken side of a top-level `if` of a constant condition */
    let taken = |cond: ir::Src, then_: ir::Range, else_: ir::Range| {
        vs_const_cond(m, cond).map(|t| if t { then_ } else { else_ })
    };
    let mut n = 0;
    for (j, nd) in nodes.iter().enumerate() {
        n += match *nd {
            IrNode::If { cond, then_, else_ } if taken(cond, then_, else_).is_some() => {
                let r = taken(cond, then_, else_).unwrap_or(then_);
                vs_side_at(m, r, &mut 0, None).map_or(1, |k| k.max(1))
            }
            IrNode::If { then_, else_, .. } => flat(then_, else_).map_or(1, |k| k + 3),
            IrNode::Loop { body, .. } if vs_dead_loop(m, body) => 0,
            IrNode::Loop { body, .. } if vs_shape_body(m, body).is_some() => {
                vs_loop_steps(m, vs_shape_body(m, body).unwrap_or(body))
            }
            IrNode::Loop { body, .. } => {
                let mut c = 0;
                vs_put_jloop(m, &nodes[..j], body, &mut [], &mut c);
                c
            }
            _ => 1,
        };
    }
    let steps = scratch.alloc_filled(n, Step::Else).map_err(|_| MaliError::OutOfScratch)?;
    let mut k = 0;
    macro_rules! put {
        ($s:expr) => {{
            steps[k] = $s;
            k += 1;
        }};
    }
    for (j, nd) in nodes.iter().enumerate() {
        match *nd {
            IrNode::Instr(id) => put!(Step::Instr(id)),
            IrNode::Return if j + 1 == nodes.len() => {}
            /* a counted or uniform-bounded `for` ([`vs_loop_shape`]) */
            /* a loop with no effect is removed ([`vs_dead_loop`]) */
            IrNode::Loop { body, .. } if vs_dead_loop(m, body) => {}
            IrNode::Loop { body, .. } if vs_shape_body(m, body).is_some() => {
                put_loop(m, vs_shape_body(m, body).unwrap_or(body), steps, &mut k)
            }
            /* any other loop is unrolled with its jumps ([`vs_put_jloop`]);
             * one Mesa keeps is refused there or in the walk
             * (intloop_loop_nested_vs: Mesa keeps the loops as blocks) */
            IrNode::Loop { body, .. } => vs_put_jloop(m, &nodes[..j], body, steps, &mut k),
            /* an `if` of a constant condition is its taken side, inline
             * ([`vs_const_cond`]): no select and no peephole limit */
            IrNode::If { cond, then_, else_ } if taken(cond, then_, else_).is_some() => {
                let r = taken(cond, then_, else_).unwrap_or(then_);
                match vs_side_at(m, r, &mut 0, None) {
                    Ok(_) => vs_put_side(m, r, steps, &mut k),
                    Err(e) => put!(Step::Refuse(e)),
                }
            }
            IrNode::If { then_, else_, .. } if flat(then_, else_).is_err() => {
                put!(Step::Refuse(flat(then_, else_).err().unwrap_or(MaliError::ControlFlow)))
            }
            IrNode::If { cond, then_, else_ } => {
                put!(Step::If(cond));
                vs_put_side(m, then_, steps, &mut k);
                put!(Step::Else);
                vs_put_side(m, else_, steps, &mut k);
                put!(Step::EndIf);
            }
            _ => put!(Step::Refuse(MaliError::ControlFlow)),
        }
    }
    Ok(&mut steps[..k])
}

/// The IR values no output of the vertex shader reads, `dead[v]` set for
/// each ([`Nir::ir_dead`]): a liveness of `steps` taken backwards, as
/// `nir_opt_dce` sees the program once the locals are SSA values. A
/// value is live when a `StoreOutput`, an `if` condition or a live value
/// reads it; a `StoreLocal` is live when a later `LoadLocal` of a live value
/// reads one of the lanes it writes before another store writes them (an
/// indexed store is always live and kills nothing); the two sides of a
/// flattened `if` are taken apart and their liveness joined. With a loop
/// among the steps nothing is marked dead.
fn vs_ir_dead(m: &Module<'_>, steps: &[Step], scratch: &Arena<'_>, dead: &mut [bool]) -> Result<(), MaliError> {
    const DEPTH: usize = 16;
    if m.instrs.len() > dead.len()
        || m.locals.len() > MAX_LOCALS
        || steps.iter().any(|s| {
            matches!(
                s,
                Step::LoopBegin(..)
                    | Step::Head(_)
                    | Step::LoopEnd(_)
                    | Step::JLoop(..)
                    | Step::JIf(..)
                    | Step::JElse(_)
                    | Step::Brk
                    | Step::Cont
            )
        })
    {
        return Ok(());
    }
    let live = scratch.alloc_filled(m.instrs.len(), false).map_err(|_| MaliError::OutOfScratch)?;
    /* the lanes of each local a later live load reads */
    let mut loc = [0u8; MAX_LOCALS];
    /* per open `if`, innermost last: the lanes after it, and those at the
     * start of its else side */
    let mut ifs = [([0u8; MAX_LOCALS], [0u8; MAX_LOCALS]); DEPTH];
    let mut depth = 0usize;
    for step in steps.iter().rev() {
        match *step {
            Step::EndIf => {
                if depth == DEPTH {
                    return Ok(());
                }
                ifs[depth] = (loc, [0; MAX_LOCALS]);
                depth += 1;
            }
            Step::Else => {
                let Some(top) = depth.checked_sub(1) else { return Ok(()) };
                ifs[top].1 = loc;
                loc = ifs[top].0;
            }
            Step::If(cond) => {
                let Some(top) = depth.checked_sub(1) else { return Ok(()) };
                depth = top;
                for (l, e) in loc.iter_mut().zip(ifs[top].1.iter()) {
                    *l |= *e;
                }
                if let Some(x) = live.get_mut(cond.val.0 as usize) {
                    *x = true;
                }
            }
            Step::Instr(id) => {
                let i = id.0 as usize;
                let Some(op) = m.instrs.get(i) else { return Ok(()) };
                let keep = match *op {
                    IrOp::StoreOutput { .. } | IrOp::Discard => true,
                    IrOp::StoreLocal { local, index, write_mask, .. } => {
                        let l = local.0 as usize;
                        let keep = index.is_some() || loc[l] & write_mask != 0;
                        if index.is_none() {
                            loc[l] &= !write_mask;
                        }
                        keep
                    }
                    IrOp::LoadLocal { local, .. } => {
                        if live[i] {
                            loc[local.0 as usize] = 0xF;
                        }
                        live[i]
                    }
                    _ => live[i],
                };
                if keep {
                    live[i] = true;
                    op.for_each_src(|s| {
                        if let Some(x) = live.get_mut(s.val.0 as usize) {
                            *x = true;
                        }
                    });
                }
            }
            Step::Refuse(_)
            | Step::LoopBegin(..)
            | Step::Head(_)
            | Step::LoopEnd(_)
            | Step::JLoop(..)
            | Step::JIf(..)
            | Step::JElse(_)
            | Step::Brk
            | Step::Cont => {}
        }
    }
    if depth != 0 {
        return Ok(());
    }
    for (d, l) in dead.iter_mut().zip(live.iter()) {
        *d = !*l;
    }
    Ok(())
}

/// A flattened vertex `if` the walk is in ([`vs_steps`]): its condition,
/// the state before it and its then side's, and the operations walked on
/// each side (`alu[0]` then, `alu[1]` else; a nested `if` adds the side
/// its folded condition picks, or both and its selects). A side over
/// [`PEEPHOLE_LIMIT_GL`] when the condition does not fold is refused.
#[derive(Clone, Copy)]
struct VsIf {
    cond: Val,
    pre: VsState,
    then: Option<VsState>,
    alu: [u32; 2],
}

/// What a side of a flattened vertex `if` writes: the locals and the
/// outputs.
#[derive(Clone, Copy)]
struct VsState {
    locals: [[Val; 4]; MAX_LOCALS],
    position: Option<[Val; 4]>,
    point_size: Option<Val>,
    varyings: [Option<[Val; 4]>; MAX_VARYINGS],
}

/// The walk's live state ([`walk`]): its locals (in the scratch arena) and
/// its outputs. [`VsState`] is 16 kB at [`MAX_LOCALS`], so the walk saves
/// and restores it in place, through these, rather than in temporaries on
/// its own frame (clippy's `large_unopt_stack_frames`).
struct VsLive<'a> {
    locals: &'a mut [[Val; 4]; MAX_LOCALS],
    position: &'a mut Option<[Val; 4]>,
    point_size: &'a mut Option<Val>,
    varyings: &'a mut [Option<[Val; 4]>; MAX_VARYINGS],
}

impl VsLive<'_> {
    /// Copies the live state into `s`.
    fn save(&self, s: &mut VsState) {
        s.locals.copy_from_slice(&self.locals[..]);
        s.position = *self.position;
        s.point_size = *self.point_size;
        s.varyings.copy_from_slice(&self.varyings[..]);
    }

    /// Makes `s` the live state.
    fn restore(&mut self, s: &VsState) {
        self.locals.copy_from_slice(&s.locals);
        *self.position = s.position;
        *self.point_size = s.point_size;
        self.varyings.copy_from_slice(&s.varyings);
    }
}

/// The [`VsIf`] of an `if` the walk enters, on condition `cond`, made in
/// its arena slot: no then side yet, no operations walked. Its `pre` is
/// for the caller to fill ([`VsLive::save`]).
fn vs_if_slot(slot: &mut Option<VsIf>, cond: Val) -> &mut VsIf {
    let f = slot.get_or_insert_with(|| VsIf {
        cond,
        pre: VsState {
            locals: [[Val::Undef; 4]; MAX_LOCALS],
            position: None,
            point_size: None,
            varyings: [None; MAX_VARYINGS],
        },
        then: None,
        alu: [0; 2],
    });
    f.cond = cond;
    f.then = None;
    f.alu = [0; 2];
    f
}

/// The `if` step of the vertex [`walk`]: makes the [`VsIf`] of an `if` on
/// `cond` in `slot` and saves the live state as its `pre`. A function of
/// its own because every [`VsState`] copy is a frame slot in an unoptimised
/// build, and clippy's `large_unopt_stack_frames` counts them in `walk`.
fn vs_if_begin(slot: &mut Option<VsIf>, cond: Val, live: &VsLive<'_>) {
    let f = vs_if_slot(slot, cond);
    live.save(&mut f.pre);
}

/// The `else` step of the vertex [`walk`]: the live state is the then side's
/// (kept in `f`), the else side starts from the state before the `if`.
fn vs_if_else(f: &mut VsIf, mut live: VsLive<'_>) {
    live.save(vs_state_slot(&mut f.then));
    live.restore(&f.pre);
}

/// The `endif` step of the vertex [`walk`], with `nifs` the depth after the
/// `if` left (its slot stays; the next `if` at this depth remakes it,
/// [`vs_if_slot`]). Returns whether a kept `if` was joined and, for one
/// under another kept `if`, the node range of its selects. Its own function
/// for the frame size reason of [`vs_if_begin`].
fn vs_if_end(
    vs: &mut Nir<'_>,
    ifs: &mut [Option<VsIf>],
    nifs: usize,
    mut live: VsLive<'_>,
    join: &mut Option<VsState>,
    phis: &mut u64,
    kept_loop: Option<&mut KeptLoop>,
) -> Result<(bool, Option<(u16, u16)>), MaliError> {
    /* the `if` left stays in its slot; those around it are `around` */
    let (around, rest) = ifs.split_at_mut(nifs);
    let f = rest.first_mut().and_then(Option::as_mut).ok_or(MaliError::Defect(Defect::IrIndex))?;
    let t = f.then.as_ref().ok_or(MaliError::Defect(Defect::IrIndex))?;
    let mut joined = false;
    let mut nested = None;
    /* the operations this `if` leaves in its parent's side */
    let left = match f.cond {
        /* a folded condition: the side it picks */
        Val::Const(c) => {
            /* the live state is the else side's */
            if c != 0 {
                live.restore(t);
            }
            f.alu[usize::from(c == 0)]
        }
        _ => {
            /* a side over the peephole limit stays an `if` Mesa keeps, as
             * does one under another kept `if` (no reference flattens two) */
            if f.alu.iter().any(|&a| a > PEEPHOLE_LIMIT_GL) {
                return Err(MaliError::ControlFlow);
            }
            /* one under another kept `if`: its selects are noted, and
             * refused at the end of the walk when an output reads one */
            let under = around.iter().flatten().any(|o| !matches!(o.cond, Val::Const(_)));
            let first = vs.n;
            let e = vs_state_slot(join);
            live.save(e);
            vs_join(vs, f.cond, &f.pre, t, e, phis)?;
            if under && vs.n > first {
                nested = Some((first as u16, vs.n as u16));
            }
            joined = true;
            /* a pair of a kept loop the `if` stored: its latch `vec2`
             * stands after the selects, not after the side's store
             * ([`vs_latch_vec16`]) */
            if let Some(kl) = kept_loop.filter(|kl| kl.next != Val::Undef) {
                let n = kl.npair;
                for q in kl.pair_at[..n].iter_mut() {
                    if e.locals[usize::from(q.0)] != f.pre.locals[usize::from(q.0)] {
                        q.1 = vs.len as u16;
                    }
                }
            }
            live.restore(e);
            f.alu[0] + f.alu[1] + 1
        }
    };
    if let Some(o) = around.last_mut().and_then(Option::as_mut) {
        o.alu[usize::from(o.then.is_some())] += left;
    }
    Ok((joined, nested))
}

/// An empty [`VsState`], built in the arena slot it fills (never on the
/// walk's frame).
fn vs_state_slot(slot: &mut Option<VsState>) -> &mut VsState {
    slot.get_or_insert_with(|| VsState {
        locals: [[Val::Undef; 4]; MAX_LOCALS],
        position: None,
        point_size: None,
        varyings: [None; MAX_VARYINGS],
    })
}

/// The join of a flattened `if` (`nir_opt_peephole_select`): a value both
/// sides leave equal is kept, another is `bcsel(c, then, else)`, the
/// `CSEL.u32.eq` of va_lower_isel (vsarith_188_predif: one per differing
/// lane, in the output's lane order). A varying lane written under the `if`
/// is a phi when Mesa's link runs (nir_opt_varyings before the select is
/// made): `phis` gets its (location, lane), a constant there stays stored
/// (`IADD_IMM.i32 r2, 0x0, #0x3F800000`, the 1.0 both sides store). A
/// value one side leaves undefined (`vsarith_partial_varying`, item 6 of
/// docs/notes/mali-vs-alu-ops.md) and a point size the sides set apart
/// (`vsarith_psiz_if`) are refused.
fn vs_join(
    vs: &mut Nir<'_>,
    c: Val,
    pre: &VsState,
    t: &VsState,
    e: &mut VsState,
    phis: &mut u64,
) -> Result<(), MaliError> {
    let sel = |vs: &mut Nir<'_>, a: Val, b: Val| -> Result<Val, MaliError> {
        if a == b {
            return Ok(a);
        }
        if a == Val::Undef || b == Val::Undef {
            return Err(MaliError::ControlFlow);
        }
        /* a negation on both sides is one negation of the select, which
         * its readers then take (gm2_cf_earlyret_vs, ideas vs 51b2's
         * `-v1` and `0.0 - v1.xyz / v1.w`: `CSEL.u32.eq r2, r0, 0x0, r2^,
         * r7^` of the operands, the negation after `normalize`'s
         * product, `FADD.f32 r0, r0^.neg, 0x0.neg` at the store) */
        let neg = |vs: &Nir<'_>, v: Val| match v {
            Val::Lane(id, 0) if vs.is_alu(v, Alu::Fneg) => Some(vs.nodes[id as usize].src[0]),
            _ => None,
        };
        if let (Some(x), Some(y)) = (neg(vs, a), neg(vs, b)) {
            let s = vs.alu(Alu::Bcsel, c, x, y)?;
            return vs.alu(Alu::Fneg, s, Val::Undef, Val::Undef);
        }
        /* two fp16 halves (the pairs a kept loop carries, [`vs_kept_begin`]):
         * the select is one of 16 bits, on the mask's low half
         * (deqp_loops2_vs_for_uni_conditional_body's `if (i < 2) res =
         * res.yzwx;`: `MUX.v2i16 .., c.h00`) */
        if vs_is_f16(vs, a) && vs_is_f16(vs, b) && vs_is_icmp32(vs, c) {
            let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, a, b], bits: 16, width: 1 };
            return Ok(Val::Lane(vs.push_node(nd)?, 0));
        }
        vs.alu(Alu::Bcsel, c, a, b)
    };
    for loc in 0..MAX_VARYINGS {
        let (a, b) = match (t.varyings[loc], e.varyings[loc]) {
            (Some(a), Some(b)) => (a, b),
            (None, None) => continue,
            /* a varying one side sets and nothing set before: the other
             * side's value is an undef, and nir_opt_remove_phis drops an
             * undef source, so the join is the one side's value, with no
             * phi (linkage.varying_7's `if (u_false) var = 1.0;`, whose
             * 1.0 the link folds into the fragment shader) */
            (Some(a), None) | (None, Some(a)) if pre.varyings[loc].is_none() => {
                e.varyings[loc] = Some(a);
                continue;
            }
            _ => return Err(MaliError::ControlFlow),
        };
        let mut out = [Val::Undef; 4];
        for i in 0..4 {
            out[i] = sel(vs, a[i], b[i])?;
            if pre.varyings[loc].is_none_or(|p| p[i] != out[i]) && loc * 4 + i < 64 {
                *phis |= 1 << (loc * 4 + i);
            }
        }
        e.varyings[loc] = Some(out);
    }
    e.position = match (t.position, e.position) {
        (Some(a), Some(b)) => {
            let mut out = [Val::Undef; 4];
            for i in 0..4 {
                out[i] = sel(vs, a[i], b[i])?;
            }
            Some(out)
        }
        (None, None) => None,
        _ => return Err(MaliError::ControlFlow),
    };
    /* a point size the sides set apart: vsarith_psiz_if orders its loads
     * and stores in a way this walk does not make yet */
    if t.point_size != e.point_size {
        return Err(MaliError::ControlFlow);
    }
    /* the last local first: `nir_lower_vars_to_ssa` puts each variable's
     * phi at the head of the merge block, so the one of the variable it
     * takes last stands first, and the selects are made in the phis' order
     * (deqp_vsunif_local_cond_assign's struct `{a; b; c}`: the `CSEL.u32.eq`
     * of `c`, then `b`'s lanes, then `a`) */
    for l in (0..MAX_LOCALS).rev() {
        for i in 0..4 {
            let (a, b) = (t.locals[l][i], e.locals[l][i]);
            /* a local one side does not define is dead after the `if`
             * unless read: undefined, as NIR's phi of an undef folds */
            e.locals[l][i] = if a == Val::Undef || b == Val::Undef { Val::Undef } else { sel(vs, a, b)? };
        }
    }
    Ok(())
}

/// Build the program of a vertex shader. `reads`: the fragment shader's
/// reads of the program (location, component mask), when the vertex shader
/// is built for one: then only those components are stored, compacted as
/// Mesa's link does ([`compact_layout`]); `moved`: the fragment shader's
/// expressions the link moves here (motion.rs), computed before the
/// stores and stored in their lanes; `fp16`: the uniforms declared mediump
/// or lowp ([`fp16_uniform`]).
pub fn build<'s>(
    m: &Module<'_>,
    scratch: &Arena<'s>,
    reads: Option<&[(u8, u8)]>,
    moved: &[super::motion::Moved],
    fp16: &dyn Fn(&str) -> bool,
) -> Result<Nir<'s>, MaliError> {
    /* a shader alone whose only refusal is a kept-flat constant lane
     * beside an interpolated lane (the pair check at the end of [`walk`]):
     * no fragment shader has asked for both yet, and the program's vertex
     * shader is built again for its fragment shader's reads, where the
     * check stays ([`walk`]'s `pair`). The shader object's own record is
     * the build for a fragment shader that reads nothing, as the link's
     * constant pass takes it (mod.rs `lowered_vs_constants`;
     * deqp_posvaryres_rnd_scalar15, whose fragment shader reads `e` alone:
     * its four lanes flat) */
    let (walked, reads) = match walk(m, scratch, reads, moved, fp16, false, true) {
        Err(MaliError::VaryingNotFromAttribute)
            if reads.is_none() && walk(m, scratch, None, moved, fp16, false, false).is_ok() =>
        {
            (walk(m, scratch, Some(&[]), moved, fp16, false, true), Some(&[][..]))
        }
        r => (r, reads),
    };
    let mut vs = walked?;
    vs.counted = vs.inputs_read()?;
    /* Mesa numbers the attribute locations a load still reads where its
     * IR is vectors (`nir_recompute_io_bases` at the end of
     * `nir_lower_io_passes` and of `nir_opt_varyings_bulk`); the back end
     * scalarises later (`bi_optimize_loop`'s `nir_lower_alu_width`) and
     * its `nir_opt_algebraic` may then remove a load, whose location stays
     * counted. The walk is per lane, so when it made such a fold
     * ([`vs_fmul`]) the locations are those of a second walk without it,
     * whose loads are a superset of the first's (it keeps a node where the
     * first folds one). A second walk that refuses is a form not
     * modelled. So is a varying lane such a fold makes a constant (or a
     * lane of uniforms, or equal to another) where the numbering depends
     * on the fold: Mesa's link (`nir_opt_varyings`, on the vectors) keeps
     * the lane computed and its location read, where our link would
     * propagate the constant into the fragment shader ([`Nir::consts`])
     * and leave the location unread (dEQP 1405_0's `vec4(.., d, ..) *
     * vec4(.., -0.0, b, a)`, `d`). The numbering depends on it when such a
     * lane of the second walk reads a location no output lane of the
     * first reads, each lane as if the fragment shader read it
     * ([`Nir::lane_inputs`], [`Nir::output_inputs`]: the link's constant
     * pass reads none). Where it does not, the first walk stands as it is,
     * as without the second (the factor a uniform, dEQP
     * basic_expression.vertex.12's `d`, or an attribute read in another
     * lane) */
    if vs.late_fold {
        /* a shader alone stores the lanes the first walk does not make
         * constant, whatever the second makes of them */
        let own = vs.own_reads;
        let reads = match (reads, &own) {
            (None, Some((own, n))) => Some(&own[..*n]),
            _ => reads,
        };
        let numbered = walk(m, scratch, reads, moved, fp16, true, true).map_err(|e| match e {
            MaliError::OutOfScratch => e,
            _ => MaliError::AttributeNumbering,
        })?;
        let counted = numbered.inputs_read()?;
        if vs.counted & !counted != 0 {
            return Err(MaliError::Defect(Defect::IrIndex));
        }
        let mut depends = 0u64;
        for o in m.outputs.iter().filter(|o| o.kind == IoKind::Varying) {
            for c in 0..o.components.min(4) {
                let link = |k: &super::link::VaryingConsts| {
                    (k.get(o.location, c), k.flat(o.location, c), k.class(o.location, c))
                };
                if link(&vs.consts) != link(&numbered.consts) {
                    depends |=
                        numbered.lane_inputs.get(usize::from(o.location) * 4 + usize::from(c)).copied().unwrap_or(0);
                }
            }
        }
        if depends & !vs.output_inputs != 0 {
            return Err(MaliError::AttributeNumbering);
        }
        vs.counted = counted;
        /* a lane the fold makes a constant is no constant to the link
         * (it runs before the back end's fold): Mesa stores it computed,
         * and the fragment shader loads it (gm2_arithconst_4's `diffuse *
         * Albedo.rgb` of `Albedo = vec4(0.0, 0.0, 1.0, 1.0)`: `IADD_IMM.i32
         * r1, 0x0, #0x0` stored into lanes 0 and 1, the `.v3` load) */
        for o in m.outputs.iter().filter(|o| o.kind == IoKind::Varying) {
            for c in 0..o.components.min(4) {
                let (l, k) = (o.location, &numbered.consts);
                if vs.consts.get(l, c).is_some() && k.get(l, c).is_none() && !k.flat(l, c) {
                    vs.consts.remove(l, c);
                }
            }
        }
    }
    Ok(vs)
}

/// Where Mesa's link resolves each lane of the IR operation `id` of `width`
/// lanes, `out` its lanes as the walk made them (`nir_scalar_resolved`,
/// nir_opt_varyings.c `deduplicate_outputs` and
/// `propagate_uniform_expressions`): 0 for a lane that is a scalar of its
/// own, or 1 + 4 * `id` + lane for a component of a vector operation, which
/// the link neither folds nor looks through. The link's NIR is vectors
/// (`nir_lower_alu_width` runs in the back end, after it), so:
///
/// * an operation of one lane is its own scalar;
/// * one whose lanes are all constants is folded (`nir_opt_constant_folding`);
/// * `a * 1.0` and `a + 0.0`, the constant the same in every lane, are `a`
///   (nir_opt_algebraic matches a vector constant lane by lane): the lanes
///   are `a`'s (`of`; varymerge_equal's `u * vec3(1.0)`, gm2_arithconst_3's
///   `diffuse * Albedo.rgb` of ones: merged);
/// * any other is kept: each lane a component of it, a constant lane too
///   (gm2_arithconst_4's `diffuse * vec3(0.0, 0.0, 1.0)`: both zeroes
///   stored; deqp_varylink_draw_single).
fn vec_origins(
    w: &Walk<'_>,
    id: u32,
    a: AluOp,
    s: &[ir::Src; 3],
    width: usize,
    out: &[Val; 4],
    of: impl Fn(ir::Src, usize) -> u16,
) -> [u16; 4] {
    let width = width.min(4);
    let lanes = &out[..width];
    if lanes.iter().filter(|v| **v != Val::Undef).count() <= 1 || lanes.iter().all(|v| matches!(v, Val::Const(_))) {
        return [0; 4];
    }
    let unit = match a {
        AluOp::Fmul => Some(F32_ONE),
        AluOp::Fadd => Some(F32_ZERO),
        _ => None,
    };
    let mut made = [0u16; 4];
    if let Some(k) = unit.and_then(|u| (0..2).find(|&k| (0..width).all(|i| lane(w, s[k], i) == Val::Const(u)))) {
        for (i, t) in made.iter_mut().enumerate().take(width) {
            *t = of(s[1 - k], i);
        }
        return made;
    }
    for (i, t) in made.iter_mut().enumerate().take(width) {
        *t = (1 + 4 * id as usize + i).min(u16::MAX as usize) as u16;
    }
    made
}

/// The loop the vertex walk is in ([`Step::LoopBegin`]).
#[derive(Clone, Copy)]
enum VsLoop {
    None,
    /// A counted loop, unrolled: its [`Step::LoopEnd`]'s index, the passes
    /// walked and the first node of the
    /// first pass (the cost bound, nir_opt_loop_unroll.c:924-925).
    Unroll {
        end: usize,
        pass: usize,
        first: usize,
        /// The trip count Mesa guesses from an array the counter
        /// subscripts (nir_fs.rs `guessed_trips`): the head test is taken
        /// while the counter is below it, its run-time bound dropped.
        guess: Option<u32>,
    },
    /// A loop Mesa keeps: its state is the walk's `kept` ([`KeptLoop`]).
    Kept,
}

/// The two 16-bit selects `v0` and `v1` of one lane write into a carried
/// pair (`bcsel(i == 0, x, p.x)`, `bcsel(i == 1, x, p.y)`: the front end's
/// run-time lane write, [`vs_kept_begin`]'s undefined pair) as one
/// two-lane select, as `nir_opt_vectorize` joins them (bi_vectorize_filter:
/// two lanes at 16 bits): the masks' `vec2` (`MKVEC.v2i16 r3, r3^.h0,
/// r4^.h0`), the value read in both lanes (`r0.h00`), the pair whole
/// (deqp_vsloop4_idx_vec2_dl_static: `MUX.v2i16 r1, r1^, r0.h00, r3^`). The
/// new nodes stand where the later select stood. Any other pair is returned
/// as it is.
fn vs_pair_bcsel16(vs: &mut Nir<'_>, v0: Val, v1: Val) -> Result<(Val, Val), MaliError> {
    let sel = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(n, 0) => match vs.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::Bcsel), src, bits: 16, width: 1 } => Some((n, src)),
            _ => None,
        },
        _ => None,
    };
    let (Some((n0, s0)), Some((n1, s1))) = (sel(vs, v0), sel(vs, v1)) else { return Ok((v0, v1)) };
    let (Val::Lane(p, 0), Val::Lane(q, 1)) = (s0[2], s1[2]) else { return Ok((v0, v1)) };
    if p != q || s0[1] != s1[1] || vs.nodes[p as usize].width != 2 || vs.nodes[p as usize].bits != 16 {
        return Ok((v0, v1));
    }
    let Val::Lane(x, c) = s0[1] else { return Ok((v0, v1)) };
    if !vs_is_icmp32(vs, s0[0]) || !vs_is_icmp32(vs, s1[0]) {
        return Ok((v0, v1));
    }
    let at = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    let (Some(k0), Some(k1)) = (at(vs, n0), at(vs, n1)) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let k = k0.max(k1);
    let u = Val::Undef;
    let mask =
        vs.insert_before(k, NirNode { kind: Kind::Alu(Alu::Vec2), src: [s0[0], s1[0], u], bits: 16, width: 2 })?;
    let bc = vs.insert_before(
        k + 1,
        NirNode { kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(x, c), Val::Lane(x, c), u], bits: 16, width: 2 },
    )?;
    let nd = NirNode {
        kind: Kind::Alu(Alu::Bcsel),
        src: [Val::Lane(mask, 0), Val::Lane(bc, 0), Val::Lane(p, 0)],
        bits: 16,
        width: 2,
    };
    let id = vs.insert_before(k + 2, nd)?;
    Ok((Val::Lane(id, 0), Val::Lane(id, 1)))
}

/// The passes of a guarded unroll the vertex walk is in: a mediump loop
/// that reads a uniform array by its counter under a run-time bound
/// (nir_fs.rs `uniform_read_trips`; `for (int i = 0; i < ui_four; i++) res
/// += u_arr[i];` of `shaders.indexing.uniform_array.*_dynamic_loop_read_vertex`).
/// `find_array_access_via_induction` takes the array's length as the trip
/// guess (nir_loop_analyze.c:400-427), so `partial_unroll` makes that many
/// passes and one past the end, each behind an `if` on its test of the
/// bound (`complex_unroll`, nir_opt_loop_unroll.c:338), each `if` nested in
/// the one before; nothing of the loop is left after the last. The pass
/// past the end reads past the array, Mesa's undefined read, so the lanes
/// it stores are the fp16 NaN (nir_fs.rs `past_end_lanes`). The front end's
/// `nir_opt_peephole_select` then flattens the inner `if`s
/// ([`vs_ladder_flatten`]); the outer ones stay branches, their phis
/// paired as fp16 `vec2`s (deqp_res_runtime_index_vec2_dyn_vs).
pub(super) struct VsLadder<'s> {
    /// The array's length: the passes it guards, the one past the end
    /// last.
    trips: u32,
    /// The head tests walked so far.
    pass: u32,
    /// Each open `if`: its condition, the block before it and its then
    /// side's first block; its locals at entry are row `i` of `rows`.
    frames: [(Val, u8, u8); super::nir_fs::MAX_UNROLL_ITERATIONS + 1],
    nframes: usize,
    rows: &'s mut [[Val; 4]],
    nl: usize,
    /// The IR instruction being walked, and the first node it may have
    /// made ([`vs_ladder_flatten`]'s groups).
    last: Option<u16>,
    marked: usize,
}

/// Every float local the body `nodes` of a [`VsLadder`] loop stores is
/// mediump: Mesa carries it at fp16 (the references' `FADD.v2f16`); a
/// highp one has no reference.
fn vs_ladder_medium(m: &Module<'_>, nodes: &[IrNode]) -> bool {
    nodes.iter().all(|n| match *n {
        IrNode::Instr(id) => match m.instr(id) {
            Some(&IrOp::StoreLocal { local, .. }) => {
                m.locals.get(local.0 as usize).is_none_or(|d| d.ty.scalar != ir::ScalarType::F32)
                    || m.local_prec_of(local) == Prec::Medium
            }
            _ => true,
        },
        _ => true,
    })
}

/// The uniform array the body `nodes` of a [`VsLadder`] loop reads is
/// read one component at a time (a `float` array).
fn vs_ladder_scalar(m: &Module<'_>, nodes: &[IrNode]) -> bool {
    nodes
        .iter()
        .any(|n| matches!(*n, IrNode::Instr(id) if matches!(m.instr(id), Some(IrOp::LoadUniformIdx { comps: 1, .. }))))
}

/// The end of a [`VsLadder`]: each open `if` closes, the innermost first.
/// The float lanes the pass past the array's end stored are the fp16 NaN
/// ([`super::select::PAST_END_NAN`]); the then side ends where the walk
/// is, an empty else side and the join follow, and each local lane the
/// `if` changed gets a phi of its then and else values there (`group_of`
/// and `pass_of`: the phi's own group). The phis of an aligned pair of
/// fp16 lanes are one `vec2` phi ([`vs_ladder_phi`]).
fn vs_ladder_close(
    m: &Module<'_>,
    vs: &mut Nir<'_>,
    ld: &mut VsLadder<'_>,
    locals: &mut [[Val; 4]; MAX_LOCALS],
    group_of: &mut [u16],
    pass_of: &mut [u8],
) -> Result<(), MaliError> {
    let nl = ld.nl;
    while let Some(i) = ld.nframes.checked_sub(1) {
        ld.nframes = i;
        let (cond, before, then_first) = ld.frames[i];
        let entry = &ld.rows[i * nl..(i + 1) * nl];
        if i as u32 == ld.trips {
            for (l, lanes) in locals.iter_mut().enumerate().take(nl) {
                if m.locals.get(l).is_none_or(|d| d.ty.scalar != ir::ScalarType::F32) {
                    continue;
                }
                for (c, v) in lanes.iter_mut().enumerate() {
                    if *v != entry[l][c] {
                        *v = Val::Const(super::select::PAST_END_NAN);
                    }
                }
            }
        }
        let then_last = vs.cur;
        let else_first = vs.new_block(before)?;
        let after = vs.new_block(before)?;
        vs.cur = after;
        let first = vs.n;
        for l in 0..nl {
            let mut c = 0;
            while c < 4 {
                let (t, e) = (locals[l][c], entry[l][c]);
                if t == e {
                    c += 1;
                    continue;
                }
                let pair = c % 2 == 0 && c + 1 < 4 && locals[l][c + 1] != entry[l][c + 1];
                let made = if pair { vs_ladder_phi(vs, [t, locals[l][c + 1]], [e, entry[l][c + 1]])? } else { None };
                match made {
                    Some(id) => {
                        locals[l][c] = Val::Lane(id, 0);
                        locals[l][c + 1] = Val::Lane(id, 1);
                        c += 2;
                    }
                    None => {
                        let bits = [t, e].iter().find_map(|v| match *v {
                            Val::Lane(n, _) => Some(vs.nodes[n as usize]),
                            _ => None,
                        });
                        /* one lane of a pair's node: a phi of one lane
                         * reads its register whole, no reference */
                        let (bits, wide) = bits.map_or((32, false), |nd| (nd.bits, nd.width == 2));
                        if bits == 16 && wide {
                            return Err(MaliError::LoopVertex);
                        }
                        let src = [vs_ladder_const(t, bits)?, vs_ladder_const(e, bits)?, Val::Undef];
                        let id = vs.push_node(NirNode { kind: Kind::Phi, src, bits, width: 1 })?;
                        locals[l][c] = Val::Lane(id, 0);
                        c += 1;
                    }
                }
            }
        }
        for n in first..vs.n {
            group_of[n] = 0xF000 | i as u16;
            pass_of[n] = i as u8;
        }
        let seq = vs.nseq;
        vs.nseq += 1;
        if vs.nifs == MAX_IFS {
            return Err(MaliError::LoopVertex);
        }
        vs.ifs[vs.nifs] = IfRegion {
            cond,
            before,
            then_first,
            then_last,
            else_first,
            else_last: else_first,
            after,
            live: true,
            guard: false,
            brk: None,
            seq,
            single: false,
            inot: false,
        };
        vs.nifs += 1;
    }
    Ok(())
}

/// A walk constant as a phi of `bits` takes it: an fp16 phi's constant is
/// its half (the NaN of the pass past the end, `0x7E00`).
fn vs_ladder_const(v: Val, bits: u8) -> Result<Val, MaliError> {
    match v {
        Val::Const(c) if bits == 16 => {
            select::f16_exact(c).map(|h| Val::Const(u32::from(h))).ok_or(MaliError::Fp16Inexact)
        }
        v => Ok(v),
    }
}

/// The `vec2` phi of two fp16 lanes whose then values `t` and else values
/// `e` are each the low and high half of one value (a two-lane node, an
/// fp16 uniform's word) or two constants, or None.
fn vs_ladder_phi(vs: &mut Nir<'_>, t: [Val; 2], e: [Val; 2]) -> Result<Option<u16>, MaliError> {
    let word = |vs: &Nir<'_>, v: [Val; 2]| -> Result<Option<Val>, MaliError> {
        Ok(match v {
            [Val::Const(a), Val::Const(b)] => {
                let h = |c| select::f16_exact(c).map(u32::from).ok_or(MaliError::Fp16Inexact);
                Some(Val::Const(h(a)? | h(b)? << 16))
            }
            /* a two-lane node's lanes, or an fp16 uniform's two lanes of
             * one word (an array element's first two) */
            [Val::Lane(n, c), Val::Lane(m, d)] if n == m && c % 2 == 0 && d == c + 1 => match vs.nodes[n as usize] {
                NirNode { kind: Kind::Alu(_) | Kind::Phi, bits: 16, width: 2, .. } if c == 0 => Some(Val::Lane(n, 0)),
                NirNode { kind: Kind::Uniform { .. }, bits: 16, .. } => Some(Val::Lane(n, c)),
                _ => None,
            },
            _ => None,
        })
    };
    let (Some(a), Some(b)) = (word(vs, t)?, word(vs, e)?) else { return Ok(None) };
    Ok(Some(vs.push_node(NirNode { kind: Kind::Phi, src: [a, b, Val::Undef], bits: 16, width: 2 })?))
}

/// The GL front end's `nir_opt_peephole_select` over a [`VsLadder`]'s
/// `if`s (gl_nir_linker.c:94-99, [`PEEPHOLE_LIMIT_GL`], uniform reads
/// allowed), counting a vector operation once a pair of fp16 lanes
/// (`group_of` and `pass_of`, as the fragment walk's `uni_vec16`), then
/// bifrost's, which takes no uniform read. Measured: the vec2 ladder of
/// deqp_res_runtime_index_vec2_dyn_vs flattens its last two passes and
/// the one past the end; the first two keep their branches. A `float`
/// array's ladder (`scalar`) takes no uniform read in the front end's call
/// either, as the fragment walk's `uni_read16`: only the pass past the end
/// flattens, in bifrost's (deqp_res_runtime_index_float_loopdyn_vs).
fn vs_ladder_flatten(vs: &mut Nir<'_>, group_of: &[u16], pass_of: &[u8], scalar: bool) {
    /* the walk's dead nodes (each fp16 element's `f2f32`) are gone by
     * then (`nir_opt_dce` in the same loop, gl_nir_linker.c:81) */
    dce(vs, None);
    vs.peephole_select(PEEPHOLE_LIMIT_GL, !scalar, &[false; MAX_IFS], Some((group_of, pass_of)));
    vs.peephole_select(PEEPHOLE_LIMIT, false, &[false; MAX_IFS], None);
}

/// The halves `v0` and `v1` as the pair a kept loop's phi takes from the
/// latch ([`vs_kept_end`]): the two-lane node they are, else their `vec2`
/// put at `at` in the order (the place after the body's last store to
/// their local, before the counter's step: deqp_loops_vs_for_uni's
/// `MKVEC.v2i16` pair before `IADD_IMM.i32 r2, r2^, #0x1`), or at the end
/// when the body stores no other way.
fn vs_latch_vec16(vs: &mut Nir<'_>, v0: Val, v1: Val, at: usize) -> Result<Val, MaliError> {
    if let (Val::Lane(n, 0), Val::Lane(m, 1)) = (v0, v1) {
        if n == m && vs.nodes[n as usize].width == 2 && vs.nodes[n as usize].bits == 16 {
            return Ok(v0);
        }
    }
    let nd = NirNode { kind: Kind::Alu(Alu::Vec2), src: [v0, v1, Val::Undef], bits: 16, width: 2 };
    let id = if at < vs.len { vs.insert_before(at, nd)? } else { vs.push_node(nd)? };
    Ok(Val::Lane(id, 0))
}

/// The operands of a mediump `a < b` in a kept loop whose lanes are 16-bit
/// values ([`vs_lane16`]: the fp16 counter's phi or its step, an fp16
/// uniform's lane): Mesa's 16-bit compare of the fp16 counter
/// (`FCMP_OR.v2f16.ge.m1 r1, r2.h00, u6.w0.h00`, the head's inverse,
/// deqp_loops4_vs_for_uni_basic_mediump_float; the do-while's, of the
/// stepped counter, deqp_loops4_vs_do_uni_basic_lowp_float).
/// None for any other compare, which keeps the fp32 walk.
fn vs_kept_cmp16(vs: &Nir<'_>, w: &Walk<'_>, s: &[ir::Src; 3]) -> Option<[Val; 2]> {
    let x = vs_lane16(vs, lane(w, s[0], 0), false)?;
    let y = vs_lane16(vs, lane(w, s[1], 0), false)?;
    (vs_is_f16(vs, x) && vs_is_f16(vs, y)).then_some([x, y])
}

/// Node list `nodes` (a loop body) loads local `l` somewhere.
fn reads_local(m: &Module<'_>, nodes: &[IrNode], l: usize) -> bool {
    nodes.iter().any(|nd| match *nd {
        IrNode::Instr(id) => matches!(m.instr(id), Some(IrOp::LoadLocal { local, .. }) if local.0 as usize == l),
        IrNode::If { then_, else_, .. } => reads_local(m, m.nodes_of(then_), l) || reads_local(m, m.nodes_of(else_), l),
        IrNode::Loop { body, .. } => reads_local(m, m.nodes_of(body), l),
        _ => false,
    })
}

/// The flag on a [`KeptLoop`] phi's lane: the phi is a 16-bit pair of
/// lanes, their code [`vs_pair_code`].
const VS_PAIR: u8 = 0x80;
/// With [`VS_PAIR`]: the phi is one 16-bit half, a vec3's lone lane `c`.
const VS_LONE: u8 = 0x40;

/// A vertex loop Mesa keeps ([`vs_kept_begin`]).
#[derive(Clone, Copy)]
struct KeptLoop {
    lp: u8,
    pre: u8,
    header: u8,
    /// The header's phis: (node, local, lane).
    phis: [(u16, u16, u8); MAX_LOCALS],
    nphi: usize,
    /// The pass counter's phi and its next value, set by the head test
    /// ([`vs_kept_head`]).
    cap_phi: u16,
    next: Val,
    /// The head test's `break` block and the locals there, which the
    /// exit takes.
    brk: u8,
    brk_locals: [[Val; 4]; MAX_LOCALS],
    /// The nodes of the loop start here ([`vs_kept_end`]).
    first: usize,
    /// Per local carried as 16-bit pairs ([`VS_PAIR`]), at most
    /// [`VS_PAIR_LOCALS`]: the local, and the place in the order right
    /// after the body's last store to it, where its pairs' `vec2`s stand.
    pair_at: [(u16, u16); VS_PAIR_LOCALS],
    npair: usize,
}

/// The locals one kept vertex loop carries as 16-bit pairs.
const VS_PAIR_LOCALS: usize = 4;

/// A loop of [`vs_loop_shape`]'s form whose head test reads a run-time
/// value (an `int` uniform's word: gm2_cf_loop_uni_vs, glmark2 loop's vs
/// 3cb0): Mesa keeps it (no limiting terminator, nir_opt_loop_unroll.c:
/// 1112-1114) and `emit_loop` lays it out (bifrost_compile.c:3738-3770), as
/// the fragment walk's kept loop ([`super::nir_fs`] `walk_kept_loop`, whose
/// blocks and regions this makes the same): the header holds one phi per
/// local lane the body stores, in the reverse of the locals' registration
/// order ([`registration_order`]), each taking the value before the loop
/// and the body's last one, then the pass counter's phi. The counter is
/// the DELIBERATE deviation from Mesa of every kept loop of this back end
/// (docs/notes/mali-loop-board-failures.md: `LOOP_CAP` passes at most, so
/// a large bound cannot run a vertex job past the GPU's timeout). The body
/// stores no output (no reference).
///
/// The loop's state is made in `kept`, in place, and this is no part of the
/// walk's frame, which every statement of the shader is walked under
/// (tests/mali_locals.rs bounds the stack of a compile).
#[inline(never)]
fn vs_kept_begin(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    body: ir::Range,
    locals: &mut [[Val; 4]; MAX_LOCALS],
    deep: bool,
    kept: &mut Option<KeptLoop>,
) -> Result<(), MaliError> {
    if vs.nloops >= MAX_LOOPS || vs.nifs >= MAX_IFS {
        return Err(MaliError::BlockTableFull);
    }
    let nodes = m.nodes_of(body);
    let mut masks = [0u8; MAX_LOCALS];
    let mut refused = None;
    /* `deep`: a loop with jumps ([`Step::JLoop`]) stores under its `if`s too */
    let mut store = |nd: &IrNode| {
        let IrNode::Instr(id) = *nd else { return };
        match m.instr(id) {
            Some(&IrOp::StoreLocal { local, index: None, write_mask, .. }) => match masks.get_mut(local.0 as usize) {
                Some(x) => *x |= write_mask,
                None => refused = refused.or(Some(MaliError::Defect(Defect::IrIndex))),
            },
            Some(IrOp::StoreLocal { .. }) => refused = refused.or(Some(MaliError::IndexedLocal)),
            Some(IrOp::StoreOutput { .. }) => refused = refused.or(Some(MaliError::LoopVertex)),
            _ => {}
        }
    };
    if deep {
        vs_visit(m, nodes, None, &mut store);
    } else {
        for nd in nodes {
            store(nd);
            /* a kept loop in this one ([`walk`]'s `outer_kept`): its stores
             * are this loop's too (deqp_loops2_vs_for_uni_nested's `res =
             * res.yzwx`, the outer phi's latch the inner exit's) */
            if let IrNode::Loop { body, .. } = *nd {
                vs_visit(m, m.nodes_of(body), None, &mut store);
            }
        }
    }
    if let Some(e) = refused {
        return Err(e);
    }
    /* a mediump float local the body stores, entering with a run-time
     * value (an attribute's): Mesa carries it at fp16 across the loop, each
     * aligned pair of lanes one 16-bit `vec2` phi (`V2F32_TO_V2F16` before
     * the loop, `MKVEC.v2i16` in the body; deqp_loops_vs_for_uni's `res =
     * res.yzwx`, `pair16` below). A loop that starts from constants meets
     * the link's refusals of its varyings first (deqp_varylink2_loop_*,
     * deqp_posvary_loop_phi_array); a mediump int is 32 bits and is
     * carried as it is */
    let mut pair16 = [false; MAX_LOCALS];
    let mut pair_form = [(4u8, false); MAX_LOCALS];
    for (l, &mask) in masks.iter().enumerate() {
        let float = m.locals.get(l).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32);
        let runtime = (0..4).any(|c| mask & (1 << c) != 0 && matches!(locals[l][c], Val::Lane(..)));
        /* a mediump vector the body reads before it stores it, undefined
         * before the loop (dEQP's `mediump vecN tmp; for (..) tmp[i] = ..`,
         * the lane ladder of [`lower`]'s run-time lane write): Mesa carries
         * it as fp16 pairs from an undefined start, which is 0
         * (deqp_vsloop4_idx_vec2_dl_static: `IADD_IMM.i32 r1, 0x0, #0x0`) */
        let undef_read = (0..4).all(|c| mask & (1 << c) == 0 || locals[l][c] == Val::Undef)
            && (0..4).any(|c| mask & (1 << c) != 0 && !super::nir_fs::declared_in(m, nodes, l, c));
        let comps = m.locals.get(l).map_or(4, |d| d.ty.comps);
        if mask != 0 && float && (runtime || undef_read) && m.local_prec_of(ir::LocalId(l as u32)) == Prec::Medium {
            /* every aligned pair the body stores whole, each lane a 32-bit
             * value before the loop (or every lane undefined; a vec3's lone
             * third lane one 16-bit half), or the pairs an earlier kept loop
             * carried ([`vs_pair_groups`]): no other form has a reference */
            if vs_pair_groups(vs, &locals[l], mask, comps, undef_read).is_none() {
                return Err(MaliError::LoopVertex);
            }
            pair16[l] = true;
            pair_form[l] = (comps, undef_read);
        }
    }
    let init = |l: ir::LocalId, _float: bool| match locals.get(l.0 as usize).map(|v| v[0]) {
        Some(Val::Const(bits)) => Some(bits),
        _ => None,
    };
    let limit =
        crate::shaderc::online::loop_count::constant_loop_entries(m, body, &init).unwrap_or(super::select::LOOP_CAP);
    let lp = vs.nloops as u8;
    vs.nloops += 1;
    let pre = vs.cur;
    let any_pair = pair16.iter().any(|&p| p);
    /* a mediump float local the body reads and does not store, holding an
     * attribute's lanes: narrowed before the loop, where lower_precision's
     * `f2fmp` of its assignment stands, not at the body's first 16-bit
     * reader (deqp_loops4_vs_wh_dyn_basic_mediump_float's `one = a_one`:
     * `FADD.f32 r0.h0, r0^, 0x0.neg` before the carried pairs' narrowing;
     * CSE'd with the reader's, [`vs_narrow_input`]; [`dce`] drops one no
     * 16-bit operation reads) */
    if any_pair {
        for (l, d) in m.locals.iter().enumerate().take(MAX_LOCALS) {
            if masks[l] != 0
                || d.ty.scalar != ir::ScalarType::F32
                || m.local_prec_of(ir::LocalId(l as u32)) != Prec::Medium
                || !reads_local(m, nodes, l)
            {
                continue;
            }
            for c in 0..usize::from(d.ty.comps.min(4)) {
                if let Val::Lane(n, k) = locals[l][c] {
                    if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) {
                        vs_narrow_input(vs, n, k)?;
                    }
                }
            }
        }
    }
    let header = vs.new_block(pre)?;
    vs.cur = header;
    let reg = registration_order(m);
    let mut order = [(0u16, 0u16); MAX_LOCALS];
    let mut nl = 0;
    for (l, &mask) in masks.iter().enumerate() {
        if mask != 0 {
            order[nl] = (u16::MAX - reg[l], l as u16);
            nl += 1;
        }
    }
    order[..nl].sort_unstable();
    let s = kept.insert(KeptLoop {
        lp,
        pre,
        header,
        phis: [(0, 0, 0); MAX_LOCALS],
        nphi: 0,
        cap_phi: 0,
        next: Val::Undef,
        brk: 0,
        brk_locals: *locals,
        first: vs.n,
        pair_at: [(0, 0); VS_PAIR_LOCALS],
        npair: 0,
    });
    for &(_, l) in &order[..nl] {
        let l = usize::from(l);
        if pair16[l] {
            if s.npair == VS_PAIR_LOCALS {
                return Err(MaliError::LoopVertex);
            }
            s.pair_at[s.npair] = (l as u16, u16::MAX);
            s.npair += 1;
            /* the pairs' narrowing in the pre-header, then their phis; a
             * pair an earlier kept loop carried (a `sequence`'s second
             * loop) is its phi's entry as it is, no narrowing */
            let (comps, undef_read) = pair_form[l];
            let (groups, ng, carried) =
                vs_pair_groups(vs, &locals[l], masks[l], comps, undef_read).ok_or(MaliError::LoopVertex)?;
            for &(a, b) in &groups[..ng] {
                let (a, b) = (usize::from(a), usize::from(b));
                if s.nphi == s.phis.len() {
                    return Err(MaliError::LoopVertex);
                }
                let lone = a == b;
                let width = if lone { 1 } else { 2 };
                let entry = if carried {
                    let Val::Lane(n, _) = locals[l][a] else { return Err(MaliError::LoopVertex) };
                    Val::Lane(n, 0)
                } else if locals[l][a] == Val::Undef {
                    Val::Const(0)
                } else {
                    /* a vec3's lone lane: narrowed alone, the load cut at
                     * the lane ([`SCALAR_F2F16`]; deqp_vsloop4_idx_vec3_dl_direct's
                     * `LD_ATTR_IMM.v3`) */
                    let src = if lone {
                        [locals[l][a], Val::Undef, SCALAR_F2F16]
                    } else {
                        [locals[l][a], locals[l][b], Val::Undef]
                    };
                    let w = vs.push_node(NirNode { kind: Kind::Alu(Alu::F2f16), src, bits: 16, width })?;
                    vs.block[w as usize] = pre;
                    Val::Lane(w, 0)
                };
                let src = [entry, Val::Undef, Val::Undef];
                let id = vs.push_node(NirNode { kind: Kind::Phi, src, bits: 16, width })?;
                locals[l][a] = Val::Lane(id, 0);
                if lone {
                    s.phis[s.nphi] = (id, l as u16, a as u8 | VS_PAIR | VS_LONE);
                } else {
                    locals[l][b] = Val::Lane(id, 1);
                    s.phis[s.nphi] = (id, l as u16, vs_pair_code(a, b));
                }
                s.nphi += 1;
            }
            continue;
        }
        for c in 0..4 {
            if masks[l] & (1 << c) == 0 {
                continue;
            }
            let v = locals[l][c];
            /* a local the body sets before it reads it: no phi */
            if v == Val::Undef {
                if !super::nir_fs::declared_in(m, nodes, l, c) {
                    return Err(MaliError::LoopVertex);
                }
                continue;
            }
            let bits = match v {
                Val::Lane(n, _) => vs.nodes[n as usize].bits,
                _ => 32,
            };
            /* a 16-bit (mediump) carried lane has no vertex reference */
            if bits != 32 || s.nphi == s.phis.len() {
                return Err(MaliError::LoopVertex);
            }
            /* a lone mediump float lane carried from a constant: one 16-bit
             * phi of one lane, its start the constant's fp16 bits (the
             * `mediump float ndx = 0.05` counter of
             * deqp_loops4_vs_for_uni_basic_mediump_float, `IADD_IMM.i32
             * .reconverge r2, 0x0, #0x2A66`; the fragment walk's
             * `walk_kept_loop` form), in a loop that carries fp16 pairs: a
             * mediump scalar alone (deqp_varylink2_loop_bcast's `res +=
             * tmp[i]`) has no vertex reference of this form and keeps its
             * fp32 phi */
            let float = m.locals.get(l).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32);
            /* or in a loop whose body reads a local that holds fp16 lanes
             * (an earlier kept loop's pairs, a narrowed product): the sum of
             * deqp_varylink2_loop_bcast's and deqp_vsloop4_idx_vec2_dl_dl's
             * second loop, `res += tmp[i]`, `IADD_IMM.i32 r1, 0x0, #0x0` and
             * `FADD.v2f16 r1, r1^.h00, r3^.h00` */
            let reads16 = (0..m.locals.len().min(MAX_LOCALS))
                .any(|l2| reads_local(m, nodes, l2) && locals[l2].iter().any(|&v| vs_is_f16(vs, v)));
            let (v, bits) = match v {
                Val::Const(k)
                    if (any_pair || reads16) && float && m.local_prec_of(ir::LocalId(l as u32)) == Prec::Medium =>
                {
                    (Val::Const(u32::from(crate::shaderc::online::mesa_fold::f32_to_f16(f32::from_bits(k)))), 16)
                }
                _ => (v, bits),
            };
            let id = vs.push_node(NirNode { kind: Kind::Phi, src: [v, Val::Undef, Val::Undef], bits, width: 1 })?;
            locals[l][c] = Val::Lane(id, 0);
            s.phis[s.nphi] = (id, l as u16, c as u8);
            s.nphi += 1;
        }
    }
    let nd = NirNode { kind: Kind::Phi, src: [Val::Const(limit), Val::Undef, Val::Undef], bits: 32, width: 1 };
    s.cap_phi = vs.push_node(nd)?;
    Ok(())
}

/// The head test of kept loop `s` on mask `c` (`if (c) {} else break;`):
/// `opt_if_simplification` swaps the sides under `inot(c)`, the inverse
/// compare (nir_opt_algebraic.py: `inot(ilt(a, b))` is `ige(a, b)`), and
/// the pass counter's `count - 1`, its compare with 0, is OR-ed into it
/// ([`vs_kept_begin`]). The `if`'s then side is the `break`, its else side
/// empty; the rest of the body follows in the join, as the fragment walk's
/// `walk_if` builds the head of a kept loop.
fn vs_kept_head(vs: &mut Nir<'_>, s: &mut KeptLoop, c: Val, locals: &[[Val; 4]; MAX_LOCALS]) -> Result<(), MaliError> {
    let Val::Lane(n, 0) = c else { return Err(MaliError::LoopVertex) };
    let nd = vs.nodes[n as usize];
    let inv = match nd.kind {
        Kind::Alu(Alu::Icmp(Cmpf::Lt)) => Alu::Icmp(Cmpf::Ge),
        Kind::Alu(Alu::Icmp(Cmpf::Ge)) => Alu::Icmp(Cmpf::Lt),
        Kind::Alu(Alu::Icmp(Cmpf::Eq)) => Alu::Icmp(Cmpf::Ne),
        Kind::Alu(Alu::Icmp(Cmpf::Ne)) => Alu::Icmp(Cmpf::Eq),
        /* a float counter's `ndx < uf_one`: `inot(flt(a, b))` is
         * `fge(a, b)` (nir_opt_algebraic.py), `FCMP_OR.f32.ge.m1`
         * (deqp_loops_vs_float_uni) or at 16 bits `FCMP_OR.v2f16.ge.m1`;
         * the cap's compare is OR-ed in by its own `LSHIFT_OR`, as the
         * fragment walk's float tests */
        Kind::Alu(Alu::Fcmp(Cmpf::Lt)) => Alu::Fcmp(Cmpf::Ge),
        /* an unsigned or other float test has no vertex reference */
        _ => return Err(MaliError::LoopVertex),
    };
    /* a 16-bit test (the fp16 counter's, [`vs_kept_cmp16`]) stays one:
     * `FCMP_OR.v2f16.ge.m1`, its mask OR-ed with the cap's as `.h0` */
    let test = if nd.bits == 16 {
        let u = Val::Undef;
        Val::Lane(
            vs.push_node(NirNode { kind: Kind::Alu(inv), src: [nd.src[0], nd.src[1], u], bits: 16, width: 1 })?,
            0,
        )
    } else {
        vs.alu(inv, nd.src[0], nd.src[1], Val::Undef)?
    };
    let next = vs.alu(Alu::Iadd, Val::Lane(s.cap_phi, 0), Val::Const(u32::MAX), Val::Undef)?;
    let stop = vs.alu(Alu::Icmp(Cmpf::Lt), next, Val::Const(0), Val::Undef)?;
    let cond = vs.alu(Alu::Ior, test, stop, Val::Undef)?;
    s.next = next;
    /* the cap's values, which `bi_iterator_schedule`'s transcription looks
     * through as Mesa's block has none of them ([`Nir::cap_head`]) */
    for v in [Val::Lane(s.cap_phi, 0), next, stop] {
        if let (Val::Lane(n, _), Some(slot)) = (v, vs.cap_head.get_mut(usize::from(vs.ncap_head))) {
            *slot = n;
            vs.ncap_head += 1;
        }
    }
    let before = vs.cur;
    let then_first = vs.new_block(before)?;
    let else_first = vs.new_block(before)?;
    let after = vs.new_block(before)?;
    vs.cur = after;
    s.brk = then_first;
    s.brk_locals = *locals;
    let seq = vs.nseq;
    vs.nseq += 1;
    vs.ifs[vs.nifs] = IfRegion {
        cond,
        before,
        then_first,
        then_last: then_first,
        else_first,
        else_last: else_first,
        after,
        live: true,
        guard: false,
        brk: Some(s.lp),
        seq,
        single: false,
        inot: false,
    };
    vs.nifs += 1;
    Ok(())
}

/// The end of kept loop `s`'s body: the header's phis take the body's last
/// values (the latch's), the exit block follows, entered by the head
/// test's `break` alone, with the locals there. A load or look-up first
/// made in the loop (its node would stand in a block the exit does not
/// follow) has no reference. `split`: the loop has no jumps, so its header
/// has two predecessors ([`vs_split_alu_of_phi`]).
fn vs_kept_end(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    locals: &mut [[Val; 4]; MAX_LOCALS],
    split: bool,
    nested: bool,
) -> Result<(), MaliError> {
    if s.next == Val::Undef {
        return Err(MaliError::LoopVertex);
    }
    for id in s.first..vs.n {
        if matches!(vs.nodes[id].kind, Kind::Input { .. } | Kind::VsTex { .. } | Kind::UniformIdx { .. })
            && vs.block[id] != s.pre
        {
            return Err(MaliError::LoopVertex);
        }
    }
    let latch = vs.cur;
    for &(id, l, c) in &s.phis[..s.nphi] {
        if c & VS_PAIR != 0 {
            continue;
        }
        let v = locals[l as usize][c as usize];
        /* a lane the body leaves as it found it (`nir_opt_remove_phis`) */
        if v == Val::Lane(id, 0) || v == Val::Undef {
            return Err(MaliError::LoopVertex);
        }
        vs.nodes[id as usize].src[1] = v;
    }
    vs.nodes[s.cap_phi as usize].src[1] = s.next;
    /* before the pairs' `vec2`s: the split's step stands after the
     * body's last store, as a `for`'s step does, so the `vec2`s go before
     * it (deqp_vsloop3_wh_uni_function_call_inout) */
    if split {
        vs_split_alu_of_phi(vs, s, latch, locals, nested)?;
    }
    /* a pair's `vec2` at the latch, the later pair's first
     * (deqp_loops_vs_for_uni: `MKVEC.v2i16 r1, r3.h1, r0.h0` of `res.zw`
     * before `res.xy`'s, as the fragment walk's `walk_kept_loop`): the
     * pairs in the reverse of their phis' order, a local's pairs by their
     * low half's lane, the last first (`(w, x)` before `(y, z)`:
     * deqp_vsloop3_do_uni_sequence's second loop, `%20 = vec2 %13.y,
     * %14.x` first); a vec3's lone half after the pairs
     * (deqp_vsloop4_idx_vec3_dl_direct: Mesa's `vec2 %25.x, %26`, then
     * `mov %25.y`) */
    let mut latch_order = [(0u16, 0u16, 0u8); 2 * VS_PAIR_LOCALS];
    let mut nlo = 0;
    for &(id, l, c) in s.phis[..s.nphi].iter().rev() {
        if c & VS_PAIR == 0 || c & VS_LONE != 0 {
            continue;
        }
        if nlo == latch_order.len() {
            return Err(MaliError::LoopVertex);
        }
        let mut j = nlo;
        while j > 0 && latch_order[j - 1].1 == l && vs_pair_lanes(latch_order[j - 1].2).0 < vs_pair_lanes(c).0 {
            latch_order[j] = latch_order[j - 1];
            j -= 1;
        }
        latch_order[j] = (id, l, c);
        nlo += 1;
    }
    for &(id, l, c) in s.phis[..s.nphi].iter().filter(|p| p.2 & VS_PAIR != 0 && p.2 & VS_LONE != 0) {
        if nlo == latch_order.len() {
            return Err(MaliError::LoopVertex);
        }
        latch_order[nlo] = (id, l, c);
        nlo += 1;
    }
    for &(id, l, c) in &latch_order[..nlo] {
        let lone = c & VS_LONE != 0;
        let (ca, cb) = vs_pair_lanes(c);
        /* a lane a highp local took from the pair and gave back unchanged
         * (an inlined `inout` parameter, deqp_vsloop3_*_function_call_inout's
         * `coords = coords.yzwx`): `f2f16(f2f32(x))` is `x` for an fp16 `x`
         * (nir_opt_algebraic.py), so the pair takes `x` */
        let unwiden = |v: Val| match v {
            Val::Lane(n, 0) => match vs.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, Val::Undef, Val::Undef], bits: 32, width: 1 }
                    if vs_is_f16(vs, x) =>
                {
                    x
                }
                _ => v,
            },
            _ => v,
        };
        if lone {
            let v0 = unwiden(locals[l as usize][ca]);
            if v0 == Val::Lane(id, 0) || !vs_is_f16(vs, v0) {
                return Err(MaliError::LoopVertex);
            }
            /* the high half of a two-lane value: moved to a register of
             * its own, the half zero-extended (deqp_vsloop4_idx_vec3_dl_direct:
             * `U16_TO_U32 r1, r5^.h1` of `coords.yzx * 0.5`'s x) */
            let v0 = match v0 {
                Val::Lane(n, 1) if vs.nodes[n as usize].width == 2 => {
                    let nd = NirNode {
                        kind: Kind::Alu(Alu::Vec2),
                        src: [v0, Val::Const(0), Val::Undef],
                        bits: 16,
                        width: 2,
                    };
                    Val::Lane(vs.push_node(nd)?, 0)
                }
                v => v,
            };
            vs.nodes[id as usize].src[1] = v0;
            continue;
        }
        let (v0, v1) = (unwiden(locals[l as usize][ca]), unwiden(locals[l as usize][cb]));
        let (v0, v1) = vs_pair_bcsel16(vs, v0, v1)?;
        if (v0, v1) == (Val::Lane(id, 0), Val::Lane(id, 1)) || !vs_is_f16(vs, v0) || !vs_is_f16(vs, v1) {
            return Err(MaliError::LoopVertex);
        }
        /* the halves of two arithmetic results ([`vs_alu16_by_source`]'s
         * split of a crossed swizzle): `nir_opt_vectorize` joins the
         * loop's 16-bit phis, so their `vec2` stands at the end of the latch,
         * after the counter's step (Mesa's NIR of
         * deqp_vsloop4_idx_vec3_dl_direct: `iadd %12, 1`, then `vec2 %25.x,
         * %26`) */
        let arith = |v: Val| match v {
            Val::Lane(n, _) => matches!(vs.nodes[n as usize].kind, Kind::Alu(a) if a != Alu::Vec2 && a != Alu::Bcsel),
            _ => false,
        };
        let crossed = matches!((v0, v1), (Val::Lane(a, _), Val::Lane(b, _)) if a != b) && arith(v0) && arith(v1);
        let at = match s.pair_at[..s.npair].iter().find(|p| p.0 == l) {
            Some(p) if !crossed => p.1,
            _ => u16::MAX,
        };
        let len = vs.len;
        vs.nodes[id as usize].src[1] = vs_latch_vec16(vs, v0, v1, usize::from(at))?;
        /* a `vec2` put at `at`: what stands there moves one on, and the
         * next one put there goes after it (the earlier pair's last); in a
         * loop without jumps one put at the end (the body's last store is
         * its last node, a `while (i++ < n)` body:
         * deqp_vsloop3_wh_dyn_sequence, `zw`'s first) is no different. A
         * loop with jumps keeps its latch's order ([`vs_kj_exit`]) */
        if vs.len > len && (usize::from(at) < len || (split && usize::from(at) == len)) {
            for p in s.pair_at[..s.npair].iter_mut().filter(|p| p.1 >= at && p.1 != u16::MAX) {
                p.1 += 1;
            }
        }
    }
    let exit = vs.new_block(s.brk)?;
    vs.cur = exit;
    *locals = s.brk_locals;
    let seq = vs.nseq;
    vs.nseq += 1;
    vs.loops[s.lp as usize] = LoopRegion { pre: s.pre, header: s.header, latch, exit, seq };
    Ok(())
}

/// The inverse of compare mask `c`, a new node (nir_opt_algebraic.py:
/// `inot(ilt(a, b))` is `ige(a, b)`, `inot(flt(a, b))` is `fge(a, b)`): what
/// `opt_if_simplification` leaves of a test whose taken side is empty
/// ([`vs_kept_head`]). An unsigned test or another float one has no vertex
/// reference.
fn vs_inverse_test(vs: &mut Nir<'_>, c: Val) -> Result<Val, MaliError> {
    let Val::Lane(n, 0) = c else { return Err(MaliError::LoopVertex) };
    let nd = vs.nodes[n as usize];
    let inv = match nd.kind {
        Kind::Alu(Alu::Icmp(Cmpf::Lt)) => Alu::Icmp(Cmpf::Ge),
        Kind::Alu(Alu::Icmp(Cmpf::Ge)) => Alu::Icmp(Cmpf::Lt),
        Kind::Alu(Alu::Icmp(Cmpf::Eq)) => Alu::Icmp(Cmpf::Ne),
        Kind::Alu(Alu::Icmp(Cmpf::Ne)) => Alu::Icmp(Cmpf::Eq),
        Kind::Alu(Alu::Fcmp(Cmpf::Lt)) if nd.bits == 32 => Alu::Fcmp(Cmpf::Ge),
        _ => return Err(MaliError::LoopVertex),
    };
    if nd.bits != 32 || nd.width != 1 {
        return Err(MaliError::LoopVertex);
    }
    vs.alu(inv, nd.src[0], nd.src[1], Val::Undef)
}

/// The value is a 32-bit integer compare's mask, which a loop's jump may
/// test ([`vs_kj_exit`], [`KjFrame`]).
fn vs_is_icmp32(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, 0) if matches!(vs.nodes[n as usize],
        NirNode { kind: Kind::Alu(Alu::Icmp(_)), bits: 32, width: 1, .. }))
}

/// The nodes of `order[start..]` that `root` reads, itself among them, put
/// first in their order, the others after them: where the back end's
/// blocks need them, a test's operands before its branch and what the
/// walk built since for the code after it. Returns the place of the first
/// of the others. More than 128 nodes there are refused.
fn vs_kj_settle(vs: &mut Nir<'_>, start: usize, root: Val) -> Result<usize, MaliError> {
    let n = vs.len - start;
    if n > 128 {
        return Err(MaliError::LoopVertex);
    }
    let mut need = 0u128;
    if let Val::Lane(r, _) = root {
        if let Some(q) = vs.order[start..vs.len].iter().position(|&x| x == r) {
            need |= 1 << q;
        }
    }
    for q in (0..n).rev() {
        if need & (1 << q) == 0 {
            continue;
        }
        for v in vs.nodes[vs.order[start + q] as usize].src {
            let Val::Lane(x, _) = v else { continue };
            if let Some(j) = vs.order[start..start + q].iter().position(|&y| y == x) {
                need |= 1 << j;
            }
        }
    }
    let mut tmp = [0u16; 128];
    let mut k = 0;
    for pass in [true, false] {
        for q in 0..n {
            if (need & (1 << q) != 0) == pass {
                tmp[k] = vs.order[start + q];
                k += 1;
            }
        }
    }
    vs.order[start..start + n].copy_from_slice(&tmp[..n]);
    Ok(start + need.count_ones() as usize)
}

/// The single exit of a kept loop with jumps (plan #402 lower-vsloop2,
/// docs/notes/mali-deqp-vsloop2.md): the loop is left when `mask` is set,
/// or one of `others` is, with the locals `at_exit`: what the loop's
/// `break`s test, each a compare's mask, Mesa's one terminator of them
/// (deqp_vsloop2_for_dyn_mixed_break_continue: `LSHIFT_OR.i32` of the
/// `else if (i == 3) break;` and the head test). The pass counter's test
/// is OR-ed into `mask` as [`vs_kept_head`] does. The nodes the walk built from `start` on that the
/// test does not read stand after the branch (`after`), in the block the
/// body goes on in, or before it with the test first (`!after`: a
/// `do .. while` whose selects the exit reads). The `if`'s then side is the
/// `break`.
fn vs_kj_exit(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    mask: Val,
    others: &[Val],
    start: usize,
    after: bool,
    at_exit: &[[Val; 4]],
) -> Result<(), MaliError> {
    if s.next != Val::Undef || !matches!(mask, Val::Lane(..)) {
        return Err(MaliError::LoopVertex);
    }
    let next = vs.alu(Alu::Iadd, Val::Lane(s.cap_phi, 0), Val::Const(u32::MAX), Val::Undef)?;
    let stop = vs.alu(Alu::Icmp(Cmpf::Lt), next, Val::Const(0), Val::Undef)?;
    let mut cond = vs.alu(Alu::Ior, mask, stop, Val::Undef)?;
    for &o in others {
        cond = vs.alu(Alu::Ior, o, cond, Val::Undef)?;
    }
    s.next = next;
    for v in [Val::Lane(s.cap_phi, 0), next, stop] {
        if let (Val::Lane(n, _), Some(slot)) = (v, vs.cap_nodes.get_mut(usize::from(vs.ncap))) {
            *slot = n;
            vs.ncap += 1;
        }
    }
    let split = vs_kj_settle(vs, start, cond)?;
    let before = vs.cur;
    if vs.order[start..vs.len].iter().any(|&id| vs.block[id as usize] != before) {
        return Err(MaliError::LoopVertex);
    }
    let then_first = vs.new_block(before)?;
    let else_first = vs.new_block(before)?;
    let join = vs.new_block(before)?;
    if after {
        for q in split..vs.len {
            vs.block[vs.order[q] as usize] = join;
        }
    }
    vs.cur = join;
    s.brk = then_first;
    s.brk_locals[..at_exit.len()].copy_from_slice(at_exit);
    /* a pair the body stored before the exit: its `vec2` stands in the
     * latch, first there */
    let at = vs.len as u16;
    for &(id, l, c) in &s.phis[..s.nphi] {
        if c & VS_PAIR == 0 {
            continue;
        }
        let (ca, cb) = vs_pair_lanes(c);
        let moved = if c & VS_LONE != 0 {
            at_exit[l as usize][ca] != Val::Lane(id, 0)
        } else {
            (at_exit[l as usize][ca], at_exit[l as usize][cb]) != (Val::Lane(id, 0), Val::Lane(id, 1))
        };
        if moved {
            if let Some(p) = s.pair_at[..s.npair].iter_mut().find(|p| p.0 == l && p.1 == u16::MAX) {
                p.1 = if after { split as u16 } else { at };
            }
        }
    }
    if vs.nifs >= MAX_IFS {
        return Err(MaliError::BlockTableFull);
    }
    let seq = vs.nseq;
    vs.nseq += 1;
    vs.ifs[vs.nifs] = IfRegion {
        cond,
        before,
        then_first,
        then_last: then_first,
        else_first,
        else_last: else_first,
        after: join,
        live: true,
        guard: false,
        brk: Some(s.lp),
        seq,
        single: false,
        inot: false,
    };
    vs.nifs += 1;
    Ok(())
}

/// The selects of a `continue`'s `if` in a kept loop ([`KjFrame`]): per
/// local lane the two sides leave apart, `bcsel(c, then, else)` at the
/// lane's width (a carried fp16 half: `MUX.v2i16 .., c.h00`), the locals of
/// `e` set to them. `swap`: `c` is the inverse of the `if`'s condition
/// (`bcsel(inot(c), a, b)` is `bcsel(c, b, a)`). The lanes in their order,
/// as Mesa's NIR has the selects (`NIR_DEBUG=print_vs` of
/// deqp_vsloop2_for_dyn_conditional_continue: `bcsel_pan %20, %10.x,
/// %10.y`, then y, z and w); `bi_pressure_schedule` orders the `MUX`es.
fn vs_kj_join(vs: &mut Nir<'_>, c: Val, swap: bool, t: &[[Val; 4]], e: &mut [[Val; 4]]) -> Result<(), MaliError> {
    for l in (0..e.len().min(t.len())).rev() {
        for i in 0..4 {
            let (a, b) = (t[l][i], e[l][i]);
            if a == b {
                continue;
            }
            if a == Val::Undef || b == Val::Undef {
                e[l][i] = Val::Undef;
                continue;
            }
            let (x, y) = if swap { (b, a) } else { (a, b) };
            e[l][i] = if vs_is_f16(vs, a) && vs_is_f16(vs, b) {
                let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, x, y], bits: 16, width: 1 };
                Val::Lane(vs.push_node(nd)?, 0)
            } else if vs_is_f16(vs, a) || vs_is_f16(vs, b) {
                return Err(MaliError::LoopVertex);
            } else {
                vs.alu(Alu::Bcsel, c, x, y)?
            };
        }
    }
    Ok(())
}

/// A `continue` behind a run-time condition in a kept loop: `if (c) { A;
/// continue; } B` is `if (c) { A } else { B }`, whose sides Mesa makes
/// selects (`nir_opt_if` and `nir_opt_peephole_select` once the copies of
/// the loop's step and test the two sides end in are one). The walk takes
/// the else side first, to the end of the body (the pass a `continue` does
/// not cut short, whose nodes stand in Mesa's order), then the then side,
/// whose step and test are the nodes the else side made (CSE), then joins
/// the two ([`vs_kj_close`]). The locals before the `if` and after the else
/// side are rows of [`Kj::rows`].
#[derive(Clone, Copy)]
struct KjFrame {
    cond: Val,
    /// `cond` is the inverse of the `if`'s condition.
    swap: bool,
    /// The else side is walked: the walk is in the then side.
    in_then: bool,
    /// The then side's steps, its `continue` excluded.
    then: (usize, usize),
    /// The exit test each side ends in (the else side's, the then side's):
    /// the mask the loop is left on.
    exits: [Option<Val>; 2],
    /// The nodes and the order's length when the `if` was met.
    n0: usize,
    len0: usize,
}

/// The `if`s of `continue`s one kept loop nests ([`KjFrame`]).
const KJ_FRAMES: usize = 2;

/// The walk's state of a kept loop with jumps ([`Step::JLoop`]).
struct Kj<'s> {
    end: usize,
    frames: [Option<KjFrame>; KJ_FRAMES],
    nframes: usize,
    /// The exit tests met and not yet built ([`vs_kj_flush`]), `npend` of
    /// them: the mask the loop is left on (`true`) or goes on with, and the
    /// inverse of the `continue`'s condition it stands behind, if any; and
    /// the order's length at the first.
    pend: [(Val, bool, Val); 3],
    npend: usize,
    pend_len: usize,
    /// The locals the walk keeps aside, `nl` (the shader's locals) a row,
    /// in the scratch arena (not on the walk's stack, which
    /// tests/mali_locals.rs bounds): row 0 at the pending exit tests, rows
    /// `1 + 2 * f` and `2 + 2 * f` before frame `f`'s `if` and after its
    /// else side, the last row [`vs_kj_close`]'s copy.
    rows: &'s mut [[Val; 4]],
    nl: usize,
}

impl Kj<'_> {
    const PEND: usize = 0;
    const SPARE: usize = 1 + 2 * KJ_FRAMES;

    fn row(&self, r: usize) -> &[[Val; 4]] {
        &self.rows[r * self.nl..(r + 1) * self.nl]
    }

    fn set_row(&mut self, r: usize, locals: &[[Val; 4]; MAX_LOCALS]) {
        let nl = self.nl;
        self.rows[r * nl..(r + 1) * nl].copy_from_slice(&locals[..nl]);
    }

    /// One more test of the pending exit, the first one at the walk's place.
    fn pend(&mut self, test: (Val, bool, Val), len: usize, locals: &[[Val; 4]; MAX_LOCALS]) {
        if self.npend == 0 {
            self.pend_len = len;
            self.set_row(Self::PEND, locals);
        }
        self.pend[self.npend] = test;
        self.npend += 1;
    }
}

/// Builds the exit of the tests kept loop `j` holds ([`Kj::pend`]), where
/// the walk stands: the later tests' masks first, then the first one's
/// (the head test's inverse), as Mesa's merged terminator has them
/// (deqp_vsloop2_for_dyn_mixed_break_continue: `ICMP_AND.u32.eq.m1` of the
/// `break`, then `ICMP_OR.s32.ge.m1` of the head test).
fn vs_kj_flush(vs: &mut Nir<'_>, s: &mut KeptLoop, j: &mut Kj<'_>) -> Result<(), MaliError> {
    if j.npend == 0 {
        return Ok(());
    }
    let n = j.npend;
    j.npend = 0;
    let mut masks = [Val::Undef; 3];
    for i in (0..n).rev() {
        let (c, on, behind) = j.pend[i];
        let m = if on { c } else { vs_inverse_test(vs, c)? };
        masks[i] = if behind == Val::Undef { m } else { vs.alu(Alu::Iand, m, behind, Val::Undef)? };
    }
    vs_kj_exit(vs, s, masks[0], &masks[1..n], j.pend_len, true, j.row(Kj::PEND))
}

/// The end of the innermost `continue`'s `if` of kept loop `j`
/// ([`KjFrame`]), both its sides walked: `locals` the then side's, set to
/// the join's. The selects stand where the `if` ended, before what the two
/// sides share (the loop's step, and its test), as
/// `nir_opt_peephole_select` leaves them (`NIR_DEBUG=print_vs` of
/// deqp_vsloop2_do_dyn_double_continue: `ieq_pan`, `i2i16`, the four
/// `bcsel_pan`, then `iadd`, `imul`, `ige_pan` and the `if` of the exit).
/// When both sides end in the loop's test (the `do .. while`'s, which each
/// `continue` copies), that one test is the exit, after the selects.
#[inline(never)]
fn vs_kj_close(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    j: &mut Kj<'_>,
    locals: &mut [[Val; 4]; MAX_LOCALS],
) -> Result<(), MaliError> {
    let Some(f) = j.nframes.checked_sub(1).and_then(|i| j.frames[i]) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    j.nframes -= 1;
    vs_kj_flush(vs, s, j)?;
    let nl = j.nl;
    let (pre, els) = (1 + 2 * j.nframes, 2 + 2 * j.nframes);
    /* the spare row: the else side's locals as the walk left them */
    j.rows.copy_within(els * nl..(els + 1) * nl, Kj::SPARE * nl);
    let exit = match f.exits {
        [None, None] => None,
        [Some(a), Some(b)] if a == b => Some(a),
        _ => return Err(MaliError::LoopVertex),
    };
    let len = vs.len;
    vs_kj_join(vs, f.cond, f.swap, &locals[..nl], &mut j.rows[els * nl..(els + 1) * nl])?;
    let made = vs.len - len;
    let mut at = len;
    for l in 0..nl {
        for i in 0..4 {
            let (e, was, before) = (j.row(els)[l][i], j.row(Kj::SPARE)[l][i], j.row(pre)[l][i]);
            let Val::Lane(n, _) = e else { continue };
            if locals[l][i] != was || was == before || usize::from(n) < f.n0 {
                continue;
            }
            if let Some(q) = vs.order[..len].iter().position(|&x| x == n) {
                at = at.min(q);
            }
        }
    }
    /* a select must stand after what it reads (a value the then side
     * alone computes stands at the end) */
    for q in len..vs.len {
        for v in vs.nodes[vs.order[q] as usize].src {
            let Val::Lane(n, _) = v else { continue };
            if vs.order[at..len].contains(&n) {
                return Err(MaliError::LoopVertex);
            }
        }
    }
    vs.order[at..vs.len].rotate_right(made);
    /* the latch's `vec2`s of the pairs the selects made stand at its end,
     * after the step; the others' move on with what the selects pushed */
    for p in s.pair_at[..s.npair].iter_mut() {
        let l = usize::from(p.0);
        if l < nl && j.row(els)[l] != j.row(Kj::SPARE)[l] {
            p.1 = u16::MAX;
        } else if p.1 != u16::MAX && usize::from(p.1) >= at {
            p.1 += made as u16;
        }
    }
    locals[..nl].copy_from_slice(j.row(els));
    if let Some(mask) = exit {
        let start = vs.len;
        vs_kj_exit(vs, s, mask, &[], start, false, &locals[..nl])?;
    }
    Ok(())
}

/// The first jump of the [`Step::JLoop`] at `steps[k - 1]` tests a value no
/// pass folds: Mesa keeps the loop (no limiting terminator with a known
/// trip count, nir_opt_loop_unroll.c). The value folds when the constants
/// and the locals' constant lanes make it, the locals the body stores read
/// as constants (what a pass may leave of them).
#[inline(never)]
fn vs_jloop_kept(m: &Module<'_>, steps: &[Step], k: usize, body: ir::Range, locals: &[[Val; 4]; MAX_LOCALS]) -> bool {
    let mut depth = 0usize;
    let mut cond = None;
    for s in &steps[k..] {
        match *s {
            Step::If(_) => depth += 1,
            Step::EndIf => depth = depth.saturating_sub(1),
            Step::JIf(c, _) if depth == 0 => {
                cond = Some(c);
                break;
            }
            Step::Instr(_) | Step::Else => {}
            _ if depth == 0 => break,
            _ => {}
        }
    }
    let Some(cond) = cond else { return false };
    let mut l = *locals;
    vs_visit(m, m.nodes_of(body), None, &mut |nd| {
        if let IrNode::Instr(id) = *nd {
            if let Some(&IrOp::StoreLocal { local, .. }) = m.instr(id) {
                if let Some(x) = l.get_mut(local.0 as usize) {
                    *x = [Val::Const(0); 4];
                }
            }
        }
    });
    !super::nir_fs::ir_folds(m, cond.val, &l, 0)
}

/// `opt_split_alu_of_phi` (nir_opt_if.c) on kept loop `s` at its latch:
/// an integer `iadd` in the header of a 32-bit phi and a constant, whose
/// value on entry folds, becomes a phi of its own: that constant from the
/// pre-header, and the `iadd` of the phi's latch value at the end of the
/// latch. Every reader of the header's `iadd` reads the new phi, which
/// stands after the header's phis. The `while (i++ < n)` counter
/// (deqp_vsloop3_wh_uni_function_call_inout: `IADD_IMM.i32.reconverge r3,
/// 0x0, #0x1` in the pre-header, `IADD_IMM.i32 r3, r5, #0x1` and `MOV.i32
/// r2, r5^` in the latch). The pass counter's own step is not split (Mesa
/// has no pass counter); a compare, a conversion or a `mov` never is.
///
/// Mesa splits nothing when the continue block, our `latch`, holds no work
/// (`nir_block_contains_work`: only `vec`s and `mov`s, nir_opt_if.c:400-405,
/// so as not to fight `opt_loop_peel_initial_break`): the `res = res.yzwx`
/// body (deqp_loops2_vs_wh_dyn_unconditional_continue, the first loop of
/// deqp_vsloop3_wh_dyn_sequence) and a `do_while`'s empty block after its
/// test (deqp_vsloop3_do_dyn_function_call_inout). The inlined `inout`
/// call's work is its parameter's `f2f32` (the highp parameter, before
/// nir_opt_algebraic folds `f2f16(f2f32(x))`). A loop with a `continue`
/// (a header of more than two predecessors) is never split: the caller
/// passes only the jump-free kept loop.
fn vs_split_alu_of_phi(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    latch: u8,
    locals: &mut [[Val; 4]; MAX_LOCALS],
    nested: bool,
) -> Result<(), MaliError> {
    /* a loop of a nested kept pair ([`walk`]'s `outer_kept`) stepping its
     * counter in the header (`while (i++ < n)`): Mesa's step and copies
     * there are of another form (deqp_loops2_vs_wh_uni_nested: `ICMP_OR
     * .s32.ge.m1 r3, r2, u5.w1` then `IADD_IMM.i32 r2, r2^, #0x1` before
     * the `BRANCHZ`, the other pair copied around the inner loop in
     * deqp_loops2_vs_wh_dyn_nested), no reference of ours yet */
    if nested
        && (s.first..vs.n).any(|j| {
            vs.block[j] == s.header
                && matches!(vs.nodes[j], NirNode { kind: Kind::Alu(Alu::Iadd), src: [Val::Lane(p, 0), Val::Const(_), _], .. }
                    if s.phis[..s.nphi].iter().any(|q| q.0 == p && q.2 & VS_PAIR == 0))
        })
    {
        return Err(MaliError::LoopVertex);
    }
    let work = (s.first..vs.n).any(|j| {
        vs.block[j] == latch
            && !matches!(vs.nodes[j].kind, Kind::Phi | Kind::Alu(Alu::Vec2))
            && Val::Lane(j as u16, 0) != s.next
    });
    if !work {
        return Ok(());
    }
    let phi_of = |vs: &Nir<'_>, v: Val| -> Option<u16> {
        let Val::Lane(n, 0) = v else { return None };
        s.phis[..s.nphi]
            .iter()
            .find(|p| p.0 == n && p.2 & VS_PAIR == 0)
            .map(|p| p.0)
            .filter(|&n| vs.nodes[n as usize].bits == 32 && vs.nodes[n as usize].width == 1)
    };
    let mut k = 0;
    while k < vs.len {
        let id = vs.order[k];
        k += 1;
        if usize::from(id) < s.first || vs.block[id as usize] != s.header || Val::Lane(id, 0) == s.next {
            continue;
        }
        let nd = vs.nodes[id as usize];
        let NirNode { kind: Kind::Alu(Alu::Iadd), src: [a, b, _], bits: 32, width: 1 } = nd else { continue };
        let (Some(p), Val::Const(c)) = (phi_of(vs, a), b) else { continue };
        let Val::Const(init) = vs.nodes[p as usize].src[0] else { continue };
        let latch_v = vs.nodes[p as usize].src[1];
        let prev = Val::Const(init.wrapping_add(c));
        /* the copy at the end of the latch, then the phi after the header's */
        let copy =
            vs.push_node(NirNode { kind: Kind::Alu(Alu::Iadd), src: [latch_v, b, Val::Undef], bits: 32, width: 1 })?;
        let last_phi = (0..vs.len)
            .filter(|&j| {
                vs.block[vs.order[j] as usize] == s.header && matches!(vs.nodes[vs.order[j] as usize].kind, Kind::Phi)
            })
            .max()
            .ok_or(MaliError::Defect(Defect::IrIndex))?;
        let np = vs.insert_before(
            last_phi + 1,
            NirNode { kind: Kind::Phi, src: [prev, Val::Lane(copy, 0), Val::Undef], bits: 32, width: 1 },
        )?;
        vs.block[np as usize] = s.header;
        if last_phi + 1 < k {
            k += 1;
        }
        /* the body's places move one on */
        for q in s.pair_at[..s.npair].iter_mut().filter(|q| q.1 != u16::MAX && usize::from(q.1) > last_phi) {
            q.1 += 1;
        }
        /* `nir_def_replace`: every reader of the `iadd` reads the phi */
        let (from, to) = (Val::Lane(id, 0), Val::Lane(np, 0));
        for j in 0..vs.n {
            if j == usize::from(np) {
                continue;
            }
            for x in vs.nodes[j].src.iter_mut() {
                if *x == from {
                    *x = to;
                }
            }
        }
        for l in locals.iter_mut().chain(s.brk_locals.iter_mut()) {
            for x in l.iter_mut() {
                if *x == from {
                    *x = to;
                }
            }
        }
    }
    Ok(())
}

/// The IR values an invariant output reads, one flag per value: glsl's
/// `propagate_invariance` makes every variable an invariant output's
/// assignment reads invariant too, and glsl_to_nir makes the assignments
/// to them exact. A local read is every store to it. The pragma's
/// outputs are refused before this matters ([`build`]). A matrix
/// product's term ([`is_mat_product_term`]) is not exact: Mesa splits the
/// product out of the assignment into `ir_var_temporary` columns
/// (lower_mat_op_to_vec.cpp) after the last `propagate_invariance`
/// (glsl_parser_extras.cpp:2291-2318), and glsl_to_nir builds exact only an
/// assignment to an invariant or precise variable (glsl_to_nir.cpp:1899):
/// the zero term of `u_mat * vec4(p.xyz, 0.0)` folds away
/// (deqp_foldvs_exact_fmazero). What the term reads stays marked.
fn invariant_values<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<&'s mut [bool], MaliError> {
    let marks = scratch.alloc_filled(m.instrs.len(), false).map_err(|_| MaliError::OutOfScratch)?;
    for (i, op) in m.instrs.iter().enumerate() {
        if let IrOp::StoreOutput { slot, .. } = op {
            marks[i] = m.outputs.iter().any(|o| o.is_invariant() && o.slot() == *slot);
        }
    }
    loop {
        let mut changed = false;
        for i in (0..m.instrs.len()).rev() {
            if !marks[i] {
                continue;
            }
            let op = &m.instrs[i];
            let mut mark = |v: ValueId| {
                if let Some(x) = marks.get_mut(v.0 as usize).filter(|x| !**x) {
                    *x = true;
                    changed = true;
                }
            };
            op.for_each_src(|s| mark(s.val));
            if let IrOp::LoadLocal { local, .. } = *op {
                for (j, o) in m.instrs.iter().enumerate() {
                    if matches!(*o, IrOp::StoreLocal { local: l, .. } if l == local) {
                        mark(ValueId(j as u32));
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (i, x) in marks.iter_mut().enumerate() {
        if *x && is_mat_product_term(m, ValueId(i as u32)) {
            *x = false;
        }
    }
    Ok(marks)
}

/// The IR instructions of vertex module `m` Mesa's `nir_opt_dce` keeps,
/// one flag per value: the output stores and the `if` conditions (a loop's
/// head test among them), and to a fixed point what they read, through
/// values and locals ([`super::mark_reads`]), as the fragment walk's
/// `nir_fs::ir_live`. A store to a local that a later store overwrites
/// whole before any read ([`overwritten_stores`]) reads nothing: Mesa's
/// `nir_lower_vars_to_ssa` leaves it no use, and `nir_opt_dce` drops it and
/// what only it reads (deqp_constrnd_atan_zero_lanes_vs: `vec4 b =
/// acos(atan(v_color)); b = ...;`). What this drops no output depends on.
fn vs_ir_live<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], MaliError> {
    let oom = |_| MaliError::OutOfScratch;
    let live = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    let live_local = scratch.alloc_filled(m.locals.len(), false).map_err(oom)?;
    let overwritten = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    overwritten_stores(m, m.nodes_of(m.body), scratch, overwritten)?;
    /* and, to a fixed point, a whole store of a local among `main`'s own
     * statements that a later one replaces before a live value loads it
     * (nir_fs.rs `replaced_stores`, the fragment walk's rule): a load only
     * a replaced store read is no read (deqp_kfold_k2_neglit_expr_vs:
     * `v_color = vec4(c, ..) - ..; v_color = v_color; v_color = vec4(d,
     * e, b, d);`, where Mesa's program loads `c` for the later `a = c`
     * alone, after `d`) */
    let pending = scratch.alloc_filled(m.locals.len(), None::<u32>).map_err(oom)?;
    for _ in 0..=m.instrs.len() {
        for (l, op) in live.iter_mut().zip(m.instrs) {
            *l = matches!(op, IrOp::StoreOutput { .. } | IrOp::Discard);
        }
        for n in m.nodes {
            if let IrNode::If { cond, .. } = n {
                if let Some(l) = live.get_mut(cond.val.0 as usize) {
                    *l = true;
                }
            }
        }
        live_local.fill(false);
        super::mark_reads(m, live, live_local, |i| overwritten[i]);
        /* an overwritten store is marked with its local's other stores, and
         * read nothing (the `folded` closure above): it is no store at all */
        for (l, o) in live.iter_mut().zip(overwritten.iter()) {
            *l &= !*o;
        }
        if !super::nir_fs::replaced_stores(m, live, pending, overwritten) {
            break;
        }
    }
    Ok(live)
}

/// Marks in `overwritten` each store of node list `nodes` that a later
/// store of the same list replaces whole (no index, every lane of a local
/// that is no array) before anything reads that local. `pending` holds,
/// per local, the last such store of the list not read since; each list
/// has its own, from `scratch`. A read
/// anywhere in a nested `if` or loop, and any jump, ends every pending
/// store; a store in a nested `if` or loop ends none (it may not run) and
/// replaces none. Each nested list is scanned on its own.
pub(super) fn overwritten_stores(
    m: &Module<'_>,
    nodes: &[IrNode],
    scratch: &Arena<'_>,
    overwritten: &mut [bool],
) -> Result<(), MaliError> {
    let pending = scratch.alloc_filled(m.locals.len(), None::<u32>).map_err(|_| MaliError::OutOfScratch)?;
    for n in nodes {
        match *n {
            IrNode::Instr(id) => match m.instr(id) {
                Some(&IrOp::LoadLocal { local, .. }) => {
                    if let Some(p) = pending.get_mut(local.0 as usize) {
                        *p = None;
                    }
                }
                Some(&IrOp::StoreLocal { local, index, write_mask, .. }) => {
                    let whole = m.locals.get(local.0 as usize).is_some_and(|d| {
                        let all = (1u8 << d.ty.comps.min(4)) - 1;
                        index.is_none() && d.array_len == 1 && write_mask & all == all
                    });
                    if let Some(p) = pending.get_mut(local.0 as usize) {
                        if let (true, Some(s)) = (whole, *p) {
                            if let Some(o) = overwritten.get_mut(s as usize) {
                                *o = true;
                            }
                        }
                        *p = if whole { Some(id.0) } else { None };
                    }
                }
                _ => {}
            },
            IrNode::If { then_, else_, .. } => {
                for r in [then_, else_] {
                    overwritten_stores(m, m.nodes_of(r), scratch, overwritten)?;
                    end_read_locals(m, m.nodes_of(r), pending);
                }
            }
            IrNode::Loop { body, .. } => {
                overwritten_stores(m, m.nodes_of(body), scratch, overwritten)?;
                end_read_locals(m, m.nodes_of(body), pending);
            }
            IrNode::Break | IrNode::Continue | IrNode::Return => pending.fill(None),
        }
    }
    Ok(())
}

/// Ends the pending store ([`overwritten_stores`]) of each local that node
/// list `nodes` reads anywhere, and every one when it holds a jump.
fn end_read_locals(m: &Module<'_>, nodes: &[IrNode], pending: &mut [Option<u32>]) {
    for n in nodes {
        match *n {
            IrNode::Instr(id) => {
                if let Some(&IrOp::LoadLocal { local, .. }) = m.instr(id) {
                    if let Some(p) = pending.get_mut(local.0 as usize) {
                        *p = None;
                    }
                }
            }
            IrNode::If { then_, else_, .. } => {
                end_read_locals(m, m.nodes_of(then_), pending);
                end_read_locals(m, m.nodes_of(else_), pending);
            }
            IrNode::Loop { body, .. } => end_read_locals(m, m.nodes_of(body), pending),
            IrNode::Break | IrNode::Continue | IrNode::Return => pending.fill(None),
        }
    }
}

/// The vertex walk of [`build`]; `numbering` models Mesa's IR where it
/// numbers the attribute locations ([`Nir::numbering_walk`]); without `pair` a kept-flat constant lane
/// beside an interpolated lane is not refused ([`build`] asks whether that
/// pair is a shader's only refusal).
fn walk<'s>(
    m: &Module<'_>,
    scratch: &Arena<'s>,
    reads: Option<&[(u8, u8)]>,
    moved: &[super::motion::Moved],
    fp16: &dyn Fn(&str) -> bool,
    numbering: bool,
    pair: bool,
) -> Result<Nir<'s>, MaliError> {
    if m.instrs.len() > MAX_VALUES {
        return Err(MaliError::TooManyValues);
    }
    if m.locals.len() > MAX_LOCALS {
        return Err(MaliError::TooManyLocals);
    }
    let mut vs = Nir::new(scratch)?;
    vs.numbering_walk = numbering;
    let vals = scratch.alloc_filled(MAX_VALUES, [Val::Undef; 4]).map_err(|_| MaliError::OutOfScratch)?;
    let w = &mut Walk { vals, locals: super::nir_fs::local_table(scratch)? };
    let mut position: Option<[Val; 4]> = None;
    let mut point_size: Option<Val> = None;
    let mut varyings: [Option<[Val; 4]>; MAX_VARYINGS] = [None; MAX_VARYINGS];
    /* (in the scratch arena: 4 states of 17 kB would put the frame over clippy's
     * stack threshold) a flattened `if` ([`vs_steps`]): its condition, the state before it
     * and its then side's; `phis`, the varying lanes it wrote ([`vs_join`]) */
    let ifs = scratch.alloc_filled(VS_IF_DEPTH, None::<VsIf>).map_err(|_| MaliError::OutOfScratch)?;
    /* the else side's state as an `if` is joined ([`vs_join`]), in the
     * arena for the same reason */
    let join = &mut scratch.alloc_filled(1, None::<VsState>).map_err(|_| MaliError::OutOfScratch)?[0];
    let mut nifs = 0usize;
    let mut phis = 0u64;
    /* the constant lanes of a mediump vector stored beside computed ones,
     * which the vertex shader stores (the `StoreOutput` arm below) */
    let mut kept = 0u64;
    /* those beside fp16 uniform sums alone: flat ([`uniform_sum16`]) */
    let mut kept_uniform = 0u64;
    let mut joined = false;
    /* the selects of an `if` under another kept `if`, as node ranges. Mesa
     * flattens such a pair with words no reference of this walk draws
     * (deqp_ctrlflow_vs_elseif's paired `FCMP_OR.v2f16`,
     * deqp_ctrlres_vs_nested_bool's `LSHIFT_AND.i32`), so a shader whose
     * output reads one is refused. Where every one is dead (the nested `if`
     * writes values a later store overwrites, which `nir_opt_dce` removes
     * with its selects) the shader is the one without them:
     * deqp_ctrlres_vs_nested_long, CT-4 of mali-ctrlres-lowering.md */
    let mut nested = [(0u16, 0u16); 8];
    let mut nnested = 0usize;
    /* where Mesa's link resolves each lane (`nir_scalar_resolved`, through
     * `mov` and `vec`): 0 a scalar of its own (the lane's value names it),
     * or 1 + 4 * value + lane, a component of the vector operation `value`
     * ([`vec_origins`]); per IR value, per local and per varying lane */
    let origins = scratch.alloc_filled(MAX_VALUES, [0u16; 4]).map_err(|_| MaliError::OutOfScratch)?;
    let mut local_origins = [[0u16; 4]; MAX_LOCALS];
    let mut varying_origins = [[0u16; 4]; MAX_VARYINGS];
    /* the loop being walked ([`Step::LoopBegin`]) */
    let mut lp = VsLoop::None;
    /* the loops around it, innermost last (a nested counted loop,
     * [`vs_loop_shape`]) */
    let mut outer = [VsLoop::None; 4];
    let mut nouter = 0;
    let mut kept_loop: Option<KeptLoop> = None;
    /* the kept loop around `kept_loop`: a kept loop in a kept loop, each
     * with no jumps (deqp_loops2_vs_for_uni_nested) */
    let mut outer_kept: Option<KeptLoop> = None;
    /* a kept loop in `outer_kept` was walked: the outer one is of a pair */
    let mut nested_seen = false;
    /* the body of the kept loop with no jumps being walked */
    let mut kept_body: Option<ir::Range> = None;
    /* the kept loop is one with jumps ([`Kj`]) */
    let mut kj: Option<Kj> = None;
    /* the product of compare results the walk is in ([`vs_chain_step`]) */
    let mut mask_chains = [MaskChain::NONE; MAX_MASK_CHAINS];
    /* a guarded unroll ([`VsLadder`]), and each node's IR instruction and
     * pass in it (the front end's count of vector operations,
     * [`vs_ladder_flatten`]) */
    let mut ladder: Option<VsLadder<'_>> = None;
    let mut laddered = false;
    /* the array a ladder reads is of `float`s ([`vs_ladder_flatten`]) */
    let mut ladder_scalar = false;
    let group_of = scratch.alloc_filled(MAX_NODES, u16::MAX).map_err(|_| MaliError::OutOfScratch)?;
    let pass_of = scratch.alloc_filled(MAX_NODES, 0u8).map_err(|_| MaliError::OutOfScratch)?;
    let steps = vs_steps(m, scratch)?;
    vs_ir_dead(m, steps, scratch, vs.ir_dead)?;
    let exact_values = invariant_values(m, scratch)?;
    vs.medium_build = (0..m.instrs.len()).any(|i| m.prec_of(ValueId(i as u32)) == Prec::Medium);
    vs.chain16 = vs_chain16_ok(m);
    let live = vs_ir_live(m, scratch)?;
    let mut k = 0;
    while k < steps.len() {
        let step = steps[k];
        k += 1;
        if let Some(ld) = ladder.as_mut() {
            if let Some(id) = ld.last.take() {
                for n in ld.marked..vs.n {
                    group_of[n] = id;
                    pass_of[n] = ld.pass as u8;
                }
            }
            ld.marked = vs.n;
            if let Step::Instr(id) = step {
                ld.last = Some(id.0 as u16);
            }
        }
        let id = match step {
            Step::Instr(id) => {
                vs.exact_build = exact_values.get(id.0 as usize).copied().unwrap_or(false);
                vs.exact_medium = vs.exact_build && m.prec_of(ValueId(id.0)) == Prec::Medium;
                /* a store after an exit test of a kept loop with jumps:
                 * the test is built first ([`vs_kj_flush`]) */
                if let (Some(j), Some(s), Some(IrOp::StoreLocal { .. })) =
                    (kj.as_mut(), kept_loop.as_mut(), m.instr(id))
                {
                    vs_kj_flush(&mut vs, s, j)?;
                }
                id
            }
            Step::Refuse(e) => return Err(e),
            /* a counted loop (its head test folds on the counter's
             * constants) is unrolled, pass after pass, as `simple_unroll`
             * does (nir_opt_loop_unroll.c:105; gm2_intloop_const_vs); one
             * whose test reads a run-time value is kept ([`vs_kept_begin`];
             * gm2_cf_loop_uni_vs) */
            Step::LoopBegin(body, end) => {
                let Some(head) = m.nodes_of(body).iter().find_map(|n| match *n {
                    IrNode::If { cond, .. } => Some(cond),
                    _ => None,
                }) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                /* a mediump loop reading a uniform array by its counter
                 * under a run-time bound: unrolled behind its guards
                 * ([`VsLadder`]) */
                if let (VsLoop::None, None, false, Some(trips)) = (
                    lp,
                    kept_loop.as_ref(),
                    super::nir_fs::ir_folds(m, head.val, w.locals, 0),
                    super::nir_fs::uniform_read_trips(m, m.nodes_of(body)),
                ) {
                    if !vs_ladder_medium(m, m.nodes_of(body)) {
                        return Err(MaliError::LoopVertex);
                    }
                    let nl = m.locals.len().max(1);
                    let rows = scratch
                        .alloc_filled((trips as usize + 1) * nl, [Val::Undef; 4])
                        .map_err(|_| MaliError::OutOfScratch)?;
                    ladder = Some(VsLadder {
                        trips,
                        pass: 0,
                        frames: [(Val::Undef, 0, 0); super::nir_fs::MAX_UNROLL_ITERATIONS + 1],
                        nframes: 0,
                        rows,
                        nl,
                        last: None,
                        marked: vs.n,
                    });
                    laddered = true;
                    ladder_scalar = vs_ladder_scalar(m, m.nodes_of(body));
                    lp = VsLoop::Unroll { end: end as usize, pass: 0, first: vs.n, guess: None };
                    continue;
                }
                let guess = super::nir_fs::guessed_trips(m, m.nodes_of(body));
                let mut counted = super::nir_fs::ir_folds(m, head.val, w.locals, 0) || guess.is_some();
                let mut past_limit = false;
                /* a counted loop past `max_unroll_iterations` passes, its
                 * carried mediump vector in 16-bit pairs: Mesa keeps it
                 * (nir_opt_loop_unroll.c:1112-1150), the bound a pushed
                 * word (deqp_loops2_vs_do_con_101_iterations: `ICMP_OR.s32
                 * .ge.m1 r1, r2, u5.w1, 0x0` of the 101) */
                if counted && guess.is_none() && matches!(lp, VsLoop::None) {
                    let init = |l: ir::LocalId, _float: bool| match w.locals.get(l.0 as usize).map(|v| v[0]) {
                        Some(Val::Const(bits)) => Some(bits),
                        _ => None,
                    };
                    let entries = crate::shaderc::online::loop_count::constant_loop_entries(m, body, &init);
                    if entries.is_some_and(|e| e as usize > super::nir_fs::MAX_UNROLL_ITERATIONS + 1) {
                        counted = false;
                        past_limit = true;
                        /* the do-while Mesa makes of it, its first test
                         * folded (the fragment walk's `rotated_loop`): the
                         * body after the head test first, then the steps
                         * before it and the test, on the stepped counter
                         * (deqp_shapes loops_vs_for_constant, `for (i = 0;
                         * i < 101; i++)`: Mesa's words those of
                         * deqp_loops2_vs_do_con_101_iterations). Taken for
                         * a body of instructions alone, where Mesa peels
                         * the first test ([`super::nir_fs::peels_initial_break`]):
                         * a body that only moves lanes keeps its test at
                         * the top (`while (i++ < 101) res = res.yzwx;`,
                         * the exit taking the header's values), and one
                         * whose steps before the test store a local (that
                         * `i++`) and is peeled has no reference: the
                         * rotation drops those steps' first pass */
                        let end = end as usize;
                        let nodes = m.nodes_of(body);
                        let at = nodes.iter().position(|n| matches!(n, IrNode::If { .. }));
                        let h = (k..end).find(|&j| matches!(steps[j], Step::Head(_)));
                        if let (Some(h), Some(at)) = (
                            h.filter(|&h| {
                                (k..end).all(|j| j == h || matches!(steps[j], Step::Instr(_))) && h + 1 < end
                            }),
                            at,
                        ) {
                            match super::nir_fs::peels_initial_break(m, &nodes[..at], &nodes[at + 1..]) {
                                Some(true) => steps[k..end].rotate_left(h - k + 1),
                                Some(false) => {}
                                None => return Err(MaliError::LoopVertex),
                            }
                        }
                    }
                }
                /* a kept loop in a kept loop, neither with jumps, the
                 * outer's head test taken: the outer's state set aside
                 * until the inner one ends */
                if matches!(lp, VsLoop::Kept)
                    && !counted
                    && kj.is_none()
                    && outer_kept.is_none()
                    && kept_loop.as_ref().is_some_and(|s| s.next != Val::Undef)
                {
                    /* the outer body storing a float local besides the
                     * inner loop (deqp_loops2_vs_for_uni_nested_tricky_dataflow_1's
                     * `res = coords;`): Mesa's words differ in form (its
                     * `U16_TO_U32` copies), no reference of ours */
                    let stores_float = kept_body.is_some_and(|b| {
                        m.nodes_of(b).iter().any(|nd| match *nd {
                            IrNode::Instr(id) => matches!(m.instr(id),
                                Some(IrOp::StoreLocal { local, .. })
                                    if m.locals.get(local.0 as usize).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32)),
                            _ => false,
                        })
                    });
                    if stores_float {
                        return Err(MaliError::LoopVertex);
                    }
                    outer_kept = kept_loop.take();
                    nested_seen = true;
                    vs_kept_begin(&mut vs, m, body, w.locals, false, &mut kept_loop)?;
                    continue;
                }
                /* a loop in a loop: both unrolled, or no reference */
                if !matches!(lp, VsLoop::None) {
                    if matches!(lp, VsLoop::Kept) || !counted || nouter == outer.len() {
                        return Err(MaliError::LoopVertex);
                    }
                    outer[nouter] = lp;
                    nouter += 1;
                }
                lp = if counted {
                    VsLoop::Unroll { end: end as usize, pass: 0, first: vs.n, guess }
                } else {
                    vs_kept_begin(&mut vs, m, body, w.locals, false, &mut kept_loop)?;
                    kept_body = Some(body);
                    /* a counted loop kept past the limit with no fp16 pair
                     * carried (a highp one) has no vertex reference
                     * (mali_int_loops.rs `a_counted_loop_of_33_passes_stays_refused`) */
                    if past_limit && kept_loop.as_ref().is_some_and(|s| s.npair == 0) {
                        return Err(MaliError::LoopVertex);
                    }
                    VsLoop::Kept
                };
                continue;
            }
            Step::Head(src) => {
                /* a kept loop's 16-bit test is taken as it is ([`vs_kept_head`]) */
                let mut c = match (lp, lane(w, src, 0)) {
                    (VsLoop::Kept, c) if vs_is_mask16(&vs, c) => c,
                    (_, c) => vs_widen(&mut vs, c)?,
                };
                if let (VsLoop::Unroll { guess: Some(trips), .. }, false, Some(&IrOp::Alu(AluOp::Ilt, [a, _, _]))) =
                    (lp, matches!(c, Val::Const(_)), m.def(src.val))
                {
                    if let Val::Const(i) = lane(w, a, 0) {
                        c = Val::Const(if (i as i32) < trips as i32 { u32::MAX } else { 0 });
                    }
                }
                if let (Some(ld), VsLoop::Unroll { end, .. }) = (ladder.as_mut(), lp) {
                    let p = ld.pass;
                    ld.pass += 1;
                    /* past the pass after the array's end: the `if`s
                     * close, innermost first, and the loop is left */
                    if p > ld.trips {
                        vs_ladder_close(m, &mut vs, ld, w.locals, group_of, pass_of)?;
                        ladder = None;
                        lp = VsLoop::None;
                        k = end + 1;
                        continue;
                    }
                    if !vs_is_icmp32(&vs, c) || ld.nframes == ld.frames.len() {
                        return Err(MaliError::LoopVertex);
                    }
                    let nl = ld.nl;
                    let i = ld.nframes;
                    ld.rows[i * nl..(i + 1) * nl].copy_from_slice(&w.locals[..nl]);
                    let before = vs.cur;
                    let then_first = vs.new_block(before)?;
                    vs.cur = then_first;
                    ld.frames[i] = (c, before, then_first);
                    ld.nframes += 1;
                    continue;
                }
                match (lp, kept_loop.as_mut()) {
                    /* the counter's test, folded: past the last pass the
                     * loop is left, the rest of that pass dead */
                    (VsLoop::Unroll { end, first, .. }, _) if c == Val::Const(0) => {
                        if vs.n - first > super::nir_fs::LOOP_UNROLL_LIMIT * super::nir_fs::MAX_UNROLL_ITERATIONS {
                            return Err(MaliError::LoopVertex);
                        }
                        lp = VsLoop::None;
                        if nouter > 0 {
                            nouter -= 1;
                            lp = outer[nouter];
                        }
                        k = end + 1;
                    }
                    (VsLoop::Unroll { .. }, _) if matches!(c, Val::Const(_)) => {}
                    (VsLoop::Kept, Some(s)) if s.next == Val::Undef => vs_kept_head(&mut vs, s, c, w.locals)?,
                    /* a test that does not fold in a pass of an unrolled
                     * loop (`complex_unroll`) has no vertex reference */
                    _ => return Err(MaliError::LoopVertex),
                }
                continue;
            }
            /* a loop unrolled with its jumps ([`vs_put_jloop`]): pass after
             * pass, each jump's condition folded, until a `break` leaves it */
            /* one whose first jump no pass folds is a loop Mesa keeps
             * ([`vs_jloop_kept`], [`Kj`]; plan #402 lower-vsloop2) */
            Step::JLoop(end, body) if matches!(lp, VsLoop::None) && vs_jloop_kept(m, steps, k, body, w.locals) => {
                vs_kept_begin(&mut vs, m, body, w.locals, true, &mut kept_loop)?;
                lp = VsLoop::Kept;
                let nl = m.locals.len().max(1);
                kj = Some(Kj {
                    end: end as usize,
                    frames: [None; KJ_FRAMES],
                    nframes: 0,
                    pend: [(Val::Undef, false, Val::Undef); 3],
                    npend: 0,
                    pend_len: 0,
                    rows: scratch
                        .alloc_filled((Kj::SPARE + 1) * nl, [Val::Undef; 4])
                        .map_err(|_| MaliError::OutOfScratch)?,
                    nl,
                });
                continue;
            }
            Step::JLoop(end, _) => {
                if !matches!(lp, VsLoop::None) {
                    if matches!(lp, VsLoop::Kept) || nouter == outer.len() {
                        return Err(MaliError::LoopVertex);
                    }
                    outer[nouter] = lp;
                    nouter += 1;
                }
                lp = VsLoop::Unroll { end: end as usize, pass: 0, first: vs.n, guess: None };
                continue;
            }
            /* in a kept loop: an exit test, or a `continue`'s `if`
             * ([`KjFrame`]) */
            Step::JIf(src, at) if kj.is_some() => {
                let (Some(j), Some(s)) = (kj.as_mut(), kept_loop.as_mut()) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let at = at as usize;
                let Some(&Step::JElse(x)) = at.checked_sub(1).and_then(|i| steps.get(i)) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let x = x as usize;
                let c = lane(w, src, 0);
                let end_of_loop = j.end;
                /* `if (c) {} else break;` (the loop goes on with `c`) and
                 * `if (c) break;` */
                let exit = if at - 1 == k && x == at + 1 && matches!(steps[at], Step::Brk) {
                    Some(false)
                } else if at - 1 == k + 1 && x == at && matches!(steps[k], Step::Brk) {
                    Some(true)
                } else {
                    None
                };
                if let Some(on) = exit {
                    if !vs_is_icmp32(&vs, c) {
                        return Err(MaliError::LoopVertex);
                    }
                    k = x;
                    let nl = j.nl;
                    let same = j.npend == 0 || j.row(Kj::PEND) == &w.locals[..nl];
                    let Some(fi) = j.nframes.checked_sub(1) else {
                        /* outside a `continue`'s `if`: one more test of the
                         * exit, as long as nothing was stored since the last */
                        if !same {
                            vs_kj_flush(&mut vs, s, j)?;
                        }
                        if j.npend == j.pend.len() || s.next != Val::Undef {
                            return Err(MaliError::LoopVertex);
                        }
                        j.pend((c, on, Val::Undef), vs.len, w.locals);
                        continue;
                    };
                    let unstored = j.row(1 + 2 * fi) == &w.locals[..nl];
                    let (npend, full) = (j.npend, j.npend == j.pend.len());
                    let Some(f) = j.frames[fi].as_mut() else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    let side = usize::from(f.in_then);
                    /* a `break` that opens the else side: `if (!c) { if (d)
                     * break; .. }`, one more test of the exit behind `!c` */
                    if side == 0 && on && fi == 0 && !f.swap && unstored && same && !full && s.next == Val::Undef {
                        let ne = vs_inverse_test(&mut vs, f.cond)?;
                        (f.cond, f.swap) = (ne, true);
                        let len = if npend == 0 { f.len0 } else { vs.len };
                        j.pend((c, on, ne), len, w.locals);
                        continue;
                    }
                    /* a test that ends the side (the `do .. while`'s, which
                     * each `continue` copies) */
                    let last = match side {
                        0 => matches!(steps[k], Step::Cont) || k == end_of_loop,
                        _ => k == f.then.1,
                    };
                    if !last || f.exits[side].is_some() {
                        return Err(MaliError::LoopVertex);
                    }
                    f.exits[side] = Some(if on { c } else { vs_inverse_test(&mut vs, c)? });
                    continue;
                }
                /* `if (c) { .. continue; }`: the else side first */
                if at < k + 2
                    || !matches!(steps[at - 2], Step::Cont)
                    || j.nframes == j.frames.len()
                    || !vs_is_icmp32(&vs, c)
                {
                    return Err(MaliError::LoopVertex);
                }
                j.set_row(1 + 2 * j.nframes, w.locals);
                j.frames[j.nframes] = Some(KjFrame {
                    cond: c,
                    swap: false,
                    in_then: false,
                    then: (k, at - 2),
                    exits: [None; 2],
                    n0: vs.n,
                    len0: vs.len,
                });
                j.nframes += 1;
                k = at;
                continue;
            }
            Step::JElse(_) | Step::Brk if kj.is_some() => return Err(MaliError::LoopVertex),
            /* a `continue` ends the pass: the then side's own, or the
             * body's last statement (what follows it never runs) */
            Step::Cont if kj.is_some() => {
                let Some(j) = kj.as_ref() else { return Err(MaliError::Defect(Defect::IrIndex)) };
                if let Some(f) = j.nframes.checked_sub(1).and_then(|i| j.frames[i].as_ref()) {
                    if f.in_then && k - 1 != f.then.1 {
                        return Err(MaliError::LoopVertex);
                    }
                }
                k = j.end;
                continue;
            }
            Step::LoopEnd(_) if kj.is_some() => {
                let (Some(j), Some(s)) = (kj.as_mut(), kept_loop.as_mut()) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let mut again = false;
                while let Some(fi) = j.nframes.checked_sub(1) {
                    let Some(f) = j.frames[fi].as_mut() else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    /* the else side is walked: now the then side */
                    if !f.in_then {
                        f.in_then = true;
                        k = f.then.0;
                        let nl = j.nl;
                        j.set_row(2 + 2 * fi, w.locals);
                        w.locals[..nl].copy_from_slice(j.row(1 + 2 * fi));
                        again = true;
                        break;
                    }
                    vs_kj_close(&mut vs, s, j, w.locals)?;
                }
                if again {
                    continue;
                }
                vs_kj_flush(&mut vs, s, j)?;
                vs_kept_end(&mut vs, s, w.locals, false, false)?;
                kept_loop = None;
                lp = VsLoop::None;
                kj = None;
                continue;
            }
            /* in an unrolled one, a jump's condition that does not fold in a
             * pass: a loop Mesa keeps whose first jump folded (`complex_unroll`
             * takes none of these), no reference */
            Step::JIf(src, at) => {
                match lane(w, src, 0) {
                    Val::Const(0) => k = at as usize,
                    Val::Const(_) => {}
                    _ => return Err(MaliError::LoopVertex),
                }
                continue;
            }
            Step::JElse(at) => {
                k = at as usize;
                continue;
            }
            Step::Brk => {
                let VsLoop::Unroll { end, first, .. } = lp else { return Err(MaliError::Defect(Defect::IrIndex)) };
                if vs.n - first > super::nir_fs::LOOP_UNROLL_LIMIT * super::nir_fs::MAX_UNROLL_ITERATIONS {
                    return Err(MaliError::LoopVertex);
                }
                lp = VsLoop::None;
                if nouter > 0 {
                    nouter -= 1;
                    lp = outer[nouter];
                }
                k = end + 1;
                continue;
            }
            Step::Cont => {
                let VsLoop::Unroll { end, .. } = lp else { return Err(MaliError::Defect(Defect::IrIndex)) };
                k = end;
                continue;
            }
            Step::LoopEnd(begin) => {
                match lp {
                    /* `simple_unroll` takes a trip count of at most
                     * `max_unroll_iterations` (bifrost_compile.h:140) */
                    VsLoop::Unroll { ref mut pass, .. } => {
                        *pass += 1;
                        if *pass > super::nir_fs::MAX_UNROLL_ITERATIONS {
                            return Err(MaliError::LoopVertex);
                        }
                        k = begin as usize + 1;
                    }
                    VsLoop::Kept => {
                        let mut s = kept_loop.take().ok_or(MaliError::Defect(Defect::IrIndex))?;
                        /* a loop of a nested pair whose `i + 1` the split
                         * would make a phi of its own (`while (i++ < n)`):
                         * Mesa keeps the step in the header there, no
                         * reference of ours yet (deqp_loops2_vs_wh_uni_nested) */
                        vs_kept_end(&mut vs, &mut s, w.locals, true, nested_seen)?;
                        lp = VsLoop::None;
                        if outer_kept.is_some() {
                            kept_loop = outer_kept.take();
                            lp = VsLoop::Kept;
                        } else {
                            nested_seen = false;
                        }
                    }
                    VsLoop::None => return Err(MaliError::Defect(Defect::IrIndex)),
                }
                continue;
            }
            Step::If(c) => {
                /* a 16-bit mask as its 32-bit `i2i32` ([`vs_widen`]) */
                let cond = vs_widen(&mut vs, lane(w, c, 0))?;
                let live = VsLive {
                    locals: w.locals,
                    position: &mut position,
                    point_size: &mut point_size,
                    varyings: &mut varyings,
                };
                vs_if_begin(ifs.get_mut(nifs).ok_or(MaliError::ControlFlow)?, cond, &live);
                nifs += 1;
                continue;
            }
            Step::Else => {
                let f = nifs.checked_sub(1).and_then(|i| ifs[i].as_mut()).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let live = VsLive {
                    locals: w.locals,
                    position: &mut position,
                    point_size: &mut point_size,
                    varyings: &mut varyings,
                };
                vs_if_else(f, live);
                continue;
            }
            Step::EndIf => {
                nifs = nifs.checked_sub(1).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let live = VsLive {
                    locals: w.locals,
                    position: &mut position,
                    point_size: &mut point_size,
                    varyings: &mut varyings,
                };
                let (j, n) = vs_if_end(&mut vs, ifs, nifs, live, join, &mut phis, kept_loop.as_mut())?;
                if let Some(n) = n {
                    *nested.get_mut(nnested).ok_or(MaliError::ControlFlow)? = n;
                    nnested += 1;
                }
                joined |= j;
                continue;
            }
        };
        /* a value no output or condition reads: `nir_opt_dce` removed it
         * before Mesa asks any width or form question ([`vs_ir_live`]) */
        if live.get(id.0 as usize) == Some(&false) {
            continue;
        }
        if let (Some(IrOp::Alu(..)), Some(o)) = (m.instr(id), nifs.checked_sub(1).and_then(|i| ifs[i].as_mut())) {
            o.alu[usize::from(o.then.is_some())] += 1;
        }
        let op = m.instr(id).ok_or(MaliError::Defect(Defect::IrIndex))?;
        let width = m.comps_of(ValueId(id.0)) as usize;
        let mut out = [Val::Undef; 4];
        /* a uniform array read at an index the walk folded to a constant
         * (an unrolled loop's counter, [`VsLoop::Unroll`]): Mesa's
         * unrolling makes the deref's index a constant before
         * `nir_lower_uniforms_to_ubo`, so the read is the constant-index one
         * (deqp_uniarray_loop_float_vs, byte-equal to float_const_vs; the
         * fragment walk's rule, nir_fs.rs `walk_nodes`); the index clamped
         * as the IR reads it */
        let folded;
        let op = match *op {
            IrOp::LoadUniformIdx { base_dw, stride_dw, len, index, comps } if len > 0 => match lane(w, index, 0) {
                Val::Const(k) => {
                    let k = (k as i32).clamp(0, i32::from(len) - 1) as u16;
                    folded = IrOp::LoadUniform { dword_off: base_dw + k * stride_dw, comps };
                    &folded
                }
                _ => op,
            },
            _ => op,
        };
        match *op {
            IrOp::ConstF32(bits) => out = bits.map(Val::Const),
            /* a 32-bit integer constant is its bits (NIR's `load_const`
             * has no type); vid.vert's `% 4` and `== k`, inst.vert's `== 3` */
            IrOp::ConstI32(bits) => out = bits.map(|b| Val::Const(b as u32)),
            /* a boolean literal is NIR's 0 / ~0 (`nir_const_value` of a
             * 1-bit `true` once `pan_nir_lower_bool_to_bitsize` widens it;
             * nir_fs.rs folds it the same): the rsg programs' `true` and
             * `bool(1)` fold through [`fold_int`] and the `bcsel` arm
             * (deqp_intval_rsg_conv_vs; plan #377 lower-intval-2) */
            IrOp::ConstBool(bits) => out = bits.map(|b| Val::Const(if b { u32::MAX } else { 0 })),
            IrOp::LoadInput { slot: IoSlot::Attrib(loc), comps } => {
                let n = vs.load(Kind::Input { loc, comps })?;
                for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                    *o = Val::Lane(n, c as u8);
                }
            }
            /* gl_VertexID and gl_InstanceID: the preloaded r60 and r61
             * (builtin_43, builtin_47.expect.json: `LSHIFT_AND.i32 r0, r60^,
             * ..`, `ICMP_OR.u32.eq.m1 r4, r61^, ..`) */
            IrOp::LoadInput { slot: slot @ (IoSlot::VertexId | IoSlot::InstanceId), .. } => {
                let reg = if slot == IoSlot::VertexId { super::ra::VERTEX_ID } else { super::ra::INSTANCE_ID };
                out[0] = Val::Lane(vs.load(Kind::Preload { reg })?, 0);
            }
            IrOp::LoadInput { .. } => return Err(MaliError::SpecialInput),
            IrOp::LoadUniform { dword_off, comps } => {
                let (u, total) = uniform_of_stage(m, dword_off, true)?;
                /* a struct's mediump matrix member, one an array or not:
                 * fp32 in Mesa's block, narrowed where mediump operations
                 * read it ([`member16`]) */
                let member = member16(u, fp16);
                /* a highp matrix array's column passed on to mediump
                 * operations through the parameters it is copied to
                 * (dEQP's `compare_mat4(u_var[1], ..)`,
                 * [`vs_copied_to_medium`]): Mesa's block holds it fp32 and
                 * the column is narrowed a pair of words at a time, as a
                 * mediump member's (deqp_vsuniarr3_mat4_highp: `MOV.i32 r0,
                 * u6.w0`, `V2F32_TO_V2F16 r0, u5.w1, r0^`); read any other
                 * way it has no reference */
                let highp_arr = matrix_array(u).is_some() && !fp16_uniform(u, fp16) && !member;
                if highp_arr && !vs_copied_to_medium(&vs, m, ValueId(id.0))? {
                    return Err(MaliError::UniformArray);
                }
                let float = matches!(u.gl_type as u32, GL_FLOAT | GL_FLOAT_VEC2 | GL_FLOAT_VEC3 | GL_FLOAT_VEC4);
                vs.members16 |= member;
                /* the load Mesa makes: the whole vector, or one column, or
                 * one element of a vec4 array */
                let (base, size) = if let Some((_, rows, stride)) = matrix_cols(u.gl_type) {
                    (u.dword_off + (dword_off - u.dword_off) / stride * stride, rows)
                } else if let Some(load) = element_load(u, dword_off) {
                    load
                } else {
                    (u.dword_off, total)
                };
                let first = dword_off - base;
                if first + comps as u16 > size {
                    return Err(MaliError::Defect(Defect::IrIndex));
                }
                if fp16_uniform(u, fp16) && array_element(u).is_some() {
                    /* an fp16 array element: each word its own load (its
                     * offset is no constant to `nir_lower_uniforms_to_ubo`,
                     * so the alignment is 4 and the load is cut a word a
                     * piece, select.rs `UboLayout::load_of`), a node of two
                     * lanes a word, each lane widened by its own `f2f32`
                     * where an fp32 operation reads it (deqp_uniarray_vec4_const_vs:
                     * `FADD.v2f16 r0, u6.w1, r0` of the zw words) */
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        let k = first as usize + c;
                        let word = (k / 2 * 2) as u16;
                        let n = vs.load16(Kind::Uniform { dword: base + word, comps: (size - word).min(2) as u8 })?;
                        *o = vs.alu(Alu::F2f32, Val::Lane(n, (k % 2) as u8), Val::Undef, Val::Undef)?;
                    }
                } else if fp16_uniform(u, fp16) {
                    /* a mediump float uniform is fp16 in the block
                     * (lower_precision.cpp:1023-1060 with
                     * `fp16_const_buffers`), each lane read widened by its
                     * own `f2f32` (`F16_TO_F32 r4, u4.w1.h1`,
                     * vsfp16_19_hello.expect.json; docs/notes/mali-precision.md) */
                    let n = vs.load16(Kind::Uniform { dword: base, comps: size as u8 })?;
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        let l = Val::Lane(n, (first as usize + c) as u8);
                        *o = vs.alu(Alu::F2f32, l, Val::Undef, Val::Undef)?;
                    }
                } else if member {
                    /* a mediump matrix member's column: its fp32 words,
                     * each narrowed where a mediump operation reads it
                     * (`f2fmp`, [`vs_is_member32`]), as a float member's.
                     * Mesa pairs the narrowings by the load pieces the
                     * block's alignment cuts and the vectorizer joins
                     * ([`pair_narrowings`], select.rs `UboLayout::load_of`,
                     * `join_loads`), not by column: a column at an odd
                     * word pairs across columns, a word alone is `FADD.f32
                     * .h0`, and `MKVEC.v2i16` rebuilds the column's pairs
                     * ([`rebuild_together`]; deqp_vsuniarr2_struct_mat4_arr,
                     * struct_vec3_mat2) */
                    let n = vs.load(Kind::Uniform { dword: base, comps: size as u8 })?;
                    vs.member_f16[n as usize / 64] |= 1 << (n % 64);
                    vs.member_mat[n as usize / 64] |= 1 << (n % 64);
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        *o = Val::Lane(n, (first as usize + c) as u8);
                    }
                } else if highp_arr {
                    /* a highp matrix array's column read by mediump
                     * operations: its fp32 words narrowed a pair at a time (`f2fmp` of the column, cut into its
                     * aligned pairs: `MOV.i32 r0, u6.w0`, `V2F32_TO_V2F16
                     * r0, u5.w1, r0^`, deqp_vsuniarr_unused_mat2), a row
                     * left alone narrowed by itself (a mat3's z), each lane
                     * widened by its own `f2f32` where an fp32 operation
                     * reads it, as an fp16 uniform's */
                    let n = vs.load(Kind::Uniform { dword: base, comps: size as u8 })?;
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        let k = (first as usize + c) as u8;
                        let lo = k & !1;
                        let f = if lo + 1 < size as u8 {
                            vs_node16w(&mut vs, Alu::F2f16, [Val::Lane(n, lo), Val::Lane(n, lo + 1), Val::Undef], 2)?
                        } else {
                            vs_node16w(&mut vs, Alu::F2f16, [Val::Lane(n, lo), Val::Undef, SCALAR_F2F16], 1)?
                        };
                        *o = vs.alu(Alu::F2f32, Val::Lane(f, k - lo), Val::Undef, Val::Undef)?;
                    }
                } else {
                    let n = vs.load(Kind::Uniform { dword: base, comps: size as u8 })?;
                    if float && u.name.contains('.') && fp16(u.name) {
                        vs.member_f16[n as usize / 64] |= 1 << (n % 64);
                    }
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        *o = Val::Lane(n, (first as usize + c) as u8);
                    }
                }
            }
            /* a float array's element at an int uniform: Mesa's 32-bit
             * `load_ubo(0, base + (index << 2))`, `LSHIFT_OR.i32`,
             * `IADD_IMM.i32` and `LD_PKA.i32` (uniarray_vs.expect.json's
             * varying program, docs/notes/mali-uniform-arrays.md) */
            /* a mediump vec2, vec3 or vec4 array's fp16 element at an int
             * uniform ([`uniform_idx16`]): each lane widened by its own
             * `f2f32` where an fp32 operation reads it, as a constant
             * index's element (deqp_uniarray_dyn_vec{2,3,4}_vs) */
            IrOp::LoadUniformIdx { base_dw, index, comps, .. }
                if uniform_of(m, base_dw).is_ok_and(|(u, _)| u.array_len > 1 && fp16_uniform(u, fp16)) =>
            {
                let n = uniform_idx16(&mut vs, m, base_dw, comps, lane(w, index, 0))?;
                for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                    *o = vs.alu(Alu::F2f32, Val::Lane(n, c as u8), Val::Undef, Val::Undef)?;
                }
            }
            IrOp::LoadUniformIdx { base_dw, stride_dw, index, comps, .. } => {
                /* a struct array's member: its element's stride (glsl.rs
                 * `struct_array_reads`); an array's own element, none */
                let stride = match uniform_of(m, base_dw) {
                    Ok((u, _)) if u.array_len <= 1 && u.dword_off == base_dw && u.name.contains("].") => stride_dw,
                    _ => 0,
                };
                let n = uniform_idx_at(&mut vs, m, base_dw, stride, comps, lane(w, index, 0))?;
                for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                    *o = Val::Lane(n, c as u8);
                }
            }
            IrOp::LoadLocal { local, index: None, comps } => {
                let s = w.locals.get(local.0 as usize).ok_or(MaliError::Defect(Defect::IrIndex))?;
                out[..comps as usize].copy_from_slice(&s[..comps as usize]);
            }
            IrOp::StoreLocal { local, index: None, src, write_mask } => {
                let mut lanes = [Val::Undef; 4];
                for (i, t) in lanes.iter_mut().enumerate() {
                    *t = lane(w, src, i);
                }
                /* a mediump local stores an integer's float narrowed
                 * (lower_precision: `float(res)` of the operator suite's
                 * `mediump vec4 color`, [`vs_narrow_stored`]); a boolean's
                 * float (`b2f`, no precision) and a constant (fp32 bits in
                 * the walk, fp16 where a 16-bit operation reads it) stay as
                 * they are; a highp local widens a 16-bit lane */
                let medium = local_class_of(m, local)? == Prec::Medium;
                for (i, t) in lanes.iter_mut().enumerate() {
                    if write_mask & (1 << i) == 0 {
                        continue;
                    }
                    *t = match (medium, vs_alu_of(&vs, *t)) {
                        (true, Some((Alu::I2f | Alu::U2f, _))) if !vs_is_f16(&vs, *t) => vs_narrow_stored(&mut vs, *t)?,
                        /* a 16-bit mask stays one: a bool local has no
                         * precision, and its users widen it where they are
                         * 32-bit ([`vs_widen`]) */
                        (false, _) if vs_is_mask16(&vs, *t) => *t,
                        (false, _) => vs_widen(&mut vs, *t)?,
                        _ => *t,
                    };
                }
                let s = w.locals.get_mut(local.0 as usize).ok_or(MaliError::Defect(Defect::IrIndex))?;
                for (i, t) in lanes.iter().enumerate() {
                    if write_mask & (1 << i) != 0 {
                        s[i] = *t;
                    }
                }
                /* a local a kept loop carries as 16-bit pairs: its `vec2`s
                 * stand after its last store ([`vs_latch_vec16`]); one stored
                 * before the head test (a `do .. while`) has them after the
                 * test, in the latch, and the exit reads the phis' halves
                 * (deqp_loops_vs_dowhile_uni: Mesa's `MKVEC.v2i16` pair after
                 * the `BRANCHZ`, `F16_TO_F32 r0, r0^.h1` of the exit) */
                if let Some(kl) = kept_loop.as_mut().filter(|kl| kl.next != Val::Undef) {
                    let n = kl.npair;
                    if let Some(p) = kl.pair_at[..n].iter_mut().find(|p| u32::from(p.0) == local.0) {
                        p.1 = vs.len as u16;
                    }
                }
            }
            IrOp::LoadLocal { .. } | IrOp::StoreLocal { .. } => return Err(MaliError::IndexedLocal),
            IrOp::StoreOutput { slot, src } => {
                let mut lanes = [Val::Undef; 4];
                for (i, t) in lanes.iter_mut().enumerate() {
                    *t = lane(w, src, i);
                }
                /* a varying holds only its declared lanes (one declaration
                 * per location: a matrix's column, an array's element). A
                 * source's lanes past them are whatever its value holds (a
                 * folded swizzle's constant fills all four, a folded
                 * `float(q)` only the first), and a lane one store fills
                 * and another does not is a `sel` of an undef at the join,
                 * which the link's constant pass refuses
                 * (conditionals.combined.37: `g = vec4(..).yx.t`, then
                 * `if (..) g = float(q)`) */
                if let IoSlot::Varying(_) = slot {
                    let n = m.outputs.iter().find(|d| d.slot() == slot).map_or(4, |d| usize::from(d.components));
                    for t in lanes.iter_mut().skip(n) {
                        *t = Val::Undef;
                    }
                }
                /* a mediump vector stored to an output is widened whole
                 * (`f2f32` of the vector, lower_precision): with a computed
                 * lane among them, Mesa's link sees every lane of it
                 * computed (`nir_scalar_is_const` does not see through the
                 * conversion, and `nir_lower_alu_width` cuts it only after
                 * the link), so a constant lane is neither propagated into
                 * the fragment shader nor made flat: the vertex shader
                 * stores it, as the fp16 value it holds (`kept`;
                 * deqp_intval_opvs_add_int_highp's `IADD_IMM.i32 r2, 0x0,
                 * #0x3F19A000`, the 0.6 rounded to fp16). A vector whose
                 * computed lanes read no attribute is convergent whole, and
                 * the link's rule for it is the flat one below
                 * (deqp_misc_spill_*, deqp_unitype_vsmat3_lowp: uniforms
                 * alone beside constants; Mesa keeps vsmat3_lowp's 1.0 in
                 * its flat `.v4` too, the fp16 sums' `f2f32` hiding it,
                 * which the link's refusal of a kept lane from no
                 * attribute stands before). Each 16-bit lane is its own
                 * `f2f32` (`F16_TO_F32 r1, r0.h0`), in lane order at the
                 * store. */
                let medium = medium_src(&vs, m, src)?;
                /* or of fp16 uniforms alone (deqp_uniarray_*_const_vs's
                 * `vec4(res, 0.0, 1.0)` of a mediump array's sum: the
                 * constants stored in the flat `.v4` beside it, `IADD_IMM.i32
                 * r4, 0x0, #0x0`, `kept_flat` below) */
                let attr = lanes.iter().any(|l| matches!(l, Val::Lane(n, _) if vs.reads_attribute(*n)));
                let usum = lanes.iter().any(|l| matches!(l, Val::Lane(n, _) if uniform_sum16(&vs, *n)));
                let computed = attr || usum;
                for (i, t) in lanes.iter_mut().enumerate() {
                    match (*t, slot) {
                        (Val::Const(c), IoSlot::Varying(loc)) if medium && computed => {
                            *t = Val::Const(as_f16(c)?);
                            kept |= 1 << (loc as usize * 4 + i);
                            if !attr {
                                kept_uniform |= 1 << (loc as usize * 4 + i);
                            }
                        }
                        _ => *t = vs_widen(&mut vs, *t)?,
                    }
                }
                match slot {
                    IoSlot::Position => position = Some(lanes),
                    IoSlot::Varying(loc) => {
                        *varyings.get_mut(loc as usize).ok_or(MaliError::VaryingLocation)? = Some(lanes)
                    }
                    IoSlot::PointSize => {
                        vs.note(Prod::PointSize);
                        point_size = Some(lanes[0]);
                    }
                    _ => return Err(MaliError::FragOutput),
                }
            }
            /* a product or sum the front end classed mediump over a
             * mediump local's narrowed lanes and constants: fp16, in lane
             * pairs ([`vs_alu16`]) */
            IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_pairs16(&vs, m, w, &s, width)? =>
            {
                vs_alu16(&mut vs, a, m, w, &s, width, id.0 as usize, &mut out)?;
            }
            /* a scalar mediump product or sum of a shader that halves a
             * mediump local again and again: fp16, its constant chains
             * folded ([`vs_chain16`]) */
            IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s)
                if vs.chain16
                    && width == 1
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_chain16_operands(&vs, m, w, &s)? =>
            {
                out[0] = vs_chain16(&mut vs, a, [lane(w, s[0], 0), lane(w, s[1], 0)])?;
            }
            /* a mediump product of a mediump local's lanes, one
             * attribute's, and one constant: fp16 on the load's narrowed
             * pairs ([`vs_fmul16_input`]) */
            IrOp::Alu(AluOp::Fmul, s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_fmul16_input_ok(&vs, m, w, &s, width)?.is_some() =>
            {
                let k = vs_fmul16_input_ok(&vs, m, w, &s, width)?.ok_or(MaliError::Defect(Defect::IrIndex))?;
                vs_fmul16_input(&mut vs, w, &s, k, width, &mut out)?;
            }
            /* one over fp16 uniforms and mediump attributes: fp16 too, the
             * uniform's words read whole ([`vs_alu16u`]) */
            IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd | AluOp::Ffma | AluOp::Fneg), s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_uniform16(&vs, m, w, a, &s, width)? =>
            {
                if a == AluOp::Fmul && is_attr_vec_mat_term(m, a, &s) {
                    vs_mat16_inputs(&mut vs, m, &s)?;
                }
                vs_alu16u(&mut vs, a, m, w, &s, width, &mut out)?;
            }
            /* a kept loop's head test of its fp16 counter ([`vs_kept_cmp16`]) */
            IrOp::Alu(AluOp::Flt, s)
                if kept_loop.is_some()
                    && width == 1
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_kept_cmp16(&vs, w, &s).is_some() =>
            {
                let [x, y] = vs_kept_cmp16(&vs, w, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let nd = NirNode { kind: Kind::Alu(Alu::Fcmp(Cmpf::Lt)), src: [x, y, Val::Undef], bits: 16, width: 1 };
                out[0] = Val::Lane(vs.push_node(nd)?, 0);
            }
            /* the mediump sum an `int()` alone reads, of a mediump
             * attribute's lane and a constant ([`vs_f2i_sum16`]): fp16 */
            IrOp::Alu(AluOp::Fadd, s)
                if width == 1
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_f2i_sum16(&vs, m, w, ValueId(id.0), &s)?.is_some() =>
            {
                let (n, c, k) =
                    vs_f2i_sum16(&vs, m, w, ValueId(id.0), &s)?.ok_or(MaliError::Defect(Defect::IrIndex))?;
                let x = vs_narrow_input(&mut vs, n, c)?;
                let k = Val::Const(u32::from(crate::shaderc::online::mesa_fold::f32_to_f16(f32::from_bits(k))));
                out[0] = Val::Lane(vs_node16w(&mut vs, Alu::Fadd, [x, k, Val::Undef], 1)?, 0);
            }
            /* `abs` of a mediump local's lanes (mediump attributes'): fp16,
             * one lane at a time ([`vs_fabs16`]) */
            IrOp::Alu(AluOp::Fabs, s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_abs16(&vs, m, w, &s, width)? =>
            {
                vs_fabs16(&mut vs, m, w, &s, width, &mut out)?;
            }
            /* `fract` of the same lanes: fp16 too ([`vs_ffract16`]) */
            IrOp::Alu(AluOp::Ffract, s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_abs16(&vs, m, w, &s, width)? =>
            {
                vs_ffract16(&mut vs, m, w, &s, width, &mut out)?;
            }
            IrOp::Alu(a, s) => {
                /* a mediump operation of a lowp or mediump sampler's texels
                 * other than the fp16 arms' is fp16 in Mesa too, a form
                 * this fp32 walk does not build (mali-vs-lookups.md §7) */
                let medium = vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium;
                if medium
                    && (0..super::nir_fs::ir_arity(a)).any(|k| {
                        (0..width.max(1)).any(|i| {
                            matches!(lane(w, s[k], i), Val::Lane(n, _)
                                if matches!(vs.nodes[n as usize].kind, Kind::VsTex { medium: true, .. }))
                        })
                    })
                {
                    return Err(MaliError::TexVertex);
                }
                /* lanes an arm makes for every lane at once, at lane 0 */
                let mut held = [Val::Undef; 4];
                let mut held2 = [Val::Undef; 4];
                let split = if a == AluOp::Fmul { split_const(w, &s, width) } else { [false; 2] };
                /* the operands' lanes, a 16-bit one widened ([`vs_widen`]) */
                let mut xs = [[Val::Undef; 4]; 3];
                for (k, xk) in xs.iter_mut().enumerate().take(super::nir_fs::ir_arity(a)) {
                    for (i, x) in xk.iter_mut().enumerate().take(width.max(1)) {
                        /* but the fp16 sum an `int()` reads ([`vs_f2i_sum16`]) */
                        let v = lane(w, s[k], i);
                        let sum16 = a == AluOp::F2i
                            && matches!(v, Val::Lane(n, 0) if vs.nodes[n as usize]
                                == NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 1, ..vs.nodes[n as usize] }
                                && matches!(vs.nodes[n as usize].src[1], Val::Const(_)));
                        *x = if sum16 { v } else { vs_widen(&mut vs, v)? };
                    }
                }
                /* an invariant output's sum or product of a 16-bit value
                 * and another run-time one that no fp16 arm took: the highp
                 * `gl_Position += vec4(value.xyz / 1.0 + a_input.xyz * 0.1,
                 * 1.0)` in a loop (deqp_vscprod_inv_loop3_lowp, Mesa's 82
                 * words against 99 here), the mediump `a_input + 0.05 *
                 * vec4(fract(value.xyz / 1.0e2), 1.0)`
                 * (deqp_loops2_vs_inv_mediump_2, Mesa's all at 16 bits).
                 * Mesa's words are not this fp32 walk's, so they keep the
                 * refusal they had */
                if matches!(a, AluOp::Fadd | AluOp::Fmul) && vs.exact_build {
                    let half16 = |v: Val| matches!(v, Val::Lane(n, _) if vs.nodes[n as usize].bits == 16);
                    let konst = |v: Val| matches!(v, Val::Const(_));
                    if (0..2)
                        .any(|k| (0..width.max(1)).any(|i| half16(lane(w, s[k], i)) && !konst(lane(w, s[1 - k], i))))
                    {
                        return Err(MaliError::ArithConstant);
                    }
                }
                /* a constant times a 16-bit product with a constant
                 * ([`vs_fmul16_input`]'s) that the pair arm did not take (a
                 * vec3's, whose third lane is alone): Mesa's is fp16 too,
                 * folded (nir_opt_algebraic.py:2406) or, exact, kept; this
                 * fp32 walk has neither form: refused by name */
                if a == AluOp::Fmul && medium {
                    let cprod = |v: Val| {
                        matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize],
                            NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, src: [_, Val::Const(_), _], .. }))
                    };
                    let konst = |v: Val| matches!(v, Val::Const(_));
                    if (0..2).any(|k| (0..width.max(1)).any(|i| konst(lane(w, s[k], i)) && cprod(lane(w, s[1 - k], i))))
                    {
                        return Err(MaliError::ArithConstant);
                    }
                }
                /* `degrees`: Mesa's factor is the literal 57.29578
                 * (builtin_functions.cpp `_degrees`, 0x42652EE1), the front
                 * end's `180.0 / PI` in fp32 one ulp below it; this fp32
                 * product takes Mesa's word, as the fragment walk's
                 * (deqp_constprod_constchain_degrees_vs's FAU word). At 16
                 * bits both round to the same half */
                if a == AluOp::Fmul {
                    const DEGREES: u32 = (180.0 / core::f32::consts::PI).to_bits();
                    for (k, xk) in xs.iter_mut().enumerate().take(2) {
                        if matches!(m.def(s[k].val), Some(IrOp::ConstF32(c)) if c.iter().all(|&b| b == DEGREES)) {
                            *xk = [Val::Const(DEGREES + 1); 4];
                        }
                    }
                }
                /* a mediump compare against a constant: at 16 bits, every
                 * lane at once ([`vs_cmp16`]) */
                let lanes = match vs_cmp16_ok(&vs, m, w, a, &s, width)? {
                    Some((k, wd)) => {
                        vs_cmp16(&mut vs, w, a, &s, k, wd, &mut out)?;
                        0
                    }
                    None => width,
                };
                /* a mediump kernel of a vec3 or vec4 runs lane by lane in
                 * Mesa's narrowing groups ([`vs_kernel_groups`]) */
                let ord = if medium { vs_kernel_groups(&vs, a, &xs[0], lanes) } else { [0, 1, 2, 3] };
                for &l in ord.iter().take(lanes) {
                    let o = &mut out[l];
                    let x = |k: usize| xs[k][l];
                    /* a lane past an operand's: the front end gives a
                     * built-in or a `++` of a narrower local the width of
                     * its result (`abs` of a `vec2` local, four lanes), and
                     * Mesa's operation has the operand's width, so nothing
                     * is computed for the lane (deqp_varylink_op_abs_vec2:
                     * the `abs` of two lanes only). A reduction reads its
                     * operands whole at lane 0 */
                    let reduces = matches!(a, AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 | AluOp::Bany | AluOp::Ball);
                    /* a select with one undef arm is its other arm
                     * (nir_opt_undef.c `opt_undef_csel`): the `bcsel(i ==
                     * k, x, old)` the front end makes of a store at a
                     * run-time index (`tmp[ui_zero] = x`) into a local not
                     * yet written (deqp_posvaryres_struct_local_loop) */
                    if a == AluOp::Bcsel && x(0) != Val::Undef && (x(1) == Val::Undef) != (x(2) == Val::Undef) {
                        *o = if x(1) == Val::Undef { x(2) } else { x(1) };
                        continue;
                    }
                    if !reduces && (0..super::nir_fs::ir_arity(a)).any(|k| x(k) == Val::Undef) {
                        *o = Val::Undef;
                        continue;
                    }
                    /* a mediump operation on a built-in kernel's result
                     * (`tan`'s `sin(x) * (1.0 / cos(x))`, `log`'s `log2(x) *
                     * ln 2`), or a kernel of a computed mediump operand
                     * (`exp`'s `exp2(x * log2 e)`): Mesa's are fp16 around
                     * the fp32 kernel (deqp_arith_op_angle_tan_vs_mediump:
                     * `FRCP.f16`, `FMA.v2f16`), arith step 6, no form in
                     * this fp32 walk. `pow`'s `exp2(log2(a) * b)` is the
                     * one `fpow` at either precision
                     * (deqp_arith_op_exponential_pow_vs_mediump) */
                    if medium {
                        let kernel = |v: Val| {
                            matches!(
                                vs_alu_of(&vs, v),
                                Some((Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2 | Alu::Fpow, _))
                            )
                        };
                        let arity = super::nir_fs::ir_arity(a);
                        let pow_inner = a == AluOp::Fmul
                            && m.instrs
                                .iter()
                                .any(|op| matches!(op, IrOp::Alu(AluOp::Fexp2, e) if e[0].val == ValueId(id.0)));
                        if (0..arity).any(|k| kernel(x(k))) && !pow_inner {
                            return Err(MaliError::Arithmetic);
                        }
                        let pow = matches!(vs_alu_of(&vs, x(0)), Some((Alu::Fmul, [p, q, _]))
                            if vs.is_alu(p, Alu::Flog2) || vs.is_alu(q, Alu::Flog2));
                        /* a mediump kernel of a vec3 or a vec4 (`sin`,
                         * `cos` of three lanes or four, `exp2`, `log2` of
                         * four): compared with Mesa's words for the lanes
                         * of one attribute's load, which run in its
                         * narrowing groups ([`vs_kernel_groups`],
                         * deqp_arithres_vswide_*). Any other operand of
                         * that many lanes has no reference: refused, not
                         * guessed */
                        /* (a scalar's operand is one lane in every lane) */
                        let n =
                            (0..lanes).filter(|&i| xs[0][i] != Val::Undef && !xs[0][..i].contains(&xs[0][i])).count();
                        let wide = match a {
                            AluOp::Fsin | AluOp::Fcos => n > 2,
                            AluOp::Fexp2 | AluOp::Flog2 => n > 3 && !pow,
                            _ => false,
                        };
                        let load = |v: Val| match v {
                            Val::Lane(n, _)
                                if matches!(
                                    vs.nodes[n as usize],
                                    NirNode { kind: Kind::Input { .. }, bits: 32, .. }
                                ) =>
                            {
                                Some(n)
                            }
                            _ => None,
                        };
                        if wide
                            && !(0..lanes)
                                .filter(|&i| xs[0][i] != Val::Undef)
                                .all(|i| load(xs[0][i]).is_some() && load(xs[0][i]) == load(xs[0][0]))
                        {
                            return Err(MaliError::Arithmetic);
                        }
                        if matches!(a, AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 | AluOp::Fexp2)
                            && vs_alu_of(&vs, x(0)).is_some()
                            && !(a == AluOp::Fexp2 && pow)
                        {
                            return Err(MaliError::Arithmetic);
                        }
                    }
                    /* a mediump sum or product of two constants: fp16 at
                     * each step, every constant rounded to half and every
                     * result too (lower_precision, then
                     * `nir_opt_constant_folding` at 16 bits; [`fold16`]).
                     * deqp_constop_mat3sub_vs's `in0 - in1` and the sum of
                     * its columns: x is -2^-11 (`0x9000`) where fp32 gives
                     * -2.98e-8, which no fp16 holds. A result fp16 holds
                     * only as a subnormal keeps the fp32 fold */
                    if let (AluOp::Fadd | AluOp::Fmul, Val::Const(p), Val::Const(q)) = (a, x(0), x(1)) {
                        if medium {
                            if let Ok(c) = fold16(a, p, q) {
                                *o = Val::Const(c);
                                continue;
                            }
                        }
                    }
                    /* highp `atan` and `atan(y, x)` (builtin_call.rs; Mesa's
                     * `nir_atan`, `nir_atan2`, fp32): the `fabs` of a value
                     * range analysis finds not negative is the value
                     * (nir_opt_algebraic.py:2020, [`vs_not_negative`]);
                     * atan2's `fneg(arc)` stands before its `fmin`, as
                     * Mesa builds the select's arguments right to left
                     * ([`super::nir_fs::atan2_fneg`]); atan's `fabs(t) *
                     * fsign(x)` is `nir_copysign(t, x)`, the sign's mask
                     * first ([`super::nir_fs::atan_sign`]). As the fragment
                     * walk's (nir_fs.rs); deqp_fmavs2_trig_atan_highp_*,
                     * atan2_highp_* */
                    if !medium {
                        if a == AluOp::Fabs && vs_not_negative(&vs, x(0)) {
                            *o = x(0);
                            continue;
                        }
                        if let Some((_, arc)) = super::nir_fs::atan2_fneg(m, a, id.0 as usize) {
                            vs.alu(Alu::Fneg, lane(w, arc, l), Val::Undef, Val::Undef)?;
                        }
                        if let Some((t, sx)) = super::nir_fs::atan_sign(m, a, &s) {
                            let through = |inner: ir::Src, outer: ir::Src| ir::Src {
                                val: inner.val,
                                swizzle: core::array::from_fn(|k| inner.swizzle[outer.swizzle[k] as usize & 3]),
                            };
                            let (xv, tv) = (lane(w, through(sx, s[1]), l), lane(w, through(t, s[0]), l));
                            if !matches!(xv, Val::Const(_)) {
                                let sign = vs.alu(Alu::Iand, xv, Val::Const(0x8000_0000), Val::Undef)?;
                                let mag = vs.alu(Alu::Iand, tv, Val::Const(0x7fff_ffff), Val::Undef)?;
                                *o = vs.alu(Alu::Ior, mag, sign, Val::Undef)?;
                                continue;
                            }
                        }
                    }
                    /* highp `refract`'s `(eta * eta) * b` of a run-time
                     * `eta` (builtin_call.rs) is Mesa's `eta * (eta * b)`
                     * (builtin_functions.cpp `_refract`;
                     * deqp_fmavs_refract_highp_float_float: `FMA.f32 r2,
                     * r7, r2^, 0x0.neg`, then `FMA.f32 r2, r7.neg, r2^,
                     * 0x3F800000`) */
                    if a == AluOp::Fmul && !medium {
                        if let Some(eta) = refract_eta_square(m, &s) {
                            let e = lane(w, eta, l);
                            let inner = vs.alu(Alu::Fmul, e, x(1), Val::Undef)?;
                            *o = vs.alu(Alu::Fmul, e, inner, Val::Undef)?;
                            continue;
                        }
                    }
                    /* a statement of a product of compare results */
                    if a == AluOp::Fmul && l == 0 && width <= 1 {
                        if let Some(v) = vs_chain_step(&mut vs, m, &mut mask_chains, id.0, &s, x(0), x(1))? {
                            *o = v;
                            continue;
                        }
                    }
                    *o = match a {
                        AluOp::Fadd => vs_fadd(&mut vs, m, &s, x(0), x(1))?,
                        AluOp::Fneg => vs.alu(Alu::Fneg, x(0), Val::Undef, Val::Undef)?,
                        /* `a / b` is `a * rcp(b)` from the front end */
                        AluOp::Frcp => vs.alu(Alu::Frcp, x(0), Val::Undef, Val::Undef)?,
                        /* a lane past the source's: the front end gives
                         * `normalize`'s product of a vec3 and its `rsq` four
                         * lanes (builtin_call.rs), the last undefined */
                        AluOp::Fmul if x(0) == Val::Undef || x(1) == Val::Undef => Val::Undef,
                        /* `smoothstep`'s last product: the front end's `(t *
                         * t) * (3.0 - 2.0 * t)` is Mesa's `t * (t * (3.0 -
                         * 2.0 * t))` (builtin_functions.cpp `_smoothstep`, as
                         * nir_fs.rs; gm2_fma_3..5: `FMA.f32 r2, r1, r2^,
                         * 0x0.neg`, then `FMA.f32 r1, r1^, r2^, 0x0.neg`) */
                        AluOp::Fmul if vs_smoothstep_tail(&vs, x(0), x(1)).is_some() => {
                            let t = vs_smoothstep_tail(&vs, x(0), x(1)).ok_or(MaliError::Defect(Defect::IrIndex))?;
                            let ti = vs.alu(Alu::Fmul, t, x(1), Val::Undef)?;
                            vs.alu(Alu::Fmul, t, ti, Val::Undef)?
                        }
                        /* a constant over a product read once (:2393); not
                         * a lane whose zero only the back end folds
                         * ([`split_const`], [`vs_fmul`]). The other lanes of
                         * such a vector take the rule once the back end has
                         * scalarised them (deqp_varylink_draw_multi's
                         * `vec4(u * color, 1.0) * 0.5`: `u * 0.5` first,
                         * `FMA.f32 r0, u3.w1, 0x38000000.h1, r0^.neg`, then
                         * each lane's `FMA.f32 r, r0, a, 0.5`) */
                        AluOp::Fmul
                            if medium && vs_cmp_side(&vs, x(0)).is_some() && vs_cmp_side(&vs, x(1)).is_some() =>
                        {
                            match vs_cmp_and(&mut vs, x(0), x(1))? {
                                Some(v) => v,
                                None => vs_fmul(&mut vs, split, x(0), x(1))?,
                            }
                        }
                        /* the product of two `b2f` of a 32-bit integer's
                         * compare against 0 (dEQP's `compare_ivecN`, the
                         * product of `compare_int`s of an int uniform's
                         * words): `b2f(iand(a, b))` and `ieq(umax(x, y), 0)`
                         * ([`vs_zero_and`]) */
                        AluOp::Fmul if vs_zero_test(&vs, x(0)).is_some() && vs_zero_test(&vs, x(1)).is_some() => {
                            vs_zero_and(&mut vs, x(0), x(1))?
                        }
                        /* any other product of two `b2f` of 32-bit
                         * booleans: `b2f(iand(a, b))` (nir_opt_algebraic.py:1679),
                         * the `iand` of a compare its `ICMP_AND` (opt.rs
                         * `fuse_cmp`); deqp_unif2_arr_int_array's three
                         * `compare_int`s: `ICMP_OR.u32.eq.m1`, two
                         * `ICMP_AND.u32.eq.m1`, one `CSEL.u32.eq`;
                         * arr_bool_array's `[0] == false`, `[1] == true`,
                         * `[2] == true`: `LSHIFT_OR.i32 .. u5.w1.not`, two
                         * `LSHIFT_AND.i32` ([`vs_b2f_mask`]) */
                        AluOp::Fmul if vs_b2f_mask(&vs, m, x(0)).is_some() && vs_b2f_mask(&vs, m, x(1)).is_some() => {
                            vs_b2f_and(&mut vs, m, x(0), x(1))?
                        }
                        AluOp::Fmul if split == [false; 2] || !(is_zero(x(0)) || is_zero(x(1))) => {
                            match vs_fmul_const_up(&mut vs, m, &s, x(0), x(1))? {
                                Some(v) => v,
                                None => vs_fmul(&mut vs, split, x(0), x(1))?,
                            }
                        }
                        AluOp::Fmul => vs_fmul(&mut vs, split, x(0), x(1))?,
                        /* a matrix product's last term by a `w` of 1.0
                         * (`M * vec4(p, 1.0)`): `fmul(c3, 1.0)` is `c3`
                         * (nir_opt_algebraic.py:292) and the term `fadd(acc,
                         * c3)`, the sum first as GLSL's `add(acc, term)`
                         * (S1 of docs/notes/mali-vs-constant-products.md,
                         * vsfold_one.expect.json's `FADD.f32 r1, r1^,
                         * u9.w0`). A sum of two terms is S2, which moves the
                         * column into the first term, every lane's
                         * `ffma(c0, x, c3)` first, then every lane's
                         * `ffma(c1, y, ..)` (made at lane 0, `held`;
                         * gm2_arithconst_1's `vec4(position, 0.0, 1.0)`,
                         * [`vs_two_terms`]) */
                        AluOp::Ffma
                            if is_mat_term(m, &s) && mat_column(m, &s) == Some(3) && x(1) == Val::Const(F32_ONE) =>
                        {
                            vs.note(Prod::MatProduct);
                            if l == 0 && vs_two_terms(&vs, x(2)).is_some() {
                                let mut terms = [[Val::Undef; 4]; 4];
                                for (i, t) in terms.iter_mut().enumerate().take(width) {
                                    *t = vs_two_terms(&vs, lane(w, s[2], i)).ok_or(MaliError::ArithConstant)?;
                                }
                                let mut first = [Val::Undef; 4];
                                for (i, f) in first.iter_mut().enumerate().take(width) {
                                    *f = vs.alu(Alu::Ffma, terms[i][0], terms[i][1], lane(w, s[0], i))?;
                                }
                                for (i, h) in held.iter_mut().enumerate().take(width) {
                                    *h = vs.alu(Alu::Ffma, terms[i][2], terms[i][3], first[i])?;
                                }
                            }
                            match held[l] {
                                Val::Undef if vs_two_terms(&vs, x(2)).is_some() => {
                                    return Err(MaliError::ArithConstant)
                                }
                                Val::Undef => vs.alu(Alu::Fadd, x(2), x(0), Val::Undef)?,
                                h => h,
                            }
                        }
                        /* any other term by 1.0 or -1.0 (a `w` of -1.0, a
                         * `z` of 1.0): NIR's rules
                         * (:311-314) meet it inside the vector sums of the
                         * product, which no reference draws in this stage */
                        AluOp::Ffma
                            if is_mat_term(m, &s)
                                && [x(0), x(1)].iter().any(|v| matches!(v, Val::Const(F32_ONE | F32_MINUS_ONE))) =>
                        {
                            return Err(MaliError::ArithConstant);
                        }
                        /* a mat3's or mat2's column has no lane past its rows
                         * (the front end's term is four lanes wide) */
                        AluOp::Ffma if is_mat_term(m, &s) && (x(0) == Val::Undef || x(2) == Val::Undef) => Val::Undef,
                        AluOp::Ffma if is_mat_term(m, &s) => {
                            vs.note(Prod::MatProduct);
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* the front end's `mod(x, y)`: `FMA.f32 r0,
                         * y.neg, floor, x` (gl_test case 221, gm2_fma_6) */
                        AluOp::Ffma if is_fmod(m, &s) => vs_fmod(&mut vs, x(2), x(0), x(1))?,
                        /* `cross(a, b)`: the front end's `ffma(a.yzx, b.zxy,
                         * fneg(fmul(a.zxy, b.yzx)))` is what Mesa's late
                         * fusion makes of GLSL's `a.yzx * b.zxy - a.zxy *
                         * b.yzx`, the first product fused and the `fneg` the
                         * addend's `.neg` (vsfma_cross.expect.json,
                         * docs/notes/mali-vs-fma.md) */
                        AluOp::Ffma if is_cross(m, &s) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
                        /* `mix(a, b, t)`: Mesa's `lower_flrp` makes `a + t
                         * * (b - a)`, the front end's `ffma(t, b - a, a)`
                         * (gm2_fma_7: every lane's `FADD.f32 d, b, a.neg`,
                         * then `FMA.f32 r, t, d, a`); `smoothstep`'s `3.0 -
                         * 2.0 * t`, `FMA.f32 r, 0x40000000.neg, t, 3.0`
                         * (gm2_fma_3..5) */
                        AluOp::Ffma if is_mix(m, &s) || is_smoothstep_inner(m, &s) => {
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* `reflect(I, N)`: `dot(N, I) * -2.0` is
                         * `fneg(fadd(d, d))` (`fmul(a, 2.0)`, then the
                         * `fneg` taken up the product), the `fneg` the
                         * `.neg` of each lane's `FMA.f32 r, d.neg, N, I`
                         * (gm2_fma_8: `FADD.f32 r4, r4^, r4^`); made once
                         * at lane 0 (`held`) */
                        AluOp::Ffma if is_reflect(m, &s) => {
                            if l == 0 {
                                let Some(IrOp::Alu(_, [d, ..])) = m.def(s[0].val) else {
                                    return Err(MaliError::Defect(Defect::IrIndex));
                                };
                                let d = lane(w, *d, 0);
                                let d2 = vs.alu(Alu::Fadd, d, d, Val::Undef)?;
                                held[0] = vs.alu(Alu::Fneg, d2, Val::Undef, Val::Undef)?;
                            }
                            vs.alu(Alu::Ffma, held[0], x(1), x(2))?
                        }
                        /* `reflect(I, N)` of floats, fp32: `ffma(-(N + N),
                         * I * N, I)` ([`is_reflect1`]), the front end's
                         * product `fmul(N, I)` left to [`dce`]; made once
                         * at lane 0 (`held`), every lane reads it */
                        AluOp::Ffma if !medium && is_reflect1(m, &s) => {
                            if l == 0 {
                                let (n, i) = (x(1), x(2));
                                let n2 = vs.alu(Alu::Fadd, n, n, Val::Undef)?;
                                let neg = vs.alu(Alu::Fneg, n2, Val::Undef, Val::Undef)?;
                                /* its own node: the front end's `fmul(N,
                                 * I)` stands before the sum, and Mesa's
                                 * `I * N` after it (the commutative CSE of
                                 * [`Nir::alu`] would take the earlier one) */
                                let p = Val::Lane(vs.push(Kind::Alu(Alu::Fmul), [i, n, Val::Undef])?, 0);
                                held[0] = vs.alu(Alu::Ffma, neg, p, i)?;
                            }
                            held[0]
                        }
                        /* K6a, highp: a `const matN` column times an
                         * attribute's lane ([`is_const_mat_term`]). A zero
                         * entry's term is gone (`fmul(a, 0.0)`), an entry of
                         * 1.0 over nothing yet is the lane itself, any other
                         * is `FMA.f32 r, #entry, lane, acc`, the entry a
                         * FAU word (deqp_fmares_k6_const_highp_mat4_vec4:
                         * `FMA.f32 r0, u5.w1, r3, r0^` of the identity with
                         * a fourth column). An entry of 1.0 over a sum has
                         * no reference and stays refused */
                        AluOp::Ffma if !medium && is_const_mat_term(m, &s) && x(2) == Val::Undef => Val::Undef,
                        AluOp::Ffma
                            if !medium
                                && is_const_mat_term(m, &s)
                                && matches!(x(0), Val::Const(c) if plain(c))
                                && (vs.numbering_walk
                                    || is_zero(x(0))
                                    || !is_zero(x(2)) && x(0) != Val::Const(F32_ONE)
                                    || is_zero(x(2))) =>
                        {
                            vs.note(Prod::MatProduct);
                            if vs.numbering_walk {
                                /* the folds are the back end's, after Mesa
                                 * numbers the attribute locations
                                 * ([`vs_fmul`]): every lane stays read */
                                Val::Lane(vs.push(Kind::Alu(Alu::Ffma), [x(0), x(1), x(2)])?, 0)
                            } else if is_zero(x(0)) {
                                vs.late_fold |= !matches!(x(1), Val::Const(_));
                                x(2)
                            } else if !is_zero(x(2)) {
                                vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                            } else if x(0) == Val::Const(F32_ONE) {
                                x(1)
                            } else {
                                vs.alu(Alu::Fmul, x(0), x(1), Val::Undef)?
                            }
                        }
                        /* K6c, highp: an attribute matrix's column times a
                         * uniform matrix's lane ([`is_attr_mat_term`]): each
                         * lane's `FMA.f32` chain, the uniform's words in the
                         * FAU (deqp_fmares_k6_dyn_highp_mat3_mat3,
                         * k6_mulassign_highp_mat4) */
                        AluOp::Ffma
                            if !medium && is_attr_mat_term(m, &s) && (x(0) == Val::Undef || x(2) == Val::Undef) =>
                        {
                            Val::Undef
                        }
                        AluOp::Ffma
                            if !medium && is_attr_mat_term(m, &s) && (0..3).all(|i| matches!(x(i), Val::Lane(..))) =>
                        {
                            vs.note(Prod::MatProduct);
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* of three constants, the fold of a built-in on
                         * constants ([`Nir::alu`]'s unfused `a * b + c`):
                         * the front end's `atan` polynomial of a constant
                         * (deqp_constrnd_atan_zero_lanes_vs) */
                        AluOp::Ffma if (0..3).all(|i| matches!(x(i), Val::Const(_))) => {
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* `asin`'s and `acos`'s polynomial and Taylor
                         * term, fp32 at every precision as Mesa's
                         * ([`is_asin_term`]) */
                        AluOp::Ffma if is_asin_term(m, &s) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
                        /* highp `atan`'s polynomial in `u * u`, its bias
                         * step and atan2's `b2f(flip) * pi/2` ([`is_atan_term`]),
                         * fp32 as Mesa's (deqp_fmavs2_trig_atan_highp_*:
                         * `FMA.f32 r7, u6.w1, r5, r7^`); the mediump ones
                         * are fp16 in Mesa (T5 of the trig design), refused */
                        AluOp::Ffma if !medium && is_atan_term(m, &s) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
                        /* highp `refract`'s `ffma(fneg(t), N, eta * I)`
                         * (builtin_call.rs, [`is_refract`])
                         * is Mesa's `eta * I - t * N`, every lane's product
                         * first, then every lane's sum, the late fusion
                         * taking `eta * I` (deqp_fmavs2_trig_refract_highp
                         * _vec2_float: `FMA.f32 r1, r2, r1^, 0x0.neg`, `FMA.f32
                         * r0, r2^, r0^, 0x0.neg`, then `FMA.f32 r1, r7, r5^,
                         * r1^.neg`); the products made at lane 0 (`held`).
                         * An invariant output's (T7 of the trig design: its
                         * lane order is not this one) stays refused */
                        AluOp::Ffma
                            if !medium
                                && !vs.exact_build
                                && is_refract(m, &s)
                                && matches!(vs_alu_of(&vs, x(0)), Some((Alu::Fneg, _))) =>
                        {
                            if l == 0 {
                                for (i, h) in held.iter_mut().enumerate().take(width) {
                                    let t = match vs_alu_of(&vs, xs[0][i]) {
                                        Some((Alu::Fneg, [t, ..])) => t,
                                        _ => return Err(MaliError::FusedMultiplyAdd),
                                    };
                                    if xs[1][i] != Val::Undef {
                                        *h = vs.alu(Alu::Fmul, t, xs[1][i], Val::Undef)?;
                                    }
                                }
                            }
                            let np = vs.alu(Alu::Fneg, held[l], Val::Undef, Val::Undef)?;
                            vs.alu(Alu::Fadd, x(2), np, Val::Undef)?
                        }
                        AluOp::Ffma => return Err(MaliError::FusedMultiplyAdd),
                        AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 if l == 0 => {
                            vs.note(Prod::Dot);
                            let n = match a {
                                AluOp::Fdot2 => 2,
                                AluOp::Fdot3 => 3,
                                _ => 4,
                            };
                            /* the dot product of two negated vectors is that
                             * of the vectors (`fdot(fneg(a), fneg(b))`,
                             * nir_opt_algebraic.py:4237-4239; `normalize` of
                             * a select of negations, [`vs_join`]:
                             * gm2_cf_earlyret_vs's `FMA.f32 r1, r2, r2,
                             * 0x0.neg` of the select) */
                            let unneg = |v: Val| match v {
                                Val::Lane(id, 0) if vs.is_alu(v, Alu::Fneg) => Some(vs.nodes[id as usize].src[0]),
                                _ => None,
                            };
                            let (mut la, mut lb) = ([Val::Undef; 4], [Val::Undef; 4]);
                            for i in 0..n {
                                (la[i], lb[i]) = (lane(w, s[0], i), lane(w, s[1], i));
                            }
                            if (0..n).all(|i| unneg(la[i]).is_some() && unneg(lb[i]).is_some()) {
                                for i in 0..n {
                                    (la[i], lb[i]) = (unneg(la[i]).unwrap_or(la[i]), unneg(lb[i]).unwrap_or(lb[i]));
                                }
                            }
                            let swap: [bool; 4] =
                                core::array::from_fn(|i| i < n && unneg(la[i]).is_none() && unneg(lb[i]).is_some());
                            let (va, vb) = (|i: usize| la[i], |i: usize| lb[i]);
                            if let Some(c) = const_dot(n, va, vb)? {
                                vs.note_user(Prod::Folded);
                                c
                            } else if (0..n).all(|i| lb[i] == Val::Const(F32_ONE) && vs_is_f16(&vs, la[i]))
                                && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                            {
                                /* a mediump `dot(v, vec3(1.0))` of fp16
                                 * lanes: `fdot`'s products by 1.0 dropped,
                                 * the sums at 16 bits from the last lane
                                 * (deqp_vsloop4_idx_vec3_dl_direct:
                                 * `FADD.v2f16 r0, r2.h11, r3^.h00`, then
                                 * `FADD.v2f16 r0, r2^.h00, r0^.h00`) */
                                let mut acc = la[n - 1];
                                for i in (0..n - 1).rev() {
                                    acc = Val::Lane(vs_node16w(&mut vs, Alu::Fadd, [la[i], acc, Val::Undef], 1)?, 0);
                                }
                                acc
                            } else if let Some(d) = vs_dot_factored(&mut vs, m, w, &s, n)? {
                                d
                            } else {
                                let mut acc = vs.alu(Alu::Fmul, va(n - 1), vb(n - 1), Val::Undef)?;
                                for i in (0..n - 1).rev() {
                                    /* each term is an `fmul` before the late
                                     * fusion: `fmul(a, fneg(b))` is
                                     * `fneg(fmul(b, a))` (nir_opt_algebraic.py
                                     * :2387, `a` bound to the fneg's source),
                                     * fused as `ffma(fneg(b), a, acc)`, the
                                     * negated factor first (gm2_cprod_6's
                                     * `dot(n, -eye)`: `FMA.f32 r0, r2^.neg,
                                     * r5^, r0^.neg`) */
                                    let (p, q) = if swap[i] { (vb(i), va(i)) } else { (va(i), vb(i)) };
                                    acc = vs.alu(Alu::Ffma, p, q, acc)?;
                                }
                                acc
                            }
                        }
                        AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 => Val::Undef,
                        /* `imod(a, 2^k)` is `iand(a, 2^k - 1)`
                         * (nir_opt_algebraic.py's power-of-two rule;
                         * builtin_43's `LSHIFT_AND.i32 r0, r60^, 0x0.b00,
                         * u5.w1`, the 3 a FAU word) */
                        AluOp::Imod => match x(1) {
                            Val::Const(b) if (b as i32) > 0 && b.is_power_of_two() => {
                                vs.alu(Alu::Iand, x(0), Val::Const(b - 1), Val::Undef)?
                            }
                            _ => return Err(MaliError::IntValue),
                        },
                        /* logic and equality of two 16-bit masks: 16-bit
                         * ([`vs_mask_op16`]) */
                        AluOp::Iand | AluOp::Ior | AluOp::Ixor | AluOp::Ieq | AluOp::Ine
                            if vs_is_mask16(&vs, lane(w, s[0], l)) && vs_is_mask16(&vs, lane(w, s[1], l)) =>
                        {
                            vs_mask_op16(&mut vs, a, lane(w, s[0], l), lane(w, s[1], l))?
                        }
                        /* `ieq(b, true)` is `b` and `ieq(b, false)` is
                         * `inot(b)` (nir_opt_algebraic.py, as nir_fs.rs's
                         * int_lane): dEQP's `compare_bool(u_var, true)`
                         * (deqp_intval_uniapi_bool_vs) */
                        AluOp::Ieq | AluOp::Ine
                            if (matches!(x(1), Val::Const(0 | u32::MAX)) && vs_is_bool(&vs, m, x(0)))
                                || (matches!(x(0), Val::Const(0 | u32::MAX)) && vs_is_bool(&vs, m, x(1))) =>
                        {
                            let (b, c) = if matches!(x(1), Val::Const(_)) { (x(0), x(1)) } else { (x(1), x(0)) };
                            if (c == Val::Const(u32::MAX)) == (a == AluOp::Ieq) {
                                b
                            } else {
                                vs.alu(Alu::Inot, b, Val::Undef, Val::Undef)?
                            }
                        }
                        /* `ieq_pan`, a 0 / ~0 mask; `ior` of two masks is
                         * the compares' `ICMP_OR` (opt.rs `fuse_cmp`) */
                        AluOp::Ieq => vs.alu(Alu::Icmp(Cmpf::Eq), x(0), x(1), Val::Undef)?,
                        AluOp::Ior => vs.alu(Alu::Ior, x(0), x(1), Val::Undef)?,
                        /* `bcsel(a, b, b)` is `b` and `bcsel(a, 1.0, 0.0)`
                         * is `b2f32(a)` (nir_opt_algebraic.py), the
                         * `CSEL.u32.eq c, 0, 0, 1.0` of va_lower_isel */
                        AluOp::Bcsel if x(1) == x(2) => x(1),
                        /* `bcsel(inot(a), b, c)` is `bcsel(a, c, b)`
                         * (nir_opt_algebraic.py; deqp_intval_uniapi_bool_initial_vs's
                         * `u_var == false ? 1.0 : 0.0`: the `CSEL.u32.eq`
                         * with its arms swapped) */
                        AluOp::Bcsel if matches!(vs_alu_of(&vs, x(0)), Some((Alu::Inot, _))) => {
                            let c = vs_alu_of(&vs, x(0)).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
                            if x(2) == Val::Const(F32_ONE) && x(1) == Val::Const(F32_ZERO) {
                                vs.alu(Alu::B2f, c, Val::Undef, Val::Undef)?
                            } else {
                                vs.alu(Alu::Bcsel, c, x(2), x(1))?
                            }
                        }
                        AluOp::Bcsel if x(1) == Val::Const(F32_ONE) && x(2) == Val::Const(F32_ZERO) => {
                            vs.alu(Alu::B2f, x(0), Val::Undef, Val::Undef)?
                        }
                        /* two fp16 halves on a 32-bit compare's mask (a
                         * run-time lane write of a carried pair,
                         * deqp_vsloop4_*: `MUX.v2i16 r1, r1^, r0.h00, r3^`):
                         * a 16-bit select, as [`vs_join`]'s */
                        AluOp::Bcsel
                            if vs_is_icmp32(&vs, x(0))
                                && vs_lane16(&vs, x(1), false).is_some_and(|v| vs_is_f16_value(&vs, v))
                                && vs_lane16(&vs, x(2), false).is_some_and(|v| vs_is_f16_value(&vs, v)) =>
                        {
                            let (t, e) = (
                                vs_lane16(&vs, x(1), false).unwrap_or(Val::Undef),
                                vs_lane16(&vs, x(2), false).unwrap_or(Val::Undef),
                            );
                            match vs_bisect16(&mut vs, x(0), t, e)? {
                                Some(v) => v,
                                None => {
                                    let nd =
                                        NirNode { kind: Kind::Alu(Alu::Bcsel), src: [x(0), t, e], bits: 16, width: 1 };
                                    Val::Lane(vs.push_node(nd)?, 0)
                                }
                            }
                        }
                        AluOp::Bcsel => vs.alu(Alu::Bcsel, x(0), x(1), x(2))?,
                        /* the clamps of vsarith_182_fsat and _fsatfolded
                         * (docs/notes/mali-vs-compare-clamp.md section 3) */
                        /* of two computed highp operands, a plain fp32
                         * `FMAX` / `FMIN` (arith step 2;
                         * deqp_arith_op_common_clamp_vs_highp's `clamp(in0,
                         * in1, in2)`: `FMAX.f32 r0, r2^, r0^`, then
                         * `FMIN.f32 r0, r0^, r5^`). A mediump one is
                         * Mesa's fp16 pair (step 6): refused in
                         * [`vs_clamp`] */
                        AluOp::Fmax | AluOp::Fmin
                            if !medium && !matches!(x(0), Val::Const(_)) && !matches!(x(1), Val::Const(_)) =>
                        {
                            vs.alu(if a == AluOp::Fmax { Alu::Fmax } else { Alu::Fmin }, x(0), x(1), Val::Undef)?
                        }
                        AluOp::Fmax | AluOp::Fmin => vs_clamp(&mut vs, a, x(0), x(1))?,
                        /* `ceil` of a highp lane is one `FROUND.f32.rtp`
                         * (deqp_arith_op_common_ceil_vs_highp); `sign` is
                         * `b2f(0 < x) - b2f(x < 0)` (nir_opt_algebraic.py's
                         * `lower_fsign`), two `FCMP_OR.f32.lt.f1` and an
                         * `FADD.f32 a, b.neg` (deqp_arith_op_common_sign_vs
                         * _highp). The mediump ones are fp16 in Mesa (step
                         * 6): no form here */
                        /* `sin`, `cos`, `log2`, `exp2` of a computed fp32
                         * lane: Mesa's kernels (emit.rs `fsincos`,
                         * `flog2`, `fexp2`; deqp_arith_op_angle_sin_vs
                         * _highp). `exp2(log2(a) * b)` is `fpow(a, b)`
                         * (nir_opt_algebraic.py:1872; the front end's
                         * `pow`), the exponent scaled by the log
                         * (deqp_arith_op_exponential_pow_vs_highp) */
                        AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 if !matches!(x(0), Val::Const(_)) => {
                            let op = match a {
                                AluOp::Fsin => Alu::Fsin,
                                AluOp::Fcos => Alu::Fcos,
                                _ => Alu::Flog2,
                            };
                            let v = vs.alu(op, x(0), Val::Undef, Val::Undef)?;
                            /* a mediump lane's result is narrowed where it
                             * is made (lower_precision's `f2fmp` of each
                             * scalarised lane: the vec2 `sin`'s `FADD.f32
                             * r2.h0` between the two kernels); a highp one
                             * at its assignment ([`vs_narrow_assigned`]) */
                            if medium {
                                vs_narrow_stored(&mut vs, v)?;
                            }
                            v
                        }
                        AluOp::Fexp2 if !matches!(x(0), Val::Const(_)) => match vs_alu_of(&vs, x(0)) {
                            Some((Alu::Fmul, [p, q, _])) if vs.is_alu(p, Alu::Flog2) || vs.is_alu(q, Alu::Flog2) => {
                                /* an invariant output's: the rules below are
                                 * `fexp2(contract)` and NIR's exact `fpow` is
                                 * kept, the product by the exponent an
                                 * `FMA_RSCALE` factor of the `FEXP`
                                 * (deqp_foldvs_exact_pow2); not lowered */
                                if vs.exact_build {
                                    return Err(MaliError::AlgebraicForm);
                                }
                                let (l, b) = if vs.is_alu(p, Alu::Flog2) { (p, q) } else { (q, p) };
                                let base = vs_alu_of(&vs, l).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
                                /* `fexp2(fmul(flog2(a), 2.0))` is `fmul(a,
                                 * a)` (nir_opt_algebraic.py:1876; jellyfish
                                 * vs 08a2's `pow(max(1.0 - d / r, 0.0),
                                 * 2.0)`: one `FMA.f32 r, a, a, 0x0.neg`, no
                                 * `FPOW_SC_DET`; gm2_pow2_1.._4). Only in a
                                 * shader with no tree Mesa computes at 16
                                 * bits ([`Nir::medium_build`], as the
                                 * constant products' fold): there Mesa's
                                 * `pow` is 16-bit under lower_precision and
                                 * its square an `FMA.v2f16`, which this fp32
                                 * walk does not make. The exponents the
                                 * rules beside it rewrite have no reference */
                                let two = b == Val::Const(2.0f32.to_bits());
                                if matches!(b, Val::Const(c) if matches!(f32::from_bits(c), 1.0 | 3.0 | 4.0))
                                    || (two && (medium || vs.medium_build))
                                {
                                    return Err(MaliError::AlgebraicForm);
                                }
                                if two {
                                    vs.alu(Alu::Fmul, base, base, Val::Undef)?
                                } else {
                                    vs.alu(Alu::Fpow, base, b, Val::Undef)?
                                }
                            }
                            _ => vs.alu(Alu::Fexp2, x(0), Val::Undef, Val::Undef)?,
                        },
                        AluOp::Fceil if !medium && !matches!(x(0), Val::Const(_)) => {
                            vs.alu(Alu::Fceil, x(0), Val::Undef, Val::Undef)?
                        }
                        AluOp::Fsign if !medium && !matches!(x(0), Val::Const(_)) => {
                            /* on the vector before it is scalarised: every
                             * lane's `0 < x`, then every lane's `x < 0`,
                             * then each lane's `fadd` (made at lane 0,
                             * `held`; a vec2's four `FCMP_OR.f32.lt.f1`
                             * before its two `FADD.f32`) */
                            if l == 0 {
                                let zero = Val::Const(F32_ZERO);
                                if (0..lanes).any(|i| matches!(xs[0][i], Val::Const(_))) {
                                    return Err(MaliError::Arithmetic);
                                }
                                /* a lane past the operand's has none */
                                let live = |i: usize| xs[0][i] != Val::Undef;
                                for (i, h) in held.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                                    let pos = vs.alu(Alu::Fcmp(Cmpf::Lt), zero, xs[0][i], Val::Undef)?;
                                    *h = vs.alu(Alu::B2f, pos, Val::Undef, Val::Undef)?;
                                }
                                for (i, h) in held2.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                                    let neg = vs.alu(Alu::Fcmp(Cmpf::Lt), xs[0][i], zero, Val::Undef)?;
                                    let n = vs.alu(Alu::B2f, neg, Val::Undef, Val::Undef)?;
                                    *h = vs.alu(Alu::Fneg, n, Val::Undef, Val::Undef)?;
                                }
                            }
                            vs.alu(Alu::Fadd, held[l], held2[l], Val::Undef)?
                        }
                        /* `abs` is the `.abs` modifier on its consumer and
                         * `floor` one `FROUND.f32.rtn` (vsarith_181_fmactrl,
                         * docs/notes/mali-vs-abs-if.md) */
                        AluOp::Fabs => vs.alu(Alu::Fabs, x(0), Val::Undef, Val::Undef)?,
                        AluOp::Ffloor => vs.alu(Alu::Ffloor, x(0), Val::Undef, Val::Undef)?,
                        /* `fract(a)` is `fadd(a, fneg(ffloor(a)))`
                         * (nir_opt_algebraic.py's `lower_ffract`, then
                         * `lower_fsub`), rewritten on the vector before
                         * it is scalarised: every lane's `ffloor` first
                         * (made at lane 0, `held`), then each lane's
                         * `fadd`; `FROUND.f32.rtn` and `FADD.f32 a, r.neg`
                         * (vsarith_fract.expect.json, whose pressure
                         * schedule differs in the lane-by-lane order) */
                        AluOp::Ffract if x(0) == Val::Undef => Val::Undef,
                        AluOp::Ffract => {
                            if l == 0 {
                                /* a lane past the operand's (a local vec2
                                 * copy, the front end's four lanes) has no
                                 * `ffloor` (deqp_posvary_fract_*) */
                                for (i, h) in held.iter_mut().enumerate().take(width) {
                                    let a = lane(w, s[0], i);
                                    *h = if a == Val::Undef {
                                        Val::Undef
                                    } else {
                                        vs.alu(Alu::Ffloor, a, Val::Undef, Val::Undef)?
                                    };
                                }
                            }
                            let n = vs.alu(Alu::Fneg, held[l], Val::Undef, Val::Undef)?;
                            vs.alu(Alu::Fadd, x(0), n, Val::Undef)?
                        }
                        /* `inversesqrt` is one `FRSQ.f32`
                         * (vsarith_vrcp.expect.json); `sqrt` is
                         * `frcp(frsq(a))` (`lower_fsqrt`,
                         * nir_opt_algebraic.py:1908, as nir_fs.rs):
                         * `FRSQ.f32` then `FRCP.f32` (gm2_vsarith_6,
                         * glmark2 function's `fract(sqrt(d))`) */
                        AluOp::Frsq => vs.alu(Alu::Frsq, x(0), Val::Undef, Val::Undef)?,
                        AluOp::Fsqrt if x(0) == Val::Undef => Val::Undef,
                        /* of a constant, `sqrtf` (correctly rounded): the
                         * GLSL folder's (ir_expression_operation.py's
                         * `sqrt`) and NIR's `fsqrt` fold, both before
                         * `lower_fsqrt` (deqp_constrnd_sqrt_zero_vs's
                         * `exp2(sqrt(0.0))`; `frcp(frsq(0.0))` is a
                         * reciprocal of an infinity) */
                        AluOp::Fsqrt if matches!(x(0), Val::Const(_)) => {
                            let Val::Const(c) = x(0) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                            vs.note_user(Prod::Folded);
                            Val::Const(fold::fold_float(AluOp::Fsqrt, c, 0, 0).ok_or(MaliError::ConstantFold)?)
                        }
                        /* `sqrt(exp2(a))` is `exp2(0.5 * a)`
                         * (nir_opt_algebraic.py's `('fsqrt', ('fexp2',
                         * a))`), and the half folds into a constant
                         * factor of `a` (`exp`'s `a * log2 e`), the
                         * constant first (deqp_constrnd_sqrt_zero_vs:
                         * `FMA.f32 r0, u.w, r0^, 0x0.neg` of log2 e / 2,
                         * one `FEXP.f32` and no `FRSQ`/`FRCP`) */
                        /* `fsqrt(contract)`: not in an invariant output's
                         * tree (deqp_foldvs_exact_sqrtexp, _sqrtexp2) */
                        AluOp::Fsqrt if !vs.exact_build && vs.is_alu(x(0), Alu::Fexp2) => {
                            let e = vs_alu_of(&vs, x(0)).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
                            let half = |k: u32| {
                                let h = f32::from_bits(k) * 0.5;
                                (h.is_normal() && h * 2.0 == f32::from_bits(k)).then(|| h.to_bits())
                            };
                            let m = match vs_alu_of(&vs, e) {
                                Some((Alu::Fmul, [Val::Const(k), b, _])) | Some((Alu::Fmul, [b, Val::Const(k), _]))
                                    if !matches!(b, Val::Const(_)) && half(k).is_some() =>
                                {
                                    vs.alu(Alu::Fmul, Val::Const(half(k).unwrap_or(k)), b, Val::Undef)?
                                }
                                _ => vs.alu(Alu::Fmul, Val::Const(F32_HALF), e, Val::Undef)?,
                            };
                            vs.alu(Alu::Fexp2, m, Val::Undef, Val::Undef)?
                        }
                        AluOp::Fsqrt => {
                            let r = vs.alu(Alu::Frsq, x(0), Val::Undef, Val::Undef)?;
                            vs.alu(Alu::Frcp, r, Val::Undef, Val::Undef)?
                        }
                        /* a lane past the compared vector's (a vec2 or vec3
                         * compared as the front end's four lanes) */
                        AluOp::Feq | AluOp::Fne | AluOp::Flt | AluOp::Fle
                            if x(0) == Val::Undef || x(1) == Val::Undef =>
                        {
                            Val::Undef
                        }
                        /* a compare that only an `any` / `all` reads is not
                         * kept: [`vs_reduce`] reads its sources, and
                         * [`dce`] drops these */
                        AluOp::Feq => vs.alu(Alu::Fcmp(Cmpf::Eq), x(0), x(1), Val::Undef)?,
                        AluOp::Fne => vs.alu(Alu::Fcmp(Cmpf::Ne), x(0), x(1), Val::Undef)?,
                        /* `bool(x)` is `fneu(x, 0.0)` (glsl_to_nir.cpp's
                         * `f2b`); `float(b)` is `bcsel_pan(b, 1.0, 0.0)`
                         * (bifrost_nir_algebraic.py:127), the `CSEL.u32.eq
                         * c, 0, 0, 1.0` of va_lower_isel per lane
                         * (deqp_intval_opvs_less_ivec4's `vec4(bvec4)`);
                         * of a constant both fold ([`fold_int`]) */
                        AluOp::F2b | AluOp::B2f if x(0) == Val::Undef => Val::Undef,
                        AluOp::F2b | AluOp::B2f => match fold_int(a, x(0), x(1)) {
                            Some(v) => v,
                            None if a == AluOp::F2b => {
                                vs.alu(Alu::Fcmp(Cmpf::Ne), x(0), Val::Const(F32_ZERO), Val::Undef)?
                            }
                            None => match vs_alu_of(&vs, x(0)) {
                                /* `b2f(inot(a))` is `bcsel_pan(a, 0.0, 1.0)`
                                 * (bifrost_nir_algebraic.py:129) */
                                Some((Alu::Inot, [c, ..])) => {
                                    vs.alu(Alu::Bcsel, c, Val::Const(F32_ZERO), Val::Const(F32_ONE))?
                                }
                                _ => vs.alu(Alu::B2f, x(0), Val::Undef, Val::Undef)?,
                            },
                        },
                        AluOp::Flt => vs.alu(Alu::Fcmp(Cmpf::Lt), x(0), x(1), Val::Undef)?,
                        /* GLSL's `<=` is `fge` with its sources swapped
                         * (glsl_to_nir.cpp:2488), as nir_fs.rs */
                        AluOp::Fle => vs.alu(Alu::Fcmp(Cmpf::Ge), x(1), x(0), Val::Undef)?,
                        AluOp::Bany | AluOp::Ball if l == 0 => vs_reduce(&mut vs, m, w, a, s[0])?,
                        AluOp::Bany | AluOp::Ball => Val::Undef,
                        /* the 32-bit conversions and shifts of
                         * intbool_199_vsc and intbool_89_flatlast
                         * (docs/notes/mali-int-and-size.md, vs-int-convert):
                         * `F32_TO_S32.rtz`, `F32_TO_U32.rtz`, `S32_TO_F32`,
                         * `U32_TO_F32`, `FROUND.f32.rtz`, `LSHIFT_OR.i32`,
                         * `ARSHIFT_OR.i32`, `RSHIFT_OR.i32`, `ISUB.s32`;
                         * constants fold as NIR's (`fold_int`). The front end
                         * gives a conversion of a scalar no width (four
                         * lanes): the lanes past its source's stay undefined */
                        AluOp::Ftrunc
                        | AluOp::F2i
                        | AluOp::F2u
                        | AluOp::I2f
                        | AluOp::U2f
                        | AluOp::Ishl
                        | AluOp::Ishr
                        | AluOp::Ushr
                        | AluOp::Ineg
                        | AluOp::Iadd
                            if x(0) == Val::Undef =>
                        {
                            Val::Undef
                        }
                        AluOp::Ftrunc => vs.alu(Alu::Ftrunc, x(0), Val::Undef, Val::Undef)?,
                        AluOp::F2i
                        | AluOp::F2u
                        | AluOp::I2f
                        | AluOp::U2f
                        | AluOp::Ishl
                        | AluOp::Ishr
                        | AluOp::Ushr
                        | AluOp::Ineg
                        | AluOp::Iadd => match fold_int(a, x(0), x(1)) {
                            Some(v) => v,
                            None => {
                                let alu_of = |v: Val| match v {
                                    Val::Lane(n, 0) => match vs.nodes[n as usize] {
                                        NirNode { kind: Kind::Alu(op), src, width: 1, .. } => Some((op, src)),
                                        _ => None,
                                    },
                                    _ => None,
                                };
                                let (p, q) = (x(0), x(1));
                                let (op, s0, s1) = match a {
                                    /* of an fp16 sum ([`vs_f2i_sum16`]):
                                     * `F16_TO_S32.rtz` */
                                    AluOp::F2i if vs_is_f16(&vs, p) => (Alu::F2i32, p, Val::Undef),
                                    AluOp::F2i => (Alu::F2i, p, Val::Undef),
                                    AluOp::F2u => (Alu::F2u, p, Val::Undef),
                                    /* `i2f32(f2i32(a))` is `ftrunc(a)`
                                     * (nir_opt_algebraic.py:1250) */
                                    AluOp::I2f => match alu_of(p) {
                                        Some((Alu::F2i, [t, ..])) => (Alu::Ftrunc, t, Val::Undef),
                                        _ => (Alu::I2f, p, Val::Undef),
                                    },
                                    AluOp::U2f => (Alu::U2f, p, Val::Undef),
                                    AluOp::Ishl => (Alu::Ishl, p, q),
                                    AluOp::Ishr => (Alu::Ishr, p, q),
                                    AluOp::Ushr => (Alu::Ushr, p, q),
                                    AluOp::Ineg => (Alu::Ineg, p, Val::Undef),
                                    /* GLSL's `a - b` is `iadd(a, ineg(b))`,
                                     * which is `isub(a, b)`
                                     * (nir_opt_algebraic.py); the `ineg`
                                     * is left to `nir_opt_dce` */
                                    _ => match (alu_of(p), alu_of(q)) {
                                        (_, Some((Alu::Ineg, [b, ..]))) => (Alu::Isub, p, b),
                                        (Some((Alu::Ineg, [b, ..])), _) => (Alu::Isub, q, b),
                                        /* any other sum: `IADD.s32`, or
                                         * `IADD_IMM.i32` with a constant
                                         * (opt.rs; deqp_intval_opvs_add_int_highp
                                         * and _post_increment_int, plan #377
                                         * lower-intval-2) */
                                        _ => (Alu::Iadd, p, q),
                                    },
                                };
                                vs.alu(op, s0, s1, Val::Undef)?
                            }
                        },
                        /* one of constants folds as NIR's ([`fold_int`]):
                         * the `&&` of two compares of constants
                         * (deqp_constop_struct_param_out_vs's `s.red ==
                         * vec3(1.0, 0.0, 0.0) && s.blue == ..`) */
                        AluOp::Iand | AluOp::Ixor | AluOp::Inot | AluOp::Bnot
                            if matches!(fold_int(a, x(0), x(1)), Some(Val::Const(_)))
                                && matches!(x(0), Val::Const(_))
                                && (matches!(a, AluOp::Inot | AluOp::Bnot) || matches!(x(1), Val::Const(_))) =>
                        {
                            fold_int(a, x(0), x(1)).ok_or(MaliError::Defect(Defect::IrIndex))?
                        }
                        /* a lane past the operands' (a scalar's conversion
                         * is four lanes wide, as above) */
                        AluOp::Imul
                        | AluOp::Idiv
                        | AluOp::Iand
                        | AluOp::Ixor
                        | AluOp::Ilt
                        | AluOp::Ile
                        | AluOp::Ine
                        | AluOp::Ult
                        | AluOp::Ule
                        | AluOp::Imin
                        | AluOp::Imax
                            if x(0) == Val::Undef || x(1) == Val::Undef =>
                        {
                            Val::Undef
                        }
                        /* `/` of two run-time integers: the `nir_lower_idiv`
                         * sequence ([`vs_idiv`]) */
                        AluOp::Idiv => vs_idiv(&mut vs, x(0), x(1))?,
                        AluOp::B2i | AluOp::I2b | AluOp::Inot | AluOp::Bnot if x(0) == Val::Undef => Val::Undef,
                        /* the 32-bit integer operations of the dEQP
                         * operator suite's `*_vertex` cases, the compares
                         * and bool logic (plan #377 lower-intval-2,
                         * docs/notes/mali-deqp-intval.md section 8): an
                         * integer stays 32 bits in every precision
                         * (`caps->int16` is false), a boolean is a 0 / ~0
                         * mask of its compare's width. Constants fold as
                         * NIR's ([`fold_int`]). */
                        AluOp::Imul
                        | AluOp::Iand
                        | AluOp::Ixor
                        | AluOp::Ilt
                        | AluOp::Ile
                        | AluOp::Ine
                        | AluOp::Ult
                        | AluOp::Ule
                        | AluOp::Imin
                        | AluOp::Imax
                        | AluOp::B2i
                        | AluOp::I2b
                        | AluOp::Inot
                        | AluOp::Bnot => match fold_int(a, x(0), x(1)) {
                            Some(v) => v,
                            None => {
                                let (p, q) = (x(0), x(1));
                                match a {
                                    /* `IMUL.i32` (deqp_intval_opvs_mul_ivec3_mediump) */
                                    AluOp::Imul => vs.alu(Alu::Imul, p, q, Val::Undef)?,
                                    /* `LSHIFT_AND.i32`, `LSHIFT_XOR.i32` */
                                    AluOp::Iand => vs.alu(Alu::Iand, p, q, Val::Undef)?,
                                    AluOp::Ixor => vs.alu(Alu::Ixor, p, q, Val::Undef)?,
                                    /* `ICMP_OR.s32.lt.m1` (deqp_intval_opvs_less_ivec4);
                                     * GLSL's `<=` is `ige` with its sources
                                     * swapped (glsl_to_nir.cpp:2488) */
                                    AluOp::Ilt => vs.alu(Alu::Icmp(Cmpf::Lt), p, q, Val::Undef)?,
                                    AluOp::Ile => vs.alu(Alu::Icmp(Cmpf::Ge), q, p, Val::Undef)?,
                                    AluOp::Ine => vs.alu(Alu::Icmp(Cmpf::Ne), p, q, Val::Undef)?,
                                    AluOp::Ult => vs.alu(Alu::Ucmp(Cmpf::Lt), p, q, Val::Undef)?,
                                    AluOp::Ule => vs.alu(Alu::Ucmp(Cmpf::Ge), q, p, Val::Undef)?,
                                    /* `CSEL.s32.lt` / `.gt` (bifrost_compile.c:3061-3070) */
                                    AluOp::Imin => vs.alu(Alu::Imin, p, q, Val::Undef)?,
                                    AluOp::Imax => vs.alu(Alu::Imax, p, q, Val::Undef)?,
                                    /* `MUX.i32 0, 1, b` */
                                    AluOp::B2i => vs.alu(Alu::B2i, p, Val::Undef, Val::Undef)?,
                                    /* `i2b(a)` is `ine(a, 0)`: of a bool
                                     * uniform's word (0 / ~0 in the FAU,
                                     * `UniformBooleanTrue`) it is the word
                                     * itself (deqp_intval_uniapi_bool_vs's
                                     * `CSEL.u32.eq r0, u5.w1, 0x0, ..`); of
                                     * another integer the compare */
                                    AluOp::I2b if vs_is_uniform_word(&vs, m, p) => p,
                                    AluOp::I2b => vs.alu(Alu::Icmp(Cmpf::Ne), p, Val::Const(0), Val::Undef)?,
                                    /* `!` of a run-time boolean; the walk's
                                     * users fold it (`bcsel(inot(a), b, c)`
                                     * is `bcsel(a, c, b)` below) */
                                    _ => vs.alu(Alu::Inot, p, Val::Undef, Val::Undef)?,
                                }
                            }
                        },
                        /* `%` with a run-time divisor and the unsigned
                         * forms have no reference (ES 1.00 has neither) */
                        AluOp::Udiv | AluOp::Umod | AluOp::Umin | AluOp::Umax => return Err(MaliError::IntValue),
                        /* `log2`, `exp2`, `pow`, `exp` and `log` of constants:
                         * the GLSL front end folds the call with the C
                         * library at fp32 ([`super::nir_fs::libm_call`]), as
                         * in the fragment walk; `fold::fold_float`'s op-by-op
                         * fold has no exact form for them
                         * (deqp_arith_constexpr_flog2_vs_highp,
                         * deqp_arith_constexpr_fexp2_vs_highp). A result that
                         * is not zero or a normal float has no reference */
                        _ if (0..super::nir_fs::ir_arity(a)).all(|i| matches!(x(i), Val::Const(_)))
                            && super::nir_fs::libm_call(m, a, &s, w.vals, l).is_some() =>
                        {
                            let (f, p, q) =
                                super::nir_fs::libm_call(m, a, &s, w.vals, l).ok_or(MaliError::ConstantFold)?;
                            let r = crate::shaderc::online::mesa_fold::fold_glsl(f, p, q).to_bits();
                            /* a lane past the call's exact width
                             * ([`ir::Module::lanes_of`]): the front end
                             * records a built-in of a constant `vec2` or
                             * `vec3` four lanes wide (`comps`) and the
                             * constant's padding lanes are 0, so `log2` or
                             * `log` of them is -inf. Mesa's call has the
                             * argument's width and computes nothing for the
                             * lane (deqp_vsconst3_random_vertex56's `log(vec2(63,
                             * 355))`) */
                            if !plain(r) && m.lanes_of(ValueId(id.0)).is_some_and(|n| l >= usize::from(n)) {
                                Val::Undef
                            } else if !plain(r) {
                                return Err(MaliError::ConstantFold);
                            } else {
                                vs.note_user(Prod::Folded);
                                Val::Const(r)
                            }
                        }
                        /* another operation of constant lanes: the folds
                         * `fold::fold_float` makes exactly (`sign`, an
                         * `exp2` of an integer, ...), which are the bits
                         * any libm gives; the others keep the refusal */
                        _ if (0..super::nir_fs::ir_arity(a)).all(|i| matches!(x(i), Val::Const(_))) => {
                            let c = |i: usize| match x(i) {
                                Val::Const(c) => c,
                                _ => 0,
                            };
                            let r = fold::fold_float(a, c(0), c(1), c(2)).ok_or(MaliError::Arithmetic)?;
                            vs.note_user(Prod::Folded);
                            Val::Const(r)
                        }
                        _ => return Err(MaliError::Arithmetic),
                    };
                }
                /* a mediump product built at 32 bits ([`Nir::medium32`]) */
                if medium && a == AluOp::Fmul {
                    for o in out.iter().take(lanes) {
                        if let Val::Lane(n, _) = *o {
                            if vs.nodes[n as usize].kind == Kind::Alu(Alu::Fmul) && vs.nodes[n as usize].bits == 32 {
                                vs.medium32[n as usize / 64] |= 1 << (n % 64);
                            }
                        }
                    }
                }
                /* a dot product (and a reduction) is one value, whatever
                 * width the IR gives it */
                if matches!(a, AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 | AluOp::Bany | AluOp::Ball) {
                    out = [out[0]; 4];
                }
            }
            IrOp::Tex {
                dim: dim @ (TexDim::D2 | TexDim::Cube),
                shadow: false,
                proj: false,
                ret: ScalarType::F32,
                sampler,
                coord,
                lod: TexLod::Lod(level),
                offset: None,
            } => {
                let cube = dim == TexDim::Cube;
                /* a build that reports ES 2.0 reads a vertex stage's cube
                 * as the 2D array of its faces, so the unit wraps and
                 * filters inside the face as ES 2.0 3.7.5 does
                 * (`cube_noseam`, docs/notes/mali-cube-noseam.md) */
                let layers = cube && super::vertex_cubes_as_layers();
                let mut layer = Val::Undef;
                let (s, t) = if layers {
                    let (x, y, z) = (lane(w, coord, 0), lane(w, coord, 1), lane(w, coord, 2));
                    let (s, t, l) = vs.cube_layer(x, y, z)?;
                    layer = l;
                    (s, t)
                } else if cube {
                    /* [`Nir::cube_desc`]. A constant lane of the direction
                     * stays an operand: the intrinsics fold no constant,
                     * and `va_lower_constants` makes it an immediate
                     * (case114_v.expect.json's `CUBEFACE1 r2, 0x3F800000,
                     * r1, r0`), every lane of a direction of constants too
                     * (vslookup_101_cubelod.expect.json's `CUBEFACE1 r0,
                     * 0x3F800000, 0x0, 0x0`) */
                    let (x, y, z) = (lane(w, coord, 0), lane(w, coord, 1), lane(w, coord, 2));
                    vs.cube_desc(x, y, z)?
                } else {
                    /* a constant lane: its FAU word moved to the staging
                     * register, whether the other lane is a constant too
                     * (unitype_100.expect.json's `textureLod(vtex,
                     * vec2(0.25), 0.0)`, `MOV.i32 r2, u6.w0` and `MOV.i32
                     * r3, u6.w0`) or an attribute's lane used in place
                     * (case149_vstexconst{,_s}.expect.json, `MOV.i32 r1,
                     * u5.w1` / `MOV.i32 r0, u5.w1`) */
                    (lane(w, coord, 0), lane(w, coord, 1))
                };
                let level = lane(w, level, 0);
                /* the texels' width (mali-vs-lookups.md §7): a look-up of
                 * a lowp or mediump sampler is fp16 in Mesa's NIR
                 * (lower_precision's builtin), and `pan_nir_fuse_io_cvt`
                 * makes it fp32 again only when every reader converts it
                 * up (`f2f32`). It stays fp16 when a mediump product or
                 * sum reads it, the reader of [`vs_alu16u`]
                 * (gm2_texvert_3's `texture2D(s, uv).xyz * 2.0 - 1.0`);
                 * after `nir_opt_cse` that holds for each copy of one
                 * look-up (gm2_texvert_4) */
                let medium = vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium;
                let half = (medium || vs_tex_to_medium_local(m, id)) && vs_tex_read16(&vs, m, id)?;
                /* `nir_scalar_is_zero`: the bits 0 */
                let explicit = level != Val::Const(F32_ZERO);
                let x = if explicit { vs.sfixed_8_8(level)? } else { Val::Undef };
                let kind = Kind::VsTex { explicit, cube, layers, sampler, index: 0, medium };
                let src = if layers {
                    /* the layer and the level, staged after S and T */
                    let k = Kind::VsTexLayer { explicit };
                    let ls = [layer, x, Val::Undef];
                    let seen = vs.order[..vs.len]
                        .iter()
                        .copied()
                        .find(|&n| vs.nodes[n as usize].kind == k && vs.nodes[n as usize].src == ls);
                    let p = match seen {
                        Some(p) => p,
                        None => vs.push(k, ls)?,
                    };
                    [s, t, Val::Lane(p, 0)]
                } else {
                    [s, t, x]
                };
                /* a second look-up of one sampler at one coordinate and
                 * level is the first's (`nir_opt_cse`; gm2_texvert_4: one
                 * TEX_SINGLE, both varyings read it). One built fp32 that
                 * a later copy wants fp16 has no form here */
                let seen = vs.order[..vs.len]
                    .iter()
                    .copied()
                    .find(|&k| vs.nodes[k as usize].kind == kind && vs.nodes[k as usize].src == src);
                let n = match seen {
                    Some(k) if half && vs.nodes[k as usize].bits != 16 => return Err(MaliError::TexVertex),
                    Some(k) => k,
                    None => vs.push_sized(kind, src, if half { 16 } else { 32 })?,
                };
                for (c, o) in out.iter_mut().enumerate() {
                    *o = Val::Lane(n, c as u8);
                }
            }
            IrOp::Tex { .. } | IrOp::TexSize { .. } => return Err(MaliError::TexVertex),
            /* fragment only (the front end refuses it in a vertex shader) */
            IrOp::Discard => return Err(MaliError::DiscardForm),
        }
        let origin = |origins: &[[u16; 4]], s: ir::Src, i: usize| {
            origins.get(s.val.0 as usize).map_or(0, |o| o[s.swizzle[i] as usize & 3])
        };
        let mut made = [0u16; 4];
        match *op {
            IrOp::LoadLocal { local, index: None, .. } => {
                made = local_origins.get(local.0 as usize).copied().unwrap_or([0; 4]);
            }
            IrOp::StoreLocal { local, index: None, src, write_mask } => {
                if let Some(t) = local_origins.get_mut(local.0 as usize) {
                    for (i, t) in t.iter_mut().enumerate() {
                        if write_mask & (1 << i) != 0 {
                            *t = origin(origins, src, i);
                        }
                    }
                }
            }
            IrOp::StoreOutput { slot: IoSlot::Varying(loc), src } => {
                if let Some(t) = varying_origins.get_mut(loc as usize) {
                    for (i, t) in t.iter_mut().enumerate() {
                        *t = origin(origins, src, i);
                        /* a lane of no vector operation that is an fp16
                         * value widened at the store: lower_precision's
                         * `f2f32` of the whole mediump vector, whose
                         * components the link keys apart
                         * (deqp_varylink2_loop_bcast,
                         * deqp_vsloop4_idx_vec2_dl_static: `vec3(res)`
                         * stored three times, `VAR0.xyz`) */
                        if *t == 0 {
                            let v = lane(w, src, i);
                            /* (a lane of uniforms alone the link merges
                             * and propagates as it is:
                             * deqp_posvary_flat_lane_vec4_v86) */
                            let widened = match v {
                                Val::Lane(n, _) if !vs.reads_attribute(n) => false,
                                Val::Lane(n, _) => match vs.nodes[n as usize] {
                                    NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], .. } => vs_is_f16(&vs, x),
                                    _ => vs_is_f16(&vs, v),
                                },
                                _ => false,
                            };
                            if widened {
                                *t = (1 + 4 * id.0 as usize + i).min(u16::MAX as usize) as u16;
                            }
                        }
                    }
                }
            }
            IrOp::Alu(a, s) => made = vec_origins(w, id.0, a, &s, width, &out, |s, i| origin(origins, s, i)),
            _ => {}
        }
        if let Some(o) = origins.get_mut(id.0 as usize) {
            *o = made;
        }
        if let Some(v) = w.vals.get_mut(id.0 as usize) {
            *v = out;
        }
    }
    /* a lane that is a component of a vector operation is as divergent as
     * the operation (`nir_vertex_divergence_analysis` marks a definition,
     * not its components): beside a lane that reads an attribute, a lane of
     * uniforms alone or a constant is interpolated like it, stored as it is
     * (deqp_varylink_va_multi3's `u_colorScale * color`, whose `z` is the
     * uniform: a `MOV` in the smooth `.v3`; deqp_varylink_draw_multi's
     * `.. * 0.5 + 0.5`, whose `w` is 1.0: stored in the smooth `.v4`).
     * `divergent`: those lanes; `apart`: every lane of a vector operation */
    let (mut divergent, mut apart) = (0u64, 0u64);
    for (l, tags) in varying_origins.iter().enumerate() {
        for (c, &t) in tags.iter().enumerate() {
            if t == 0 {
                continue;
            }
            let of = w.vals.get((t as usize - 1) / 4).copied().unwrap_or([Val::Undef; 4]);
            /* a vector operation of constants alone is a constant to the
             * link: Mesa's GLSL front end folds it before NIR
             * (`ir_constant_expression.cpp`; deqp_constprod_fma_matmul_const_vs's
             * `in0 * in1` of two `const mat2`, whose columns' lanes the
             * fragment shader takes as constants) */
            if of.iter().all(|v| matches!(v, Val::Const(_) | Val::Undef)) {
                continue;
            }
            apart |= 1 << (l * 4 + c);
            if of.iter().any(|v| matches!(*v, Val::Lane(n, _) if !vs.convergent(n))) {
                divergent |= 1 << (l * 4 + c);
            }
        }
    }
    /* a constant lane of a vector operation the link does not fold (it folds
     * an operation of constants alone, and the back end scalarises after the
     * link) is no constant to the link: the vertex shader stores it (`kept`),
     * flat with the operation's other lanes when no lane of it reads an
     * attribute (`kept_flat`; deqp_varylink_draw_single's `vec4(u * color,
     * 1.0) * 0.5 + 0.5`: four flat lanes, the 1.0 an `IADD_IMM.i32`). A
     * shader with a late fold ([`vs_fmul`]) keeps its own rule for these
     * lanes, in both of its walks ([`build`]: the constants the numbering
     * walk does not have are taken back, and a lane the attribute numbering
     * depends on is refused) */
    let mut kept_flat = kept_uniform;
    let late = vs.late_fold || numbering;
    for (l, lanes) in varyings.iter().enumerate().filter(|_| !late) {
        for (c, v) in lanes.iter().flatten().enumerate() {
            let bit = 1u64 << (l * 4 + c);
            if matches!(v, Val::Const(_)) && apart & bit != 0 && (phis | kept) & bit == 0 {
                kept |= bit;
                if divergent & bit == 0 {
                    kept_flat |= bit;
                }
            }
        }
    }
    /* the columns of a mediump matrix varying stored with a constant lane
     * (`kept`): each column is one `f2f32` of a vector to the link, whose
     * lanes it resolves to the conversion's components, so none of them
     * equals another lane and the equal diagonal is stored twice beside
     * the stored constants; the GLSL linker packs the columns into one
     * varying (`lower_packed_varyings`, the reference's
     * `packed:out0[0],out0[1]`). Measured: deqp_varylink2_mat2's
     * `mat2(in0)` of a mediump float, four stores `in0, 0.0, 0.0, in0`;
     * deqp_varylink2_float_to_mat4, sixteen. A matrix of a converted int
     * (deqp_varylink2_int_to_mat2's `mat2(in0)`: the `i2f` a scalar, no
     * kept lane) merges and propagates as any varying: one store */
    let matrix = m
        .outputs
        .iter()
        .filter(|o| o.kind == IoKind::Varying && super::glsl::columns(o.gl_type) > 1)
        .map(|o| 0xfu64.checked_shl(u32::from(o.location) * 4).unwrap_or(0))
        .filter(|&b| kept & b != 0)
        .fold(0u64, |b, o| b | o);
    /* an invariant output keeps its arithmetic exact in Mesa (no
     * contraction): refused, unless every invariant output is a copy (an
     * attribute, a uniform or a constant, through locals), which has no
     * arithmetic to keep exact. Measured: deqp_misc_invariant_position,
     * `invariant gl_Position; gl_Position = a_pos;`, whose position
     * program is the non-invariant one's, the viewport transform fused
     * (`FMA.f32 r0, r0^, u0.w0, u0.w1`). The test is the specification's,
     * wider than Mesa's ([`super::mesa_invariant`]): a shader under
     * `#pragma STDGL invariant(all)` with no declared output is refused
     * too (unless its outputs are copies), though Mesa compiles it as
     * without the pragma. Lowered: a shader whose arithmetic all goes to
     * outputs declared invariant (every other output a copy, no pragma)
     * is built exact, with no late fusion ([`fuse`]): an exact `fmul`
     * stays `FMA.f32 a, b, -0` and its `fadd` a separate `FADD.f32`, the
     * viewport transform still fused, as made
     * (deqp_misc2_invariant_posonly). Exactness is per value
     * ([`Nir::mark_exact`], before [`fuse`]): an invariant output beside a
     * computed non-invariant one keeps exact the terms they share
     * (`nir_opt_cse` carries `exact` into the one left,
     * deqp_misc2_invariant_cse), the rest of the other output fused. The
     * pragma's stays refused */
    let exact = m.outputs.iter().any(|o| o.is_invariant()) && !output_copies(m, true);
    let pragma = m.outputs.iter().any(|o| o.invariant == crate::shaderc::online::ir::Invariance::Pragma);
    if exact && pragma {
        return Err(MaliError::Invariant);
    }
    /* the locations the output lanes read, whichever the fragment shader
     * reads ([`build`]) */
    if numbering {
        for (l, lanes) in varyings.iter().enumerate() {
            for (c, &v) in lanes.iter().flatten().enumerate() {
                let read = vs.inputs_of(&[v])?;
                if let Some(x) = vs.lane_inputs.get_mut(4 * l + c) {
                    *x = read;
                }
            }
        }
    } else if vs.late_fold {
        let mut roots = [Val::Undef; 4 * MAX_VARYINGS + 5];
        let lanes = varyings.iter().flatten().flatten().chain(position.iter().flatten()).chain(point_size.iter());
        for (r, &v) in roots.iter_mut().zip(lanes) {
            *r = v;
        }
        vs.output_inputs = vs.inputs_of(&roots)?;
    }
    /* the constant lanes of the shader's own stores, which Mesa's link
     * propagates into the fragment shader before it moves code
     * (nir_opt_varyings.c:2880-2900, `propagate_uniform_expressions`: a
     * constant is a uniform expression): [`super::link::VaryingConsts`] */
    for o in m.outputs.iter().filter(|o| o.kind == IoKind::Varying) {
        /* a varying declared and never written: each lane an undef, which
         * the link takes into the fragment shader's loads and stores no
         * slot for ([`super::link::VaryingConsts::push_undef`]) */
        let Some(lanes) = varyings.get(o.location as usize).copied().flatten() else {
            for c in 0..o.components.min(4) {
                vs.consts.push_undef(o.location, c);
            }
            continue;
        };
        for (c, l) in lanes.iter().enumerate().take(o.components as usize) {
            let phi = phis & (1 << (o.location as usize * 4 + c)) != 0;
            match *l {
                /* a constant both sides of an `if` store is a phi when the
                 * link runs: stored flat ([`vs_join`]) */
                Val::Const(_) if phi => vs.consts.push_flat(o.location, c as u8),
                /* a constant lane of a mediump vector the link sees computed:
                 * stored by this stage, read interpolated (`kept`) */
                Val::Const(_) if kept_flat & (1 << (o.location as usize * 4 + c)) != 0 => {
                    vs.consts.push_flat(o.location, c as u8)
                }
                Val::Const(_) if kept & (1 << (o.location as usize * 4 + c)) != 0 => {}
                Val::Const(bits) => vs.consts.push(o.location, c as u8, bits),
                /* a lane of a vector operation that reads an attribute in
                 * another lane: interpolated (`divergent`) */
                Val::Lane(..) if divergent & (1 << (o.location as usize * 4 + c)) != 0 => {}
                /* a lane of uniforms alone, which the link promotes to
                 * flat ([`super::link::VaryingConsts::push_flat`]) */
                Val::Lane(n, _) if vs.convergent(n) => vs.consts.push_flat(o.location, c as u8),
                _ => {}
            }
        }
    }
    /* the interpolated lanes equal to an earlier one, which Mesa's link
     * merges (`deduplicate_outputs`): [`super::link::VaryingConsts::push_equal`] */
    let decls: [Option<&ir::IoDecl<'_>>; MAX_VARYINGS] =
        core::array::from_fn(|i| m.outputs.iter().filter(|o| o.kind == IoKind::Varying).nth(i));
    /* a lane's value: the vertex shader's outputs are temporaries stored
     * at its end (`nir_lower_io_passes`, nir_lower_io.c:1434-1453), so
     * deduplicate_outputs compares the values the lanes hold there,
     * wherever a vertex `if` wrote them (b15: equal on both sides; v01,
     * v15, v19: one lane before or after the `if`). A join of two values
     * (a select or a phi) Mesa merges too (b13 stores two lanes), but its
     * vertex words for the join are not this back end's (the third
     * review's b14): those lanes stay apart and the program is refused
     * (`VaryingDuplicate`). The interpolation qualifier is the fragment
     * shader's ([`super::link::FsConsts::class`]'s reader, nir_fs.rs
     * `layout`) */
    let lane_at = |o: &ir::IoDecl<'_>, c: usize| {
        if matrix & 1u64.checked_shl(u32::from(o.location) * 4 + c as u32).unwrap_or(0) != 0 {
            return None;
        }
        let l = varyings.get(o.location as usize).copied().flatten()?;
        let phi = phis & (1 << (o.location as usize * 4 + c)) != 0;
        match l[c & 3] {
            Val::Lane(n, _) if phi && matches!(vs.nodes[n as usize].kind, Kind::Phi | Kind::Alu(Alu::Bcsel)) => None,
            Val::Lane(n, _) if vs.nodes[n as usize].kind == Kind::Phi => None,
            /* the key is where the link resolves the lane, not divergence
             * (`deduplicate_outputs`' `nir_scalar_resolved`): two lanes of
             * one uniform value merge (varymerge_equal's `vec4(u *
             * vec3(1.0), 1.0)`: one flat lane), two components of one vector
             * operation do not, equal or not (deqp_varylink_draw_single:
             * three lanes of `ffma(u, 0.5, 0.5)`, each stored) */
            Val::Lane(..) => Some((varying_origins[o.location as usize & (MAX_VARYINGS - 1)][c & 3], l[c & 3])),
            _ => None,
        }
    };
    let mut equal = [(0u8, 0u8, 0u8, 0u8); 4 * MAX_VARYINGS];
    let mut nequal = 0;
    for (i, o) in decls.iter().enumerate().filter_map(|(i, o)| o.map(|o| (i, o))) {
        for c in 0..(o.components as usize).min(4) {
            let Some(v) = lane_at(o, c) else { continue };
            let earlier = decls[..=i].iter().flatten().find_map(|e| {
                let last = if e.location == o.location { c } else { e.components as usize };
                (0..last.min(4)).find(|&d| lane_at(e, d) == Some(v)).map(|d| (e.location, d as u8))
            });
            if let (Some((l, d)), Some(x)) = (earlier, equal.get_mut(nequal)) {
                *x = (o.location, c as u8, l, d);
                nequal += 1;
            }
        }
    }
    for &(l, c, of_l, of_c) in &equal[..nequal] {
        vs.consts.push_equal(l, c, of_l, of_c);
    }
    /* the fragment shader's moved expressions, cloned at the end of the
     * shader's own code (nir_opt_varyings.c:4398-4401) */
    super::motion::apply(&mut vs, &mut varyings, moved)?;
    let p = position.ok_or(MaliError::NoPosition)?;
    if nnested != 0 {
        let outs = position.iter().flatten().chain(point_size.iter()).chain(varyings.iter().flatten().flatten());
        for v in outs {
            if let Val::Lane(n, _) | Val::Pair(n, _) = *v {
                if vs.reads_node(n, |x, _| nested[..nnested].iter().any(|r| (r.0..r.1).contains(&x))) {
                    return Err(MaliError::ControlFlow);
                }
            }
        }
    }
    if p.contains(&Val::Undef) {
        return Err(MaliError::PositionLane);
    }
    /* the varyings, laid out as Mesa's link does (nir_opt_varyings): it
     * propagates a constant lane into the fragment shader (sel_v_const: a
     * program's vertex shader is built for a fragment shader that took the
     * constant lanes, mod.rs `compile_fs_for_vs`, so it stores none of
     * them), promotes a lane that reads no attribute to flat (sel_v_uniform,
     * below) and merges two lanes of equal value (sel_v_duplicate, refused:
     * the layout would not be this stage's alone) */
    let decls = m.outputs.iter().filter(|o| o.kind == IoKind::Varying);
    vs.nvar = generic_layout(decls.clone().map(|o| (o.location, o.components, o.gl_type)), &mut vs.varyings)?;
    /* a shader alone that stores a constant lane is built for its own lanes
     * less its constant ones, the layout the link's fragment shader reads
     * once they are folded into it (codegen.rs `compile_vs_without_consts`,
     * which this makes the shader's own compile) */
    let mut own = [(0u8, 0u8); MAX_VARYINGS];
    let mut nown = 0;
    let konst = |o: &&ir::IoDecl<'_>, c: u8| match varyings.get(o.location as usize).copied().flatten() {
        /* never written: an undef the link takes (`push_undef`) */
        None => true,
        Some(l) => {
            matches!(l[c as usize & 3], Val::Const(_))
                && (phis | kept) & (1 << (o.location as usize * 4 + (c as usize & 3))) == 0
        }
    };
    /* a lane equal to an earlier one, which the link's fragment shader reads
     * from that one: a shader alone is built without it too (the three
     * equal colour lanes of gm2_arithconst_3's `diffuse * Albedo.rgb`) */
    let dup = |o: &&ir::IoDecl<'_>, c: u8| equal[..nequal].iter().any(|e| (e.0, e.1) == (o.location, c));
    let reads = match reads {
        None if decls.clone().any(|o| (0..o.components).any(|c| konst(&o, c) || dup(&o, c))) => {
            for o in decls {
                let mask = (0..o.components).filter(|&c| !konst(&o, c) && !dup(&o, c)).fold(0u8, |m, c| m | 1 << c);
                if mask == 0 {
                    continue;
                }
                *own.get_mut(nown).ok_or(MaliError::VaryingLocation)? = (o.location, mask);
                nown += 1;
            }
            vs.own_reads = Some((own, nown));
            Some(&own[..nown])
        }
        r => r,
    };
    compact_layout(&mut vs, reads);
    let mut seen = [(0u16, Val::Undef); 4 * MAX_VARYINGS];
    let mut nseen = 0;
    /* each stored lane's class in scalar slot order (`fs_assign_slot_groups`,
     * nir_opt_varyings.c:5228-5290): interpolated (`smooth`) or convergent
     * (`flat`: uniforms alone, a constant the link sees computed by a phi
     * or a vector operation of uniforms); [`fill`] packs them */
    let mut classes = [(0u8, 0u8, false); 4 * MAX_VARYINGS];
    let mut nclasses = 0;
    /* a convergent lane that is a constant (of a phi, or kept beside a
     * vector operation of uniforms): with an interpolated lane beside it,
     * Mesa's link may propagate the constant rather than fill a free word
     * (no reference draws the pair, mali_draw_oom's
     * `conditionals_attribute_select`), so the pair stays refused */
    let mut const_flat = false;
    for k in 0..vs.nvar {
        let v = vs.varyings[k];
        if vs.masks[k] != (1 << v.comps) - 1 {
            /* a part (or none) of it is stored */
            vs.note(Prod::VaryingCompacted);
        }
        let lanes = match varyings.get(v.location as usize).copied().flatten() {
            Some(l) => l,
            /* never written and so not stored ([`compact_layout`] over
             * the reads the undef lanes left out) */
            None if vs.masks[k] == 0 => continue,
            None => return Err(MaliError::VaryingForm),
        };
        let attr = |l: Val| match l {
            Val::Lane(id, c) => match vs.nodes[id as usize].kind {
                Kind::Input { loc, .. } => Some((id, loc, c)),
                _ => None,
            },
            _ => None,
        };
        let whole = attr(lanes[0]).is_some_and(|(id, loc, _)| {
            let declared = m.inputs.iter().find(|d| d.slot() == IoSlot::Attrib(loc)).map(|d| d.components);
            declared == Some(v.comps)
                && lanes[..v.comps as usize].iter().enumerate().all(|(c, l)| *l == Val::Lane(id, c as u8))
        });
        let stored = (0..v.comps as usize).filter(|&c| vs.masks[k] & (1 << c) != 0);
        for (c, l) in stored.map(|c| (c, lanes[c])) {
            let (mut flat, mut smooth) = (false, false);
            match l {
                Val::Undef => return Err(MaliError::VaryingForm),
                Val::Const(_) if phis & (1 << (v.location as usize * 4 + c)) != 0 => {
                    flat = true;
                    const_flat = true;
                }
                /* a constant lane of a vector operation of uniforms: stored
                 * flat beside them (`kept_flat`) */
                Val::Const(_) if kept_flat & (1 << (v.location as usize * 4 + c)) != 0 => {
                    const_flat = true;
                    vs.prods |= 1 << Prod::VaryingComputed as u32;
                    classes[nclasses] = (v.location, c as u8, true);
                    nclasses += 1;
                    continue;
                }
                /* a lane the back end's fold made a constant, which the
                 * link saw computed ([`build`]) and the fragment shader
                 * reads: stored as it is, each store its own constant
                 * (gm2_arithconst_4), equal or not to another; a constant
                 * lane of a mediump vector the same (`kept`) */
                Val::Const(_) if vs.late_fold || kept & (1 << (v.location as usize * 4 + c)) != 0 => {
                    vs.prods |= 1 << Prod::VaryingComputed as u32;
                    classes[nclasses] = (v.location, c as u8, false);
                    nclasses += 1;
                    continue;
                }
                Val::Const(_) => return Err(MaliError::VaryingNotFromAttribute),
                /* a convergent lane (`nir_vertex_divergence_analysis`: no
                 * attribute behind it) is promoted to flat, its store
                 * below: one behind a texture look-up (a `tex` is no
                 * uniform expression, nir_opt_varyings.c:2846-2878), a
                 * uniform array read at a run-time index (measured:
                 * uniarray_vs.expect.json keeps the `LD_PKA.i32` in the
                 * varying program), or uniforms alone (117, 181, 191, 199:
                 * the link neither propagates nor moves them, the
                 * fragment shader loads them flat, varyconst_*.expect.json) */
                Val::Lane(..) if divergent & (1 << (v.location as usize * 4 + c)) != 0 => smooth = true,
                Val::Lane(n, _) if vs.uniform_only(n) => flat = true,
                /* fp16 arithmetic of fp16 array elements read at a run-time
                 * index (`uniform_idx16`), widened at the store: convergent,
                 * flat beside the constant lanes kept with it
                 * (deqp_uniarray_dyn_vec2_vs's `vec4(res, 0.0, 1.0)`, the
                 * fragment shader's `.v4.src_flat32`) */
                Val::Lane(n, _) if widened_sum16(&vs, n) => flat = true,
                /* a look-up or a run-time indexed read with no attribute
                 * behind it: convergent too (the conversion below) */
                Val::Lane(n, _) if !vs.reads_attribute(n) && vs.convergent(n) => flat = true,
                /* no attribute behind it, and no reference of its form
                 * (a phi of uniforms) */
                Val::Lane(n, _) if !vs.reads_attribute(n) && !vs.reads_tex(n) && !vs.reads_indexed(n) => {
                    return Err(MaliError::VaryingNotFromAttribute)
                }
                Val::Lane(..) => smooth = true,
                Val::Pair(..) => return Err(MaliError::Defect(Defect::IrIndex)),
            }
            debug_assert!(flat != smooth);
            classes[nclasses] = (v.location, c as u8, flat);
            nclasses += 1;
            let key = (varying_origins[v.location as usize & (MAX_VARYINGS - 1)][c], l);
            let in_matrix = matrix & 1u64.checked_shl(u32::from(v.location) * 4 + c as u32).unwrap_or(0) != 0;
            if seen[..nseen].contains(&key) && !in_matrix {
                return Err(MaliError::VaryingDuplicate);
            }
            seen[nseen] = key;
            nseen += 1;
            if !whole {
                let p = if attr(l).is_some() { Prod::VaryingSwizzle } else { Prod::VaryingComputed };
                vs.prods |= 1 << p as u32;
            }
        }
        if whole {
            vs.note(Prod::Varying);
        }
    }
    if pair && const_flat && classes[..nclasses].iter().any(|l| !l.2) {
        return Err(MaliError::VaryingNotFromAttribute);
    }
    /* the convergent lanes that take the interpolated vec4's free words:
     * stored as they are, no conversion */
    let mut words = [0u8; 4 * MAX_VARYINGS];
    let filled = fill(&classes[..nclasses], &mut words)?;
    for (&(loc, c, _), &w) in classes[..nclasses].iter().zip(&words) {
        if let Some(k) = vs.varyings[..vs.nvar].iter().position(|v| v.location == loc) {
            vs.lane_words[k][c as usize & 3] = w;
        }
    }
    /* the viewport transform, before the position's store */
    vs.user = false;
    vs.exact_build = false;
    vs.user_end = vs.n;
    let scale = vs.load(Kind::Sysval(Sysval::ViewportScale))?;
    let offset = vs.load(Kind::Sysval(Sysval::ViewportOffset))?;
    vs.note(if matches!(p[3], Val::Const(_)) { Prod::ViewportConstW } else { Prod::ViewportW });
    /* a w that selects between constants none of which is below zero:
     * Mesa's range analysis takes a zero of either sign as zero, so `1/w`
     * is not negative and the clamp's `fmax` goes, and the w the
     * reciprocal reads is the +0.0 one (deqp_constop_nz_shared_vs's `w`
     * of `a_position * -0.0` or 1.0: `CSEL ... 0x3F800000, 0x0`, then
     * `FRCP`, `FMIN` alone) */
    let nonneg = |v: Val| matches!(v, Val::Const(k) if k == F32_NEG_ZERO || (k >> 31 == 0 && plain(k)));
    let pz = |v: Val| if v == Val::Const(F32_NEG_ZERO) { Val::Const(F32_ZERO) } else { v };
    /* a w of ±0.0: `frcp` is ±inf, which the clamp takes to ±2^15 only
     * when the whole position is a constant vector (the first
     * nir_opt_constant_folding folds the chain:
     * deqp_cfold2_zero_operand_rcp_inf). With a lane not constant
     * (`vec4(p, 0.0, 0.0)`) the w reaches `frcp` as a constant only after
     * copy propagation, and nir_opt_algebraic drops the clamp first: Mesa
     * stores w = +inf (pan_shc), not lowered. The constant vector is the
     * IR's: one store of a constant, not lanes the walk folded */
    let mut stores = m.instrs.iter().filter_map(|op| match op {
        IrOp::StoreOutput { slot: IoSlot::Position, src } => Some(src.val),
        _ => None,
    });
    let const_position = match (stores.next(), stores.next()) {
        (Some(v), None) => matches!(m.def(v), Some(IrOp::ConstF32(_))),
        _ => false,
    };
    if is_zero(p[3]) && !const_position {
        return Err(MaliError::ConstantFold);
    }
    let mut w = p[3];
    let mut clamp_low = true;
    if let Some((Alu::Bcsel, [c, a, b])) = vs_alu_of(&vs, w) {
        if nonneg(a) && nonneg(b) {
            if a == Val::Const(F32_NEG_ZERO) || b == Val::Const(F32_NEG_ZERO) {
                w = vs.alu(Alu::Bcsel, c, pz(a), pz(b))?;
            }
            clamp_low = false;
        }
    }
    let r = vs.alu(Alu::Frcp, w, Val::Undef, Val::Undef)?;
    let r = if clamp_low { vs.alu(Alu::Fmax, r, Val::Const(W_RECIP_MIN), Val::Undef)? } else { r };
    let wr = vs.alu(Alu::Fmin, r, Val::Const(W_RECIP_MAX), Val::Undef)?;
    let mut ndc = [Val::Undef; 3];
    for (c, d) in ndc.iter_mut().enumerate() {
        *d = vs.alu(Alu::Fmul, p[c], wr, Val::Undef)?;
    }
    let mut s = [Val::Undef; 3];
    for (c, d) in s.iter_mut().enumerate() {
        *d = vs.alu(Alu::Fmul, ndc[c], Val::Lane(scale, c as u8), Val::Undef)?;
    }
    let mut screen = [Val::Undef; 4];
    for c in 0..3 {
        screen[c] = vs.alu(Alu::Fadd, s[c], Val::Lane(offset, c as u8), Val::Undef)?;
    }
    screen[3] = wr;
    /* nir_lower_point_size (bifrost_nir.c: a minimum of 1.0) on the fp16
     * point size (pan_nir_collect_varyings: PSIZ is fp16), after the
     * viewport transform: the outputs are stored in slot order */
    let psiz = match point_size {
        /* the front end writes gl_PointSize as one float */
        Some(Val::Undef) => return Err(MaliError::Defect(Defect::IrIndex)),
        Some(x) => {
            let h = vs.alu(Alu::F2f16, x, Val::Undef, Val::Undef)?;
            Some(vs.alu_sized(Alu::Fmax, 16, h, Val::Const(F16_ONE), Val::Undef)?)
        }
        None => None,
    };
    /* pan_nir_lower_vs_outputs: the stores, at the end, the varyings in
     * the layout's order (measured: sel_v_color_uv_written_reversed) */
    let lea = vs.push(Kind::Lea { out: 0 }, [Val::Undef; 3])?;
    for (c, v) in screen.iter().enumerate() {
        store(&mut vs, 0, lea, c as u8, false, *v)?;
    }
    if let Some(x) = psiz {
        let lea = vs.push(Kind::Lea { out: 2 }, [Val::Undef; 3])?;
        store(&mut vs, 2, lea, 0, false, x)?;
    }
    if vs.masks[..vs.nvar].iter().any(|&m| m != 0) {
        /* a convergent varying promoted to flat (nir_opt_varyings.c:
         * 4964-5002, the compaction's `FS_VEC4_TYPE_FLAT` path): since
         * interpolation would have turned an infinity into a NaN, the
         * producer stores `ffma(x, 0.0, x)`, exact (`build_convert_inf_to_
         * nan`, :1111-1117), before the store of each lane, when the
         * fragment shader's use of the input preserves NaNs
         * (`uses_preserve_nans`, :1094-1108: a store, an `if`, a
         * NaN-preserving operation). The pair's fragment shader is not
         * known here; a colour stored or an `if` tested is the shape
         * measured (tools/mali/testdata/cube_vs), so the conversion is
         * made for every convergent lane. Exact: no algebraic rule folds
         * the `ffma` (the node is pushed, not built by [`Nir::alu`]). */
        /* one conversion of a value, whichever lanes store it
         * (`nir_opt_cse`; deqp_varylink_draw_single: one `FMA.f32 r0, r0^,
         * 0x0, r0^`, stored three times) */
        let mut converted = [(Val::Undef, Val::Undef); 4 * MAX_VARYINGS];
        let mut nconverted = 0;
        for k in 0..vs.nvar {
            let v = vs.varyings[k];
            let Some(lanes) = varyings.get_mut(v.location as usize).and_then(|l| l.as_mut()) else { continue };
            for (c, l) in lanes.iter_mut().enumerate().take(v.comps as usize) {
                let Val::Lane(n, _) = *l else { continue };
                if vs.masks[k] & (1 << c) == 0 || vs.reads_attribute(n) {
                    continue;
                }
                /* interpolated with its vector's other lanes (`divergent`),
                 * or a convergent lane in an interpolated vec4 ([`fill`]) */
                if (divergent | filled) & (1 << (v.location as usize * 4 + c)) != 0 {
                    continue;
                }
                if let Some(&(_, y)) = converted[..nconverted].iter().find(|x| x.0 == *l) {
                    *l = y;
                    continue;
                }
                /* a select of two constants that is an `if`'s phi
                 * ([`vs_join`]; `phis`): nir_opt_if's `opt_split_alu_of_phi`
                 * moves the `ffma` into the `if`'s sides, where it folds on
                 * the constants: a new select of the same constants in the
                 * `ffma`'s place (vsarith_188_predif: the 0.25 / 0.75 lane's
                 * `CSEL` after the other lanes' `FMA`s), the first one left
                 * to [`dce`]. GLSL's own `c ? 1.0 : 0.0` is a `bcsel` from
                 * the start and keeps its exact `ffma`
                 * (deqp_intval_uniapi_bool_initial_vs: `CSEL.u32.eq` then
                 * `FMA.f32 r0, r0^, 0x0, r0^`). */
                let phi = phis & (1 << (v.location as usize * 4 + c)) != 0;
                if let (true, Some((Alu::Bcsel, src @ [_, Val::Const(_), Val::Const(_)]))) = (phi, vs_alu_of(&vs, *l)) {
                    let f = NirNode { kind: Kind::Alu(Alu::Bcsel), src, bits: 32, width: 1 };
                    *l = Val::Lane(vs.push_node(f)?, 0);
                    continue;
                }
                vs.note(Prod::VaryingConvergent);
                let x = *l;
                let f = NirNode { kind: Kind::Alu(Alu::Ffma), src: [x, Val::Const(F32_ZERO), x], bits: 32, width: 1 };
                *l = Val::Lane(vs.push_node(f)?, 0);
                if let Some(e) = converted.get_mut(nconverted) {
                    *e = (x, *l);
                    nconverted += 1;
                }
            }
        }
        let lea = vs.push(Kind::Lea { out: 1 }, [Val::Undef; 3])?;
        /* in word order (deqp_varylink2_vec_uniform: the uniform lane 1
         * stored last, at word 3) */
        let mut order = [(0u8, 0u8, 0u8); 4 * MAX_VARYINGS];
        let mut norder = 0;
        for k in 0..vs.nvar {
            for c in (0..vs.varyings[k].comps).filter(|&c| vs.masks[k] & (1 << c) != 0) {
                *order.get_mut(norder).ok_or(MaliError::VaryingLocation)? = (vs.lane_words[k][c as usize], k as u8, c);
                norder += 1;
            }
        }
        order[..norder].sort_unstable();
        for &(word, k, c) in &order[..norder] {
            let v = vs.varyings[k as usize];
            let lanes = varyings[v.location as usize].ok_or(MaliError::Defect(Defect::IrIndex))?;
            /* the output's store is per 16-byte slot: a slot's first
             * word past offset 0 is its `iadd` (constant second) */
            store(&mut vs, 1, lea, word, word.is_multiple_of(4), lanes[c as usize])?;
        }
    }
    /* the values of the invariant outputs, exact ([`Nir::mark_exact`]) */
    if exact {
        let mut roots = [Val::Undef; 4 * MAX_VARYINGS + 5];
        let mut nroots = 0;
        let mut root = |v: Val| {
            if let Some(r) = roots.get_mut(nroots) {
                *r = v;
                nroots += 1;
            }
        };
        for o in m.outputs.iter().filter(|o| o.is_invariant()) {
            match o.kind {
                IoKind::Position => p.iter().for_each(|&v| root(v)),
                IoKind::PointSize => point_size.iter().for_each(|&v| root(v)),
                IoKind::Varying => {
                    varyings.get(o.location as usize).copied().flatten().iter().flatten().for_each(|&v| root(v))
                }
                _ => {}
            }
        }
        vs.mark_exact(&roots[..nroots]);
    }
    if laddered {
        vs_ladder_flatten(&mut vs, group_of, pass_of, ladder_scalar);
    }
    /* a [`vs_chain16`] shader's dead fp32 and widened nodes do not keep
     * its products from fusing (Mesa's `nir_opt_dce` runs before
     * `nir_opt_algebraic_late`); its two products of one value left
     * unfused are one two-lane product ([`vectorize_cprod16`]) */
    if vs.chain16 {
        dce(&mut vs, None);
    }
    fuse(&mut vs);
    late_rules(&mut vs);
    dce(&mut vs, None);
    if vs.chain16 {
        vectorize_cprod16(&mut vs);
    }
    /* each live look-up's descriptor index: its sampler's rank by binding
     * among the samplers the live look-ups read (`textures_used` after
     * DCE; a look-up no output reads binds nothing), the fragment's rule
     * (nir_fs.rs `layout`; vslookup_149_rank.expect.json: `u_s2` then
     * `u_s0` read are handles 0x20011801 and 0x20001800) */
    let mut read = 0u64;
    for k in 0..vs.len {
        if let Kind::VsTex { sampler, .. } = vs.nodes[vs.order[k] as usize].kind {
            read |= 1u64.checked_shl(u32::from(sampler)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
    }
    for k in 0..vs.len {
        if let Kind::VsTex { sampler, ref mut index, .. } = vs.nodes[vs.order[k] as usize].kind {
            *index = match vs_sampler_key(m, sampler) {
                /* a sampler in an array of structs: Mesa's location order */
                Some(key) => (0..64u8)
                    .filter(|&b| read & (1u64 << b) != 0)
                    .filter(|&b| vs_sampler_key(m, b).is_some_and(|k| k < key))
                    .count() as u8,
                None => (read & ((1u64 << sampler) - 1)).count_ones() as u8,
            };
        }
    }
    shrink(&mut vs, m)?;
    move_members16(&mut vs);
    opt_move(&mut vs, scratch)?;
    /* a fragment expression the link moved in (`nir_opt_varyings`) is
     * cloned before the link's own `nir_opt_move` run (bifrost_nir.c:889),
     * so the loads it reads move twice: two attribute loads that share it
     * as their first user swap at each run and keep their order
     * (deqp_mixprec3_hp2_sum's moved `in0 + in1`: `a_in0`'s `.v3` load,
     * then `a_in1`'s, then the `FADD.f32`) */
    if !moved.is_empty() {
        opt_move(&mut vs, scratch)?;
    }
    /* each compare stands before its first user (`nir_move_comparisons`,
     * bifrost_nir.c:375-381, run on every stage): a flattened `if`'s
     * before its first select (vsarith_188_predif's `FCMP_OR.f32.lt.m1`
     * after both sides' arithmetic), `vec4(lessThan(a, b))`'s each before
     * its lane's `CSEL.u32.eq` (deqp_intval_opvs_less_ivec4) */
    let _ = joined;
    /* `pan_nir_lower_bool_to_bitsize` makes the `i2i32` of a 16-bit
     * compare that a 32-bit `iand` reads right before that `iand`, where
     * the first run of `nir_move_comparisons` put the compare
     * (deqp_texmiscres_tv_rnd_2d_ivec: the texel compare's
     * `FCMP_OR.v2f16.lt.m1` and `S16_TO_S32` after the `ivecN ==` chain,
     * before the last `LSHIFT_AND.i32`); the compare then follows it */
    move_before_users_by(&mut vs, scratch, &|vs, id| {
        matches!(vs.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::I2i32), src: [Val::Lane(k, _), ..], .. }
            if matches!(vs.nodes[k as usize], NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, .. }))
            && vs
                .uses(id)
                .all(|(u, _)| matches!(vs.nodes[u as usize], NirNode { kind: Kind::Alu(Alu::Iand), bits: 32, .. }))
    })?;
    /* `move_all` has `nir_move_copies` too: a `vec2` of fp16 halves right
     * before the operation that reads it (deqp_intval_opvs_mul_ivec3_mediump:
     * each `MKVEC.v2i16` before its `FMA.v2f16`) */
    move_compares(&mut vs, scratch, true)?;
    /* an `inot` is a comparison to the pass too (`nir_alu_instr_is_comparison`,
     * nir.c:3313), and the pass runs twice on a vertex shader, before and
     * after `pan_nir_lower_bool_to_bitsize` (bifrost_nir.c:381 and the
     * link's run; measured on Mesa 26.2.1's per-pass NIR of
     * deqp_vsuarr_init_multi): the `inot` an `iand` reads beside a compare
     * ends up after that compare, `ior`, `ieq`, `inot`, `iand`
     * (`ICMP_OR.u32.eq.m1` then `LSHIFT_OR.i32 r2, 0x0, 0x0.b00, r2^.not`
     * before their `LSHIFT_AND.i32`) */
    /* an `inot` a 16-bit `iand` reads is read through the `i2i16` that
     * `pan_nir_lower_bool_to_bitsize` puts before the `iand`, so the second
     * run finds it before its user already, ahead of the compare beside it
     * (deqp_vsuniarr3_r99: `LSHIFT_OR.i32 r1, 0x0, 0x0.b00, u5.w1.not`, then
     * `FCMP_OR.v2f16`, then `LSHIFT_AND.v2i16`; [`vs_model_mask`] puts it
     * there) */
    move_before_users_by(&mut vs, scratch, &|vs, id| {
        matches!(vs.nodes[id as usize].kind, Kind::Alu(Alu::Inot))
            && !vs.uses(id).all(|(u, _)| vs.nodes[u as usize].bits == 16)
    })?;
    vs_mask_compares(&mut vs);
    Ok(vs)
}

/// `fs_assign_slot_groups` (nir_opt_varyings.c:5228-5290, documented at
/// :419-425) over the stored lanes in scalar slot order, `(location, lane,
/// convergent)`: the interpolated lanes take the first scalar slots in
/// their order, then the convergent ones fill the words left free in the
/// last interpolated vec4 (interpolated, stored as they are:
/// deqp_posvary_tex_uniform_w's uniform alpha), and those left over are
/// flat in vec4s of their own after them (`FMA x, 0, x`, `.src_flat32`;
/// deqp_posvary_flat_sep_kau_bs26's `e` at word 4 after a full vec4). With
/// no interpolated lane all are flat (varyconst_*). A convergent lane laid
/// out before an interpolated one moves after it (deqp_varylink2_vec_uniform's
/// `vec4(i + h, g, f, b)`: `g` at word 3; deqp_posvary_flat_sep_vec4_bs51's
/// uniform vec4 `a` at words 1-3 and its w flat at word 4, after the float
/// `b`). `words[i]` is lane `i`'s word. The convergent lanes left
/// interpolated, as `location * 4 + lane` bits; [`super::nir_fs`]'s `layout`
/// applies the same rule to the same lanes.
pub(super) fn fill(lanes: &[(u8, u8, bool)], words: &mut [u8]) -> Result<u64, MaliError> {
    let interp = lanes.iter().filter(|l| !l.2).count();
    let free = if interp == 0 { 0 } else { (4 - interp % 4) % 4 };
    let (mut i, mut c) = (0usize, 0usize);
    let mut filled = 0u64;
    for (k, l) in lanes.iter().enumerate() {
        let w = if l.2 {
            if c < free {
                filled |= 1 << (l.0 as u32 * 4 + l.1 as u32);
            }
            c += 1;
            interp + c - 1
        } else {
            i += 1;
            i - 1
        };
        *words.get_mut(k).ok_or(MaliError::VaryingLocation)? =
            u8::try_from(w).map_err(|_| MaliError::VaryingLocation)?;
    }
    Ok(filled)
}

/// The runs of one varying's components at consecutive words, `(byte
/// offset, components)`, in component order: one varying record each
/// ([`super::VaryingSlot`]; a varying of which a lane [`fill`] moved is in
/// more than one place). `words[c]` is component `c`'s word, None when it is
/// not stored.
pub(super) fn runs(words: [Option<u8>; 4]) -> ([(u16, u8); 4], usize) {
    let mut out = [(0u16, 0u8); 4];
    let mut n = 0;
    let mut last: Option<u8> = None;
    for (c, w) in words.iter().enumerate() {
        let Some(w) = *w else { continue };
        match last {
            Some(p) if n > 0 && w == p.wrapping_add(1) => out[n - 1].1 |= 1 << c,
            _ => {
                out[n] = (4 * u16::from(w), 1 << c);
                n += 1;
            }
        }
        last = Some(w);
    }
    (out, n)
}

/// Mesa's link keeps only the components the fragment shader reads
/// (`compact_varyings`, the fragment side's nir_fs.rs `layout`): each
/// component read, in layout order, takes the next scalar slot. Without
/// `reads` every component is stored where the layout puts it.
fn compact_layout(vs: &mut Nir<'_>, reads: Option<&[(u8, u8)]>) {
    let Some(reads) = reads else {
        for k in 0..vs.nvar {
            vs.masks[k] = (1 << vs.varyings[k].comps) - 1;
        }
        return;
    };
    let mut s = 0u16;
    for k in 0..vs.nvar {
        let v = &mut vs.varyings[k];
        let full = (1u8 << v.comps) - 1;
        let mask = reads.iter().find(|r| r.0 == v.location).map_or(0, |r| r.1 & full);
        vs.masks[k] = mask;
        v.offset = 4 * s;
        s += mask.count_ones() as u16;
    }
}

/// One word's store, after its address: `first` says the word is its
/// output's first (whose `iadd` keeps the constant second).
fn store(vs: &mut Nir<'_>, out: u8, lea: u16, word: u8, first: bool, data: Val) -> Result<(), MaliError> {
    let addr = if word == 0 {
        Val::Undef
    } else {
        Val::Lane(vs.push(Kind::Addr { out, word, swapped: first }, [Val::Lane(lea, 0), Val::Undef, Val::Undef])?, 0)
    };
    vs.push(Kind::Store { out, word }, [data, addr, Val::Undef])?;
    Ok(())
}

/// `bifrost_nir_lower_algebraic_late` (bifrost_nir_algebraic.py:31), after
/// the fusion (nir_opt_algebraic_late, bifrost_nir.c:338-358): a product
/// with 2.0 left is `fadd(a, a)`.
pub(super) fn late_rules(vs: &mut Nir<'_>) {
    for k in 0..vs.len {
        let x = vs.order[k] as usize;
        let nd = vs.nodes[x];
        let two = nd.src[..2].iter().position(|v| *v == Val::Const(F32_TWO));
        if let (Kind::Alu(Alu::Fmul), Some(k)) = (nd.kind, two) {
            let a = nd.src[1 - k];
            vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Fadd), src: [a, a, Val::Undef], ..nd };
            if x < vs.user_end {
                vs.note(Prod::FmulTwo);
            }
        }
    }
}

/// `bcsel(a, fadd(b, c), fadd(b, d))`, one of the sums used once, is
/// `fadd(b, bcsel(a, c, d))` (nir_opt_algebraic.py:4139-4143, a late rule:
/// "These kinds of sequences can occur after nir_opt_peephole_select").
/// Each `fadd` is matched both ways round, the first sum's order before
/// the second's (nir_search's commutative combinations: the second
/// expression's swap is the higher bit). The new select stands before the
/// `fadd`, which takes the old select's place. Measured:
/// fbload_predlive_fs_coord.stderr's `s = b - a` / `s = a + b`, `%18 =
/// bcsel_pan %17, %13 (fneg a), %3 (a)` then `%19 = fadd %5 (b), %18`.
pub(super) fn bcsel_fadd(vs: &mut Nir<'_>) -> Result<(), MaliError> {
    let mut k = 0;
    while k < vs.len {
        let x = vs.order[k] as usize;
        let nd = vs.nodes[x];
        k += 1;
        let (Kind::Alu(Alu::Bcsel), 32, 1) = (nd.kind, nd.bits, nd.width) else { continue };
        let sum = |vs: &Nir<'_>, v: Val| match v {
            Val::Lane(n, 0) => match vs.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::Fadd), src, bits: 32, width: 1 } => Some((n, [src[0], src[1]])),
                _ => None,
            },
            _ => None,
        };
        let (Some((t, ts)), Some((e, es))) = (sum(vs, nd.src[1]), sum(vs, nd.src[2])) else { continue };
        if vs.uses(t).count() != 1 && vs.uses(e).count() != 1 {
            continue;
        }
        let found = (0..4u8).find_map(|comb| {
            let (tb, tc) = if comb & 1 == 0 { (ts[0], ts[1]) } else { (ts[1], ts[0]) };
            let (eb, ed) = if comb & 2 == 0 { (es[0], es[1]) } else { (es[1], es[0]) };
            (tb == eb).then_some((tb, tc, ed))
        });
        let Some((b, c, d)) = found else { continue };
        let sel = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [nd.src[0], c, d], ..nd };
        let n = vs.insert_before(k - 1, sel)?;
        vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Fadd), src: [b, Val::Lane(n, 0), Val::Undef], ..nd };
        k += 1;
    }
    Ok(())
}

/// [`bcsel_fadd`] on the one-lane 16-bit nodes of a mediump shader's
/// flattened ladder (nir_fs.rs `guarded16`), as bifrost's late loop runs it
/// (bifrost_nir.c:335-344): each `nir_opt_algebraic_late` call walks the
/// instructions last first (nir_search.c:879-906) and tries a fired rule's
/// users again after the walk (`nir_algebraic_update_automaton`, :617-638,
/// the new instructions themselves not); a fired rule's new select stands
/// before the `fadd` that takes the old select's place (:687-714); the
/// first rule (the then side's sum used once) before the second, each
/// trying the commutative combinations in order. `is_used_once` counts
/// every use still in the program, a dead one's too, until the `nir_opt_dce`
/// after the call; the calls repeat while one makes progress. So a ladder
/// of `acc += u` sums peels one `fadd` a call down to the first that is
/// no sum (cflow_71_deadloop: `%10 = bcsel_pan %9, %3.y, %7` of `2 * u_k.y`
/// and `3 * u_k.y`, then `%11 = fadd %1.y, %10`, docs/notes/mali-control-flow.md).
pub(super) fn bcsel_fadd16(vs: &mut Nir<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    let sum = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(n, 0) => match vs.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::Fadd), src, bits: 16, width: 1 } => Some((n, [src[0], src[1]])),
            _ => None,
        },
        _ => None,
    };
    let work = scratch.alloc_filled(2 * MAX_NODES, 0u16).map_err(|_| MaliError::OutOfScratch)?;
    loop {
        let mut progress = false;
        let mut nw = 0;
        for k in (0..vs.len).rev() {
            work[nw] = vs.order[k];
            nw += 1;
        }
        let mut next = 0;
        while next < nw {
            let x = work[next] as usize;
            next += 1;
            let nd = vs.nodes[x];
            let (Kind::Alu(Alu::Bcsel), 16, 1) = (nd.kind, nd.bits, nd.width) else { continue };
            let Some(k) = vs.order[..vs.len].iter().position(|&id| id as usize == x) else { continue };
            let (Some((t, ts)), Some((e, es))) = (sum(vs, nd.src[1]), sum(vs, nd.src[2])) else { continue };
            let once = [vs.uses(t).count() == 1, vs.uses(e).count() == 1];
            let found = (0..2).filter(|&r| once[r]).find_map(|_| {
                (0..4u8).find_map(|comb| {
                    let (tb, tc) = if comb & 1 == 0 { (ts[0], ts[1]) } else { (ts[1], ts[0]) };
                    let (eb, ed) = if comb & 2 == 0 { (es[0], es[1]) } else { (es[1], es[0]) };
                    (tb == eb).then_some((tb, tc, ed))
                })
            });
            let Some((b, c, d)) = found else { continue };
            let sel = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [nd.src[0], c, d], ..nd };
            let n = vs.insert_before(k, sel)?;
            vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Fadd), src: [b, Val::Lane(n, 0), Val::Undef], ..nd };
            progress = true;
            for (id, _) in vs.uses(x as u16) {
                if nw == work.len() {
                    return Err(MaliError::TooManyValues);
                }
                work[nw] = id;
                nw += 1;
            }
        }
        if !progress {
            return Ok(());
        }
        dce(vs, None);
    }
}

/// `nir_opt_vectorize` of the one-word narrowings of mediump struct-member
/// words ([`vs_is_member32`]) once the block's loads are known
/// ([`select::UboLayout::vs`], its `nir_opt_load_store_vectorize` joins):
/// two `f2f16`s of words of one joined load, in one aligned word pair, in
/// one block, become one two-lane `f2f16` (`V2F32_TO_V2F16`, bi_vectorize_filter
/// gives `f2f16` width 2 before v11), the earlier one's word first, in the
/// earlier one's place; the later word's load moves before it
/// (deqp_unif2_arr_struct_array: `s[0].b[1].a` and `s[0].b[1].b[0].x`,
/// words 6 and 7 of one load). Then [`dce`].
///
/// A mediump matrix member's words are such narrowings too (the walk's
/// `LoadUniform` arm, `member_mat`), so a column pairs by the load pieces
/// alignment cuts and the vectorizer joins, not by column
/// (deqp_vsuniarr2_struct_mat4_arr's `m1[1]` from word 17: word 17 alone,
/// then 18-19, 20-21 across columns 0 and 1, ...). First the 16-bit `vec2`s
/// that rebuild each column's pairs from its narrowings stand together
/// ([`rebuild_together`]).
pub fn pair_narrowings(vs: &mut Nir<'_>, ubo: &select::UboLayout) -> Result<(), MaliError> {
    /* a `vec2` of two one-word narrowings of one matrix member's column:
     * the column's load */
    let rebuilt = |vs: &Nir<'_>, id: u16| -> Option<u16> {
        let NirNode {
            kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(a, 0), Val::Lane(b, 0), Val::Undef], bits: 16, ..
        } = vs.nodes[id as usize]
        else {
            return None;
        };
        let col = |x: u16| match vs.nodes[x as usize] {
            NirNode {
                kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(n, _), Val::Undef, Val::Undef], width: 1, ..
            } if vs.member_mat[n as usize / 64] & (1 << (n % 64)) != 0 => Some(n),
            _ => None,
        };
        col(a).filter(|&n| col(b) == Some(n))
    };
    rebuild_together(vs, &rebuilt);
    let word = |vs: &Nir<'_>, v: Val| -> Option<(u16, u16)> {
        let Val::Lane(n, c) = v else { return None };
        let NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. } = vs.nodes[n as usize] else { return None };
        Some((n, ubo.word(dword + u16::from(c))?))
    };
    let narrowing = |vs: &Nir<'_>, id: u16| -> Option<(u16, u16)> {
        match vs.nodes[id as usize] {
            NirNode { kind: Kind::Alu(Alu::F2f16), src: [v, Val::Undef, Val::Undef], bits: 16, width: 1 } => {
                word(vs, v)
            }
            _ => None,
        }
    };
    let mut gone = [0u64; MAX_NODES / 64];
    let is_gone = |g: &[u64; MAX_NODES / 64], n: u16| g[n as usize / 64] & (1 << (n % 64)) != 0;
    let mut k = 0;
    while k < vs.len {
        let a = vs.order[k];
        k += 1;
        let Some((_, wa)) = narrowing(vs, a).filter(|_| !is_gone(&gone, a)) else { continue };
        /* a load of its own holds a member's last words (deqp_intvalvs_fv_sia6:
         * `m1.yzw` of the last struct, `V2F32_TO_V2F16 r3, u11.w1, r3^` of
         * y and z and `FADD.f32 r4.h0, u12.w1, 0x0.neg` of w) */
        let Some(load) = ubo.vectorized(wa).or_else(|| ubo.load_of(wa).filter(|l| l.1 > 1)) else { continue };
        let pair = |w: u16| (w - load.0) / 2;
        let found = (k..vs.len).map(|j| vs.order[j]).find(|&b| {
            !is_gone(&gone, b)
                && vs.block[b as usize] == vs.block[a as usize]
                && narrowing(vs, b)
                    .is_some_and(|(_, wb)| wb != wa && wb >= load.0 && wb < load.0 + load.1 && pair(wb) == pair(wa))
        });
        let Some(b) = found else { continue };
        let Some((nb, _)) = narrowing(vs, b) else { continue };
        let (sa, sb) = (vs.nodes[a as usize].src[0], vs.nodes[b as usize].src[0]);
        vs.nodes[a as usize] = NirNode { kind: Kind::Alu(Alu::F2f16), src: [sa, sb, Val::Undef], bits: 16, width: 2 };
        for x in 0..vs.n {
            for s in vs.nodes[x].src.iter_mut() {
                match *s {
                    Val::Lane(n, 0) if n == b => *s = Val::Lane(a, 1),
                    Val::Pair(n, Swz::H00) if n == b => *s = Val::Pair(a, Swz::H11),
                    _ => {}
                }
            }
        }
        gone[b as usize / 64] |= 1 << (b % 64);
        /* the later word's load stands before the joined narrowing */
        let at = vs.order[..vs.len].iter().position(|&x| x == a);
        let lb = vs.order[..vs.len].iter().position(|&x| x == nb);
        if let (Some(at), Some(lb)) = (at, lb) {
            if lb > at {
                vs.order.copy_within(at..lb, at + 1);
                vs.order[at] = nb;
                k += 1;
            }
        }
    }
    /* a 16-bit `vec2` of one joined narrowing's lanes 0 and 1 is that
     * narrowing (`nir_copy_prop`): no `MKVEC` */
    for v in 0..vs.n {
        let NirNode {
            kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(a, 0), Val::Lane(b, 1), Val::Undef], bits: 16, ..
        } = vs.nodes[v]
        else {
            continue;
        };
        if a != b || vs.nodes[a as usize].kind != Kind::Alu(Alu::F2f16) || vs.nodes[a as usize].width != 2 {
            continue;
        }
        for x in 0..vs.n {
            for s in vs.nodes[x].src.iter_mut() {
                match *s {
                    Val::Lane(n, l) if n as usize == v => *s = Val::Lane(a, l),
                    Val::Pair(n, w) if n as usize == v => *s = Val::Pair(a, w),
                    _ => {}
                }
            }
        }
    }
    /* `nir_opt_vectorize` after the loads are joined: two scalar `fadd`s
     * of a constant that read the two lanes of one joined narrowing are
     * one two-lane `fadd`, where the later one stood
     * (deqp_intvalvs_fv_ais8: `compare_float(u_var.m2[1], ..)` and
     * `compare_float(u_var.m2[2], ..)`, two statements: `V2F32_TO_V2F16
     * r2, u8.w1, r2^`, `FADD_IMM.v2f16 r2, r2^, #0x48C9C7F6`) */
    let part = |vs: &Nir<'_>, id: u16| match vs.nodes[id as usize] {
        NirNode {
            kind: Kind::Alu(Alu::Fadd),
            src: [Val::Lane(a, l), Val::Const(k), Val::Undef],
            bits: 16,
            width: 1,
        } if k <= 0xffff
            && l < 2
            && vs.nodes[a as usize].width == 2
            && vs.nodes[a as usize].kind == Kind::Alu(Alu::F2f16)
            && vs_is_member16(vs, a) =>
        {
            Some((a, l, k))
        }
        _ => None,
    };
    let mut k = 0;
    while k < vs.len {
        let x = vs.order[k];
        k += 1;
        let Some((a, lx, kx)) = part(vs, x) else { continue };
        let found = (k..vs.len).find(|&j| {
            let y = vs.order[j];
            vs.block[y as usize] == vs.block[x as usize] && part(vs, y).is_some_and(|(b, ly, _)| b == a && ly != lx)
        });
        let Some(j) = found else { continue };
        let y = vs.order[j];
        let Some((_, _, ky)) = part(vs, y) else { continue };
        let (klo, khi) = if lx == 0 { (kx, ky) } else { (ky, kx) };
        vs.nodes[y as usize] = NirNode {
            kind: Kind::Alu(Alu::Fadd),
            src: [Val::Lane(a, 0), Val::Const(klo | (khi << 16)), Val::Undef],
            bits: 16,
            width: 2,
        };
        let ly = 1 - lx;
        for n in 0..vs.n {
            if n == usize::from(y) {
                continue;
            }
            for s in vs.nodes[n].src.iter_mut() {
                match *s {
                    Val::Lane(v, 0) if v == x => *s = Val::Lane(y, lx),
                    Val::Lane(v, 0) if v == y => *s = Val::Lane(y, ly),
                    Val::Pair(v, Swz::H00) if v == x || v == y => {
                        let l = if v == x { lx } else { ly };
                        *s = Val::Pair(y, if l == 0 { Swz::H00 } else { Swz::H11 });
                    }
                    _ => {}
                }
            }
        }
        /* what read the earlier one, and what reads that, stands after
         * the pair, in its order */
        let mut late = [0u64; MAX_NODES / 64];
        late[y as usize / 64] |= 1 << (y % 64);
        let mut to = j;
        let mut i = k;
        while i < to {
            let o = vs.order[i];
            let reads = vs.nodes[o as usize].src.iter().any(
                |s| matches!(*s, Val::Lane(v, _) | Val::Pair(v, _) if late[v as usize / 64] & (1 << (v % 64)) != 0),
            );
            if reads {
                late[o as usize / 64] |= 1 << (o % 64);
                vs.order[i..=to].rotate_left(1);
                to -= 1;
            } else {
                i += 1;
            }
        }
    }
    dce(vs, None);
    Ok(())
}

/// The late fusion, last instruction first (nir_search.c's worklist pops
/// the last instruction first).
pub(super) fn fuse(vs: &mut Nir<'_>) {
    for k in (0..vs.len).rev() {
        let x = vs.order[k] as usize;
        /* an exact `fadd` is not fused; the viewport transform, made after
         * the shader's own nodes, is not exact ([`Nir::exact`]) */
        if vs.nodes[x].kind != Kind::Alu(Alu::Fadd) || (vs.exact[x] && x < vs.user_end) {
            continue;
        }
        /* the rules in their list order (nir_opt_algebraic.py:3816-3820),
         * each trying the fadd's sources in order: `fadd(fmul(a, b), c)`,
         * then `fadd(fneg(fmul(a, b)), c)` -> `ffma(fneg(a), b, c)`. A
         * 16-bit vector of two lanes reads its product whole
         * ([`Val::Pair`] of both halves, nir_fs.rs `revector_coords`) */
        /* the fused node takes the product's width ([`NirNode`]'s `..fm`
         * below), so the product must be as wide as the fadd: a one-lane
         * fadd of one lane of a two-lane fp16 product stays an fadd. Fused,
         * it would be a two-lane ffma whose one-lane addend the selection
         * reads whole (nir_fs.rs `select_highp`, a `Lane` of a two-lane
         * value in a two-lane node is `.h01`): lane 0 of the sum would add
         * the addend's lane 0 instead of the lane it reads (a mat3 of
         * swizzled columns read in a mediump loop,
         * `indexing.matrix_subscript.mat3_static_write_dynamic_loop_read_fragment`:
         * `FMA.v2f16 r5, r1, 0x38000000.h11, r0` for `y + z * 0.5`) */
        let x_width = (vs.nodes[x].bits, vs.nodes[x].width);
        let whole = |vs: &Nir<'_>, v: Val| match v {
            Val::Lane(f, 0) | Val::Pair(f, Swz::H01) => {
                ((vs.nodes[f as usize].bits, vs.nodes[f as usize].width) == x_width).then_some(f)
            }
            _ => None,
        };
        /* an exact product is not fused into an inexact fadd either
         * (nir_search: no exact instruction in the matched tree;
         * deqp_cfold3_inv_highp_loop2's `v_unrelated` sums) */
        let product = |vs: &Nir<'_>, v: Val| match whole(vs, v) {
            Some(f)
                if vs.nodes[f as usize].kind == Kind::Alu(Alu::Fmul)
                    && vs.live_in_order(f)
                    && !(vs.exact[f as usize] && (f as usize) < vs.user_end) =>
            {
                vs.only_used_by_fadd(f).then_some(f)
            }
            _ => None,
        };
        let mut fused = false;
        for s in 0..2 {
            let Some(f) = product(vs, vs.nodes[x].src[s]) else { continue };
            let other = vs.nodes[x].src[1 - s];
            let fm = vs.nodes[f as usize];
            vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Ffma), src: [fm.src[0], fm.src[1], other], ..fm };
            if x < vs.user_end {
                vs.note(if matches!(other, Val::Const(_)) { Prod::FusedConstAddend } else { Prod::Fused });
            }
            fused = true;
            break;
        }
        if fused {
            continue;
        }
        for s in 0..2 {
            let Some(g) = whole(vs, vs.nodes[x].src[s]) else { continue };
            let gn = vs.nodes[g as usize];
            if gn.kind != Kind::Alu(Alu::Fneg) || !vs.live_in_order(g) || !vs.only_used_by_fadd(g) {
                continue;
            }
            let Some(f) = product(vs, gn.src[0]) else { continue };
            let other = vs.nodes[x].src[1 - s];
            let fm = vs.nodes[f as usize];
            /* `fneg` of a constant folds (`nir_opt_constant_folding` in the
             * late loop): femtovg filter_image's `fpos - 3.0 * dir`, the
             * constant -3.0 an `IADD_IMM #0xC0400000` beside a uniform; a
             * 16-bit node's constant is its fp16 halves by now (nir_fs.rs
             * `vectorize16`): the sign of each (cflow_148_texbranch's `0.5 -
             * 2.0 * u.w`, `FMA.v2f16 .., 0x40000000.neg.h11, ..` once the
             * constant lowering finds -2.0 as the table's 2.0 negated) */
            if let Val::Const(c) = fm.src[0] {
                let sign = match (fm.bits, fm.width) {
                    (32, _) => 1 << 31,
                    (_, 2) => 0x8000_8000,
                    _ => 0x8000,
                };
                vs.nodes[x] =
                    NirNode { kind: Kind::Alu(Alu::Ffma), src: [Val::Const(c ^ sign), fm.src[1], other], ..fm };
                if x < vs.user_end {
                    vs.note(Prod::FusedNegated);
                }
                break;
            }
            /* the new fneg stands where the fadd does */
            let Ok(n) = vs.insert_before(
                k,
                NirNode { kind: Kind::Alu(Alu::Fneg), src: [fm.src[0], Val::Undef, Val::Undef], ..fm },
            ) else {
                break;
            };
            vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Ffma), src: [Val::Lane(n, 0), fm.src[1], other], ..fm };
            if x < vs.user_end {
                vs.note(Prod::FusedNegated);
            }
            break;
        }
    }
}

/// The late reassociation of a sum into a negated fused dot product
/// (nir_opt_algebraic.py:4004-4005, "Things that look like DPH"; the
/// fragment stage only: Mesa's condition leaves out the vertex stage), after
/// [`fuse`], on fp32 lanes: `fadd(fneg(ffma(a, b, ffma(c, d, fmul(e, f)))),
/// g)` is `ffma(fneg(a), b, ffma(fneg(c), d, ffma(fneg(e), f, g)))`, a
/// commutative match on the fadd; the outer `ffma` and the `fmul` used once,
/// `g` not a constant, `e` and `f` neither a constant nor an `fsign`. The
/// terrain noise's `m - vec4(dot(x0, x0), ..)` (gm2_locals_noise,
/// docs/notes/mali-local-arrays.md section 7). The three rules before it in
/// Mesa's list (the sums without the fneg, :3998-4003) match no reference,
/// glmark2 or corpus shader and are not taken; none of them matches an fneg,
/// so this one's matches are Mesa's whatever the order.
pub(super) fn dot_addend(vs: &mut Nir<'_>) -> Result<(), MaliError> {
    let mut k = 0;
    while k < vs.len {
        let x = vs.order[k] as usize;
        let nd = vs.nodes[x];
        let matched = match nd {
            NirNode { kind: Kind::Alu(Alu::Fadd), bits: 32, width: 1, src } => (0..2).find_map(|s| {
                let g = src[1 - s];
                let chain = vs.negated_dot(src[s])?;
                (!matches!(g, Val::Const(_))).then_some((chain, g))
            }),
            _ => None,
        };
        let Some((chain, g)) = matched else {
            k += 1;
            continue;
        };
        /* the new chain, innermost first, before the fadd; each first factor
         * negated (a constant's sign flipped, as [`fuse`] does) */
        let mut acc = g;
        let mut at = k;
        for (j, &f) in chain.iter().rev().enumerate() {
            let fd = vs.nodes[f as usize];
            let a = match fd.src[0] {
                Val::Const(c) => Val::Const(c ^ F32_NEG_ZERO),
                a => {
                    let neg =
                        NirNode { kind: Kind::Alu(Alu::Fneg), src: [a, Val::Undef, Val::Undef], bits: 32, width: 1 };
                    let n = vs.insert_before(at, neg)?;
                    at += 1;
                    Val::Lane(n, 0)
                }
            };
            let node = NirNode { kind: Kind::Alu(Alu::Ffma), src: [a, fd.src[1], acc], bits: 32, width: 1 };
            if j + 1 == chain.len() {
                vs.nodes[x] = node;
            } else {
                acc = Val::Lane(vs.insert_before(at, node)?, 0);
                at += 1;
            }
        }
        if x < vs.user_end {
            vs.note(Prod::FusedNegated);
        }
        k = at + 1;
    }
    Ok(())
}

impl Nir<'_> {
    /// The `ffma`, `ffma` and `fmul` of [`dot_addend`]'s `fneg(ffma(a, b,
    /// ffma(c, d, fmul(e, f))))`, outermost first, when `p` is one.
    fn negated_dot(&self, p: Val) -> Option<[u16; 3]> {
        let fp32 = |v: Val, op: Alu| match v {
            Val::Lane(n, 0) => match self.nodes[n as usize] {
                NirNode { kind, bits: 32, width: 1, .. } if kind == Kind::Alu(op) && self.live_in_order(n) => Some(n),
                _ => None,
            },
            _ => None,
        };
        let once = |n: u16| self.uses(n).count() == 1;
        let neg = fp32(p, Alu::Fneg)?;
        let outer = fp32(self.nodes[neg as usize].src[0], Alu::Ffma).filter(|&n| once(n))?;
        let inner = fp32(self.nodes[outer as usize].src[2], Alu::Ffma)?;
        let mul = fp32(self.nodes[inner as usize].src[2], Alu::Fmul).filter(|&n| once(n))?;
        /* `is_not_const_and_not_fsign`: no `fsign` reaches this graph (the
         * GLSL front end's `sign` is a select) */
        if self.nodes[mul as usize].src[..2].iter().any(|s| matches!(s, Val::Const(_))) {
            return None;
        }
        Some([outer, inner, mul])
    }

    /// `is_only_used_by_fadd` (nir_search_helpers.h:594-613): every use an
    /// fadd, or an fneg whose own uses are.
    pub(super) fn only_used_by_fadd(&self, id: u16) -> bool {
        self.uses(id).all(|(u, _)| match self.nodes[u as usize].kind {
            Kind::Alu(Alu::Fadd) => true,
            Kind::Alu(Alu::Fneg) => self.only_used_by_fadd(u),
            _ => false,
        })
    }

    /// A node inserted into the order before position `k`; its id.
    pub(super) fn insert_before(&mut self, k: usize, nd: NirNode) -> Result<u16, MaliError> {
        if self.n >= MAX_NODES {
            return Err(MaliError::TooManyValues);
        }
        let id = self.n as u16;
        self.nodes[self.n] = nd;
        self.block[self.n] = self.block[self.order[k] as usize];
        self.n += 1;
        self.order.copy_within(k..self.len, k + 1);
        self.order[k] = id;
        self.len += 1;
        Ok(id)
    }

    fn live_in_order(&self, id: u16) -> bool {
        self.order[..self.len].contains(&id)
    }
}

/// The two 32-bit compares of a lane write's mask `vec2`
/// ([`vs_pair_bcsel16`]) into a vec3 or vec4 right before it, the higher
/// lane's first, as Mesa's NIR has them (deqp_vsloop4_idx_vec3_dl_direct:
/// `ieq_pan %12, 1`, then `ieq_pan %12, 0`, their `i2i16`s, `vec2 %17,
/// %18`; _vec4_dl_static: `ieq 1`, `ieq 0`, then `ieq 3`, `ieq 2`). A
/// vec2's stay lower lane first (_vec2_dl_static: `ieq 0`, `ieq 1`): the
/// write is a vec3 or vec4 when another lane's equality compare of the same
/// index stands in the program. A compare another node reads stays where
/// it is.
fn vs_mask_compares(vs: &mut Nir<'_>) {
    let mut k = 0;
    while k < vs.len {
        let id = vs.order[k];
        let nd = vs.nodes[id as usize];
        k += 1;
        let (Val::Lane(lo, 0), Val::Lane(hi, 0)) = (nd.src[0], nd.src[1]) else { continue };
        if nd.kind != Kind::Alu(Alu::Vec2)
            || nd.bits != 16
            || lo == hi
            || !vs_is_icmp32(vs, nd.src[0])
            || !vs_is_icmp32(vs, nd.src[1])
            || [lo, hi].iter().any(|&c| vs.uses(c).any(|(u, _)| u != id))
        {
            continue;
        }
        let index = vs.nodes[lo as usize].src[0];
        let wide = vs.order[..vs.len].iter().any(|&o| {
            o != lo
                && o != hi
                && vs_is_icmp32(vs, Val::Lane(o, 0))
                && matches!(vs.nodes[o as usize], NirNode { kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)), src: [i, Val::Const(_), _], .. } if i == index)
        });
        if !wide {
            continue;
        }
        let at = |vs: &Nir<'_>, c: u16| vs.order[..vs.len].iter().position(|&o| o == c);
        let (Some(pl), Some(ph)) = (at(vs, lo), at(vs, hi)) else { continue };
        /* the nodes from the earlier compare to the `vec2`, the two
         * compares taken out and put last, `hi` first */
        let start = pl.min(ph);
        let end = k - 1;
        let mut w = start;
        for q in start..end {
            let o = vs.order[q];
            if o != lo && o != hi {
                vs.order[w] = o;
                w += 1;
            }
        }
        vs.order[w] = hi;
        vs.order[w + 1] = lo;
    }
}

/// `nir_opt_dce`: what no store needs leaves the order. With `only` the
/// stores of one IDVS variant are the roots (bifrost_compile.c:4374-4399):
/// 0 the position's and the point size's, 1 the varyings'; `live` says
/// what stays.
pub fn dce(vs: &mut Nir<'_>, only: Option<u8>) {
    for l in vs.live.iter_mut() {
        *l = false;
    }
    /* an `if`'s condition is read by the `if` (`nir_if::condition` is a
     * use), so it lives as long as the region does */
    for r in vs.ifs[..vs.nifs].iter().filter(|r| r.live) {
        if let Val::Lane(c, _) = r.cond {
            vs.live[c as usize] = true;
        }
    }
    /* in reverse order, again while a loop header's phi made a node of the
     * body (later in the order) live */
    let mut progress = true;
    while progress {
        progress = false;
        for k in (0..vs.len).rev() {
            let id = vs.order[k] as usize;
            let nd = vs.nodes[id];
            let root = match nd.kind {
                Kind::Store { out, .. } | Kind::Lea { out } | Kind::Addr { out, .. } => {
                    only.is_none_or(|o| o == out || (o == 0 && out == 2))
                }
                /* a side effect (`nir_instr_is_dead`: an intrinsic that
                 * cannot be eliminated) */
                Kind::Discard => true,
                _ => false,
            };
            if !(root || vs.live[id]) {
                continue;
            }
            vs.live[id] = true;
            for v in nd.src {
                if let Val::Lane(n, _) | Val::Pair(n, _) = v {
                    if nd.kind == Kind::Phi && !vs.live[n as usize] {
                        progress |= vs.order[k + 1..vs.len].contains(&n);
                    }
                    vs.live[n as usize] = true;
                }
            }
        }
    }
    if only.is_none() {
        let mut j = 0;
        for k in 0..vs.len {
            if vs.live[vs.order[k] as usize] {
                vs.order[j] = vs.order[k];
                j += 1;
            }
        }
        vs.len = j;
    }
}

/// [`dce`] of IDVS variant `out` of a vertex shader with kept loops
/// ([`vs_kept_begin`]): whether the variant keeps them. A loop none of the
/// variant's stores needs (no node of its body, header phi included, is
/// live without the head test's `if`) is dead whole, its `if` with it
/// (`nir_opt_dead_cf`): the variant is one block (gm2_intloop_uniform_vs's
/// varying program, where the loop feeds only the position). A variant
/// that needs one loop and not another has no reference.
pub fn variant_dce(vs: &mut Nir<'_>, out: u8) -> Result<bool, MaliError> {
    /* a [`VsLadder`]'s kept `if`s: the variant keeps them when it needs a
     * node of theirs (a side's or a join's phi); else it is one block, the
     * `if`s dead (`nir_opt_dead_cf`; the position program of
     * deqp_res_runtime_index_vec2_dyn_vs) */
    if vs.nloops == 0 && vs.live_ifs().next().is_some() {
        let saved = vs.ifs;
        for r in vs.ifs[..vs.nifs].iter_mut() {
            r.live = false;
        }
        dce(vs, Some(out));
        vs.ifs = saved;
        let needed = vs.live_ifs().any(|r| {
            vs.order[..vs.len].iter().any(|&id| {
                let b = vs.block[id as usize];
                vs.live[id as usize] && (vs.inside(r, b) || (b == r.after && vs.nodes[id as usize].kind == Kind::Phi))
            })
        });
        if !needed {
            for r in vs.ifs[..vs.nifs].iter_mut() {
                r.live = false;
            }
            dce(vs, Some(out));
            vs.ifs = saved;
            return Ok(false);
        }
        dce(vs, Some(out));
        return Ok(true);
    }
    if vs.nloops == 0 {
        dce(vs, Some(out));
        return Ok(false);
    }
    let saved = vs.ifs;
    for r in vs.ifs[..vs.nifs].iter_mut() {
        r.live = false;
    }
    dce(vs, Some(out));
    vs.ifs = saved;
    let mut kept = 0;
    for r in &vs.loops[..vs.nloops] {
        let inside = |b: u8| b >= r.header && b <= r.latch;
        if vs.order[..vs.len].iter().any(|&id| vs.live[id as usize] && inside(vs.block[id as usize])) {
            kept += 1;
        }
    }
    if kept == 0 {
        return Ok(false);
    }
    if kept != vs.nloops {
        return Err(MaliError::LoopVertex);
    }
    dce(vs, Some(out));
    Ok(true)
}

/// `nir_opt_shrink_vectors` for the loads: the lanes up to the highest one
/// read.
fn shrink(vs: &mut Nir<'_>, m: &Module<'_>) -> Result<(), MaliError> {
    /* a two-lane 16-bit product by a constant of another such product or
     * of an attribute's narrowed pair ([`vs_fmul16_input`]) whose high lane
     * nothing reads is the product of the low lane alone (`FMA.v2f16 r3,
     * r3^.h00, u3.w0, 0x0.neg`): a chain's last products once only its low
     * lane is read (deqp_loops2_vs_inv_lowp_loop_1: `value *= 1.1` six
     * times, `v_unrelated = value` in the third pass and `value.xyz` after
     * the loop: the z, w pair's last three products). Last first, so that
     * a shrunk product frees the high lane of the one it reads */
    for k in (0..vs.len).rev() {
        let id = vs.order[k];
        let NirNode { kind: Kind::Alu(Alu::Fmul), src: [Val::Lane(x, 0), c @ Val::Const(_), _], bits: 16, width: 2 } =
            vs.nodes[id as usize]
        else {
            continue;
        };
        let chain = match vs.nodes[x as usize] {
            NirNode { kind: Kind::Alu(Alu::Fmul), src: [_, Val::Const(_), _], bits: 16, width: 2 } => true,
            NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(n, _), ..], bits: 16, width: 2 } => {
                matches!(vs.nodes[n as usize].kind, Kind::Input { .. })
            }
            _ => false,
        };
        let high = vs.uses(id).any(|(u, s)| {
            let un = vs.nodes[u as usize];
            match un.src[s] {
                Val::Lane(_, 0) => un.bits == 16 && un.width == 2 && matches!(un.kind, Kind::Alu(_)),
                Val::Pair(_, Swz::H00) => false,
                _ => true,
            }
        });
        if chain && !high && vs.uses(id).next().is_some() {
            vs.nodes[id as usize].width = 1;
            vs.nodes[id as usize].src = [Val::Lane(x, 0), c, Val::Undef];
        }
    }
    for k in 0..vs.len {
        let id = vs.order[k];
        let mut top = 0u8;
        let input = matches!(vs.nodes[id as usize].kind, Kind::Input { .. });
        for (u, s) in vs.uses(id) {
            let un = vs.nodes[u as usize];
            match un.src[s] {
                /* an attribute lane narrowed alone is lane `c` of the
                 * `f2fmp` of the whole vector's aligned pair, shrunk only
                 * after the load was (deqp_posvary_fract_mediump_vec3:
                 * `a_in0.zxy` narrowed, `FADD.f32 r1.h0, r2^` of z, the
                 * load `.v4`) */
                Val::Lane(_, c)
                    if input
                        && un.kind == Kind::Alu(Alu::F2f16)
                        && un.bits == 16
                        && un.width == 1
                        && un.src[2] != SCALAR_F2F16 =>
                {
                    top = top.max((c | 1) + 1)
                }
                Val::Lane(_, c) => top = top.max(c + 1),
                /* a 16-bit node's first word ([`vs_pair16`]) */
                Val::Pair(_, Swz::H00) => top = top.max(1),
                Val::Pair(..) => top = top.max(2),
                _ => {}
            }
        }
        let nd = &mut vs.nodes[id as usize];
        match nd.kind {
            Kind::Input { loc, comps } => {
                nd.kind = Kind::Input { loc, comps: top.min(comps) };
                vs.prods |= 1 << Prod::AttrLane as u32;
            }
            Kind::Uniform { dword, comps } => {
                let (u, total) = uniform_of_stage(m, dword, true)?;
                let p = match total {
                    _ if matrix_cols(u.gl_type).is_some() => Prod::UniformMat4Column,
                    _ if u.array_len > 1 => Prod::UniformVec4,
                    1 => Prod::UniformFloat,
                    2 => Prod::UniformVec2,
                    3 => Prod::UniformVec3,
                    4 => Prod::UniformVec4,
                    _ => Prod::UniformMat4Column,
                };
                vs.prods |= 1 << p as u32;
                if top < comps {
                    vs.prods |= 1 << Prod::UniformShrunk as u32;
                }
                vs.nodes[id as usize].kind = Kind::Uniform { dword, comps: top };
            }
            _ => {}
        }
    }
    Ok(())
}

/// The 16-bit `vec2`s that rebuild one mediump matrix member's column
/// from its one-word narrowings (`group` names the column's load,
/// [`vs_member_lane16`]) stand together, in their order, right before the
/// first reader of any of them in their block: lower_precision's `f2fmp`
/// of the whole column is one 16-bit vector whose pairs the back end
/// cuts into `MKVEC.v2i16`s where the vector stood
/// (deqp_vsuniarr2_struct_mat4_arr: a column's two `MKVEC.v2i16` before
/// its two `FMAX.v2f16`).
fn rebuild_together(vs: &mut Nir<'_>, group: &dyn Fn(&Nir<'_>, u16) -> Option<u16>) {
    let reads = |vs: &Nir<'_>, u: u16, id: u16| {
        let nd = vs.nodes[u as usize];
        nd.src[..nd.arity()].iter().any(|v| matches!(*v, Val::Lane(n, _) | Val::Pair(n, _) if n == id))
    };
    let pos = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    let mut done = [u16::MAX; 64];
    let mut nd = 0;
    let mut k = 0;
    while k < vs.len {
        let Some(col) = group(vs, vs.order[k]) else {
            k += 1;
            continue;
        };
        if done[..nd].contains(&col) || nd == done.len() {
            k += 1;
            continue;
        }
        done[nd] = col;
        nd += 1;
        let block = vs.block[vs.order[k] as usize];
        /* a column's pairs: two for a mat4's, one for a mat2's */
        let mut members = [0u16; 4];
        let mut nm = 0;
        for j in k..vs.len {
            let id = vs.order[j];
            if group(vs, id) == Some(col) && vs.block[id as usize] == block && nm < members.len() {
                members[nm] = id;
                nm += 1;
            }
        }
        let members = &members[..nm];
        let first = (k + 1..vs.len)
            .find(|&j| group(vs, vs.order[j]) != Some(col) && members.iter().any(|&g| reads(vs, vs.order[j], g)));
        let Some(f) = first.filter(|&f| vs.block[vs.order[f] as usize] == block) else {
            k += 1;
            continue;
        };
        /* every member's sources stand before the reader */
        let ready = members.iter().all(|&g| {
            let nd = vs.nodes[g as usize];
            nd.src[..nd.arity()].iter().all(|v| match *v {
                Val::Lane(n, _) | Val::Pair(n, _) => pos(vs, n).is_none_or(|p| p < f),
                _ => true,
            })
        });
        if !ready {
            k += 1;
            continue;
        }
        /* each member, in order, taken out and put right before the reader */
        let reader = vs.order[f];
        for &g in members {
            let (Some(p), Some(_)) = (pos(vs, g), pos(vs, reader)) else { continue };
            vs.order.copy_within(p + 1..vs.len, p);
            let r = pos(vs, reader).unwrap_or(vs.len - 1);
            vs.order.copy_within(r..vs.len - 1, r + 1);
            vs.order[r] = g;
        }
        k += 1;
    }
}

/// `nir_opt_move_block` (nir_opt_move.c:46-118) over the one block: walked
/// backwards, each movable instruction is inserted before its first user;
/// an instruction already just before that user stays and keeps its own
/// index, so a later one that shares the user goes after it.
/// The narrowings of a mediump matrix member's column ([`vs_is_member16`])
/// stand together right before the first reader of any of them in their
/// block: lower_precision puts one `f2fmp` of the column where the mediump
/// operation reads the member, not where the walk loads it, and
/// `nir_lower_alu_width` cuts it into its pairs in place
/// (deqp_vsuniarr_unused_mat2: a column's two `V2F32_TO_V2F16` before its
/// two `FADD_IMM.v2f16`, column 0 first).
fn move_members16(vs: &mut Nir<'_>) {
    let column = |vs: &Nir<'_>, id: u16| match vs.nodes[id as usize].src[0] {
        Val::Lane(n, _) if vs_is_member16(vs, id) => Some(n),
        _ => None,
    };
    let reads = |vs: &Nir<'_>, u: u16, id: u16| {
        let nd = vs.nodes[u as usize];
        nd.src[..nd.arity()].iter().any(|v| matches!(*v, Val::Lane(n, _) | Val::Pair(n, _) if n == id))
    };
    /* each column once, in the order its first narrowing stands */
    let mut done = [u16::MAX; 64];
    let mut nd = 0;
    let mut k = 0;
    while k < vs.len {
        let Some(col) = column(vs, vs.order[k]) else {
            k += 1;
            continue;
        };
        if done[..nd].contains(&col) || nd == done.len() {
            k += 1;
            continue;
        }
        done[nd] = col;
        nd += 1;
        let group = |vs: &Nir<'_>, j: usize| column(vs, vs.order[j]) == Some(col);
        let block = vs.block[vs.order[k] as usize];
        /* the first reader of any narrowing of this column */
        let first = (k + 1..vs.len)
            .find(|&j| !group(vs, j) && (k..j).any(|g| group(vs, g) && reads(vs, vs.order[j], vs.order[g])));
        let Some(f) = first.filter(|&f| vs.block[vs.order[f] as usize] == block) else {
            k += 1;
            continue;
        };
        /* the group's members before `f`, kept in their order, then the
         * rest of the nodes before `f` */
        let mut moved = [0u16; 8];
        let mut nm = 0;
        let mut w = k;
        for j in k..f {
            let id = vs.order[j];
            if group(vs, j) && nm < moved.len() {
                moved[nm] = id;
                nm += 1;
            } else {
                vs.order[w] = id;
                w += 1;
            }
        }
        vs.order[w..f].copy_from_slice(&moved[..nm]);
        /* `k` holds the next node now (or this group, when nothing stood
         * between it and its reader) */
    }
}

fn opt_move(vs: &mut Nir<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    move_before_users(vs, scratch, Kind::movable)
}

/// [`opt_move`] of the comparisons (`nir_move_comparisons`,
/// bifrost_nir.c:375-381; nir_opt_sink.c:94-95) over a mediump shader's
/// flattened ladder, one block (nir_fs.rs `guarded16`): each compare stands
/// right before the first select that reads it, so the passes' compares
/// come innermost first (cflow_71_deadloop.expect.json: `FCMP_OR.v2f16.ge`
/// of pass 7 before its `MUX.v2i16`, the constants pushed in that order,
/// `u3.w0` = (7.0, 7.0), `u3.w1` = (6.0, 6.0), `u4.w0` = (4.0, 5.0)).
/// An integer compare moves the same way (`nir_alu_instr_is_comparison`,
/// nir.c:3292-3314: `ilt`, `ult`, `ige`, `uge`, `ieq`, `ine` beside the
/// float ones): deqp_intval_reslib_bvec_fs's `bvec3 == bvec3`, each
/// `ICMP_OR.v2u16` right before the `LSHIFT_AND.v2i16` that reads it, and
/// the `FCMP_OR.v2f16` of the pair before the first of those.
/// A `b2i32` is a copy to the pass (nir_opt_sink.c:72, `nir_move_copies`)
/// and moves the same way (deqp_intval_reslib_mixed_fs's `CSEL.u32.eq` right
/// before the compare that reads it); so is a `vec2` of fp16 halves, moved
/// with `copies` (deqp_intval_opfs_sub_assign_ivec2_lowp's `MKVEC.v2i16`
/// right before the `FMA.v2f16` that reads it).
///
/// Mesa runs the pass twice on a fragment shader: at the link
/// (bifrost_nir.c:889-890, on the linker's NIR) and at the compile (:380-381,
/// after the bool lowering). Two compares that share a first user swap at
/// each run (the later one is already in place and keeps its index, the
/// earlier lands between), so the final order is the original one
/// (deqp_intval_opfs_logical_xor's two `FCMP_OR.v2f16` before the
/// `LSHIFT_XOR`, measured on Mesa 26.2.1's per-pass NIR with
/// `NIR_DEBUG=print_fs`); a caller that models both runs calls this twice.
pub(super) fn move_compares(vs: &mut Nir<'_>, scratch: &Arena<'_>, copies: bool) -> Result<(), MaliError> {
    /* `uge_pan` / `ult_pan` are comparisons too (nir.c:3292-3314):
     * `nir_lower_idiv`'s two `ICMP_OR.u32.ge` each right before the `CSEL`
     * that reads it (deqp_intval_opvs_div_ivec2_highp) */
    if copies {
        move_before_users(vs, scratch, |k| {
            matches!(k, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::B2i | Alu::Vec2))
        })
    } else {
        move_before_users(vs, scratch, |k| {
            matches!(k, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::B2i))
        })
    }
}

/// [`move_compares`]'s second run, the compile's (bifrost_nir.c:380-381),
/// after `pan_nir_lower_bool_to_bitsize`: a 32-bit compare that a 16-bit
/// mask operation reads second is read through the `i2i16` that pass puts
/// right before the operation (`make_sources_canonical`, the first
/// source's width), not a comparison, so the compare's first user is no
/// comparison's and it keeps its place, while the 16-bit compares sink to
/// the operation (deqp_fsintres_vcomb_int_bool_bvec2: `ICMP_OR.u32.eq.m1`
/// of `bvec2(int, ..).x`, then `FCMP_OR.v2f16.ne.m1` and `ICMP_OR.v2u16.eq
/// .m1` of `.y`, then `LSHIFT_AND.v2i16`).
pub(super) fn move_compares_late(vs: &mut Nir<'_>, scratch: &Arena<'_>, copies: bool) -> Result<(), MaliError> {
    move_before_users_by(vs, scratch, &|vs, id| {
        let nd = vs.nodes[id as usize];
        let kind = match nd.kind {
            Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::B2i) => true,
            Kind::Alu(Alu::Vec2) => copies,
            _ => false,
        };
        let narrowed = nd.bits == 32
            && matches!(nd.kind, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_)))
            && vs.uses(id).next().is_some()
            && vs.uses(id).all(|(u, _)| {
                let r = vs.nodes[u as usize];
                matches!(r.kind, Kind::Alu(Alu::Iand | Alu::Ior | Alu::Ixor))
                    && r.bits == 16
                    && r.src[1] == Val::Lane(id, 0)
                    && r.src[0] != Val::Lane(id, 0)
            });
        kind && !narrowed
    })
}

/// `nir_opt_move_block` of the instructions `movable` takes ([`opt_move`]).
fn move_before_users(vs: &mut Nir<'_>, scratch: &Arena<'_>, movable: fn(Kind) -> bool) -> Result<(), MaliError> {
    move_before_users_by(vs, scratch, &|vs, id| movable(vs.nodes[id as usize].kind))
}

/// [`move_before_users`] of the nodes `movable` takes by more than their
/// kind.
fn move_before_users_by(
    vs: &mut Nir<'_>,
    scratch: &Arena<'_>,
    movable: &dyn Fn(&Nir<'_>, u16) -> bool,
) -> Result<(), MaliError> {
    let index = scratch.alloc_filled(MAX_NODES, 0u32).map_err(|_| MaliError::OutOfScratch)?;
    let mut next = 1u32;
    let mut pos = vs.len;
    while pos > 0 {
        pos -= 1;
        let id = vs.order[pos];
        index[id as usize] = next;
        next += 1;
        if !movable(vs, id) {
            continue;
        }
        /* the first user: the user with the largest index. A loop
         * header's phi is no user here: it stands before the latch value
         * it reads (`nir_opt_move` moves within a block, and skips a phi;
         * deqp_loops_vs_for_uni's `MKVEC.v2i16` of the latch) */
        let mut first: Option<usize> = None;
        for (u, _) in vs.uses(id) {
            if vs.nodes[u as usize].kind == Kind::Phi {
                continue;
            }
            let at = vs.order[..vs.len].iter().position(|&x| x == u).ok_or(MaliError::Defect(Defect::IrIndex))?;
            if first.is_none_or(|f| index[u as usize] > index[vs.order[f] as usize]) {
                first = Some(at);
            }
        }
        let Some(mut f) = first else { continue };
        let fi = index[vs.order[f] as usize];
        while f > 0 && index[vs.order[f - 1] as usize] == fi && vs.order[f - 1] != id {
            f -= 1;
        }
        if f > 0 && vs.order[f - 1] == id {
            /* already before its user: it keeps its own index
             * (nir_opt_move.c:91-92, `continue` before the index is taken),
             * so an earlier instruction with the same user lands between it
             * and the user */
            continue;
        }
        /* remove from `pos`, insert before `f` (f > pos) */
        vs.order.copy_within(pos + 1..f, pos);
        vs.order[f - 1] = id;
        index[id as usize] = fi;
        if matches!(vs.nodes[id as usize].kind, Kind::Input { .. }) {
            let k = f - 1;
            if k > 0 && matches!(vs.nodes[vs.order[k - 1] as usize].kind, Kind::Input { .. }) {
                vs.note(Prod::SharedFirstUse);
            }
        }
    }
    Ok(())
}
