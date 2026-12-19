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
//! The vertex walk's limits, the node kinds ([`Kind`]), the control-flow
//! regions and the products ([`Prod`]).

use super::*;

/// The instructions one vertex shader may hold here (the fragment walk's
/// too). The largest measured, femtovg's filter_image (24 unrolled
/// passes), takes 1153; fill_color with 256 offset arms (case 194's
/// offarm256) 611 (docs/notes/mali-int-and-size.md); glmark2 terrain fs
/// 1637's fragment walk 1805, one node per lane of its scalarised fp16
/// operations (docs/notes/mali-fs-arith.md 5.8). The walk's own tables of
/// this many entries are in the scratch arena (`Nir::new`), its bitsets
/// too, so the cap does not move the deepest stack of a compile
/// (tests/mali_locals.rs); 5.8 names the passes' tables still on the
/// stack, which grow with it off that path.
pub const MAX_NODES: usize = 2048;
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
    /// preloads in r59 ([`super::super::ra::POSITION_XY`]), a 16-bit vec2, x in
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
    pub(super) const fn movable(self) -> bool {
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
