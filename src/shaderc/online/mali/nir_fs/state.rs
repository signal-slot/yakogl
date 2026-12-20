// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The walk's state ([`Fs`]) and its tables.

use super::*;

/// Which algebraic rule an `fmul` or `fadd`'s constant source makes for a
/// 16-bit lane pair.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Rule {
    None,
    /// The second source is the identity (1.0, or 0.0 for fadd) in both lanes.
    IdentitySecond,
    IdentityFirst,
    /// A source is -1.0 in both lanes (an fneg).
    Negate,
    /// A source of an `fmul` is 0.0 (or -0.0) in both lanes.
    Zero,
}

/// A fragment shader built on the graph. Its tables of [`MAX_LOCALS`]
/// entries, its uniform block and its other tables past a few hundred
/// bytes are in the scratch arena, not in the struct: an `Fs` moves by
/// value out of [`walk`] and through the frames of a compile, and with
/// them inline (19 KiB) each move was a copy in a frame on the deepest
/// path (tests/mali_locals.rs bounds the stack of a compile).
pub struct Fs<'s> {
    pub nir: Nir<'s>,
    /// The shader's float precision: a highp one's arithmetic is fp32.
    pub(in super::super) prec: FsPrecision,
    /// A value of the other width met ([`MaliError::MixedPrecision`],
    /// reported when no other gap is).
    pub mixed: bool,
    /// The lanes (bit `4 * loc + component`, `loc` below 32) of mediump
    /// varyings a mediump shader stores as loaded to a local it declares
    /// highp, a highp parameter included ([`FsPrecision::highp_locals`]):
    /// Mesa's local holds the varying's fp32 word, so the lane is read as a
    /// highp varying's from then on ([`Fs::hp_lane`]). Measured:
    /// deqp_mixcol_hp_param's `func(in highp float a)` called with the
    /// mediump `in0`, `FADD.f32 r1, r0, r0` then `FADD.f32 r1.h0, r1^.neg,
    /// 0x0.neg` where the mediump `g` takes it. Set in program order: a
    /// mediump store of the lane walked before the highp store is not
    /// narrowed (not covered).
    pub(in super::super) hp_root: u128,
    /// The varying lanes its fp16 operations read were converted explicitly
    /// ([`convert_inputs16`], the colour-of-booleans route).
    pub(in super::super) inputs16: bool,
    /// A mediump shader with no kept loop selects varying lanes under an
    /// integer compare ([`walk_if16`]): [`loop16`]'s route, its lanes
    /// converted first (deqp_loops_fs_uncond_break).
    pub(in super::super) sel16: bool,
    /// The dot products walked with a negated operand whose last lane's
    /// product is not negated ([`Fs::dot_operands`]): that product's node
    /// and the chain's last, for [`dot_forms`].
    pub(super) neg_dots: [(u16, u16); MAX_NEG_DOTS],
    pub(super) n_neg_dots: usize,
    /// A dot's negated lane took the order of a product the walk made
    /// before it, the negated operand not first ([`Fs::dot_operands`]):
    /// Mesa's order of the two dots may be the other one, so [`select`]
    /// makes no late negation at its reader for such a shader.
    pub(super) dot_read: bool,
    /// The guard being walked ([`walk_guard`]) is that of the pass past a
    /// read array's end ([`read_trips`]): its continue side's float lanes
    /// are the undefined read's, and no pass follows.
    pub(super) past_end: bool,
    /// The mediump shader holds a loop unrolled by the array it reads
    /// ([`read_trips`]): [`read16`]'s route.
    pub(in super::super) read16: bool,
    /// [`read16`]'s loop reads a `float` uniform array by its counter
    /// ([`uniform_read_by_counter`]): the front end's `peephole_select`
    /// speculates no uniform read, so each pass's guard stays a branch
    /// for bifrost's call, as Mesa's ladder of deqp_loops2_fs_idx_uni_float
    /// (a vector array's is [`Fs::uni_vec16`]).
    pub(super) uni_read16: bool,
    /// [`read16`]'s loop reads a vector of a uniform array by its counter
    /// (`shaders.indexing.uniform_array.vec{2,3,4}_dynamic_loop_read_*`):
    /// the front end's `peephole_select` speculates the reads and counts
    /// each vector operation once, as NIR's vector instructions are, not
    /// each of its lanes ([`nir::Nir::peephole_select`]'s `groups`, the
    /// nodes' [`Fs::origin`]). With [`nir::PEEPHOLE_LIMIT_GL`] that flattens the
    /// last two passes and the one past the end, and the second pass, which
    /// would count 9, stays a branch (deqp_res_runtime_index_vec2_dyn_fs).
    pub(super) uni_vec16: bool,
    /// Each node's IR instruction (its place in NIR's order, [`keys`]).
    pub(in super::super) origin: &'s mut [u16],
    /// Each node's pass of the unrolled loop that made it (0 outside a
    /// loop; the outer loop's for a nested one, [`walk_passes`]): the order
    /// of a loop's nodes, which share their [`Fs::origin`] ([`Fs::key`]).
    pub(super) pass: &'s mut [u8],
    /// Each node an unrolled loop's pass made: (its IR instruction, the
    /// lanes of that instruction's result it is, one bit each, 0 for none);
    /// (`u16::MAX`, 0) for a node outside a loop. The loop's nodes share
    /// their [`Fs::origin`], so this is what still names a vector
    /// instruction ([`walk_passes`], [`Fs::loop_pair_lane`]).
    pub(super) loop_lane: &'s mut [(u16, u8)],
    /// Each IR instruction's place in NIR's order.
    pub(super) keys: &'s mut [u32],
    /// Each IR instruction's width (`Module::lanes_of`): a node whose
    /// instruction is a vector stands for lanes `nir_lower_alu_width`
    /// splits two by two, though they CSE'd into one node here
    /// ([`Fs::wide`]).
    pub(super) ir_comps: &'s mut [u8],
    /// Each IR instruction's lanes as the walk left them ([`Fs::pair_lane`];
    /// empty until the walk ends).
    pub(super) ir_vals: &'s [[Val; 4]],
    /// Each IR instruction is live ([`ir_live`]): the walk builds no node
    /// for a dead one, as `nir_opt_dce` leaves none before any width or
    /// form question.
    pub(super) ir_live: &'s [bool],
    /// Bit `n % 64` of word `n / 64`: node `n` is read ([`Fs::mark_live`]).
    pub(super) live: [u64; MAX_NODES / 64],
    /// The colour's lanes, once the shader stores it.
    pub(in super::super) colour: Option<[Val; 4]>,
    /// The lanes of the outputs at locations 1.. (`layout(location = n)
    /// out vec4`, render target n), once stored; each is its own `BLEND`
    /// after output 0's (`pan_nir_lower_fs_outputs`,
    /// docs/notes/mali-fragment-outputs.md). Only in straight-line code
    /// ([`walk`]).
    pub(in super::super) targets: [Option<[Val; 4]>; MAX_TARGETS - 1],
    /// The shader writes gl_FragColor: Mesa lowers it to all eight targets
    /// (`nir_lower_fragcolor(.., 8)`, pan_shader.c:556-561) and drops the
    /// stores past the first (`panfrost_nir_remove_fragcolor_stores`), but
    /// `outputs_written` keeps them, so `blend_pan` copies its colour into
    /// a new vector at the store (bifrost_compile.c:1683-1688, "explicit
    /// copy since BLEND inputs are precoloured"): its moves after ATEST.
    pub(super) fragcolor: bool,
    /// The expressions Mesa's link moves into the program's vertex shader
    /// (motion.rs), in the order they were found.
    pub moved: [Moved; MAX_MOVED],
    pub nmoved: usize,
    /// Each varying location's first read (`u32::MAX`: not read).
    pub(super) var_key: [u32; MAX_VARYINGS],
    /// The same of the reads that are live ([`ir_live`]): where Mesa's
    /// `f2fmp` of the variable stands once the dead code is gone (a read
    /// only a replaced colour store took is none).
    pub(super) var_live_key: [u32; MAX_VARYINGS],
    /// Bit `v`: varying location `v`'s load is stored into a global
    /// (`mat3 out0;` ... `out0 = var;`), directly or through a
    /// constructor's temporary: Mesa's loads and `f2f16`s of it stand at
    /// that copy ([`convert_inputs16`]).
    pub(super) var_to_global: u32,
    /// The varying lanes two or more live instructions read
    /// ([`fs_bool::lanes_read_twice`], [`Fs::mask_op`]).
    pub(super) lanes_read_twice: u128,
    /// Each read float varying location's declared components (0: not
    /// read, or not a float), for [`conversion_order`].
    pub(super) var_comps: [u8; MAX_VARYINGS],
    /// Each varying location's lanes an fp16 `fmul` or `fadd` read and the
    /// walk folded away (`x * 1.0`, `x + 0.0` of a lane pair) where the
    /// identity holds on some lanes of the operation only: at the link
    /// the operation is still an fp16 one, so its operands are converted
    /// with the tree's `f2fmp`, not at the colour's store (sel_v_color_uv:
    /// `v_color * vec4(v_uv, 1.0, 1.0)` converts z,w right after x,y).
    /// An identity on every lane is folded at the link (the walk's `Fmul`
    /// and `Fadd` arm), so its operand is the colour's own lane.
    pub(super) folded: [u8; MAX_VARYINGS],
    /// Each varying location's lanes a product by ±0.0 read that the
    /// constant-product rule folded away ([`Fs::op`]'s `fmul(#a, fmul(b,
    /// #c))`): Mesa keeps such a lane's product beside a computed lane and
    /// loads them, so the layout keeps them read ([`layout`]).
    pub(super) zero_kept: [u8; MAX_VARYINGS],
    /// The values of the lanes the walk made one lane at a time from a
    /// pair of 16-bit lanes `nir_lower_alu_width` splits (a mixed
    /// constructor's constants across two pairs, the `Fmul` and `Fadd`
    /// arm): [`vectorise`] pairs nothing across them, each lane its own
    /// tree and the word packed (deqp_colourpair_rnd_fs_zk_tree,
    /// _ck_madd).
    pub(super) split: [Val; 8],
    pub(super) nsplit: usize,
    /// The lanes of a product pair the late fusion leaves apart from its
    /// sum (unfused.rs): its constant lanes straddle two 16-bit pairs of a
    /// constructor's packed constant, so the pair is two products until
    /// after `nir_opt_algebraic_late` (random.conditionals.fragment.2's
    /// `FMA.v2f16 .., 0x0.neg`, then `FADD_IMM.v2f16`).
    pub(super) unfused: [Val; 8],
    pub(super) nunfused: usize,
    /// The fp32 nodes of a mediump shader's product or sum that
    /// lower_precision leaves highp for an integer's float among its leaves
    /// ([`int_high`]): roots of a highp island ([`Fs::hp32`]), as a highp
    /// varying's lane is.
    pub(super) int_hi: [u64; MAX_NODES / 64],
    /// The fp32 values a local the mediump shader declares highp took from
    /// fp16 lanes (lower_precision's `f162f` at the assignment, the walk's
    /// `StoreLocal` arm): roots of a highp island ([`Fs::hp32`]) whose
    /// operations widen the fp16 values they read beside it (terrain fs
    /// 4d26's `highp vec3 lVector = lPosition.xyz + vViewPosition.xyz`,
    /// gm2_terrtex_5).
    pub(super) hp_local: [u16; 6],
    pub(super) n_hp_local: u8,
    /// The reads of mediump locals such an island's operations widened
    /// ([`Fs::hp_local`]): the `LoadLocal` and the operation that reads it.
    /// lower_precision converts a lowered variable read in a highp
    /// expression in a statement of its own before the one that reads it
    /// (`lower_variables_visitor::handle_rvalue`'s temporary, inserted
    /// before `base_ir`), which no later grafting moves ([`walk`]).
    pub(super) hp_reads: [(u16, u16); 4],
    pub(super) n_hp_reads: u8,
    /// The lanes of a local vector a flattened `if` selects whole
    /// ([`walk_if16`]): `nir_opt_peephole_select` makes one vector
    /// `bcsel` of the local's phi, a lane the two sides agree on included,
    /// and `nir_lower_alu_width` splits it into lane pairs only after the
    /// last `bcsel(a, b, b)` fold (gm2_fcsel_2: `MUX.v2i16 r1, u2.w0, u2.w1,
    /// r0.h00` of the xy words, `MUX.v2i16 r0, 0x0, 0x0, r0^.h00` of z).
    pub(super) vsel: [Val; 8],
    pub(super) nvsel: usize,
    /// The selects a flattened `if` makes of an inlined call's return slot
    /// ([`walk_if16`]): a function's return value is fp32 in Mesa (a
    /// `return` stores `f2f32` of its fp16 value), so the `if`s the GL
    /// linker's peephole takes are 32-bit `bcsel`s of widened sides
    /// ([`ret_chain`], docs/notes/mali-ideas.md 5.4).
    pub(super) retsel: [u16; MAX_RET_SELECTS],
    pub(super) nretsel: usize,
    pub(super) pcoord_key: u32,
    /// gl_FragCoord's first read in a highp shader ([`FRAG_Z`]).
    pub(super) fz_key: u32,
    /// The input node of each varying location, of gl_PointCoord and of
    /// gl_FragCoord.z ([`FRAG_Z`]).
    pub(super) inputs: [Option<u16>; MAX_VARYINGS],
    pub(super) pcoord: Option<u16>,
    pub(super) fz: Option<u16>,
    /// The loads, in Mesa's order.
    pub varyings: [FsVarying; MAX_VARYINGS],
    pub nvar: usize,
    pub reads: [FsRead; MAX_VARYINGS],
    pub nreads: usize,
    pub(super) lane_of: [[Option<(u8, u8)>; 4]; MAX_VARYINGS],
    /// The varying locations that are a matrix varying's column past its
    /// first, one bit each ([`layout`]): one variable with the column
    /// before it, converted by one `f2fmp` ([`conversion_order`]).
    pub(super) mat_col: u32,
    /// The varying locations that are a varying array's element past its
    /// first (`var[1]`, ... beside `var`), one bit each ([`layout`]): one
    /// variable with the element before it, converted by one `f2fmp`
    /// ([`conversion_order`]; deqp_mixprec3_vary_array_static).
    pub(super) arr_el: u32,
    pub compacted: bool,
    pub(super) alpha: Option<u16>,
    /// The uniform array elements read at a run-time index
    /// ([`Kind::UniformIdx`]), in the walk's order: one vec4 element
    /// (uniidx_d), or a float array's elements, one lane each
    /// (case108_uniidx). With any, the program loads the block from memory
    /// (`LD_PKA`) and the frame uploads it (`MaliShader::ubo`).
    pub ubo_idx: [u16; MAX_UBO_READS],
    pub nubo: usize,
    /// A highp shader's uniform block ([`select_highp`]'s): where Mesa's
    /// loads are, which [`uniform_vector`] vectorises by.
    pub(super) ubo: &'s mut UboLayout,
    /// The `b2f` nodes the walk made of a product of compare selects
    /// ([`Fs::cmp_product`]), with the leaves a chain folded on so far
    /// (Undef for a product of two leaves or of two products) and the
    /// mask of the product the chain started from.
    pub(super) cmp_chain: &'s mut [(Val, Val, Val); MAX_CMP_CHAIN],
    pub(super) ncmp_chain: usize,
    /// Each such product's level: 1 a product of compares (`compare_vec4`'s),
    /// 2 a product of those (`compare_mat4`'s).
    pub(super) cmp_level: [u8; MAX_CMP_CHAIN],
    /// The select chains the walk folded ([`Fs::chain_fold`]): the node the
    /// chain is so far (a `bcsel` of the varying, or the `b2f` once the
    /// link folded the varying to 1.0) and its compares' masks in source
    /// order, from which each further link builds the whole tree again.
    pub(super) sel_chain: [(Val, [Val; MAX_SEL_LEAVES], u8); MAX_SEL_CHAIN],
    pub(super) nsel_chain: usize,
    /// The link folded a varying's lane to 1.0 ([`super::super::link::FsConsts`]):
    /// a product of 1.0 and a compare's float starts a select chain.
    pub(super) link_one: bool,
    /// The `b2f` nodes the walk made of a product of 32-bit booleans'
    /// floats, each with its two factors: an earlier such node or a leaf
    /// (a mask), so that the product's leaves in source order are its
    /// factors' ([`Fs::bool_product`]; three words an entry, not the
    /// leaves themselves, to keep `Fs` small on the stack, mali_locals).
    pub(super) bool_chain: &'s mut [(Val, Val, Val); MAX_CMP_CHAIN],
    pub(super) nbool_chain: usize,
    /// The products of dEQP's uniform check that mix 16-bit compare masks
    /// with 32-bit booleans ([`Fs::mix_product`]): the node the product is
    /// so far, the value the masks select (a varying's lane, or 1.0 once
    /// the link folded it) and the masks in source order.
    pub(super) mix_chain: [(Val, Val, [Val; MAX_MIX_LEAVES], u8); MAX_MIX_CHAIN],
    /// Where each of those masks stands (the IR instruction that
    /// multiplied its factor in).
    pub(super) mix_at: [[u16; MAX_MIX_LEAVES]; MAX_MIX_CHAIN],
    pub(super) nmix_chain: usize,
    /// The shader reads bool or bvec struct member words that are not next
    /// to each other (`mod.rs` `reads_member_words_apart`, its bools
    /// counted): [`word_not_order`] refuses its De Morgan pairs.
    pub bool_words_apart: bool,
    /// The struct-member words a chain of member checks reads, Mesa's
    /// packed dword of each and the vector it is a lane of
    /// ([`member_words`]): (front-end dword, Mesa's, the front-end dword of
    /// the vector's first lane).
    pub packed: &'s mut [(u16, u16, u16); MAX_PACKED],
    pub npacked: u8,
    pub prods: u128,
    /// The texture look-ups the shader makes, in the walk's order (an
    /// unrolled loop's once per pass). Each node is 16 bits wide
    /// (`TEX_SINGLE ... .16`, the lowp sampler's texel read by the mediump
    /// colour alone) until a lane of it is stored to a local: a highp
    /// variable, which GLSL's lower_precision leaves at fp32, so the
    /// look-up returns fp32 lanes (`.32`; measured:
    /// fvg_texture_copy_unclipped.expect.json's `TEX_SINGLE.slot1.skip
    /// .reserved.32.2d.computed @r0:r1:r2:r3`).
    pub(super) look_ups: &'s mut [TexLookup; MAX_LOOK_UPS],
    pub(super) nlook: usize,
    /// The size queries the shader makes, in the walk's order
    /// ([`Fs::tex_size`]).
    pub(super) sizes: [SizeQuery; MAX_SIZE_QUERIES],
    pub(super) nsizes: usize,
    /// The rows of emit.rs selected ([`emit::bit`]).
    pub rows: u128,
    /// The pair nodes the colour took (its use of [`MAX_PAIRS`]).
    pub npairs: usize,
    /// gl_FragCoord's x and y once the shader reads it ([`Fs::frag_coord`]),
    /// and the node of its z and w.
    pub(super) frag_xy: Option<[Val; 2]>,
    pub(super) frag_zw: Option<u16>,
    /// gl_FragCoord's x and y narrowed to fp16, the mediump read of an ES
    /// 1.00 shader ([`Fs::frag_coord16`]).
    pub(super) frag16: Option<[Val; 2]>,
    /// The mediump ES 1.00 shader's gl_FragCoord read is taken whole by a
    /// highp local (glmark2's `highp vec2 FragCoord = gl_FragCoord.xy`,
    /// [`highp_copy`]): the read is the fp32 lanes ([`Fs::frag_coord`]), an
    /// island of fp32 as a mediump ES 3.00 shader's ([`Fs::fc32`];
    /// docs/notes/mali-fragcoord-fp16.md).
    pub(super) fc_copy: bool,
    /// Each local's rank by its first load or store in the walk, and the
    /// colour's by its first store (`u32::MAX`: none yet): the order
    /// `nir_lower_vars_to_ssa` registers the variables in
    /// (`register_variable_uses`, nir_lower_vars_to_ssa.c:245), whose
    /// phis the phi builder then inserts each at its block's start
    /// (nir_phi_builder.c:274-296), so a join's phis stand in the reverse
    /// of this order ([`walk_if`]).
    pub(super) rank: &'s mut [u32; MAX_LOCALS],
    pub(super) colour_rank: u32,
    pub(super) next_rank: u32,
    /// The `demote_if`s the walk made ([`Fs::discard`]): the program's
    /// `can_discard` (`MaliShader::can_discard`).
    pub discards: u8,
    /// The loops being unrolled around the nodes being walked
    /// ([`walk_loop`]).
    pub(super) loops: u8,
    /// The run-time `break` of the innermost loop being unrolled, by its
    /// condition's IR value (`u32::MAX`: none yet): `complex_unroll` takes
    /// one ([`walk_guard`]).
    pub(super) guard: u32,
    /// The innermost loop Mesa keeps around the nodes being walked
    /// ([`walk_kept_loop`]): its index in `nir.loops`.
    pub(super) kept: Option<u8>,
    /// That loop's body (its nodes' address and count): the run whose
    /// `if (c) { step; continue; }` [`walk_nodes`] reshapes.
    pub(super) kept_body: (usize, usize),
    /// That loop's pass counter, until its head test takes it
    /// ([`LoopCap`]).
    pub(super) cap: Option<LoopCap>,
    /// The nodes of every kept loop's cap (its phi, its step, its compare
    /// with 0): the scheduler leaves them out of Mesa's schedule
    /// (`Prog::cap`, sched.rs `schedule_capped`).
    pub(super) cap_nodes: [u16; 3 * nir::MAX_LOOPS],
    pub(super) ncap: u8,
    /// The `break`s of the kept loops walked so far ([`BreakEdge`]).
    pub(super) breaks: [BreakEdge; MAX_BREAKS],
    pub(super) nbreaks: usize,
    /// The locals the module has (`Module::locals`, at most [`MAX_LOCALS`]):
    /// the entries of every copy of the locals' lanes ([`Fs::pool`]).
    pub(super) nl: usize,
    /// The copies of the locals' lanes the walk keeps, `nl` entries each, in
    /// the scratch arena rather than on the stack (the walk nests a frame per
    /// `if` and per guarded pass, and a copy of every local in each would put
    /// [`MAX_LOCALS`] lanes on the stack per level; docs/notes/
    /// mali-local-arrays.md section 7): the first [`MAX_BREAKS`] are the
    /// `break`s' ([`BreakEdge`]), the rest a stack of the `if`s' saved and
    /// then-side lanes ([`walk_if`], [`walk_if16`]) from `ptop` up.
    pub(super) pool: &'s mut [[Val; 4]],
    pub(super) ptop: usize,
    /// Each local's place in `nir_lower_vars_to_ssa`'s registration
    /// ([`nir::registration_order`]): the order of a loop header's phis.
    pub(super) reg: &'s [u16; MAX_LOCALS],
    /// The module's [`grafted_locals`], made once before the walk and in the
    /// scratch arena: its search keeps a stack of [`MAX_VALUES`] entries,
    /// which [`kept_local`] would otherwise put on top of the walk's
    /// deepest nesting (fvg_filter_image's 24 guarded passes,
    /// tests/mali_locals.rs's stack survey).
    pub(super) grafted: &'s [Option<ir::ValueId>],
}

/// The `break`s a kept loop may take ([`BreakEdge`]).
pub const MAX_BREAKS: usize = 8;

/// The hidden pass counter of a kept loop ([`walk_kept_loop`]): its header
/// phi, the passes left, `limit` from the pre-header ([`loop_cap_limit`]).
/// The head test subtracts 1 and ORs `count < 0` into its `break`
/// ([`walk_nodes`]).
#[derive(Clone, Copy)]
pub(super) struct LoopCap {
    pub(super) phi: u16,
    /// The phi's value at the latch: the head's `count - 1`, once made.
    pub(super) next: Val,
}

/// A `break` of a kept loop: the block whose jump enters the loop's exit,
/// and the locals and the colour as they stand there (the exit's phis
/// take one source from each, in the order the jumps were emitted).
/// The locals' lanes of break `k` are [`Fs::pool`]'s table `k`.
#[derive(Clone, Copy)]
pub(super) struct BreakEdge {
    pub(super) lp: u8,
    pub(super) block: u8,
    /// Its table in [`Fs::pool`].
    pub(super) slot: u8,
    pub(super) colour: Option<[Val; 4]>,
}

impl BreakEdge {
    pub(super) const NONE: BreakEdge = BreakEdge { lp: 0, block: 0, slot: 0, colour: None };
}

/// The `if`s' tables [`Fs::pool`] holds past the `break`s': a saved and a
/// then-side table per nesting level of [`walk_if`] and [`walk_if16`]. An
/// `if` region is at most [`nir::MAX_IFS`] deep; a deeper nesting of
/// flattened mediump `if`s is [`MaliError::BlockTableFull`].
pub(super) const POOL_IF_TABLES: usize = 2 * (nir::MAX_IFS + 2);

impl<'s> Fs<'s> {
    /// Table `t` of the pool.
    pub(super) fn table(&self, t: usize) -> &[[Val; 4]] {
        &self.pool[t * self.nl..(t + 1) * self.nl]
    }

    pub(super) fn table_mut(&mut self, t: usize) -> &mut [[Val; 4]] {
        let nl = self.nl;
        &mut self.pool[t * nl..(t + 1) * nl]
    }

    /// `locals` copied into the pool's next free table; its index.
    pub(super) fn push_locals(&mut self, locals: &[[Val; 4]; MAX_LOCALS]) -> Result<usize, MaliError> {
        let t = self.ptop;
        if (t + 1) * self.nl > self.pool.len() {
            return Err(MaliError::BlockTableFull);
        }
        let nl = self.nl;
        self.table_mut(t).copy_from_slice(&locals[..nl]);
        self.ptop += 1;
        Ok(t)
    }

    /// Table `t` copied back into `locals`.
    pub(super) fn load_locals(&self, t: usize, locals: &mut [[Val; 4]; MAX_LOCALS]) {
        locals[..self.nl].copy_from_slice(self.table(t));
    }
}
