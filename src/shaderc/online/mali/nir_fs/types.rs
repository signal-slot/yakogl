// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment walk's limits and the texture look-up and size-query
//! records.

use super::*;

/// A pair node's index ([`P::Op`], the node fields of [`Leaf`], the
/// graph's caches and the selection's events): wide enough for any
/// [`MAX_PAIR_NODES`].
pub(super) type NodeIx = u16;

/// The vectorised operations and operands of the colour (case 166's
/// sixteen look-ups and their sums take 126, unitype_166c; glmark2 ideas fs
/// 1aca more than 255). Not what [`NodeIx`] names: the graph's per-node
/// tables ([`Pairs`], [`select`]'s) are on the compile's stack, about 60
/// bytes a node. At 1024 no reference pair's deepest stack moves
/// (tests/mali_locals.rs's survey); at 1536 most do, gm2_ideas_3 by 20 KiB.
pub const MAX_PAIR_NODES: usize = 1024;
const _: () = assert!(MAX_PAIR_NODES <= NodeIx::MAX as usize + 1);

/// The selects of inlined calls' return slots one shader keeps the record
/// of ([`Fs::retsel`]): three levels of three lanes, c565's, and room for
/// two more such calls. A select past them is not recorded and keeps its
/// refusal.
pub(super) const MAX_RET_SELECTS: usize = 32;

/// The `demote_if`s one shader may hold ([`Fs::discard`]).
pub const MAX_DISCARDS: usize = 8;
/// The dot products with a negated lane a fragment shader may hold
/// ([`Fs::neg_dots`]).
pub(super) const MAX_NEG_DOTS: usize = 8;

/// The colour outputs a shader may write, one a render target
/// (`BIR_FAU_BLEND_0 ... + 7`, va_pack.c:100-101).
pub const MAX_TARGETS: usize = 8;

/// The run-time indexed uniform reads one shader may make ([`Fs::ubo_idx`]).
pub const MAX_UBO_READS: usize = 8;

/// The products of compare selects one shader keeps the chain of
/// ([`Fs::cmp_product`]); a product past them folds its masks in source
/// order.
pub(super) const MAX_CMP_CHAIN: usize = 64;
/// The select chains one shader keeps the leaves of ([`Fs::chain_fold`]) and
/// the leaves of one (the elements of a uniform array dEQP compares one
/// after the other).
pub(super) const MAX_SEL_CHAIN: usize = 4;
pub(super) const MAX_SEL_LEAVES: usize = 9;
/// The links of a chain of uniform array elements ([`Fs::chain_mask`]'s
/// kinds 0 to 4): past five Mesa's tree is another, not modelled.
pub(super) const MAX_ARRAY_LEAVES: usize = 5;
/// [`Fs::chain_leaf`]'s kinds of a struct member's link ([`Fs::narrowed_link`]).
pub(super) const LINK_FLOAT: u8 = 5;
pub(super) const LINK_VEC4: u8 = 6;
pub(super) const LINK_MAT2: u8 = 7;
pub(super) const LINK_MAT4: u8 = 8;
pub(super) const LINK_VEC2: u8 = 9;
/// [`Fs::chain_leaf`]'s kind of an element of a plain `mat4` array checked
/// against constants other than 0.0 (kind 4 is the same element against
/// zeros): its columns' trees as kind 4's, each lane `fabs(fadd(u, -K))`.
pub(super) const LINK_ARR_MAT4: u8 = 10;
/// The struct-member words [`member_words`] places: as many as the FAU
/// holds (a word past the table was left unplaced and narrowed alone;
/// deqp_cf2b_chainprod_nested's struct reads 96).
pub(super) const MAX_PACKED: usize = 128;
/// The masks and joins [`Fs::chain_tree`]'s model makes, the dead included.
pub(super) const MAX_CHAIN_NODES: usize = 64;

/// The pass of the GL front end's optimisation loop in which a struct
/// member's link of `kind` becomes one `b2f` ([`Fs::chain_tree`]), measured
/// with the tree (a `float`, a `vec2` and a `mat2` at once, a `vec4` on the
/// third pass, a `mat4` on the fifth); None for another kind.
pub(super) fn link_ready(kind: u8) -> Option<u8> {
    match kind {
        LINK_FLOAT | LINK_VEC2 | LINK_MAT2 => Some(1),
        LINK_VEC4 => Some(3),
        LINK_MAT4 => Some(5),
        _ => None,
    }
}

/// [`Fs::chain_tree`]'s result: each node a link (`(link, u8::MAX)`) or
/// the join of two nodes, `fmax(node[a], node[b])`, and the root's index.
pub(super) struct ChainTree {
    pub(super) node: [(u8, u8); MAX_CHAIN_NODES],
    pub(super) n: usize,
    pub(super) root: u8,
}
/// The leaves one product of 32-bit booleans' floats holds ([`Fs::bool_product`]).
pub(super) const MAX_BOOL_LEAVES: usize = 16;
/// The products of mixed masks a shader may hold ([`Fs::mix_product`]) and
/// the masks of one (dEQP's `multiple_basic_array` has nine).
pub(super) const MAX_MIX_CHAIN: usize = 4;
pub(super) const MAX_MIX_LEAVES: usize = 12;

/// A product of dEQP's uniform check so far ([`Fs::mix_parts`]): the value
/// its masks select, the masks in source order, and where each stands.
#[derive(Clone, Copy)]
pub(super) struct MixParts {
    pub(super) base: Val,
    pub(super) leaf: [Val; MAX_MIX_LEAVES],
    pub(super) at: [u16; MAX_MIX_LEAVES],
    pub(super) n: usize,
}

/// `nir_opt_loop_unroll`'s bounds as bifrost sets them: a loop of at most
/// `max_unroll_iterations` passes (bifrost_compile.h:140-144, read at
/// nir_opt_loop_unroll.c:899-931) whose unrolled body costs at most
/// `LOOP_UNROLL_LIMIT * max_unroll_iterations` instructions (:36, :925)
/// is unrolled; any other keeps its back edge, which no reference draws
/// ([`MaliError::LoopForm`]).
pub const MAX_UNROLL_ITERATIONS: usize = 32;
pub const LOOP_UNROLL_LIMIT: usize = 26;

/// How a run of nodes ends ([`walk_nodes`]): by falling through, or by a
/// `break` or `continue` of the loop being unrolled around it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Flow {
    Next,
    Break,
    Continue,
}

/// The coordinate of a fragment shader's look-up: the two lanes of one
/// vec2 varying read whole, or two constants (gl_test cases 122 and 197's
/// `vec2(0.5)`). `va_lower_tex` makes each lane a staging register
/// whatever it is (pan_nir_lower_tex.c:831-832); a constant's is a
/// `COLLECT` source the constant passes make a FAU word, moved into the
/// staging register (tools/mali/testdata/tex_coord_const.expect.json:
/// `MOV.i32 r0, u2.w0`, `MOV.i32 r1, u2.w0`). Any other coordinate is
/// `Computed`: its two lanes are the look-up node's `src[0]` and `src[1]`,
/// values of the graph like the colour's, each a staging word as it is
/// (measured: fvg_fill_image.expect.json's `MOV.i32 r6, r5^`, `MOV.i32 r7,
/// r4^` of `(paintMat * vec3(fpos, 1.0)).xy / extent`;
/// docs/notes/mali-texture-refusals.md, section (d)).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TexCoord {
    Varying(u8),
    Const(u32, u32),
    Computed,
}

/// A shader's texture look-up: `texture2D(sampler, coordinate)`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TexLookup {
    /// The sampler binding (`Op::Tex::sampler`): which GL sampler the
    /// descriptors at [`TEX_INDEX`] describe.
    pub sampler: u8,
    pub coord: TexCoord,
    /// A cube map's look-up (`textureLod(samplerCube, dir, lod)`,
    /// [`walk_nodes`]): its coordinate is [`TexCoord::Computed`], the
    /// look-up node's three sources.
    pub cube: Option<Cube>,
    /// A `texelFetch` at level 0 of a highp shader ([`walk_nodes`]): its
    /// coordinate is [`TexCoord::Computed`], two integer lanes, and the
    /// look-up `TEX_FETCH` ([`super::super::bir::LodMode::Fetch`]).
    pub fetch: bool,
    /// A 2D array's look-up of a mediump shader ([`walk_nodes`]; case 42
    /// es3array): its coordinate is [`TexCoord::Computed`], three lanes
    /// (the layer the third, fp32 of a look-up and an integer of a
    /// `texelFetch`), the dimension `2d.array_enable`, and the texels
    /// written those the colour reads ([`tex_mask`]).
    pub array: bool,
    /// A 3D texture's look-up of a highp shader ([`walk_nodes`]; case 48
    /// es3vol, texmore_48): its coordinate is [`TexCoord::Computed`], three
    /// lanes (fp32 of `texture` and `textureLod`, integers of a
    /// `texelFetch`), the dimension `3d`.
    pub d3: bool,
    /// `textureLod(s, p, 0.0)`: the level the constant 0, `ZERO_LOD` with
    /// no level word ([`super::super::bir::LodMode::Zero`]; `nir_scalar_is_zero`,
    /// pan_nir_lower_tex.c:929-930; texmore_48's `TEX_SINGLE ... .3d.zero`).
    pub zero: bool,
    /// `textureCube(s, dir, bias)`'s bias (case 101 cubebias), a mediump
    /// uniform's lane, else undefined: `COMPUTED_BIAS`
    /// ([`super::super::bir::LodMode::ComputedBias`]), the third staging word its
    /// 8.8 form ([`select`]).
    pub bias: Val,
    /// `texture(sampler2DShadow, vec3)` (case 218 shadowcmp,
    /// docs/notes/mali-fragcoord-fp16-ops.md): the coordinate is
    /// [`TexCoord::Computed`] with the reference as its third lane
    /// (`nir_tex_src_comparator`, the third staging word), the look-up
    /// `TEX_SINGLE ... .shadow` (`compare_enable`) writing `.r` alone, the
    /// one lane the node has.
    pub shadow: bool,
    /// `texture2DProj(s, v)` of a mediump shader at a varying's raw lanes
    /// (deqp_texlook_tf_proj_vec3, _vec4_bias): its coordinate is
    /// [`TexCoord::Computed`], the node's sources s, t and the divisor,
    /// fp32 words of the load divided at the look-up (`FRCP.f32`, then
    /// `FMA.f32` of s and t by it, [`select`]).
    pub proj: bool,
    /// The IR instruction of the look-up.
    pub at: u16,
    /// The look-up's node (the texels' lanes).
    pub node: u16,
    /// The texture and sampler index of its descriptors ([`tex_handle`]),
    /// set by [`layout`].
    pub index: u8,
    /// Its coordinate's load (none for a constant or computed coordinate),
    /// set by [`layout`].
    pub load: Option<u8>,
    /// The lane of [`TexLookup::load`] the coordinate starts at, set by
    /// [`layout`]: 0, or 2 for a vec2 varying the link packed after
    /// another in one slot (gm2_fclane_2's `t1` beside `t0`).
    pub load_lane: u8,
    /// The texels the colour reads (bit `c`: texel `c`), set by [`layout`].
    pub lanes: u8,
}

impl TexLookup {
    /// A look-up at IR instruction `at`, its node `node`.
    pub(super) fn new(
        sampler: u8,
        coord: TexCoord,
        cube: Option<Cube>,
        fetch: bool,
        at: usize,
        node: u16,
    ) -> TexLookup {
        TexLookup { sampler, coord, cube, fetch, at: at as u16, node, ..TexLookup::NONE }
    }

    pub(super) const NONE: TexLookup = TexLookup {
        sampler: 0,
        coord: TexCoord::Computed,
        cube: None,
        fetch: false,
        array: false,
        d3: false,
        zero: false,
        bias: Val::Undef,
        shadow: false,
        proj: false,
        at: 0,
        node: 0,
        index: 0,
        load: None,
        load_lane: 0,
        lanes: 0,
    };

    /// The colour reads it ([`layout`]; Mesa's DCE takes one it does not).
    pub fn live(&self) -> bool {
        self.lanes != 0
    }

    /// Its level comes from the derivatives (`COMPUTED_LOD`, or
    /// `COMPUTED_BIAS`; `bi_instr_uses_helpers`): neither a fetch, nor a
    /// level given.
    pub fn computed(&self) -> bool {
        match self.cube {
            Some(Cube { lod }) => lod == CubeLod::Computed,
            None => !self.fetch && !self.zero,
        }
    }
}

/// A `textureSize(s, 0)` the walk met ([`Fs::tex_size`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SizeQuery {
    /// The sampler binding.
    pub sampler: u8,
    /// The node of the descriptor's first eight bytes ([`Kind::TexDesc`]
    /// at byte 0).
    pub node: u16,
    /// The size's lanes (the join's values; the third undefined for a 2D
    /// texture).
    pub out: [Val; 3],
    /// The descriptor index of its sampler ([`tex_handle`]), set by
    /// [`layout`].
    pub index: u8,
    /// The colour reads a lane of it ([`layout`]; Mesa's DCE takes the
    /// query, its `if` and its loads when none is read).
    pub live: bool,
}

impl SizeQuery {
    pub(super) const NONE: SizeQuery = SizeQuery { sampler: 0, node: 0, out: [Val::Undef; 3], index: 0, live: false };
}

/// The size queries one fragment shader may make (texmore_46 makes two).
pub const MAX_SIZE_QUERIES: usize = 8;

/// The look-ups one fragment shader may make (femtovg's filter_image makes
/// 49: one, then two in each of 24 unrolled passes,
/// fvg_filter_image.expect.json).
pub const MAX_LOOK_UPS: usize = 64;

/// A cube look-up's staging ([`TexLookup::cube`]). In a highp shader the
/// look-up node's sources are `build_cube_desc`'s S and T and, at an
/// explicit level, its 8.8 word ([`nir::Nir::cube_desc`],
/// [`nir::Nir::sfixed_8_8`]), fp32 nodes of the graph; in a mediump one
/// they are the direction's three lanes, fp16 ones converted at the
/// look-up (`F16_TO_F32` each, the cube ops being fp32 only) and the
/// descriptor built there ([`select`]; case41.expect.json).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cube {
    /// The level mode (pan_nir_lower_tex.c:927-946).
    pub lod: CubeLod,
}

/// A cube look-up's level ([`Cube::lod`]), as `va_lower_tex` picks it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CubeLod {
    /// `textureLod` at the constant 0 (`nir_scalar_is_zero`): `ZERO_LOD`,
    /// two staging words.
    Zero,
    /// `textureLod` at another level: `EXPLICIT`, a third staging word.
    Explicit,
    /// `textureCube` with no level, or with a bias ([`TexLookup::bias`]):
    /// the level from the derivatives, `COMPUTED_LOD` (fstex_cube.expect
    /// .json's `.cube.computed`), or `COMPUTED_BIAS` with the bias word.
    Computed,
}

/// The texture and sampler index of a shader's first sampler. Mesa
/// numbers the samplers the linked program reads, not the ones it
/// declares (sel_t_second: `u_tex1` read alone is index 0), in their
/// declaration order (texmore_2: `u_tex0` 0, `u_tex1` 1), and the gallium
/// driver binds the texture of that sampler's unit there.
pub const TEX_INDEX: u32 = 0;

/// The handle's low word of descriptor index `index` (`va_tex_handle`,
/// pan_nir_lower_tex.c:723-745): texture table 4 (`PAN_TABLE_TEXTURE`)
/// and sampler table 3 (`PAN_TABLE_SAMPLER`), each at `index`; a pushed
/// FAU word (texmore_2.expect.json's `20001800 20011801`, `MOV.i32 r2,
/// u2.w0` and `MOV.i32 r4, u2.w1`).
pub const fn tex_handle(index: u32) -> u32 {
    (4 << 27) | (index << 16) | (3 << 11) | index
}

/// The handle of [`TEX_INDEX`].
pub const TEX_HANDLE: u32 = tex_handle(TEX_INDEX);

/// The location [`FsVarying`] give gl_PointCoord: none
/// of a varying's (the selector keeps 16).
pub const POINT_COORD: u8 = u8::MAX;

/// The location [`FsVarying`] give gl_FragCoord.z of a highp shader, read
/// as a special varying (`load_frag_coord_z`, which
/// `pan_nir_lower_var_special_pan` makes `load_var_special_pan` of
/// `BI_VARYING_NAME_FRAG_Z`, pan_nir_lower_var_special.c:17-38; Valhall's
/// `LD_VAR_SPECIAL.frag_z`, bifrost_compile.c:1419-1440): none of a
/// varying's either.
pub const FRAG_Z: u8 = u8::MAX - 1;

/// The uniform dword the graph names `gl_FbWposYTransform` by, the state
/// uniform `st_nir_lower_wpos_ytransform` adds for gl_FragCoord's y
/// (st_glsl_to_nir.cpp:395-435, `STATE_FB_WPOS_Y_TRANSFORM`): past every
/// front-end dword, so it is no declared uniform's. Mesa's state slot
/// follows the declared uniforms in the default block (select.rs
/// `UboLayout::fs32`), and its words are the draw's
/// ([`super::super::fau::FauWord::FbWposYTransform`]).
pub const FB_WPOS_Y_TRANSFORM: u16 = 0xfff0;

/// 0.5, the pixel centre `nir_lower_wpos_ytransform` adds (`adjX`, `adjY`
/// with panfrost's integer-centre cap, nir_lower_wpos_ytransform.c:194-200).
pub(super) const F32_HALF: u32 = 0x3f00_0000;
