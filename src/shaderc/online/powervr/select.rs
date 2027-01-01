// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2024 Imagination Technologies Ltd.
// SPDX-FileCopyrightText: 2025 Imagination Technologies Ltd.
// SPDX-FileCopyrightText: 2015 Red Hat
// Derived from Mesa 26.2.1 src/imagination/pco/ and
// src/compiler/nir/nir_lower_idiv.c (MIT).
// The upstream part stays under its licence (LICENSES/MIT.txt); our
// changes are Apache-2.0. See NOTICE.
//! IR to USC instruction groups, in virtual registers.
//!
//! The PowerVR half of what `super::super::select` does for the GC7000, and
//! deliberately the same shape: walk the IR, resolve every operand, emit one
//! description per operation, and let the machine half below the seam
//! ([`super::sel::SelGroup`]) decide phases, slots and internal wiring.
//!
//! # The one structural difference: this machine is scalar
//!
//! The GC7000 is a vec4 machine, so one IR operation is one instruction with
//! a write mask. **The USC is scalar**, so one IR operation over an
//! `n`-component value is `n` groups, one per component. Every value
//! therefore has up to four virtual registers rather than one, and a source
//! names a component.
//!
//! `ir.md` chose the vector IR knowing this: "Scalarising a vector IR for the
//! USC is a mechanical per-component expansion. Going the other way ... is a
//! pattern-matching pass over sequences that no longer say they belong
//! together." This file is that mechanical expansion, and it is about sixty
//! lines of it.
//!
//! # What it refuses, and why each refusal is here rather than a guess
//!
//! Three things are not settled at the seam yet, and each would be a guess
//! about somebody else's half:
//!
//! * **`Fdot2`/`Fdot3`/`Fdot4`.** `builtins::shape` calls them
//!   `Shape::Lower("fmul then fmad per component")`, and `sel.rs` says a
//!   `Shape::Lower` expands "inside the builder, never here". Those two are
//!   consistent only if the builder can see the components, and it cannot:
//!   `SelGroup::srcs` is three scalars and `Fdot3` needs six. Either
//!   selection expands it -- which is what `ir.md` predicted -- or the seam
//!   grows a vector form. Asked of pvrgpu-platform; refused until answered.
//! * **Fragment varyings.** A varying arrives through the coefficient file
//!   and may need an iterator (`fitr`) the builder emits. Until that is said,
//!   a fragment shader that reads a varying is refused by name.
//! * **Vertex outputs.** `abi.md`: the program writes them with the
//!   `uvsw_write` family, which is a backend operation and not an `AluOp`,
//!   so it cannot be a `SelGroup` at all. [`Selected::outputs`] hands the
//!   builder the per-component sources instead and the builder emits the
//!   writes -- the same split the GC7000 side uses for its io lists.
//!
//! A refusal that names the open question is worth more than code written
//! against a guess: the refusal is a gap somebody can see.

use super::sel::{Bank, MachineOp, Mods, OpType, PredArm, SelDst, SelGroup, SelOp, SelSrc, SmpLod, Trig, VReg};
use crate::shaderc::online::arena::{AVec, Arena, ArenaError};
use crate::shaderc::online::idiv_const;
use crate::shaderc::online::ir;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The deepest nesting of flattened `if` arms selection follows
/// ([`Sel::flat_arms`]); a look-up nested more deeply is refused by name.
const MAX_FLAT_ARMS: usize = 32;

/// How many guarded operands [`Sel::guards`] remembers.
const GUARD_CACHE: usize = 16;

/// One flattened `if` arm the walk is inside ([`Sel::flat_arms`]).
#[derive(Clone, Copy)]
struct FlatArm {
    /// The `if`'s condition.
    cond: SelSrc,
    /// The then arm (taken where `cond` is nonzero), or the else arm.
    then: bool,
    /// Whether this arm and every arm around it is taken, once a look-up
    /// asked ([`Sel::arm_active`]): a value and whether it is inverted
    /// (zero where taken). Reused by the arm's later look-ups and by the
    /// arms inside it: the program is straight-line code, so the group
    /// that made it comes before them all.
    active: Option<(SelSrc, bool)>,
}

/// What selection produces for the USC builder.
pub struct Selected<'a> {
    /// The program, one group per operation per component.
    pub groups: &'a [SelGroup],
    /// How many virtual registers were handed out; the allocator sizes its
    /// map from this.
    pub vregs: u32,
    /// Where each written output's components come from, in order.
    ///
    /// NOT groups: a vertex output is a `uvsw_write` and the fragment colour
    /// is a move to `po0`, neither of which is an [`ir::Op`]. The builder
    /// emits them, and this says what to write.
    pub outputs: &'a [(ir::IoSlot, [Option<SelSrc>; 4])],
    /// Which virtual register each fragment varying's components are read
    /// into, before the first group runs.
    ///
    /// The mirror image of `outputs`, and for the same reason. A fragment
    /// shader does not read a varying out of a register file: the coefficient
    /// file holds the plane equation and an iterator evaluates it at this
    /// fragment. That iterator is not an [`ir::Op`] either, so the builder
    /// emits it, one per component, writing into the [`VReg`] named here --
    /// after which every group reads an ordinary virtual register and nothing
    /// above this line knows the coefficient file exists.
    ///
    /// Ruled 2026-09-22: selection could instead have named [`Bank::Coeff`]
    /// directly in a `SelSrc::Fixed`, the way it names the shared file for a
    /// uniform. It does not, because a uniform really is readable as an
    /// operand and a varying is not -- it has to be evaluated first. Letting
    /// selection write `Bank::Coeff` as a source would make every group
    /// carrying one silently wrong.
    ///
    /// Empty in a vertex shader, which has no varying reads.
    pub inputs: &'a [(ir::IoSlot, [Option<VReg>; 4])],
    /// A fragment shader that discards: the boolean (all ones or zero) that
    /// says this fragment is killed, after the whole epilogue pco's
    /// `pco_nir_pfo` builds (the shader's own discards, alpha to coverage
    /// and the sample mask). The builder turns it into the ISP feedback.
    /// Like an output, it is read by the builder rather than by a group.
    pub discard: Option<SelSrc>,
    /// A shader that discards: the colour alpha BEFORE the control word's
    /// alpha-to-one, and the flag that says to apply it. `outputs` has it
    /// applied; a blend variant blends the alpha before and applies the flag
    /// to the blended colour, as pco's `pco_nir_pfo` orders them.
    pub alpha_to_one: Option<(SelSrc, SelSrc)>,
}

/// Where the per-draw control word sits relative to the uniform block, and
/// its fields: pco's `PVR_FS_META_*` (Mesa `src/imagination/common/
/// pvr_iface.h`, MIT). The driver writes `SHC_FS_META_DEFAULT` there.
const META_ALPHA_TO_ONE: (u32, u32) = (0, 1);
const META_SAMPLE_MASK: (u32, u32) = (9, 16);
const META_ALPHA_TO_COVERAGE: (u32, u32) = (25, 1);
/// `samp_num`: the sample this invocation shades (`pco_isa.py`).
const SR_SAMP_NUM: u16 = 53;

/// The special registers `gl_FragCoord.xy` is read from (Mesa
/// `pco_isa.py`): the pixel centre, and the sample position.
const SR_X_P: u16 = 97;
const SR_X_S: u16 = 98;
const SR_Y_P: u16 = 100;
const SR_Y_S: u16 = 101;

/// `face_ccw`: the ISP's facing bit, nonzero on an anticlockwise
/// primitive (Mesa `pco_isa.py`).
const SR_FACE_CCW: u16 = 44;

/// The type of a [`SelOp::Sample`] group: what its destination holds. F32
/// for a `sampler*` look-up, whose `smp` converts the texel to floats
/// (`fcnorm`); S32 / U32 for an `isampler*` / `usampler*` one, whose `smp`
/// hands back the texel's integers (pco_nir_tex.c:236: `fcnorm` is "the
/// destination is a float"). [`super::assemble`] builds the `smp` from it.
fn smp_type(ret: ir::ScalarType) -> OpType {
    match ret {
        ir::ScalarType::I32 => OpType::S32,
        ir::ScalarType::U32 => OpType::U32,
        _ => OpType::F32,
    }
}

/// Does `op` sample with the implicit level at a smooth varying read as
/// it is, so that `plane_gradients` can give it exact gradients
/// (`shaderc::pvr_proj_lod`)? The number of coordinates when it does.
/// A projective look-up qualifies only on a native volume, whose gradients
/// are the quotient's (`Sel::proj_plane_gradients`). Asked by selection, and by the online back end at link
/// ([`samples_with_plane_gradients`]).
pub fn gradients_for(m: &ir::Module<'_>, op: &ir::Op) -> Option<u32> {
    /* `shadow` either way: the shadow arm samples the depth as the plain
     * look-up of the same coordinate does, gradients included, so the W
     * plane they divide by is needed for it too (dEQP texture_functions'
     * `texture(sampler2DShadow, v_texCoord)` was refused for want of it). */
    let ir::Op::Tex {
        dim,
        proj,
        ret: ir::ScalarType::F32,
        coord,
        lod: ir::TexLod::Implicit,
        offset: None,
        sampler,
        ..
    } = *op
    else {
        return None;
    };
    let mode = crate::shaderc::proj_lod_mode();
    /* `textureProj` of a native volume (`Sel::proj_plane_gradients`): the
     * quotient p.xyz / p.w of two varyings is not affine even under a
     * constant W, so the constant-W rule below does not drop it. The 2D
     * and cube `textureProj` keep the TPU's level (the hardware or the
     * shader divides, `shaderc::pvr_proj_divide`). */
    if proj && !(dim == ir::TexDim::D3 && mode >= 2 && crate::shaderc::native_3d_enabled()) {
        return None;
    }
    /* the program's vertex shader writes a constant W: every varying is
     * affine and the TPU's own level is exact (`shaderc::fs_w_constant`) */
    if !proj && crate::shaderc::fs_w_constant() {
        return None;
    }
    /* a sampler-state variant for a sampler with no mipmap filter: the
     * level cannot change a texel, so the TPU's own is exact
     * (`shaderc::LodKey::mip_free`) */
    if mip_free(sampler) {
        return None;
    }
    let n = match dim {
        ir::TexDim::D2 if mode >= 1 => 2,
        ir::TexDim::Cube if mode >= 2 && crate::shaderc::native_cube_enabled() => 3,
        /* a native volume: pco's three-coordinate `smp`, so the same exact
         * planes; the grid of slices keeps the TPU's level */
        ir::TexDim::D3 if mode >= 2 && crate::shaderc::native_3d_enabled() => 3,
        _ => return None,
    };
    if m.stage != SHC_STAGE_FRAGMENT {
        return None;
    }
    let ir::Op::LoadInput { slot: ir::IoSlot::Varying(loc), .. } = *m.def(coord.val)? else {
        return None;
    };
    let d = m.inputs.iter().find(|d| d.kind == ir::IoKind::Varying && d.location == loc)?;
    matches!(d.interp, ir::INTERP_SMOOTH | ir::INTERP_CENTROID).then_some(n)
}

/// Is the compile in progress the sampler-state variant in which binding
/// `sampler` has one level to read (`shaderc::LodKey::mip_free`)? For a
/// shadow sampler the key also says that its minification and
/// magnification filters are the same within a level and that the compare
/// mode is on (the GL core's `stage_lod_key`), so the level of detail cannot
/// change a texel of the compare per texel either ([`Sel::pcf_taps`]), and
/// [`shadow_filter`] says which filter it is.
fn mip_free(sampler: u8) -> bool {
    sampler < 32 && crate::shaderc::compile_lod_key().mip_free & (1 << sampler) != 0
}

/// The filter within the level of a shadow look-up of `sampler`, when the
/// compile's key says it: [`mip_free`] at a shadow binding also says that
/// the minification and magnification filters are the same and that the
/// compare mode is on (the GL core's `stage_lod_key`), and
/// `shaderc::LodKey::shadow_linear` which filter that is. `Some(true)`:
/// LINEAR, the compare per texel of one footprint is the look-up;
/// `Some(false)`: NEAREST, the one texel the TPU samples, compared. `None`:
/// the sampler's meta words say it when the shader runs
/// ([`Sel::shadow_compare`]).
fn shadow_filter(sampler: u8) -> Option<bool> {
    mip_free(sampler).then(|| crate::shaderc::compile_lod_key().shadow_linear & (1 << sampler) != 0)
}

/// Is `op` a shadow look-up whose compare per texel takes the level(s) the
/// sampler's filter reads ([`Sel::pcf_taps`], [`Sel::pcf_cube_taps`]), so
/// that a sampler with one level to read ([`mip_free`]) makes it smaller?
/// Asked by the online back end for the look-up's sensitivity.
pub fn pcf_reads_levels(op: &ir::Op) -> bool {
    matches!(
        *op,
        ir::Op::Tex {
            dim: ir::TexDim::D2 | ir::TexDim::Cube | ir::TexDim::D2Array,
            shadow: true,
            ret: ir::ScalarType::F32,
            ..
        }
    )
}

/// Does this fragment shader sample with exact plane gradients, so that a
/// program whose vertex shader writes a constant W compiles it again
/// without them (the online back end's link)?
pub fn samples_with_plane_gradients(m: &ir::Module<'_>) -> bool {
    /* a projective look-up keeps its gradients under a constant W, so it
     * alone gains nothing from the second compile */
    m.instrs.iter().any(|op| !matches!(op, ir::Op::Tex { proj: true, .. }) && gradients_for(m, op).is_some())
}

/// Does this fragment shader read `gl_FragCoord`?
pub fn reads_frag_coord(m: &ir::Module<'_>) -> bool {
    m.stage == SHC_STAGE_FRAGMENT
        && m.instrs.iter().any(|op| matches!(op, ir::Op::LoadInput { slot: ir::IoSlot::FragCoord, .. }))
}

/// A stage whose uniform-block members are read with `ld`
/// (docs/notes/pvr-ubo-memory-load.md §2, §5, §8.4): which flat dwords are
/// member rows, and the option with the address pair's place.
///
/// The shared registers hold the flat array's prefix `[0, loads.pair)`
/// (the record's `uniform_sh_dwords`), and the address pairs follow it:
/// the array's, then one per block (§9). A read inside the prefix is a
/// shared-register read. A default row's read past the prefix is `ld` from
/// the array's address (the front end places rows in declaration order, so
/// a default uniform declared after a block sits past the block's rows). A
/// member's read is `ld` from its block's address, at the byte its std140
/// layout names: the code reads the bound buffer in place.
///
/// Every shared register selection names is relative to the start of the
/// uniform data, and the chain adds the descriptors' size after selection
/// (`chain::expand_samples`), so `loads.pair` is relative too. The
/// `gl_FragCoord` pair, the control word and the front-face op follow the
/// address pair ([`SharedLayout::top`]).
#[derive(Clone, Copy)]
pub struct SharedLayout<'a> {
    pub rows: super::ubo_rows::UboRows<'a>,
    pub loads: super::ubo_rows::MemberLoads,
    /// The flat array's dwords the code reads (the record's
    /// `UboRecord::array_dwords`).
    pub array_dwords: u16,
}

impl SharedLayout<'_> {
    /// Where the driver's words start: past the address pairs.
    pub fn top(&self) -> u16 {
        self.loads.end()
    }
}

/// How selection serves a uniform read ([`Sel::uniform_read`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum UniformRead {
    /// From the shared registers.
    Shared,
    /// With `ld`: a member of `block` from its bound buffer, or a default
    /// row past the prefix from the flat array.
    Memory { block: Option<u16> },
}

/// Where the driver's words start in a stage laid out by `layout`: past
/// the whole uniform data when no member is read with `ld`.
pub fn driver_top(m: &ir::Module<'_>, layout: Option<&SharedLayout<'_>>) -> u16 {
    layout.map_or(m.uniform_dwords, SharedLayout::top)
}

/// Where the driver's `gl_FragCoord.y` pair (scale, offset) sits in the
/// shared file, before the texture descriptors move it: straight after the
/// uniforms, when the shader reads `gl_FragCoord`.
pub fn ytf_dword(m: &ir::Module<'_>) -> Option<u16> {
    ytf_dword_at(m, m.uniform_dwords)
}

/// [`ytf_dword`] with the driver's words from `top` ([`driver_top`]).
pub fn ytf_dword_at(m: &ir::Module<'_>, top: u16) -> Option<u16> {
    reads_frag_coord(m).then_some(top)
}

/// Where the per-draw control word sits, likewise: after the uniforms, and
/// after the `gl_FragCoord` pair when there is one.
pub fn meta_dword(m: &ir::Module<'_>) -> u16 {
    meta_dword_at(m, m.uniform_dwords)
}

/// [`meta_dword`] with the driver's words from `top` ([`driver_top`]).
pub fn meta_dword_at(m: &ir::Module<'_>, top: u16) -> u16 {
    top + if reads_frag_coord(m) { 2 } else { 0 }
}

/// Does this fragment shader read `gl_FrontFacing`?
pub fn reads_front_facing(m: &ir::Module<'_>) -> bool {
    m.stage == SHC_STAGE_FRAGMENT
        && m.instrs.iter().any(|op| matches!(op, ir::Op::LoadInput { slot: ir::IoSlot::FrontFacing, .. }))
}

/// Where the driver's front-face op sits (the record's
/// `fs_front_face_off1` less one, before the texture descriptors move it):
/// after the uniforms, the `gl_FragCoord` pair and the control word, each
/// when the shader has one.
pub fn ff_dword(m: &ir::Module<'_>) -> Option<u16> {
    ff_dword_at(m, m.uniform_dwords)
}

/// [`ff_dword`] with the driver's words from `top` ([`driver_top`]).
pub fn ff_dword_at(m: &ir::Module<'_>, top: u16) -> Option<u16> {
    reads_front_facing(m).then(|| meta_dword_at(m, top) + u16::from(Sel::discards(m)))
}

/// Why selection could not produce a program.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelectError {
    /// An IR construct this does not handle yet, named.
    Unsupported(&'static str),
    /// A source naming a value no instruction produced.
    UndefinedValue(ir::ValueId),
    /// The scratch arena ran out.
    OutOfScratch,
}

impl From<ArenaError> for SelectError {
    fn from(_: ArenaError) -> Self {
        SelectError::OutOfScratch
    }
}

/// Components per value, and so virtual registers per value.
const LANES: u32 = 4;

/// `Sel::loaded` before the load ran.
const UNLOADED: VReg = VReg(u32::MAX);

/// A float constant with a source modifier applied: floor, then abs, then
/// negate. Floor is computed without `libm` (this crate is `no_std`): a
/// float of magnitude 2^23 or more, or a NaN or infinity, is already
/// integral; below that the truncation through `i32` is exact, and one is
/// subtracted for a negative non-integer.
fn fold_mods(bits: u32, m: Mods) -> u32 {
    let mut b = bits;
    if m.flr {
        let f = f32::from_bits(b);
        if f.is_finite() && f.abs() < 8_388_608.0 {
            let t = f as i32 as f32;
            let r = if t > f { t - 1.0 } else { t };
            /* floor(-0.5) is -1, floor(-0.0) is -0.0: keep the sign of a zero. */
            b = if r == 0.0 { (0.0f32).to_bits() | (b & 0x8000_0000) } else { r.to_bits() };
        }
    }
    if m.abs {
        b &= 0x7fff_ffff;
    }
    if m.neg {
        b ^= 0x8000_0000;
    }
    b
}

/// [`Sel::fold_zero_sums`]'s facts about a value: it is never -0.0.
const NEVER_NEG_ZERO: u8 = 1;
/// And: some reader's result depends on the sign of its zero.
const ZERO_SIGN_SEEN: u8 = 2;
/// And: it is a product, or a copy of one.
const PRODUCT: u8 = 4;

/// The constant a source is, its modifiers applied; `known` holds the
/// registers' ([`Sel::fold_constants`]).
fn known_value(s: Option<SelSrc>, known: &[Option<u32>]) -> Option<u32> {
    match s? {
        SelSrc::Imm(k) => Some(k),
        SelSrc::Virtual { v, mods } => known.get(v.0 as usize).copied().flatten().map(|k| fold_mods(k, mods)),
        SelSrc::Fixed { .. } => None,
    }
}

/// `step(edge, x)` as one group: `groups[i]`, when it is the last of the
/// three the front end writes (builtin_call.rs), `b2f(not(x < edge))`, is
/// `x >= edge ? 1.0 : 0.0`, the `scmp` pco emits for NIR's `sge`. The two
/// differ for a NaN operand alone (1.0 and 0.0), whose result GLSL ES leaves
/// undefined; NIR rewrites `inot(flt(a, b))` to `fge(a, b)` on the same
/// ground. The compare and the not go when nothing else reads them.
fn step_of(groups: &[SelGroup], i: usize, defs: &[u8], def_at: &[u32]) -> Option<SelGroup> {
    use ir::AluOp::{B2f, Bnot, Flt};
    let once = |v: VReg| defs.get(v.0 as usize) == Some(&1);
    /* the one group that writes `s`, before group `i` */
    let writer = |s: Option<SelSrc>| -> Option<&SelGroup> {
        let SelSrc::Virtual { v, mods } = s? else { return None };
        let at = *def_at.get(v.0 as usize)? as usize;
        (once(v) && mods == Mods::default() && at < i).then(|| groups.get(at)).flatten()
    };
    let g = groups.get(i).filter(|g| g.op == SelOp::Alu(B2f))?;
    let not = writer(g.srcs[0]).filter(|n| n.op == SelOp::Alu(Bnot))?;
    let less = writer(not.srcs[0]).filter(|l| l.op == SelOp::Alu(Flt))?;
    /* read here what the compare read there */
    let same = |s: &SelSrc| match s {
        SelSrc::Virtual { v, .. } => once(*v),
        SelSrc::Fixed { bank, .. } => matches!(bank, Bank::Shared | Bank::Special | Bank::VtxIn),
        SelSrc::Imm(_) => true,
    };
    less.srcs[..2].iter().flatten().all(same).then_some(SelGroup {
        op: SelOp::Machine(MachineOp::Scmp(super::sel::FloatTest::Ge)),
        ty: OpType::F32,
        dst: g.dst,
        srcs: [less.srcs[0], less.srcs[1], None],
    })
}

/// A look-up's gradients: d/dx and d/dy of up to three coordinates.
type Gradients = [[Option<SelSrc>; 2]; 3];

/// A stacked image's gradients, computed in the shader: `[[du/dx, du/dy],
/// [dv/dx, dv/dy]]` ([`Sel::sample_grads`]).
type UvGradients = [[SelSrc; 2]; 2];

/// What a shadow look-up's compare per texel reads ([`Sel::pcf_taps`]):
/// the footprints gathered at the two levels (the same one twice unless a
/// MIPMAP_LINEAR filter blends), those levels as integers, the blend
/// weight of the second, whether the filter within the level is NEAREST
/// (`None`: LINEAR, as the key says, [`shadow_filter`]), and the
/// coordinate the footprints are at. A cube's ([`Sel::pcf_cube_taps`])
/// also says which tap of each footprint is past a corner of the face, and
/// its face is square: the level's width both ways.
///
/// `t` is `None` when the sampler has one level to read
/// ([`mip_free`]): then only the first footprint and level are filled.
struct Pcf {
    taps: [[SelSrc; 4]; 2],
    corners: Option<[[SelSrc; 4]; 2]>,
    levels: [SelSrc; 2],
    t: Option<SelSrc>,
    nearest: Option<SelSrc>,
    uv: [SelSrc; 2],
    square: bool,
}

struct Sel<'a> {
    m: &'a ir::Module<'a>,
    /// The attribute locations that get registers (`abi::attribs_placed`):
    /// a location's vertex-input registers follow those below it. Of the
    /// module `select` was given, as the record's are, not of `m`, which
    /// the unroller may have left with fewer loads.
    attribs_read: super::abi::VtxinWidths,
    /// The registers `gl_VertexID` and `gl_InstanceID` are read from
    /// (`abi::vs_id_regs`), of the same module.
    id_regs: (Option<u16>, Option<u16>),
    arena: &'a Arena<'a>,
    /// The slot lanes each kept loop carries
    /// ([`crate::shaderc::online::local_live`]), of those [`Sel::loop_`]
    /// finds the body writes.
    live: crate::shaderc::online::local_live::LocalLive<'a>,
    /// The register each local slot's components currently live in.
    ///
    /// Four per slot. `if_convert` redirects them while it selects an arm --
    /// the same table the GC7000 side keeps (`src/shaderc/online/select.rs`)
    /// and for the same reason: every read and every write of a slot goes
    /// through `local_reg`, and one of them missing the redirection is a
    /// shader that computes the wrong thing without failing.
    locals_in: &'a mut [VReg],
    /// By value and lane: the register a `LoadLocal` read, fixed when it
    /// ran. A load's value is the slot's value AT the load (the IR is SSA
    /// in straight-line code); resolving it to the slot's register at each
    /// USE read whatever a later store put there -- `x = i++` got the
    /// incremented `i`, and `gl_FragColor = c; c = ...;` the new `c`.
    loaded: &'a mut [VReg],
    /// The next virtual register to hand out, for scratch this file invents.
    next_vreg: u32,
    /// Where a texture sample writes its four lanes, when not into its own
    /// value's registers: a shadow look-up samples the depth into a scratch
    /// block through the plain look-up's arm, then compares
    /// ([`Sel::shadow_compare`]). `None` everywhere else.
    tex_dst: Option<VReg>,
    /// The flattened `if` arms the walk is inside ([`Sel::if_convert`]
    /// without `pred`), outermost first. Both arms of such an `if` run, so
    /// a look-up in one runs on every instance with whatever its operands
    /// hold where the arm is not taken; [`Sel::guard_sample`] selects them
    /// through these. A fixed array, as [`Sel::guards`] is: neither takes
    /// scratch from the arena.
    flat_arms: [FlatArm; MAX_FLAT_ARMS],
    /// How many of [`Sel::flat_arms`] are in force.
    flat_depth: usize,
    /// The operands [`Sel::guard_sample`] selected since the walk last
    /// entered or left a flattened arm, (operand, safe value, guarded):
    /// a later look-up of the same arm reads the same guarded register
    /// (an arm's eight `textureLodOffset`s of one coordinate select it
    /// once). Emptied at every arm boundary, where the condition changes.
    guards: [Option<(SelSrc, SelSrc, SelSrc)>; GUARD_CACHE],
    /// The next of [`Sel::guards`] to fill, round robin.
    guards_next: usize,
    groups: AVec<'a, SelGroup>,
    inputs: AVec<'a, (ir::IoSlot, [Option<VReg>; 4])>,
    outputs: AVec<'a, (ir::IoSlot, [Option<SelSrc>; 4])>,
    /// See [`Selected::discard`].
    discard: Option<SelSrc>,
    /// See [`Selected::alpha_to_one`].
    alpha_to_one: Option<(SelSrc, SelSrc)>,
    /// The loops the unroller kept as loops (`unroll::Trip`).
    trips: &'a [super::unroll::Trip],
    /// `gl_FragCoord.x` and `.y`, computed once at the program's start
    /// (`frag_coord_prologue`).
    frag_coord: [Option<VReg>; 2],
    /// `gl_PointCoord.st`, filled by the chain's point-sprite iterator.
    point_coord: [Option<VReg>; 2],
    /// The execution mask counter, once a loop has needed it (set up once,
    /// before the first such loop: `MachineOp::CndInit`).
    emc: Option<VReg>,
    /// `gl_FrontFacing`, computed once at the program's start
    /// (`front_face_prologue`).
    front_facing: Option<VReg>,
    /// `gl_FragCoord.z` and `.w`, filled by the chain's plane iterators.
    frag_zw: [Option<VReg>; 2],
    /// Kept loops the walk is inside ([`Self::loop_`]): a value computed at
    /// depth 0 is computed on every path, before everything after it.
    loop_depth: u32,
    /// How many arms run under the execution mask (`if_convert`'s masked
    /// form) the walk is inside: a value computed there exists only in that
    /// arm's instances, so nothing computed there is cached for later.
    mask_depth: u32,
    /// 1/Q and W's two slopes, once computed at loop depth 0
    /// ([`Self::plane_gradients`]).
    grad_w: Option<[SelSrc; 3]>,
    /// Gradients computed at loop depth 0, by varying location and swizzle,
    /// for the next look-up of the same coordinate to reuse (each read of a
    /// varying is a value of its own, so the key is the varying).
    grad_cache: [Option<(u8, [u8; 4], Gradients)>; 4],
    /// Block members read with `ld` ([`SharedLayout`]); `None`, every
    /// uniform dword is a shared register as before.
    layout: Option<SharedLayout<'a>>,
    /// The colour goes to an unsigned normalised target ([`select_unorm`]).
    unorm_colour: bool,
}

impl<'a> Sel<'a> {
    /// Where the driver's words start ([`driver_top`]).
    fn top(&self) -> u16 {
        driver_top(self.m, self.layout.as_ref())
    }

    /// How a read of `lanes` flat dwords from `d` is served
    /// ([`SharedLayout`]): from the shared registers (a default row inside
    /// the prefix), or with `ld` (one member row's, or a default row's past
    /// the prefix). A read whose lanes leave one member's row or one block,
    /// mix default and member dwords, or cross the prefix's end, is refused
    /// by name: no one register read or `ld` serves it.
    fn uniform_read(&self, d: u32, lanes: u32) -> Result<UniformRead, SelectError> {
        use super::ubo_rows::{Refusal, Row};
        let Some(l) = &self.layout else { return Ok(UniformRead::Shared) };
        let lanes = lanes.max(1);
        let row = l.rows.read(d, lanes).map_err(|r| {
            SelectError::Unsupported(match r {
                Refusal::DefaultAndBlock => "a uniform read across default and block-member dwords",
                Refusal::LeavesRow => "a uniform read across two block members' rows",
                Refusal::CrossesBlocks => "a uniform read across two uniform blocks",
                Refusal::Padding | Refusal::NotStrided => "a uniform-block read the std140 layout does not place",
            })
        })?;
        let prefix = u32::from(l.loads.pair);
        Ok(match row {
            Row::Member { block, .. } => UniformRead::Memory { block: Some(block) },
            Row::Default if d + lanes <= prefix => UniformRead::Shared,
            Row::Default if d >= prefix => UniformRead::Memory { block: None },
            Row::Default => {
                return Err(SelectError::Unsupported("a uniform read across the end of the shared-register prefix"))
            }
        })
    }

    /// A read with `ld` of a default row past the shared prefix: `comps`
    /// dwords at `offset` of the draw's copy of the flat array into value
    /// `id`'s registers (docs/notes/pvr-ubo-memory-load.md §2).
    fn load_array(
        &mut self,
        id: ir::InstrId,
        offset: super::ubo_rows::MemberOffset,
        comps: u32,
    ) -> Result<(), SelectError> {
        self.load_run(id, super::ubo_rows::Base::Array, offset, 0, comps)
    }

    /// A block member's read with `ld` from its bound buffer, in place
    /// (§9): each run of lanes adjacent in the buffer ([`super::ubo_rows::runs`])
    /// is one `ld` at its first lane's byte, plus, for a run-time index, the
    /// clamped index `index` times the element's byte stride `step`.
    fn load_block(
        &mut self,
        id: ir::InstrId,
        at: super::ubo_rows::BlockBytes,
        lanes: u32,
        index: Option<(SelSrc, u32)>,
    ) -> Result<(), SelectError> {
        use super::ubo_rows::{runs, Base, MemberOffset};
        use ir::AluOp::{Iadd, Imul};
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let scaled = match index {
            Some((i, step)) => Some(self.fresh_group(SelOp::Alu(Imul), [Some(i), imm(step), None])?),
            None => None,
        };
        for (first, n) in runs(&at.lane, lanes) {
            let byte = at.lane[first as usize];
            let offset = match scaled {
                None => SelSrc::Imm(byte),
                Some(o) if byte == 0 => o,
                Some(o) => self.fresh_group(SelOp::Alu(Iadd), [Some(o), imm(byte), None])?,
            };
            self.load_run(id, Base::Block(at.block), MemberOffset::Bytes(offset), first, n)?;
        }
        Ok(())
    }

    /// One `ld` of `n` dwords at `offset` from `base`'s address into lanes
    /// `first..first + n` of value `id`: the address sum, `ld` into a fresh
    /// run and its `wdf` (§2), then a copy of each lane into the value's
    /// register. `forward_copies` lets the readers read the run itself; the
    /// copies keep the run out of the joins `if_convert` renames, which
    /// rename one register, not a run.
    fn load_run(
        &mut self,
        id: ir::InstrId,
        base: super::ubo_rows::Base,
        offset: super::ubo_rows::MemberOffset,
        first: u32,
        n: u32,
    ) -> Result<(), SelectError> {
        let loads = self.layout.map(|l| l.loads).unwrap_or_default();
        let burst = n.clamp(1, LANES) as u8;
        let addr = VReg(self.next_vreg);
        let run = VReg(self.next_vreg + 2);
        self.next_vreg += 2 + u32::from(burst);
        let groups = loads
            .load(base, offset, burst, addr, run)
            .ok_or(SelectError::Unsupported("a uniform-block member read without its address pair"))?;
        for g in groups {
            self.emit(g)?;
        }
        for k in 0..u32::from(burst) {
            self.emit(SelGroup {
                op: SelOp::Copy,
                ty: OpType::F32,
                dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), first + k))),
                srcs: [Some(SelSrc::Virtual { v: VReg(run.0 + k), mods: Mods::default() }), None, None],
            })?;
        }
        Ok(())
    }

    /// A constant-offset uniform read with `ld` ([`UniformRead::Memory`]):
    /// a member's from its block, a default row's from the flat array.
    fn load_memory(&mut self, id: ir::InstrId, dword_off: u32, comps: u32) -> Result<(), SelectError> {
        match self.uniform_read(dword_off, comps)? {
            UniformRead::Memory { block: Some(_) } => {
                let at = self.block_bytes(dword_off, comps)?;
                self.load_block(id, at, comps, None)
            }
            _ => self.load_array(id, super::ubo_rows::MemberOffset::Dword(dword_off), comps),
        }
    }

    /// [`super::ubo_rows::UboRows::block_bytes`], refused by name.
    fn block_bytes(&self, d: u32, lanes: u32) -> Result<super::ubo_rows::BlockBytes, SelectError> {
        let l = self.layout.ok_or(SelectError::Unsupported("a uniform-block member read without its address pair"))?;
        l.rows
            .block_bytes(d, lanes.max(1))
            .map_err(|_| SelectError::Unsupported("a uniform-block read the std140 layout does not place"))
    }

    /// The register a value's component lives in.
    ///
    /// Four per value whether the value uses four or one. Dense numbering
    /// would save the allocator nothing -- it maps what it is given -- and
    /// costs this file the one property that makes it readable: `VReg` is a
    /// pure function of `(value, component)`, so no table can disagree with
    /// it.
    fn reg(v: ir::ValueId, lane: u32) -> VReg {
        VReg(v.0 * LANES + lane)
    }

    /// The register block a declared fragment input lands in.
    ///
    /// After the values and the local slots. A varying gets ONE block however
    /// many times the shader reads it, because the builder iterates it once;
    /// giving each read its own would be one iterator per read.
    fn varying_reg(&self, idx: usize, lane: u32) -> VReg {
        VReg((self.m.instrs.len() as u32 + Self::slots(self.m) + idx as u32) * LANES + lane)
    }

    /// The local slots: the module's, and in a shader that discards one
    /// more after them, the discard flag. A `discard` is a store of `true`
    /// to it, so an `if` joins it like any other slot and the flag at the
    /// end is whether this fragment was discarded on the path it took.
    fn slots(m: &ir::Module<'_>) -> u32 {
        m.locals.len() as u32 + u32::from(Self::discards(m))
    }

    /// A fragment shader that discards, or one compiled for the draw's
    /// sample state ([`crate::shaderc::LodKey::sample_kill`]): both carry
    /// the epilogue, whose sample mask and alpha-to-coverage kill samples.
    fn discards(m: &ir::Module<'_>) -> bool {
        m.stage == SHC_STAGE_FRAGMENT
            && (crate::shaderc::compile_lod_key().sample_kill
                || m.instrs.iter().any(|op| matches!(op, ir::Op::Discard)))
    }

    /// The discard flag's slot, in a shader that discards.
    fn discard_local(&self) -> Option<ir::LocalId> {
        Self::discards(self.m).then_some(ir::LocalId(self.m.locals.len() as u32))
    }

    /// Which declaration a varying location is, by position in the module's
    /// input list -- the same question `Selected::inputs` answers, asked once.
    fn varying_index(&self, loc: u8) -> Option<usize> {
        self.m.inputs.iter().position(|d| d.kind == ir::IoKind::Varying && d.location == loc)
    }

    /// Fill [`Selected::inputs`] for every varying the shader reads.
    ///
    /// Declared and never read gets no block and no row: the builder would
    /// otherwise emit an iterator for a coefficient nothing consumes.
    fn declare_inputs(&mut self) -> Result<(), SelectError> {
        for (idx, d) in self.m.inputs.iter().enumerate() {
            if d.kind != ir::IoKind::Varying {
                continue;
            }
            let read = self
                .m
                .instrs
                .iter()
                .any(|op| matches!(op, ir::Op::LoadInput { slot: ir::IoSlot::Varying(l), .. } if *l == d.location));
            if !read {
                continue;
            }
            let mut regs: [Option<VReg>; 4] = [None; 4];
            for (lane, r) in regs.iter_mut().enumerate().take(d.components as usize) {
                *r = Some(self.varying_reg(idx, lane as u32));
            }
            self.inputs.push(self.arena, (ir::IoSlot::Varying(d.location), regs))?;
        }
        /* `gl_PointCoord`: two registers the chain's point-sprite iterator
         * fills, like a varying's. */
        if self.m.stage == SHC_STAGE_FRAGMENT
            && self.m.instrs.iter().any(|op| matches!(op, ir::Op::LoadInput { slot: ir::IoSlot::PointCoord, .. }))
        {
            let (s, t) = (VReg(self.next_vreg), VReg(self.next_vreg + 1));
            self.next_vreg += 2;
            self.point_coord = [Some(s), Some(t)];
            self.inputs.push(self.arena, (ir::IoSlot::PointCoord, [Some(s), Some(t), None, None]))?;
        }
        /* `gl_FragCoord.z` and `.w`: iterated with no divide from the Z and
         * W coefficient sets (Mesa pco_trans_nir.c trans_load_input_fs,
         * VARYING_SLOT_POS, NOPERSPECTIVE), registers the chain fills like a
         * varying's. Both are declared; `prune_frag_zw` drops the one the
         * program does not read, so only what is read is iterated, as pco
         * does. */
        if reads_frag_coord(self.m) {
            let (z, w) = (VReg(self.next_vreg), VReg(self.next_vreg + 1));
            self.next_vreg += 2;
            self.frag_zw = [Some(z), Some(w)];
            self.inputs.push(self.arena, (ir::IoSlot::FragCoord, [None, None, Some(z), Some(w)]))?;
        }
        /* The W plane's value (gl_FragCoord.w's iterate), which exact
         * gradients divide by (`plane_gradients`), when the program does not
         * read gl_FragCoord itself. */
        if self.frag_zw[1].is_none() && self.m.instrs.iter().any(|op| self.gradients_for(op).is_some()) {
            let w = VReg(self.next_vreg);
            self.next_vreg += 1;
            self.frag_zw = [None, Some(w)];
            self.inputs.push(self.arena, (ir::IoSlot::FragCoord, [None, None, None, Some(w)]))?;
        }
        Ok(())
    }

    /// [`gradients_for`] for this module.
    fn gradients_for(&self, op: &ir::Op) -> Option<u32> {
        gradients_for(self.m, op)
    }

    /// Exact per-pixel gradients of the `n` coordinates of `coord`, a smooth
    /// varying (`gradients_for`), as the [`SelOp::SampleGrad`] groups a
    /// [`SmpLod::Gradients`] sample takes.
    ///
    /// The iterator gives u = P / Q, P the component's plane and Q the W
    /// plane (`ditrp`), both linear in the pixel's x and y: so du/dx =
    /// (A_P - u A_Q) / Q and du/dy = (B_P - u B_Q) / Q, from the planes'
    /// A and B coefficients (`SelOp::PlaneCoeff`) and Q iterated with no
    /// divide (gl_FragCoord.w's register). This is the derivative dEQP's
    /// reference takes at the pixel; the TPU's own takes one per 2x2 quad.
    fn plane_gradients(&mut self, coord: ir::Src, n: u32) -> Result<(), SelectError> {
        use ir::AluOp::{Ffma, Fmul};
        /* Computed at loop depth 0 and outside any arm that runs under the
         * execution mask, a value is computed on every path before all that
         * follows (a flattened or predicated `if` runs both arms), so a
         * later look-up of the same coordinate reuses it; inside a kept loop
         * or a masked arm it is computed afresh. */
        let top = self.loop_depth == 0 && self.mask_depth == 0;
        let Some(ir::Op::LoadInput { slot: ir::IoSlot::Varying(loc), .. }) = self.m.def(coord.val).copied() else {
            return Err(SelectError::Unsupported("exact gradients of a value that is not a varying"));
        };
        let hit = self
            .grad_cache
            .iter()
            .flatten()
            .find(|(l, sw, _)| top && *l == loc && *sw == coord.swizzle)
            .map(|(_, _, d)| *d);
        let all = match hit {
            Some(d) => d,
            None => {
                let [rq, wa, wb] = self.w_plane(top)?;
                /* A - u A_Q as one fmad, -u * A_Q + A; then times 1/Q */
                let mut all = [[None; 2]; 3];
                for (k, d) in all.iter_mut().enumerate().take(n as usize) {
                    let c = self.src(coord, k as u32)?;
                    let SelSrc::Virtual { v, mods } = c else {
                        return Err(SelectError::Unsupported("a varying component that is not a register"));
                    };
                    let neg_c = SelSrc::Virtual { v, mods: Mods { neg: !mods.neg, ..mods } };
                    for (term, wq) in [(0u8, wa), (1, wb)] {
                        let pa = self.fresh_typed(SelOp::PlaneCoeff { term }, OpType::F32, [Some(c), None, None])?;
                        let e = self.fresh_typed(SelOp::Alu(Ffma), op_type(Ffma), [Some(neg_c), Some(wq), Some(pa)])?;
                        d[usize::from(term)] =
                            Some(self.fresh_typed(SelOp::Alu(Fmul), op_type(Fmul), [Some(e), Some(rq), None])?);
                    }
                }
                if top {
                    if let Some(slot) = self.grad_cache.iter_mut().find(|x| x.is_none()) {
                        *slot = Some((loc, coord.swizzle, all));
                    }
                }
                all
            }
        };
        /* the markers back to back: nothing may come between them and their
         * sample (`eliminate_dead`) */
        for d in &all[..n as usize] {
            self.emit(SelGroup { op: SelOp::SampleGrad, ty: OpType::F32, dst: None, srcs: [d[0], d[1], None] })?;
        }
        Ok(())
    }

    /// The W plane as exact gradients take it: `[1/Q, A_Q, B_Q]`, Q
    /// iterated with no divide (gl_FragCoord.w's register), kept for later
    /// look-ups when computed at the top level (`top`, see
    /// [`Self::plane_gradients`]).
    fn w_plane(&mut self, top: bool) -> Result<[SelSrc; 3], SelectError> {
        use ir::AluOp::Frcp;
        if let Some(w) = self.grad_w.filter(|_| top) {
            return Ok(w);
        }
        let q = self.frag_zw[1].ok_or(SelectError::Unsupported("exact gradients without the W plane"))?;
        let q = SelSrc::Virtual { v: q, mods: Mods::default() };
        let rq = self.fresh_typed(SelOp::Alu(Frcp), op_type(Frcp), [Some(q), None, None])?;
        let wa = self.fresh_typed(SelOp::PlaneCoeff { term: 0 }, OpType::F32, [None; 3])?;
        let wb = self.fresh_typed(SelOp::PlaneCoeff { term: 1 }, OpType::F32, [None; 3])?;
        if top {
            self.grad_w = Some([rq, wa, wb]);
        }
        Ok([rq, wa, wb])
    }

    /// Exact per-pixel gradients of a projective native 3D look-up
    /// (`textureProj(sampler3D, p)`, `gradients_for` with `proj`) at the
    /// quotients `u = [p.x/p.w, p.y/p.w, p.z/p.w]` the sample takes, `r`
    /// being 1/p.w ([`Self::tex_coords_r`]), as the three
    /// [`SelOp::SampleGrad`] groups of a [`SmpLod::Gradients`] sample.
    ///
    /// Each component c_k = P_k / Q and the divisor p.w = P_w / Q are
    /// iterated over the same W plane Q, so u_k = P_k / P_w, a ratio of two
    /// planes linear in x and y: du_k/dx = (A_k - u_k A_w) / P_w and
    /// du_k/dy = (B_k - u_k B_w) / P_w, with P_w = p.w * Q, so 1/P_w =
    /// r / Q. The 2D form of [`Self::plane_gradients`] with p.w's plane in
    /// place of W's. The TPU scales each by the level's width, height and
    /// depth, as it does a `textureGrad`'s (pco_nir_tex.c:274-283). Not
    /// cached: the quotients are this look-up's own values.
    fn proj_plane_gradients(&mut self, coord: ir::Src, u: [SelSrc; 3], r: SelSrc) -> Result<(), SelectError> {
        use ir::AluOp::{Ffma, Fmul};
        let top = self.loop_depth == 0 && self.mask_depth == 0;
        if !matches!(self.m.def(coord.val), Some(ir::Op::LoadInput { slot: ir::IoSlot::Varying(_), .. })) {
            return Err(SelectError::Unsupported("exact gradients of a value that is not a varying"));
        }
        let [rq, _, _] = self.w_plane(top)?;
        let rpw = self.fresh_typed(SelOp::Alu(Fmul), op_type(Fmul), [Some(r), Some(rq), None])?;
        let pw = self.src(coord, 3)?;
        if !matches!(pw, SelSrc::Virtual { .. }) {
            return Err(SelectError::Unsupported("a varying component that is not a register"));
        }
        let wab = [
            self.fresh_typed(SelOp::PlaneCoeff { term: 0 }, OpType::F32, [Some(pw), None, None])?,
            self.fresh_typed(SelOp::PlaneCoeff { term: 1 }, OpType::F32, [Some(pw), None, None])?,
        ];
        let mut all = [[None; 2]; 3];
        for (k, d) in all.iter_mut().enumerate() {
            let c = self.src(coord, k as u32)?;
            if !matches!(c, SelSrc::Virtual { .. }) {
                return Err(SelectError::Unsupported("a varying component that is not a register"));
            }
            let SelSrc::Virtual { v, mods } = u[k] else {
                return Err(SelectError::Unsupported("a projected coordinate that is not a register"));
            };
            let neg_u = SelSrc::Virtual { v, mods: Mods { neg: !mods.neg, ..mods } };
            for term in [0u8, 1] {
                let pa = self.fresh_typed(SelOp::PlaneCoeff { term }, OpType::F32, [Some(c), None, None])?;
                let e = self.fresh_typed(
                    SelOp::Alu(Ffma),
                    op_type(Ffma),
                    [Some(neg_u), Some(wab[usize::from(term)]), Some(pa)],
                )?;
                d[usize::from(term)] =
                    Some(self.fresh_typed(SelOp::Alu(Fmul), op_type(Fmul), [Some(e), Some(rpw), None])?);
            }
        }
        for d in &all {
            self.emit(SelGroup { op: SelOp::SampleGrad, ty: OpType::F32, dst: None, srcs: [d[0], d[1], None] })?;
        }
        Ok(())
    }

    /// Drop the `gl_FragCoord.z` / `.w` inputs nothing reads after dead-code
    /// removal (the prologue reads x and y; a shader reading only those
    /// iterates neither plane).
    fn prune_frag_zw(&mut self) {
        let groups = self.groups.as_slice();
        let outs = self.outputs.as_slice();
        let read = |v: VReg| {
            let hit = |s: &SelSrc| matches!(s, SelSrc::Virtual { v: x, .. } if *x == v);
            groups.iter().any(|g| g.srcs.iter().flatten().any(hit))
                || outs.iter().any(|(_, c)| c.iter().flatten().any(hit))
                || self.discard.iter().any(hit)
        };
        let mut lanes = [None; 4];
        if let Some((_, l)) = self.inputs.as_slice().iter().find(|(slot, _)| *slot == ir::IoSlot::FragCoord) {
            lanes = *l;
        }
        for lane in &mut lanes {
            if lane.is_some_and(|v| !read(v)) {
                *lane = None;
            }
        }
        if let Some((_, l)) = self.inputs.as_mut_slice().iter_mut().find(|(slot, _)| *slot == ir::IoSlot::FragCoord) {
            *l = lanes;
        }
    }

    /// Bounds-checked rather than indexed: a slot the module does not declare
    /// is malformed IR, and a compiler that panics on malformed input is a
    /// compiler that takes the whole process down instead of returning a log
    /// line.
    fn local_reg(&self, local: ir::LocalId, lane: u32) -> Result<VReg, SelectError> {
        self.locals_in
            .get(local.0 as usize * LANES as usize + lane as usize)
            .copied()
            .ok_or(SelectError::Unsupported("a local slot the module does not declare"))
    }

    /// The register a slot's component lives in when nothing redirects it.
    fn local_home(m: &ir::Module<'_>, local: u32, lane: u32) -> VReg {
        VReg((m.instrs.len() as u32 + local) * LANES + lane)
    }

    /// One component of a source operand, with modifiers folded.
    ///
    /// `lane` is the DESTINATION component; the swizzle says which of the
    /// source's components it takes. Same rule as the GC7000 side and as
    /// `ir.md`'s `StoreLocal` note, because getting it backwards permutes a
    /// value silently.
    fn src(&self, s: ir::Src, lane: u32) -> Result<SelSrc, SelectError> {
        self.src_mods(s, lane, Mods::default())
    }

    fn src_mods(&self, s: ir::Src, lane: u32, mods: Mods) -> Result<SelSrc, SelectError> {
        let pick = u32::from(s.swizzle[lane as usize % 4]);
        let def = self.m.def(s.val).ok_or(SelectError::UndefinedValue(s.val))?;
        match *def {
            /* An immediate is an operand on this machine (`bbyp0bm_imm32`,
             * 33,013 in the corpus), so a constant costs no instruction and
             * no constant-file entry. */
            /* `SelSrc::Imm` carries no modifiers, so a modifier reaching a
             * constant is APPLIED to it here: `x - 1.0` arrives as
             * `x + neg(1.0)`, and before this the `neg` was dropped and the
             * program computed `x + 1.0` -- found by running our bytes
             * against pco's on main.vert (usc-backend, 2026-09-23). Exact:
             * floor of a float constant, then abs and negate as sign-bit
             * operations, the order a source modifier applies in. */
            ir::Op::ConstF32(v) => Ok(SelSrc::Imm(fold_mods(v[pick as usize % 4], mods))),
            ir::Op::ConstI32(v) if mods == Mods::default() => Ok(SelSrc::Imm(v[pick as usize % 4] as u32)),
            /* A bool is all-ones, the same convention both machines use. */
            ir::Op::ConstBool(v) if mods == Mods::default() => {
                Ok(SelSrc::Imm(if v[pick as usize % 4] { u32::MAX } else { 0 }))
            }
            ir::Op::ConstI32(_) | ir::Op::ConstBool(_) => {
                Err(SelectError::Unsupported("a float modifier on an integer or boolean constant"))
            }
            /* The shared file is readable as a source, so a uniform read is
             * folded into its consumer and produces no group of its own.
             *
             * **`reg` is the dword's offset in the UNIFORM BLOCK, not an
             * absolute shared-file register.** On this machine the sampler
             * descriptors sit at sh0 and the uniforms follow (`abi.md`:
             * "20-dword descriptors at sh0.., uniforms after"), so the base
             * depends on how many samplers the program keeps -- which is
             * decided below this seam, when the texture path exists. Whoever
             * emits adds the base.
             *
             * Today the two are the same number for every program that
             * selects, because a program with a sampler is refused at its
             * first fetch. That makes this a convention nobody can currently
             * violate and therefore one worth writing down before the texture
             * path makes it violable. Asked of pvrgpu-platform. */
            /* One read with `ld` where the load stands (`Sel::load_run`):
             * its value's registers. */
            ir::Op::LoadUniform { dword_off, comps } => {
                if self.uniform_read(u32::from(dword_off), u32::from(comps))? != UniformRead::Shared {
                    return Ok(SelSrc::Virtual { v: Self::reg(s.val, pick), mods });
                }
                Ok(SelSrc::Fixed { bank: Bank::Shared, reg: dword_off.wrapping_add(pick as u16), mods })
            }
            ir::Op::LoadInput { slot, .. } => self.input_src(slot, pick, mods),
            /* The three modifiers are encoded on the operand, so a value
             * produced by one of them IS its operand, carrying the modifier.
             * `builtins::shape` calls these `Shape::Modifier` for exactly
             * this reason; emitting a group for them would cost an `mbyp`
             * each and the corpus shows none. */
            /* The walk goes from the outermost operation in, so `mods` are
             * applied AFTER the one met here, and the hardware applies a
             * set in one order: floor, abs, negate. An inner negate under an
             * outer abs vanishes (|-x| = |x|); under an outer floor, and an
             * inner abs under an outer floor, no set says it -- `floor(-x)`
             * folded to `-floor(x)` and `floor(abs(x))` to `abs(floor(x))`,
             * found by running `fract(-y)` against the IR. Refused by name
             * until a consumer can ask for the value to be computed. */
            ir::Op::Alu(ir::AluOp::Fneg, ref a) => {
                if mods.flr {
                    return Err(SelectError::Unsupported("a floor of a negated value: no source modifier set says it"));
                }
                let neg = if mods.abs { mods.neg } else { !mods.neg };
                self.src_mods(swizzle_through(a[0], s.swizzle), lane, Mods { neg, ..mods })
            }
            ir::Op::Alu(ir::AluOp::Fabs, ref a) => {
                if mods.flr {
                    return Err(SelectError::Unsupported(
                        "a floor of an absolute value: no source modifier set says it",
                    ));
                }
                self.src_mods(swizzle_through(a[0], s.swizzle), lane, Mods { abs: true, ..mods })
            }
            ir::Op::Alu(ir::AluOp::Ffloor, ref a) => {
                self.src_mods(swizzle_through(a[0], s.swizzle), lane, Mods { flr: true, ..mods })
            }
            ir::Op::LoadLocal { index: None, .. } => {
                let v = self.loaded.get((s.val.0 * LANES + pick) as usize).copied().unwrap_or(UNLOADED);
                if v == UNLOADED {
                    return Err(SelectError::Unsupported("a local's value used before the load that reads it"));
                }
                Ok(SelSrc::Virtual { v, mods })
            }
            _ => Ok(SelSrc::Virtual { v: Self::reg(s.val, pick), mods }),
        }
    }

    fn input_src(&self, slot: ir::IoSlot, lane: u32, mods: Mods) -> Result<SelSrc, SelectError> {
        match slot {
            ir::IoSlot::Attrib(loc) => {
                Ok(SelSrc::Fixed { bank: Bank::VtxIn, reg: super::abi::vtxin_reg(self.attribs_read, loc, lane), mods })
            }
            /* The builder's iterator lands it in a register before the
             * program runs, so a read is an ordinary register read. */
            ir::IoSlot::Varying(loc) => {
                let idx = self
                    .varying_index(loc)
                    .ok_or(SelectError::Unsupported("a varying read that the module does not declare"))?;
                Ok(SelSrc::Virtual { v: self.varying_reg(idx, lane), mods })
            }
            ir::IoSlot::FragCoord => match lane {
                0 | 1 => match self.frag_coord[lane as usize] {
                    Some(v) => Ok(SelSrc::Virtual { v, mods }),
                    None => Err(SelectError::Unsupported("gl_FragCoord read before its prologue")),
                },
                _ => match self.frag_zw.get(lane as usize - 2).copied().flatten() {
                    Some(v) => Ok(SelSrc::Virtual { v, mods }),
                    None => Err(SelectError::Unsupported("gl_FragCoord.z or .w read outside a fragment shader")),
                },
            },
            ir::IoSlot::PointCoord => match self.point_coord.get(lane as usize).copied().flatten() {
                Some(v) => Ok(SelSrc::Virtual { v, mods }),
                None => Err(SelectError::Unsupported("gl_PointCoord read outside its two lanes")),
            },
            /* gl_VertexID / gl_InstanceID: the vtxin register the vertex
             * fetch writes it to (`abi::vs_id_regs`, the record's
             * vs_vertex_id_reg1 / vs_instance_id_reg1). */
            ir::IoSlot::VertexId | ir::IoSlot::InstanceId if self.m.stage != SHC_STAGE_FRAGMENT => {
                let (vid, iid) = self.id_regs;
                let reg = if slot == ir::IoSlot::VertexId { vid } else { iid };
                let reg = reg.ok_or(SelectError::Unsupported("a vertex built-in read the module does not load"))?;
                Ok(SelSrc::Fixed { bank: Bank::VtxIn, reg, mods })
            }
            ir::IoSlot::FrontFacing if self.m.stage == SHC_STAGE_FRAGMENT => match self.front_facing {
                Some(v) if lane == 0 => Ok(SelSrc::Virtual { v, mods }),
                _ => Err(SelectError::Unsupported("gl_FrontFacing read before its prologue")),
            },
            _ => Err(SelectError::Unsupported("a built-in fragment input: not agreed at the seam yet")),
        }
    }

    fn emit(&mut self, g: SelGroup) -> Result<(), SelectError> {
        let g = if self.flat_depth == 0 { g } else { self.guard_sample(g)? };
        self.groups.push(self.arena, g)?;
        Ok(())
    }

    /// A look-up inside a flattened `if` arm ([`Sel::flat_arms`]), with its
    /// operands selected through the arms' conditions: where the arm is not
    /// taken the TPU is handed level 0 at a valid coordinate, not what the
    /// arm's arithmetic made of the other path's values. The result is
    /// discarded there by the join, so the program computes the same; what
    /// changes is what the TPU is asked to fetch.
    ///
    /// Why: pco never issues such a look-up (its arms that sample are
    /// branched under the execution mask), and ours did. Qt Quick 3D's
    /// environment-map prefilter, at roughness 0, sampled the arm it does not
    /// take with a NaN level on every pass (`D_GGX(1, 0)` is 0/0), and the
    /// AM62P's first such draw never completed (docs/notes/pvr-prefilter-stall.md).
    ///
    /// Guarded: the level word of an explicit level (`textureLod`,
    /// `texelFetch`) or a bias; and, of a form whose level is not the
    /// hardware's own, the coordinates where the arm also computes the
    /// level, and a cube's direction always (the face is chosen from it).
    /// Not guarded:
    /// - an operand that is the same whether the arm runs or not: an
    ///   immediate, a uniform, an input (`Sel::is_input`), and exact plane
    ///   gradients, made of a varying and its planes alone. Guarding the
    ///   gradients moved femtovg's programs (Slint's) by 392 bytes for
    ///   nothing. A `textureGrad`'s explicit gradients (and a stacked
    ///   image's, computed from them) are not guarded either;
    /// - the coordinates of a constant level (`textureLod(s, p, 0.0)`): the
    ///   TPU reads that level of the chain and wraps or clamps within it.
    ///   Guarding them as well put 96bc0c44f5554256.frag (a Qt Quick 3D
    ///   effect: FXAA, glow, lens flare; 102 such look-ups in its arms once
    ///   unrolled) past the 4 MiB scratch at register allocation;
    /// - an implicit level's coordinates (and a projective divisor): the TPU
    ///   takes that level from the quad's coordinates, and a neighbour's
    ///   value replaced by a constant would move the level of an instance
    ///   that does run the arm.
    ///
    /// A guarded operand is selected once per arm ([`Sel::guards`]), and the
    /// arms' condition once per arm ([`Sel::arm_active`]).
    fn guard_sample(&mut self, g: SelGroup) -> Result<SelGroup, SelectError> {
        let SelOp::Sample { proj, lod, cube, fetch, .. } = g.op else { return Ok(g) };
        /* the sample's cube z, native-array layer address and gradients, in
         * the groups right before it: taken off, guarded, and put back, so
         * they stay adjacent to it (the guard's own groups go before them) */
        let mut before = [None; 8];
        let mut n = 0usize;
        while n < before.len() {
            match self.groups.as_slice().last() {
                Some(x) if matches!(x.op, SelOp::SampleZ { .. } | SelOp::SampleAddr | SelOp::SampleGrad) => {
                    before[n] = self.groups.pop();
                    n += 1;
                }
                _ => break,
            }
        }
        let explicit = matches!(lod, SmpLod::Replace | SmpLod::Gradients);
        let f = |x: f32| SelSrc::Imm(x.to_bits());
        let guard = |s: &mut Self, x: Option<SelSrc>, safe: SelSrc| -> Result<Option<SelSrc>, SelectError> {
            let key = match x {
                /* an immediate, a uniform, a special or coefficient
                 * register, an input (`Sel::is_input`): the same value
                 * whether the arm is taken or not, not what its arithmetic
                 * made of the other path (an indexed read's index may be) */
                None | Some(SelSrc::Imm(_)) => return Ok(x),
                Some(SelSrc::Fixed { bank: Bank::Shared | Bank::Special | Bank::Coeff | Bank::VtxIn, .. }) => {
                    return Ok(x)
                }
                Some(SelSrc::Virtual { v, .. }) if s.is_input(v) => return Ok(x),
                Some(k) => k,
            };
            if let Some((_, _, out)) = s.guards.iter().flatten().find(|(k, v, _)| *k == key && *v == safe) {
                return Ok(Some(*out));
            }
            let x = match key {
                /* a modifier is a source modifier, carried by a move of
                 * its own, as `cube_uv` makes |d| and -d */
                SelSrc::Virtual { mods, .. } | SelSrc::Fixed { mods, .. } if mods != Mods::default() => {
                    s.fresh_typed(SelOp::Copy, OpType::F32, [Some(key), None, None])?
                }
                _ => key,
            };
            /* the arms' condition, made only when an operand needs it */
            let (active, inverted) = s.arm_active()?;
            let op = ir::AluOp::Bcsel;
            let srcs = if inverted { [Some(active), Some(safe), Some(x)] } else { [Some(active), Some(x), Some(safe)] };
            let out = s.fresh_typed(SelOp::Alu(op), op_type(op), srcs)?;
            s.guards[s.guards_next] = Some((key, safe, out));
            s.guards_next = (s.guards_next + 1) % GUARD_CACHE;
            Ok(Some(out))
        };
        let mut g = g;
        /* the level word (an explicit level, a bias) */
        let mut level_guarded = false;
        if !proj && lod.in_block() {
            let l = guard(self, g.srcs[2], f(0.0))?;
            level_guarded = l != g.srcs[2];
            g.srcs[2] = l;
        }
        /* Gradients are left: an exact plane gradient of a varying read as
         * it is (`plane_gradients`) is made of the varying, its plane
         * coefficients and the W plane alone -- the same whether the arm
         * runs or not -- and so is that look-up's coordinate; a
         * `textureGrad`'s are the program's own values
         * (`explicit_gradients`, `sample_grads`). */
        /* the coordinates, where the arm also makes the level, and a cube's
         * direction (the face is chosen from it) whatever the level; where
         * the arm is off, a cube's direction is (1, 0, 0), a texelFetch's
         * texel (0, 0) at its centre as every fetch is (0.5, 0.5 in texels),
         * any other look-up's coordinate (0, 0). A native 3D sample is a
         * `dmn` 3d one too (`cube`, its SampleZ `vol`) but has no face to
         * choose: it is guarded as a 2D look-up is, its third coordinate
         * as the other two (0.5 for a fetch, at texel (0, 0, 0)'s centre). */
        let vol = before[..n].iter().flatten().any(|b| b.op == SelOp::SampleZ { vol: true });
        let cube = cube && !vol;
        if explicit && (level_guarded || cube) {
            let (x, y) = match (cube, fetch) {
                (true, _) => (1.0, 0.0),
                (false, true) => (0.5, 0.5),
                (false, false) => (0.0, 0.0),
            };
            g.srcs[0] = guard(self, g.srcs[0], f(x))?;
            g.srcs[1] = guard(self, g.srcs[1], f(y))?;
            let z = if vol && fetch { 0.5 } else { 0.0 };
            for b in before[..n].iter_mut().flatten().filter(|b| matches!(b.op, SelOp::SampleZ { .. })) {
                b.srcs[0] = guard(self, b.srcs[0], f(z))?;
            }
            if proj {
                /* the divisor: 1 where the arm is off */
                g.srcs[2] = guard(self, g.srcs[2], f(1.0))?;
            }
        }
        for b in before[..n].iter().rev().flatten() {
            self.groups.push(self.arena, *b)?;
        }
        Ok(g)
    }

    /// Is `v` a lane of a varying or another input the prologue loads?
    fn is_input(&self, v: VReg) -> bool {
        self.inputs.as_slice().iter().any(|(_, lanes)| lanes.contains(&Some(v)))
    }

    /// Enter a flattened arm ([`Sel::flat_arms`]). One past
    /// [`MAX_FLAT_ARMS`] is counted and not kept: only a look-up there is
    /// refused ([`Sel::arm_active`]).
    fn enter_flat_arm(&mut self, c: SelSrc, then: bool) {
        if let Some(slot) = self.flat_arms.get_mut(self.flat_depth) {
            *slot = FlatArm { cond: c, then, active: None };
        }
        self.flat_depth += 1;
        self.guards = [None; GUARD_CACHE];
    }

    /// Enter an arm that runs under the execution mask (`masked`), or do
    /// nothing. The guards computed so far stay valid inside (computed
    /// before it, for every instance); one computed inside is not valid
    /// past it, nor in the other arm.
    fn enter_masked_arm(&mut self, masked: bool) {
        if masked {
            self.mask_depth += 1;
            self.guards = [None; GUARD_CACHE];
        }
    }

    /// Leave such an arm.
    fn leave_masked_arm(&mut self, masked: bool) {
        if masked {
            self.mask_depth -= 1;
            self.guards = [None; GUARD_CACHE];
        }
    }

    /// Leave the innermost flattened arm.
    fn leave_flat_arm(&mut self) {
        self.flat_depth -= 1;
        self.guards = [None; GUARD_CACHE];
    }

    /// Whether every flattened arm the walk is inside is taken: a value,
    /// and whether it is inverted (zero where taken, nonzero where not).
    /// The innermost arm's alone costs no group (its condition, inverted
    /// for an else arm); each arm inside another costs one select, made
    /// once per arm ([`FlatArm::active`]).
    fn arm_active(&mut self) -> Result<(SelSrc, bool), SelectError> {
        let op = ir::AluOp::Bcsel;
        let (zero, one) = (SelSrc::Imm(0), SelSrc::Imm(1));
        if self.flat_depth > MAX_FLAT_ARMS {
            return Err(SelectError::Unsupported("a look-up in flattened ifs nested more deeply than MAX_FLAT_ARMS"));
        }
        let mut prev: Option<(SelSrc, bool)> = None;
        for k in 0..self.flat_depth {
            let arm = self.flat_arms[k];
            if let Some(a) = arm.active {
                prev = Some(a);
                continue;
            }
            /* this arm's term is `cond` (then) or `cond == 0` (else); the
             * one around it, `p` (nonzero where taken) or `p` inverted:
             * where the term fails, the select's other source says "not
             * taken" in the polarity of the result, which is p's */
            let a = match prev {
                None => (arm.cond, !arm.then),
                Some((p, inv)) => {
                    let off = if inv { one } else { zero };
                    let srcs = if arm.then {
                        [Some(arm.cond), Some(p), Some(off)]
                    } else {
                        [Some(arm.cond), Some(off), Some(p)]
                    };
                    (self.fresh_typed(SelOp::Alu(op), op_type(op), srcs)?, inv)
                }
            };
            self.flat_arms[k].active = Some(a);
            prev = Some(a);
        }
        prev.ok_or(SelectError::Unsupported("a sample guard outside a flattened arm"))
    }

    /// One IR operation, expanded across its components.
    fn instr(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        match *op {
            /* A uniform read with `ld` (a block member's, or a default
             * row's past the shared prefix, `SharedLayout`) is the one
             * uniform read that is a group of its own: `ld` from the array's
             * address plus `4 * dword_off` (docs/notes/pvr-ubo-memory-load.md
             * §2). */
            ir::Op::LoadUniform { dword_off, comps }
                if self.uniform_read(u32::from(dword_off), u32::from(comps))? != UniformRead::Shared =>
            {
                self.load_memory(id, u32::from(dword_off), u32::from(comps))
            }
            /* Folded into their consumers by `src`, so they produce nothing
             * here. Reaching one of these as an instruction is not an error;
             * it means nothing needed it. */
            ir::Op::ConstF32(_)
            | ir::Op::ConstI32(_)
            | ir::Op::ConstBool(_)
            | ir::Op::LoadUniform { .. }
            | ir::Op::LoadInput { .. } => Ok(()),

            /* The registers the slot is in now, for every use of this
             * value (`Sel::loaded`). */
            ir::Op::LoadLocal { local, index: None, .. } => {
                for lane in 0..LANES {
                    let r = self.local_reg(local, lane)?;
                    if let Some(x) = self.loaded.get_mut((id.0 * LANES + lane) as usize) {
                        *x = r;
                    }
                }
                Ok(())
            }

            ir::Op::Alu(o, ref args) => self.alu(id, o, args),

            /* A store points the slot at the value's register: registers
             * are written once, so no load or output that read the slot
             * before can see this store. A value with a modifier, a
             * constant or a fixed register is copied into a fresh register
             * first (`SelOp::Copy`, `mbyp`: the bits unchanged). */
            ir::Op::StoreLocal { local, index: None, src, write_mask } => {
                for lane in 0..LANES {
                    if write_mask & (1 << lane) == 0 {
                        continue;
                    }
                    let from = self.src(src, lane)?;
                    self.store(local, lane, from)?;
                }
                Ok(())
            }

            ir::Op::StoreOutput { slot, src } => {
                let mut comps: [Option<SelSrc>; 4] = [None; 4];
                let n = self.output_components(slot);
                for (lane, c) in comps.iter_mut().enumerate().take(n) {
                    *c = Some(self.src(src, lane as u32)?);
                }
                /* A colour output narrower than a vec4 (`out int`, `out
                 * vec2`): its value has only the declared lanes, and reading
                 * the others read registers nothing writes -- refused as
                 * such when the value was an ALU result (dEQP-GLES3
                 * precision.int/uint fragment, `o_out = in0 + in1`). The
                 * components the shader does not write are undefined in GL,
                 * but the tail writes four registers and the discard
                 * epilogue reads the alpha, so they repeat lane 0. */
                if let ir::IoSlot::FragColor(loc) = slot {
                    let first = comps[0];
                    for c in comps.iter_mut().skip(self.colour_components(loc)) {
                        *c = first;
                    }
                }
                /* A slot stored again keeps the LAST value, per component:
                 * one entry per slot, so the epilogue writes each output
                 * dword once (visualization.vert assigns gl_Position twice,
                 * and was written twice to the same dwords). */
                if let Some((_, old)) = self.outputs.as_mut_slice().iter_mut().find(|(s, _)| *s == slot) {
                    for (o, c) in old.iter_mut().zip(comps) {
                        if c.is_some() {
                            *o = c;
                        }
                    }
                    return Ok(());
                }
                self.outputs.push(self.arena, (slot, comps))?;
                Ok(())
            }

            /* What selection would hand the builder for one `smp`, written
             * down at the lead's request so that pvrgpu-platform answers a
             * concrete question rather than designing in the dark. Five
             * things, and every one of them is known here and nowhere else:
             *
             * 1. **The coordinate, per component, as ordinary sources** --
             *    two for `Tex2D`, three for a cube map, and for the
             *    projective forms the divide has already happened in the
             *    front end (`ir.md`: `textureProj` is expanded), so the
             *    builder never sees a `w`.
             * 2. **The sampler binding**, as the GLSL-declared index. NOT a
             *    descriptor address: where the descriptor sits in the shared
             *    file is the base question under `LoadUniform` above, and it
             *    is decided below this seam.
             * 3. **The destination, per component.** ES 2.0's `texture2D`
             *    always yields four, but the consumer may read one -- the
             *    corpus is full of `.a` for a glyph -- and on a scalar
             *    machine a component nothing reads is a register and a cycle.
             *    So: four destination registers, each `Option`, `None` where
             *    nothing reads it.
             * 4. **The LOD**, which in ES 2.0 is exactly three cases and no
             *    more: implicit (fragment stage, the hardware computes the
             *    derivative), an explicit bias (`texture2D(s, c, bias)`,
             *    fragment only), and an explicit level (`texture2DLod`,
             *    vertex only -- and a vertex stage has no derivative, so an
             *    implicit fetch there is an error the front end already
             *    rejects). A fourth case would be ES 3.00 and is refused
             *    earlier.
             * 5. **Nothing about the texture's format, layout or state.**
             *    Selection knows none of it and must not appear to: the
             *    swizzle a format needs, the descriptor's dwords, whether
             *    the fetch is a `smp` or a gather, are the builder's.
             *
             * What I would NOT hand over, and why it matters that the answer
             * comes back rather than being assumed: whether `smp` is one
             * group or several, which phase it issues in, and whether its
             * result lands in a register or an internal one that a following
             * group must move. Those are the same class of fact as the
             * phases, and this file has none of them by design. */
            /* `texture2D(s, uv)` in a fragment shader: the marker the chain
             * expands (`SelOp::Sample`). The four results are this value's
             * four registers. The other forms -- bias, projective with a
             * level, cube, array, 3D -- and any fetch in a vertex shader take
             * other `smp` forms and are refused until each is transcribed. */
            /* `texture2DProj(s, p)` as pco emits it: the hardware divides,
             * given (x, y, q) in the data block and `smp`'s `proj`. IR v1
             * puts the divisor in lane 3 whatever the GLSL width (it was
             * lane 2 until then). */
            op @ ir::Op::Tex { sampler, coord, .. }
                if matches!(op.es100_tex(), Some((ir::Es100Tex::Tex2D | ir::Es100Tex::Tex2DProj, None))) =>
            {
                let mut proj = matches!(op.es100_tex(), Some((ir::Es100Tex::Tex2DProj, _)));
                let mut u = self.src(coord, 0)?;
                let mut v = self.src(coord, 1)?;
                let mut q = if proj { Some(self.src(coord, 3)?) } else { None };
                /* pvr_proj_divide: the divide in the shader, the quotient
                 * sampled as texture2D is (the TPU's level then comes from
                 * the quotient's derivatives; shaderc::pvr_proj_divide) */
                if let (true, Some(qv)) = (proj && crate::shaderc::proj_divide_enabled(), q) {
                    use ir::AluOp::{Fmul, Frcp};
                    let r = self.fresh_typed(SelOp::Alu(Frcp), op_type(Frcp), [Some(qv), None, None])?;
                    u = self.fresh_typed(SelOp::Alu(Fmul), op_type(Fmul), [Some(u), Some(r), None])?;
                    v = self.fresh_typed(SelOp::Alu(Fmul), op_type(Fmul), [Some(v), Some(r), None])?;
                    (proj, q) = (false, None);
                }
                let lod = if self.gradients_for(&op).is_some() {
                    self.plane_gradients(coord, 2)?;
                    SmpLod::Gradients
                } else {
                    SmpLod::Implicit
                };
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj, lod, fetch: false, offset: None, cube: false, layer: false, gather: false, ms: false },
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(u), Some(v), q],
                })
            }
            /* `textureLod(s, uv, lod)` on a 2D sampler in a fragment shader:
             * pco's `smp` with the level replacing the implicit one, the
             * level after the coordinates in the data block
             * (pco_nir_tex.c pco_emit_nir_smp: coordinates, divisor, level,
             * lookup); `texture(s, uv, bias)` the same with the bias in that
             * word and `lodm` bias. With a constant offset (`textureOffset`,
             * `textureLodOffset`) the block ends with the lookup word: u in
             * bits 0..5, v in 6..11, each truncated to its width as pco's
             * bitfield_insert does (rogue_hw_defs.h ROGUE_SMP_LOOKUP_*). */
            /* The same look-ups through an `isampler2D` / `usampler2D`
             * (`ret` I32 / U32): the group's type says so, and the sample is
             * built without `fcnorm`, as pco builds it for an integer
             * destination (pco_nir_tex.c:236, `smp_type`). */
            /* `textureGrad(s, uv, dx, dy)` (and its projective and offset
             * forms): the explicit gradients in the data block after the
             * coordinates, `lodm` gradients, as pco's txd -- the same words
             * the exact plane gradients take (`explicit_gradients`). */
            ir::Op::Tex {
                dim: ir::TexDim::D2,
                shadow: false,
                proj,
                ret: ret @ (ir::ScalarType::F32 | ir::ScalarType::I32 | ir::ScalarType::U32),
                sampler,
                coord,
                lod: lod @ (ir::TexLod::Implicit | ir::TexLod::Lod(_) | ir::TexLod::Bias(_) | ir::TexLod::Grad { .. }),
                offset,
            } => {
                let [u, v, _] = self.tex_coords(coord, 2, proj)?;
                let (mut mode, level) = match lod {
                    ir::TexLod::Grad { ddx, ddy } => {
                        self.explicit_gradients(ddx, ddy, 2)?;
                        (SmpLod::Gradients, None)
                    }
                    other => self.smp_level(other)?,
                };
                if mode != SmpLod::Gradients && self.gradients_for(op).is_some() {
                    self.plane_gradients(coord, 2)?;
                    mode = SmpLod::Gradients;
                }
                let offset = offset.map(|[du, dv, _]| super::sel::lookup_word(du, dv));
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj: false, lod: mode, fetch: false, offset, cube: false, layer: false, gather: false, ms: false },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(u), Some(v), level],
                })
            }
            /* `texelFetch(s, p, lod)` on a 2D sampler in a fragment shader:
             * `smp` with the coordinate in texels (`nncoords`) and the level
             * replaced, as pco samples it -- but at the texel's CENTRE,
             * p + 0.5, where pco passes p itself. At the corner a LINEAR
             * sampler (the binding's own: a combined image-sampler gets no
             * point sampler, pco_nir_vk.c) blends the four texels around it,
             * which gl_test case 48 read on the table path; at the centre
             * every filter returns the texel exactly. texelFetchOffset adds
             * its offset to the integer coordinate first (ES 3.00 8.8:
             * texelFetch(P + offset)), as the native array's fetch does. */
            ir::Op::Tex {
                dim: ir::TexDim::D2,
                shadow: false,
                proj: false,
                ret: ret @ (ir::ScalarType::F32 | ir::ScalarType::I32 | ir::ScalarType::U32),
                sampler,
                coord,
                lod: ir::TexLod::Fetch(l),
                offset,
            } => {
                use ir::AluOp::{Fadd, I2f};
                let g =
                    |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
                let half = Some(SelSrc::Imm(0.5f32.to_bits()));
                let mut uv = [SelSrc::Imm(0); 2];
                for (k, c) in uv.iter_mut().enumerate() {
                    let p = self.src(coord, k as u32)?;
                    let p = self.fetch_offset(p, offset, k)?;
                    let pf = g(self, I2f, [Some(p), None, None])?;
                    *c = g(self, Fadd, [Some(pf), half, None])?;
                }
                let level = self.src(l, 0)?;
                let lf = g(self, I2f, [Some(level), None, None])?;
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj: false, lod: SmpLod::Replace, fetch: true, offset: None, cube: false, layer: false, gather: false, ms: false },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(uv[0]), Some(uv[1]), Some(lf)],
                })
            }
            /* A 2D array sampled as Mesa's pco samples one (switch
             * `pvr_native_array` at compile time; docs/es3/pvr-2darray.md
             * sections 2, 4 and 5): an ordinary 2D `smp` over one layer,
             * reached by the texture address override -- `tao`, the layer's
             * 64-bit address in the data block after the level word
             * (`array_layer_addr`, pco_nir_tex.c:656-692). The TPU filters,
             * wraps and picks levels inside the layer, so the forms the
             * stacked image refused (an offset, explicit gradients, an
             * integer sampler, texelFetchOffset) are the plain 2D ones; the
             * record says `native_cube` bit 1 and the draw binds the
             * twiddled layer-major copy (`gl::native_array`). */
            ir::Op::Tex { dim: ir::TexDim::D2Array, shadow: false, proj: false, ret, sampler, coord, lod, offset }
                if crate::shaderc::native_array_enabled() =>
            {
                use ir::AluOp::{Fadd, I2f};
                let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
                let fetch = matches!(lod, ir::TexLod::Fetch(_));
                /* texelFetch: the texel's centre, p + 0.5, as the 2D fetch
                 * above; texelFetchOffset adds its offset to the integer
                 * coordinate first (ES 3.00 8.8: texelFetch(P + offset)) */
                let mut uv = [SelSrc::Imm(0); 2];
                for (k, c) in uv.iter_mut().enumerate() {
                    let p = self.src(coord, k as u32)?;
                    *c = if fetch {
                        let p = self.fetch_offset(p, offset, k)?;
                        let pf = g(self, I2f, [Some(p), None, None])?;
                        g(self, Fadd, [Some(pf), Some(SelSrc::Imm(0.5f32.to_bits())), None])?
                    } else {
                        p
                    };
                }
                let z = self.src(coord, 2)?;
                /* the address first: its arithmetic must not come between
                 * the gradient markers and the sample */
                let (lo, hi) = self.array_layer_addr(sampler, z, fetch)?;
                let (mut mode, mut level) = match lod {
                    ir::TexLod::Fetch(l) => {
                        let lv = self.src(l, 0)?;
                        (SmpLod::Replace, Some(g(self, I2f, [Some(lv), None, None])?))
                    }
                    ir::TexLod::Grad { ddx, ddy } => {
                        self.explicit_gradients(ddx, ddy, 2)?;
                        (SmpLod::Gradients, None)
                    }
                    other => self.smp_level(other)?,
                };
                /* `tao` with no level word: a zero bias per pixel (lodm bias,
                 * pplod), as pco inserts it (pco_nir_tex.c:288-294); the
                 * level still comes from the coordinates' derivatives */
                if mode == SmpLod::Implicit {
                    (mode, level) = (SmpLod::Bias, Some(SelSrc::Imm(0.0f32.to_bits())));
                }
                let offset = if fetch {
                    None
                } else {
                    offset.map(|[du, dv, _]| super::sel::lookup_word(du, dv))
                };
                self.emit(SelGroup { op: SelOp::SampleAddr, ty: OpType::U32, dst: None, srcs: [Some(lo), Some(hi), None] })?;
                self.emit(SelGroup {
                    op: SelOp::Sample {
                        binding: sampler,
                        proj: false,
                        lod: mode,
                        fetch,
                        offset,
                        cube: false,
                        layer: true,
                        gather: false,
                        ms: false,
                    },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(uv[0]), Some(uv[1]), level],
                })
            }
            /* `texelFetch` on a 2D array: glsl2usc's pvr_arrFetch, texel
             * (x, y + z * (h / layers)) of the stacked image at level `lod`
             * (h the image's height there), fetched at the texel's centre as
             * a 2D texelFetch is; texelFetchOffset's offset added to x and y
             * first, inside the layer (texelFetch(P + offset)). */
            ir::Op::Tex {
                dim: ir::TexDim::D2Array,
                shadow: false,
                proj: false,
                ret,
                sampler,
                coord,
                lod: ir::TexLod::Fetch(l),
                offset,
            } => {
                use ir::AluOp::{F2i, Fadd, I2f, Iadd, Imul};
                let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
                let level = self.src(l, 0)?;
                let [_, height] = self.tex_size_2d(sampler, level)?;
                let layers = SelSrc::Fixed { bank: Bank::Shared, reg: self.layers_dword(sampler)?, mods: Mods::default() };
                let count = g(self, F2i, [Some(layers), None, None])?;
                let h = VReg(self.next_vreg);
                self.next_vreg += 1;
                self.idiv_into(height, count, false, SelDst::Virtual(h))?;
                let h = SelSrc::Virtual { v: h, mods: Mods::default() };
                let x = self.src(coord, 0)?;
                let x = self.fetch_offset(x, offset, 0)?;
                let y = self.src(coord, 1)?;
                let y = self.fetch_offset(y, offset, 1)?;
                let z = self.src(coord, 2)?;
                let zh = g(self, Imul, [Some(z), Some(h), None])?;
                let row = g(self, Iadd, [Some(y), Some(zh), None])?;
                let half = Some(SelSrc::Imm(0.5f32.to_bits()));
                let mut uv = [SelSrc::Imm(0); 2];
                for (c, p) in uv.iter_mut().zip([x, row]) {
                    let pf = g(self, I2f, [Some(p), None, None])?;
                    *c = g(self, Fadd, [Some(pf), half, None])?;
                }
                let lf = g(self, I2f, [Some(level), None, None])?;
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj: false, lod: SmpLod::Replace, fetch: true, offset: None, cube: false, layer: false, gather: false, ms: false },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(uv[0]), Some(uv[1]), Some(lf)],
                })
            }
            /* A 3D texture as the TPU's own (`pvr_native_3d` at compile time;
             * docs/notes/pvr-3d-native.md): `smp` with `dmn` 3d over a
             * TEXTYPE_3D image, as Mesa's pco samples a sampler3D -- the
             * three coordinates as they are (a projective look-up divided
             * first), the TPU picking the mip level, filtering across
             * slices and wrapping every axis by the sampler's modes. The
             * record says `native_cube` bit 2 and the draw binds the
             * twiddled volume (`gl::native_vol`).
             *
             * Every return type: the draw binds the copy for every 3D
             * binding of a program whose record says bit 2 (an isampler3D's
             * binding is a GLES_TEXTYPE_3D too, `draw::binding_type`), so an
             * integer look-up left on the grid arms below would address the
             * twiddled copy as a grid of slices. The integer sample is the
             * 2D one's (`smp_type`: no `fcnorm`). `textureGrad` is pco's
             * txd over three axes: d/dx and d/dy of u, v and w in the data
             * block (pco_nir_tex.c:274-283), which the grid had no form for.
             * A constant offset is pco's lookup word with all three fields,
             * w in bits 12..15 (`lookup_word_3d`, pco_nir_tex.c:306-322). */
            ir::Op::Tex {
                dim: ir::TexDim::D3,
                shadow: false,
                proj,
                ret: ret @ (ir::ScalarType::F32 | ir::ScalarType::I32 | ir::ScalarType::U32),
                sampler,
                coord,
                lod: lod @ (ir::TexLod::Implicit | ir::TexLod::Lod(_) | ir::TexLod::Bias(_) | ir::TexLod::Grad { .. }),
                offset,
            } if crate::shaderc::native_3d_enabled() => {
                let ([u, v, w], rq) = self.tex_coords_r(coord, 3, proj)?;
                let (mut mode, level) = match lod {
                    ir::TexLod::Grad { ddx, ddy } => {
                        self.explicit_gradients(ddx, ddy, 3)?;
                        (SmpLod::Gradients, None)
                    }
                    other => self.smp_level(other)?,
                };
                if mode != SmpLod::Gradients && self.gradients_for(op).is_some() {
                    match rq {
                        /* `textureProj`: the quotient's own gradients */
                        Some(r) => self.proj_plane_gradients(coord, [u, v, w], r)?,
                        None => self.plane_gradients(coord, 3)?,
                    }
                    mode = SmpLod::Gradients;
                }
                let offset = offset.map(|[du, dv, dw]| super::sel::lookup_word_3d(du, dv, dw));
                self.emit(SelGroup { op: SelOp::SampleZ { vol: true }, ty: OpType::F32, dst: None, srcs: [Some(w), None, None] })?;
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj: false, lod: mode, fetch: false, offset, cube: true, layer: false, gather: false, ms: false },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(u), Some(v), level],
                })
            }
            /* texelFetch on a native 3D texture: the texel's centre,
             * p + 0.5 on each axis (w too: `nncoords` puts all three in
             * texels, as pco's txf of a 3D image passes them, pco_nir_tex.c
             * process_coords), at the level given, as the 2D fetch above and
             * the native array's. pco passes p itself; at the corner the
             * binding's own LINEAR filter would blend the eight texels
             * around it (and LINEAR_MIPMAP_LINEAR's two levels coincide
             * there only because the level is replaced by an integer), at
             * the centre every filter returns the texel. Every return type,
             * as the sample above; texelFetchOffset adds its offset to the
             * integer coordinate first (texelFetch(P + offset)). */
            ir::Op::Tex {
                dim: ir::TexDim::D3,
                shadow: false,
                proj: false,
                ret: ret @ (ir::ScalarType::F32 | ir::ScalarType::I32 | ir::ScalarType::U32),
                sampler,
                coord,
                lod: ir::TexLod::Fetch(l),
                offset,
            } if crate::shaderc::native_3d_enabled() => {
                use ir::AluOp::{Fadd, I2f};
                let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
                let half = Some(SelSrc::Imm(0.5f32.to_bits()));
                let mut c = [SelSrc::Imm(0); 3];
                for (k, ck) in c.iter_mut().enumerate() {
                    let p = self.src(coord, k as u32)?;
                    let p = self.fetch_offset(p, offset, k)?;
                    let pf = g(self, I2f, [Some(p), None, None])?;
                    *ck = g(self, Fadd, [Some(pf), half, None])?;
                }
                let level = self.src(l, 0)?;
                let lf = g(self, I2f, [Some(level), None, None])?;
                self.emit(SelGroup { op: SelOp::SampleZ { vol: true }, ty: OpType::F32, dst: None, srcs: [Some(c[2]), None, None] })?;
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj: false, lod: SmpLod::Replace, fetch: true, offset: None, cube: true, layer: false, gather: false, ms: false },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(c[0]), Some(c[1]), Some(lf)],
                })
            }
            /* textureSize of a native 3D texture: the image state's width
             * and height at the level, as a 2D image's, and the depth from
             * the image word's `depth` field plus one, shifted by the level
             * and at least 1 (pco usclib_tex_state_size for three
             * components). */
            ir::Op::TexSize { sampler, dim: ir::TexDim::D3, lod } if crate::shaderc::native_3d_enabled() => {
                let lod = self.src(lod, 0)?;
                self.emit(SelGroup { op: SelOp::NativeSize(ir::TexDim::D3), ty: OpType::U32, dst: None, srcs: [None; 3] })?;
                let [w, h] = self.tex_size_2d(sampler, lod)?;
                let depth = self.array_depth(sampler)?;
                let size = self.fresh_group(SelOp::Alu(ir::AluOp::Iadd), [Some(depth), Some(SelSrc::Imm(1)), None])?;
                let d = self.minify(size, lod)?;
                for (lane, r) in [w, h, d].into_iter().enumerate() {
                    self.emit(SelGroup {
                        op: SelOp::Copy,
                        ty: OpType::U32,
                        dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane as u32))),
                        srcs: [Some(r), None, None],
                    })?;
                }
                Ok(())
            }
            /* texelFetch on a 3D texture: glsl2usc's pvr_volFetch, texel
             * c.xy + ivec2(c.z % cols, c.z / cols) * slice of the stacked
             * image, at level 0 whatever `lod` (as the helper does), fetched at
             * the texel's centre as a 2D texelFetch is; texelFetchOffset's
             * offset added to c first (texelFetch(P + offset)). */
            ir::Op::Tex {
                dim: ir::TexDim::D3,
                shadow: false,
                proj: false,
                ret,
                sampler,
                coord,
                lod: ir::TexLod::Fetch(_),
                offset,
            } => {
                use ir::AluOp::{Fadd, I2f, Iadd, Imul};
                let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
                let layers = SelSrc::Fixed { bank: Bank::Shared, reg: self.layers_dword(sampler)?, mods: Mods::default() };
                let (cols, slice, _) = self.vol_grid(sampler, layers)?;
                let z = self.src(coord, 2)?;
                let z = self.fetch_offset(z, offset, 2)?;
                let mut cell = [SelSrc::Imm(0); 2];
                for (k, rem) in [(0usize, true), (1, false)] {
                    let d = VReg(self.next_vreg);
                    self.next_vreg += 1;
                    self.idiv_into(z, cols, rem, SelDst::Virtual(d))?;
                    cell[k] = SelSrc::Virtual { v: d, mods: Mods::default() };
                }
                let half = Some(SelSrc::Imm(0.5f32.to_bits()));
                let mut uv = [SelSrc::Imm(0); 2];
                for k in 0..2 {
                    let p = self.src(coord, k as u32)?;
                    let p = self.fetch_offset(p, offset, k)?;
                    let off = g(self, Imul, [Some(cell[k]), Some(slice[k]), None])?;
                    let t = g(self, Iadd, [Some(p), Some(off), None])?;
                    let tf = g(self, I2f, [Some(t), None, None])?;
                    uv[k] = g(self, Fadd, [Some(tf), half, None])?;
                }
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj: false, lod: SmpLod::Replace, fetch: true, offset: None, cube: false, layer: false, gather: false, ms: false },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(uv[0]), Some(uv[1]), Some(SelSrc::Imm(0.0f32.to_bits()))],
                })
            }
            /* A 3D texture, through the grid of slices it is kept in:
             * glsl2usc's pvr_vol -- the two slices around c.z * layers - 0.5
             * sampled (`vol_uv`) and mixed -- and pvr_volLod, which samples
             * level 0 whatever level it is given, as the helper does.
             *
             * A constant offset: u and v in the lookup word of each slice's
             * sample (the grid image's texels are the slices' at every
             * level), w in whole slices of level 0, the only depth the grid
             * keeps, added to c.z * layers before the slices are chosen.
             *
             * `textureGrad` (and its projective and offset forms): each
             * slice's sample takes the explicit gradients of u and v in the
             * grid image's coordinates, du / cols and dv / rows (`vol_cells`;
             * a slice is the grid's 1 / cols by 1 / rows, so the TPU's level
             * is the slice's), as pco's txd over two axes. d/dw has no word:
             * the grid keeps one level of depth, and the slices are chosen
             * from c.z alone. */
            ir::Op::Tex {
                dim: ir::TexDim::D3,
                shadow: false,
                proj,
                ret,
                sampler,
                coord,
                lod: lod @ (ir::TexLod::Implicit | ir::TexLod::Lod(_) | ir::TexLod::Bias(_) | ir::TexLod::Grad { .. }),
                offset,
            } => {
                use ir::AluOp::{Fadd, Ffma, Fmax, Fmin, Fmul};
                let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
                let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
                let layers = SelSrc::Fixed { bank: Bank::Shared, reg: self.layers_dword(sampler)?, mods: Mods::default() };
                let [u0, v0, cz] = self.tex_coords(coord, 3, proj)?;
                let uv = [u0, v0];
                let zl = g(self, Fmul, [Some(cz), Some(layers), None])?;
                let zl = match offset {
                    Some([_, _, dw]) if dw != 0 => g(self, Fadd, [Some(zl), f(f32::from(dw)), None])?,
                    _ => zl,
                };
                let offset = offset.map(|[du, dv, _]| super::sel::lookup_word(du, dv));
                /* an integer texture is read at its nearest slice, whole: no
                 * half-slice shift and no mix (ES 3.0 3.8.13 allows NEAREST
                 * only) */
                let integer = ret != ir::ScalarType::F32;
                let zm = if integer { zl } else { g(self, Fadd, [Some(zl), f(-0.5), None])? };
                let last = g(self, Fadd, [Some(layers), f(-1.0), None])?;
                let z0m = g(self, Fmax, [Some(zm), f(0.0), None])?;
                let z = g(self, Fmin, [Some(z0m), Some(last), None])?;
                let z0 = self.modified(z, Mods { neg: false, abs: false, flr: true })?;
                let z0p = g(self, Fadd, [Some(z0), f(1.0), None])?;
                let z1 = g(self, Fmin, [Some(z0p), Some(last), None])?;
                let nz0 = self.modified(z0, Mods { neg: true, abs: false, flr: false })?;
                let t = g(self, Fadd, [Some(z), Some(nz0), None])?;
                /* an explicit level samples level 0 (pvr_volLod); a bias
                 * applies to the grid image's implicit level, as a 2D array's
                 * and a cube's stacked images take one (glsl2usc has no
                 * form for it) */
                let (mode, level) = match lod {
                    ir::TexLod::Lod(_) => (SmpLod::Replace, Some(SelSrc::Imm(0.0f32.to_bits()))),
                    ir::TexLod::Bias(b) => (SmpLod::Bias, Some(self.src(b, 0)?)),
                    ir::TexLod::Grad { .. } => (SmpLod::Gradients, None),
                    _ => (SmpLod::Implicit, None),
                };
                let grads = match lod {
                    ir::TexLod::Grad { ddx, ddy } => {
                        let (_, rcols, rrows) = self.vol_cells(layers)?;
                        let mut d = [[SelSrc::Imm(0); 2]; 2];
                        for (k, r) in [rcols, rrows].into_iter().enumerate() {
                            for (j, dd) in [ddx, ddy].into_iter().enumerate() {
                                let x = self.src(ir::Src::id(dd), k as u32)?;
                                d[k][j] = g(self, Fmul, [Some(x), Some(r), None])?;
                            }
                        }
                        Some(d)
                    }
                    _ => None,
                };
                if integer {
                    let [u, v] = self.vol_uv(sampler, layers, uv, z0)?;
                    if let Some(d) = grads {
                        self.sample_grads(&d)?;
                    }
                    return self.emit(SelGroup {
                        op: SelOp::Sample {
                            binding: sampler,
                            proj: false,
                            lod: mode,
                            fetch: false,
                            offset,
                            cube: false,
                            layer: false,
                            gather: false,
                            ms: false,
                        },
                        ty: smp_type(ret),
                        dst: Some(SelDst::Virtual(self.tex_out(id))),
                        srcs: [Some(u), Some(v), level],
                    });
                }
                let mut taps = [VReg(0); 2];
                for (tap, k) in taps.iter_mut().zip([z0, z1]) {
                    let [u, v] = self.vol_uv(sampler, layers, uv, k)?;
                    *tap = VReg(self.next_vreg);
                    self.next_vreg += LANES;
                    if let Some(d) = grads {
                        self.sample_grads(&d)?;
                    }
                    self.emit(SelGroup {
                        op: SelOp::Sample {
                            binding: sampler,
                            proj: false,
                            lod: mode,
                            fetch: false,
                            offset,
                            cube: false,
                            layer: false,
                            gather: false,
                            ms: false,
                        },
                        ty: OpType::F32,
                        dst: Some(SelDst::Virtual(*tap)),
                        srcs: [Some(u), Some(v), level],
                    })?;
                }
                /* mix(a, b, t) = ffma(t, b - a, a), as the front end lowers it */
                for lane in 0..LANES {
                    let a = SelSrc::Virtual { v: VReg(taps[0].0 + lane), mods: Mods::default() };
                    let b = SelSrc::Virtual { v: VReg(taps[1].0 + lane), mods: Mods::default() };
                    let na = self.modified(a, Mods { neg: true, abs: false, flr: false })?;
                    let d = g(self, Fadd, [Some(b), Some(na), None])?;
                    self.emit(SelGroup {
                        op: SelOp::Alu(Ffma),
                        ty: OpType::F32,
                        dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane))),
                        srcs: [Some(t), Some(d), Some(a)],
                    })?;
                }
                Ok(())
            }
            /* A 2D array, sampled through the stacked 2D image it is kept in
             * (`array_uv`), as glsl2usc's pvr_arr / pvr_arrLod sample it; a
             * bias applies to the stacked image's implicit level (glsl2usc
             * has no form for it). A constant offset is the 2D sample's
             * lookup word: the stacked image's texels are the layer's at
             * every level, so u and v move by whole texels of the level the
             * TPU picks (across the layer's edge into the next layer, as the
             * stacked image filters there anyway).
             *
             * `textureGrad` (and `textureGradOffset`): the explicit gradients
             * in the stacked image's coordinates, du and dv / layers (a
             * layer is 1 / layers of the image's height), as pco's txd over
             * two axes; the TPU's level is then the layer's. */
            ir::Op::Tex {
                dim: ir::TexDim::D2Array,
                shadow: false,
                proj: false,
                ret,
                sampler,
                coord,
                lod: lod @ (ir::TexLod::Implicit | ir::TexLod::Lod(_) | ir::TexLod::Bias(_) | ir::TexLod::Grad { .. }),
                offset,
            } => {
                let (u, v) = self.array_uv(sampler, coord)?;
                let (mode, level) = match lod {
                    ir::TexLod::Grad { ddx, ddy } => {
                        use ir::AluOp::{Fmul, Frcp};
                        let layers =
                            SelSrc::Fixed { bank: Bank::Shared, reg: self.layers_dword(sampler)?, mods: Mods::default() };
                        let rl = self.fresh_typed(SelOp::Alu(Frcp), op_type(Frcp), [Some(layers), None, None])?;
                        let mut d = [[SelSrc::Imm(0); 2]; 2];
                        for (j, dd) in [ddx, ddy].into_iter().enumerate() {
                            d[0][j] = self.src(ir::Src::id(dd), 0)?;
                            let y = self.src(ir::Src::id(dd), 1)?;
                            d[1][j] = self.fresh_typed(SelOp::Alu(Fmul), op_type(Fmul), [Some(y), Some(rl), None])?;
                        }
                        self.sample_grads(&d)?;
                        (SmpLod::Gradients, None)
                    }
                    other => self.smp_level(other)?,
                };
                let offset = offset.map(|[du, dv, _]| super::sel::lookup_word(du, dv));
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj: false, lod: mode, fetch: false, offset, cube: false, layer: false, gather: false, ms: false },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(u), Some(v), level],
                })
            }
            /* A cube, sampled through the stacked 2D image it is kept in
             * (`cube_uv`), with the implicit level or a replacing one, as
             * glsl2usc's pvr_cube / pvr_cubeLod sample it, or a bias on the
             * stacked image's implicit level (glsl2usc has no form for it).
             *
             * `textureGrad`: on the native cube, pco's txd over three axes,
             * d/dx and d/dy of the direction as they are (pco_nir_tex.c
             * :274-283), as the exact plane gradients of a native cube are
             * given; on the stacked image, the direction's gradients carried
             * through the face projection `cube_uv` makes (`cube_grads`). */
            ir::Op::Tex {
                dim: ir::TexDim::Cube,
                shadow: false,
                proj: false,
                ret,
                sampler,
                coord,
                lod: lod @ (ir::TexLod::Implicit | ir::TexLod::Lod(_) | ir::TexLod::Bias(_) | ir::TexLod::Grad { .. }),
                offset: None,
            } => {
                let (mode, level) = match lod {
                    ir::TexLod::Grad { .. } => (SmpLod::Gradients, None),
                    other => self.smp_level(other)?,
                };
                /* The TPU's own cube (`gl::native_cube`, switch
                 * `pvr_native_cube` at compile time): the direction as it
                 * is, three coordinates, as pco's program for a samplerCube
                 * reads it (`smp` 3d); the record says so (`native_cube`),
                 * and the draw binds a twiddled TEXTYPE_CUBE copy. */
                if crate::shaderc::native_cube_enabled() {
                    let (x, y, z) = (self.src(coord, 0)?, self.src(coord, 1)?, self.src(coord, 2)?);
                    let mut mode = mode;
                    if let ir::TexLod::Grad { ddx, ddy } = lod {
                        self.explicit_gradients(ddx, ddy, 3)?;
                    } else if self.gradients_for(op).is_some() {
                        self.plane_gradients(coord, 3)?;
                        mode = SmpLod::Gradients;
                    }
                    self.emit(SelGroup { op: SelOp::SampleZ { vol: false }, ty: smp_type(ret), dst: None, srcs: [Some(z), None, None] })?;
                    return self.emit(SelGroup {
                        op: SelOp::Sample { binding: sampler, proj: false, lod: mode, fetch: false, offset: None, cube: true, layer: false, gather: false, ms: false },
                        ty: smp_type(ret),
                        dst: Some(SelDst::Virtual(self.tex_out(id))),
                        srcs: [Some(x), Some(y), level],
                    });
                }
                /* an explicit level clamps to that level's face (`cube_uv`) */
                let explicit = if matches!(lod, ir::TexLod::Lod(_)) { level } else { None };
                let grads = match lod {
                    ir::TexLod::Grad { ddx, ddy } => Some((ddx, ddy)),
                    _ => None,
                };
                let (u, v, d) = self.cube_uv(sampler, coord, explicit, grads)?;
                if let Some(d) = d {
                    self.sample_grads(&d)?;
                }
                self.emit(SelGroup {
                    op: SelOp::Sample { binding: sampler, proj: false, lod: mode, fetch: false, offset: None, cube: false, layer: false, gather: false, ms: false },
                    ty: smp_type(ret),
                    dst: Some(SelDst::Virtual(self.tex_out(id))),
                    srcs: [Some(u), Some(v), level],
                })
            }
            /* A shadow look-up, as Mesa's pco builds one (pco_nir_tex.c
             * lower_tex_shadow, MIT): the depth sampled as the plain look-up
             * of the same sampler samples it -- the arm above, into a scratch
             * block, with the same level, offset and gradients -- then
             * compared in the shader against the reference. The reference
             * follows the coordinate: lane 2 for a 2D sampler, lane 3 for a
             * cube or a 2D array (ir::Op::Tex).
             *
             * And, for a 2D sampler, a 2D array (native or stacked) and a
             * cube (native or stacked), the compare per texel (PCF) that ES
             * 3.0 asks of a filter that blends: the four texels of the
             * bilinear footprint gathered raw (pco's tg4, `gather`) at the
             * level -- or the two levels of a MIPMAP_LINEAR filter -- the
             * program chooses (`pcf_taps`; a cube's taps one by one across
             * the face's edges, `pcf_cube_taps`), each compared, the four
             * results weighted as the TPU would weight the depths
             * (docs/es3/pvr-2darray.md section 7.2). Which of the
             * two the pixel takes, and the filter, are the sampler's to say
             * when the shader runs (sampler meta dword 13, the back end's
             * `shadow_filter_word`), so one program serves every filter --
             * unless the draw's key says the filter (`shadow_filter`), and
             * the variant has that filter's look-up alone. */
            ir::Op::Tex {
                dim: dim @ (ir::TexDim::D2 | ir::TexDim::Cube | ir::TexDim::D2Array),
                shadow: true,
                proj,
                ret: ir::ScalarType::F32,
                sampler,
                coord,
                lod,
                offset,
            } if self.tex_dst.is_none() && (!proj || dim == ir::TexDim::D2) => {
                /* the key may say the filter (`shadow_filter`): then only
                 * its look-up, the plain sample for NEAREST and the compare
                 * per texel for LINEAR */
                let filter = shadow_filter(sampler);
                let depth = if filter == Some(true) {
                    None
                } else {
                    let depth = VReg(self.next_vreg);
                    self.next_vreg += LANES;
                    let plain =
                        ir::Op::Tex { dim, shadow: false, proj, ret: ir::ScalarType::F32, sampler, coord, lod, offset };
                    self.tex_dst = Some(depth);
                    let sampled = self.instr(id, &plain);
                    self.tex_dst = None;
                    sampled?;
                    Some(SelSrc::Virtual { v: depth, mods: Mods::default() })
                };
                /* textureProj on a 2D shadow sampler: the reference is
                 * divided too (r / q, ES 3.00 8.8), as the plain look-up's
                 * coordinates are */
                let reference = match (dim, proj) {
                    (ir::TexDim::D2, true) => self.tex_coords(coord, 3, true)?[2],
                    (ir::TexDim::D2, false) => self.src(coord, 2)?,
                    _ => self.src(coord, 3)?,
                };
                let pcf = match dim {
                    _ if filter == Some(false) => None,
                    ir::TexDim::D2 => {
                        let [u, v, _] = self.tex_coords(coord, 2, proj)?;
                        Some(self.pcf_taps(sampler, lod, [u, v], [u, v], None, None, offset)?)
                    }
                    ir::TexDim::D2Array if crate::shaderc::native_array_enabled() => {
                        let (u, v, z) = (self.src(coord, 0)?, self.src(coord, 1)?, self.src(coord, 2)?);
                        let addr = self.array_layer_addr(sampler, z, false)?;
                        Some(self.pcf_taps(sampler, lod, [u, v], [u, v], None, Some(addr), offset)?)
                    }
                    /* the stacked image: the footprint at the clamped
                     * coordinate `array_uv` gives stays in the layer, and a
                     * layer is 1 / layers of the image's height */
                    ir::TexDim::D2Array => {
                        let (u, v) = self.array_uv(sampler, coord)?;
                        let raw = [self.src(coord, 0)?, self.src(coord, 1)?];
                        let layers =
                            SelSrc::Fixed { bank: Bank::Shared, reg: self.layers_dword(sampler)?, mods: Mods::default() };
                        let frcp = ir::AluOp::Frcp;
                        let rl = self.fresh_typed(SelOp::Alu(frcp), op_type(frcp), [Some(layers), None, None])?;
                        Some(self.pcf_taps(sampler, lod, [u, v], raw, Some(rl), None, offset)?)
                    }
                    /* a cube, native or stacked: each tap of the face's
                     * footprint a texel of its own, seamless */
                    ir::TexDim::Cube => Some(self.pcf_cube_taps(sampler, lod, coord)?),
                    _ => None,
                };
                self.shadow_compare(id, sampler, depth, reference, pcf, filter.is_some())
            }
            ir::Op::Tex { .. } => Err(SelectError::Unsupported(
                "a texture fetch no GLSL ES 3.00 function makes (a projective cube or array, an offset on a cube), is not selected",
            )),
            /* `textureSize(s, lod)` on a 2D sampler in a fragment shader, as
             * pco computes it (usclib/tex.cl usclib_tex_state_size, MIT, for
             * two components): width and height less one from the image
             * state's first pair (bits 34..47, 48..61), the base level (the
             * second pair's bits 60..63) added to `lod` unless the image is
             * a STRIDE one (textype 4, bits 0..2) -- YakoGL's copy of it,
             * which the table's programs were compiled with -- each size
             * shifted right by that level and at least 1. */
            ir::Op::TexSize { sampler, dim: ir::TexDim::D2, lod } => {
                let lod = self.src(lod, 0)?;
                let size = self.tex_size_2d(sampler, lod)?;
                for (lane, r) in size.into_iter().enumerate() {
                    self.emit(SelGroup {
                        op: SelOp::Copy,
                        ty: OpType::U32,
                        dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane as u32))),
                        srcs: [Some(r), None, None],
                    })?;
                }
                Ok(())
            }
            /* textureSize of a native 2D array (`pvr_native_array`): one
             * layer's size at the level, as a 2D image's, and the layer
             * count from the image word's `depth` field plus one, unshifted
             * by the level (pco usclib/tex.cl usclib_tex_state_size:76-91;
             * docs/es3/pvr-2darray.md section 3.5). */
            ir::Op::TexSize { sampler, dim: ir::TexDim::D2Array, lod } if crate::shaderc::native_array_enabled() => {
                let lod = self.src(lod, 0)?;
                /* the word read is the layer-major copy's: the draw must bind
                 * it (record bit 1), as it binds the volume for a 3D size */
                self.emit(SelGroup { op: SelOp::NativeSize(ir::TexDim::D2Array), ty: OpType::U32, dst: None, srcs: [None; 3] })?;
                let [w, h] = self.tex_size_2d(sampler, lod)?;
                let depth = self.array_depth(sampler)?;
                let count = self.fresh_group(SelOp::Alu(ir::AluOp::Iadd), [Some(depth), Some(SelSrc::Imm(1)), None])?;
                for (lane, r) in [w, h, count].into_iter().enumerate() {
                    self.emit(SelGroup {
                        op: SelOp::Copy,
                        ty: OpType::U32,
                        dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane as u32))),
                        srcs: [Some(r), None, None],
                    })?;
                }
                Ok(())
            }
            /* textureSize of a native cube (`pvr_native_cube`): one face's
             * size at the level, as a 2D image's, from the TEXTYPE_CUBE
             * word (width and height a face's, pco usclib_tex_state_size
             * for two components); the draw binds that copy (record bit
             * 0), which a program that also samples the cube gets anyway --
             * the stacked image's word, six faces high, would be divided by
             * six below. */
            ir::Op::TexSize { sampler, dim: ir::TexDim::Cube, lod } if crate::shaderc::native_cube_enabled() => {
                let lod = self.src(lod, 0)?;
                self.emit(SelGroup { op: SelOp::NativeSize(ir::TexDim::Cube), ty: OpType::U32, dst: None, srcs: [None; 3] })?;
                let size = self.tex_size_2d(sampler, lod)?;
                for (lane, r) in size.into_iter().enumerate() {
                    self.emit(SelGroup {
                        op: SelOp::Copy,
                        ty: OpType::U32,
                        dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane as u32))),
                        srcs: [Some(r), None, None],
                    })?;
                }
                Ok(())
            }
            /* textureSize of a stacked texture, as glsl2usc's pvr_arrSize and
             * pvr_cubeSize read the stacked 2D image: a 2D array is (w,
             * h / layers, layers), a cube (w, h / 6), integer divisions
             * (`idiv_into`, nir_lower_idiv's). The quotient is at least 1
             * (GLSL ES 3.00 8.8: a level's size never reaches 0): the
             * stack's height at the level is `(count * h) >> lod`, whose
             * quotient by `count` is `h >> lod` until that is 0. */
            ir::Op::TexSize { sampler, dim: dim @ (ir::TexDim::D2Array | ir::TexDim::Cube), lod } => {
                let lod = self.src(lod, 0)?;
                let [w, h] = self.tex_size_2d(sampler, lod)?;
                let count = if dim == ir::TexDim::Cube {
                    SelSrc::Imm(6)
                } else {
                    let layers =
                        SelSrc::Fixed { bank: Bank::Shared, reg: self.layers_dword(sampler)?, mods: Mods::default() };
                    self.fresh_typed(SelOp::Alu(ir::AluOp::F2i), op_type(ir::AluOp::F2i), [Some(layers), None, None])?
                };
                let q = VReg(self.next_vreg);
                self.next_vreg += 1;
                self.idiv_into(h, count, false, SelDst::Virtual(q))?;
                let per = self.at_least_one(SelSrc::Virtual { v: q, mods: Mods::default() })?;
                /* lane 2, the layer count, for an array only (no_std: no Vec) */
                let lanes = [Some((0u32, w)), Some((1, per)), (dim == ir::TexDim::D2Array).then_some((2, count))];
                for (lane, r) in lanes.into_iter().flatten() {
                    self.emit(SelGroup {
                        op: SelOp::Copy,
                        ty: OpType::U32,
                        dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane))),
                        srcs: [Some(r), None, None],
                    })?;
                }
                Ok(())
            }
            /* textureSize of a 3D texture in the grid of slices: glsl2usc's
             * pvr_volSize, one slice's size and the slice count at level 0,
             * each halved `lod` times and at least 1 (GLSL ES 3.00 8.8: the
             * level's size, whether or not the grid holds that level; the
             * helper answered level 0 whatever `lod`, so dEQP's
             * texturesize.sampler3d cases at a level above 0 got level 0's
             * size). */
            ir::Op::TexSize { sampler, dim: ir::TexDim::D3, lod } => {
                let lod = self.src(lod, 0)?;
                let layers = SelSrc::Fixed { bank: Bank::Shared, reg: self.layers_dword(sampler)?, mods: Mods::default() };
                let (_, [sw, sh], n) = self.vol_grid(sampler, layers)?;
                let mut at = [SelSrc::Imm(0); 3];
                for (k, x) in [sw, sh, n].into_iter().enumerate() {
                    at[k] = self.minify(x, lod)?;
                }
                for (lane, r) in at.into_iter().enumerate() {
                    self.emit(SelGroup {
                        op: SelOp::Copy,
                        ty: OpType::U32,
                        dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane as u32))),
                        srcs: [Some(r), None, None],
                    })?;
                }
                Ok(())
            }
            /* `true` into all four lanes of the flag slot: a whole store, so
             * an arm that discards needs no seed copy of the flag. */
            ir::Op::Discard => {
                let local =
                    self.discard_local().ok_or(SelectError::Unsupported("`discard` outside a fragment shader"))?;
                for lane in 0..LANES {
                    self.store(local, lane, SelSrc::Imm(u32::MAX))?;
                }
                Ok(())
            }
            /* `block[base + clamp(index, 0, len - 1) * stride + lane]`, as
             * pco reads it: the dword set into index register 0, then one
             * `mbyp` per lane from `shared[idx0 + lane]`. The clamp is the
             * IR's rule (an index outside the array reads the array's end,
             * never another uniform or a descriptor). The block moves past
             * the sampler descriptors after selection, and the address
             * computed here moves with it: `chain::expand_samples` adds the
             * descriptors' size to every idx0 write. */
            ir::Op::LoadUniformIdx { base_dw, stride_dw, len, index, comps } => {
                if len == 0 {
                    return Err(SelectError::Unsupported("a dynamically indexed uniform array of no elements"));
                }
                use ir::AluOp::{Bcsel, Iadd, Ilt, Imul};
                let imm = |x: u32| Some(SelSrc::Imm(x));
                let i = self.src(index, 0)?;
                let below = self.fresh_group(SelOp::Alu(Ilt), [Some(i), imm(0), None])?;
                let i = self.fresh_group(SelOp::Alu(Bcsel), [Some(below), imm(0), Some(i)])?;
                let last = u32::from(len - 1);
                let above = self.fresh_group(SelOp::Alu(Ilt), [imm(last), Some(i), None])?;
                let i = self.fresh_group(SelOp::Alu(Bcsel), [Some(above), imm(last), Some(i)])?;
                /* An array read with `ld`. A block member's reads the bound
                 * buffer in place (§9 of docs/notes/pvr-ubo-memory-load.md):
                 * the clamped index times the elements' byte stride in the
                 * buffer, plus each lane run's byte in element 0. The
                 * elements may be rows of their own (an array of structs)
                 * but of one block, a fixed number of bytes apart
                 * (`UboRows::strided`). A default array past the shared
                 * prefix: the clamped element's byte offset in the flat
                 * array added to its address, and `ld` (§2). */
                let lanes = u32::from(comps);
                let first = self.uniform_read(u32::from(base_dw), lanes)?;
                let end = self.uniform_read(u32::from(base_dw) + last * u32::from(stride_dw), lanes)?;
                match (first, end) {
                    (UniformRead::Shared, UniformRead::Shared) => {}
                    (UniformRead::Memory { block: Some(a) }, UniformRead::Memory { block: Some(b) }) if a == b => {
                        let l = self.layout.ok_or(SelectError::Unsupported(
                            "a uniform-block member read without its address pair",
                        ))?;
                        let (at, step) = l
                            .rows
                            .strided(u32::from(base_dw), u32::from(stride_dw), u32::from(len), lanes.max(1))
                            .map_err(|_| {
                                SelectError::Unsupported("a dynamically indexed block array the std140 layout does not stride")
                            })?;
                        return self.load_block(id, at, lanes, Some((i, step)));
                    }
                    (UniformRead::Memory { block: None }, UniformRead::Memory { block: None }) => {
                        let o = self.fresh_group(SelOp::Alu(Imul), [Some(i), imm(4 * u32::from(stride_dw)), None])?;
                        let o = if base_dw == 0 {
                            o
                        } else {
                            self.fresh_group(SelOp::Alu(Iadd), [Some(o), imm(4 * u32::from(base_dw)), None])?
                        };
                        return self.load_array(id, super::ubo_rows::MemberOffset::Bytes(o), lanes);
                    }
                    (UniformRead::Memory { block: Some(_) }, UniformRead::Memory { block: Some(_) }) => {
                        return Err(SelectError::Unsupported("a dynamically indexed array across two uniform blocks"))
                    }
                    _ => {
                        return Err(SelectError::Unsupported(
                            "a dynamically indexed array partly in the shared registers and partly read with ld",
                        ))
                    }
                }
                let i = if stride_dw == 1 {
                    i
                } else {
                    self.fresh_group(SelOp::Alu(Imul), [Some(i), imm(u32::from(stride_dw)), None])?
                };
                let at = if base_dw == 0 {
                    i
                } else {
                    self.fresh_group(SelOp::Alu(Iadd), [Some(i), imm(u32::from(base_dw)), None])?
                };
                self.emit(SelGroup {
                    op: SelOp::Copy,
                    ty: OpType::U32,
                    dst: Some(SelDst::Fixed { bank: Bank::Idx0, reg: super::sel::IDX_SELF }),
                    srcs: [Some(at), None, None],
                })?;
                for lane in 0..u32::from(comps).min(LANES) {
                    self.emit(SelGroup {
                        op: SelOp::Copy,
                        ty: OpType::F32,
                        dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane))),
                        srcs: [
                            Some(SelSrc::Fixed {
                                bank: Bank::Idx0,
                                reg: super::sel::idx_shared(lane as u16),
                                mods: Mods::default(),
                            }),
                            None,
                            None,
                        ],
                    })?;
                }
                Ok(())
            }
            ir::Op::LoadLocal { .. } | ir::Op::StoreLocal { .. } => {
                Err(SelectError::Unsupported("an indexed local slot: arrays need a dynamic register index"))
            }
        }
    }

    /// How many components an output takes. Position is four; everything else
    /// is asked of the declaration, and a varying the module does not declare
    /// is one the front end should not have stored to.
    fn output_components(&self, slot: ir::IoSlot) -> usize {
        match slot {
            ir::IoSlot::Position | ir::IoSlot::FragColor(_) => 4,
            ir::IoSlot::PointSize | ir::IoSlot::FragDepth => 1,
            ir::IoSlot::Varying(loc) => self
                .m
                .outputs
                .iter()
                .find(|d| d.kind == ir::IoKind::Varying && d.location == loc)
                .map_or(4, |d| d.components as usize),
            _ => 4,
        }
    }

    /// The declared width of colour output `loc` (1..4); 4 for
    /// `gl_FragColor` / `gl_FragData`, and for one the module does not list.
    fn colour_components(&self, loc: u8) -> usize {
        self.m
            .outputs
            .iter()
            .find(|d| d.kind == ir::IoKind::Colour && d.location == loc)
            .map_or(4, |d| usize::from(d.components).clamp(1, 4))
    }

    fn alu(&mut self, id: ir::InstrId, o: ir::AluOp, args: &[ir::Src; 3]) -> Result<(), SelectError> {
        use ir::AluOp::*;
        /* Folded by `src`; see the arms there. */
        if matches!(o, Fneg | Fabs | Ffloor) {
            return Ok(());
        }
        if matches!(o, Fdot2 | Fdot3 | Fdot4) {
            return self.dot(id, terms(o), args);
        }
        if matches!(o, Bany | Ball) {
            return self.reduce(id, if o == Bany { Ior } else { Iand }, args[0]);
        }
        if matches!(o, Fsin | Fcos) {
            return self.trig(id, if o == Fsin { Trig::Sin } else { Trig::Cos }, args[0]);
        }
        /* `fract(x)`, as pco's program for it (NIR `lower_ffract`):
         * `f = floor(x) + 0.0` -- the floor a source modifier -- then
         * `-f + x`. */
        if o == Ffract {
            for lane in 0..self.result_lanes(id) {
                let x = self.src(args[0], lane)?;
                /* An operand carrying abs or negate is computed first: the
                 * floor would otherwise apply before them (see `src_mods`). */
                let x = match x {
                    SelSrc::Virtual { mods, .. } | SelSrc::Fixed { mods, .. } if mods.neg || mods.abs => {
                        let t = VReg(self.next_vreg);
                        self.next_vreg += 1;
                        self.emit(SelGroup {
                            op: SelOp::Copy,
                            ty: OpType::F32,
                            dst: Some(SelDst::Virtual(t)),
                            srcs: [Some(x), None, None],
                        })?;
                        SelSrc::Virtual { v: t, mods: Mods::default() }
                    }
                    other => other,
                };
                let floored = match x {
                    SelSrc::Virtual { v, mods } => SelSrc::Virtual { v, mods: Mods { flr: true, ..mods } },
                    SelSrc::Fixed { bank, reg, mods } => SelSrc::Fixed { bank, reg, mods: Mods { flr: true, ..mods } },
                    SelSrc::Imm(b) => SelSrc::Imm(fold_mods(b, Mods { flr: true, ..Mods::default() })),
                };
                let f = VReg(self.next_vreg);
                self.next_vreg += 1;
                self.emit(SelGroup {
                    op: SelOp::Alu(Fadd),
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(f)),
                    srcs: [Some(floored), Some(SelSrc::Imm(0)), None],
                })?;
                self.emit(SelGroup {
                    op: SelOp::Alu(Fadd),
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane))),
                    srcs: [Some(SelSrc::Virtual { v: f, mods: Mods { neg: true, ..Mods::default() } }), Some(x), None],
                })?;
            }
            return Ok(());
        }
        /* `trunc(x)`: pco sets NIR `lower_ftrunc`, which writes
         * `bcsel(x < 0, -floor(|x|), floor(|x|))` (nir_opt_algebraic.py,
         * ftrunc@32). For x < 0, `-floor(|x|)` is `-floor(-x)`, which is
         * `ceil(x)`, one group here (`builtins::shape` Fceil), so the
         * sequence is a `tst`, the `fceil`, the floor as Ffract writes it
         * (`floor(x) + 0.0`, the floor a source modifier), and a `movc`:
         * four groups, no |x| or negate to materialise. */
        if o == Ftrunc {
            for lane in 0..self.result_lanes(id) {
                let x = self.src(args[0], lane)?;
                /* An operand carrying abs or negate is computed first: the
                 * floor modifier would otherwise apply before them. */
                let x = match x {
                    SelSrc::Virtual { mods, .. } | SelSrc::Fixed { mods, .. } if mods.neg || mods.abs => {
                        self.fresh_typed(SelOp::Copy, OpType::F32, [Some(x), None, None])?
                    }
                    other => other,
                };
                let floored = match x {
                    SelSrc::Virtual { v, mods } => SelSrc::Virtual { v, mods: Mods { flr: true, ..mods } },
                    SelSrc::Fixed { bank, reg, mods } => SelSrc::Fixed { bank, reg, mods: Mods { flr: true, ..mods } },
                    SelSrc::Imm(b) => SelSrc::Imm(fold_mods(b, Mods { flr: true, ..Mods::default() })),
                };
                let neg = self.fresh_typed(SelOp::Alu(Flt), OpType::F32, [Some(x), Some(SelSrc::Imm(0)), None])?;
                let up = self.fresh_typed(SelOp::Alu(Fceil), OpType::F32, [Some(x), None, None])?;
                let down =
                    self.fresh_typed(SelOp::Alu(Fadd), OpType::F32, [Some(floored), Some(SelSrc::Imm(0)), None])?;
                self.emit(SelGroup {
                    op: SelOp::Alu(Bcsel),
                    ty: OpType::U32,
                    dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane))),
                    srcs: [Some(neg), Some(up), Some(down)],
                })?;
            }
            return Ok(());
        }
        if matches!(o, Idiv | Imod) {
            return self.idiv(id, o == Imod, args);
        }
        if matches!(o, Udiv | Umod) {
            for lane in 0..self.result_lanes(id) {
                let (x, y) = (self.src(args[0], lane)?, self.src(args[1], lane)?);
                self.udiv_into(x, y, o == Umod, SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane)))?;
            }
            return Ok(());
        }
        if !SelGroup::is_buildable(o) {
            return Err(SelectError::Unsupported("an operation the machine half refuses; see `builtins::shape`"));
        }
        let n = SelGroup::arity(o);
        let ty = op_type(o);
        /* The result's width is the widest operand's, which for a
         * component-wise operation is what the IR guarantees. */
        let lanes = self.result_lanes(id);
        for lane in 0..lanes {
            let mut srcs: [Option<SelSrc>; 3] = [None; 3];
            for (k, s) in srcs.iter_mut().enumerate().take(n) {
                *s = Some(self.src(args[k], lane)?);
            }
            let g = SelGroup {
                op: SelOp::Alu(o),
                ty,
                dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane))),
                srcs,
            };
            self.emit(g)?;
        }
        Ok(())
    }

    /// `Bany`/`Ball`: an `or`/`and` chain over all four lanes, into the
    /// result's lane 0.
    ///
    /// All four, by the IR's contract (`lower.rs` `compare_vector`): the
    /// front end repeats a narrow vector's last real lane into the spare
    /// ones, which `or` and `and` absorb, and the reduction cannot know the
    /// width. A per-lane group would compute nothing like a reduction.
    fn reduce(&mut self, id: ir::InstrId, op: ir::AluOp, arg: ir::Src) -> Result<(), SelectError> {
        let dst = Self::reg(ir::ValueId(id.0), 0);
        let first = self.src(arg, 0)?;
        for k in 1..LANES {
            let acc = if k == 1 { first } else { SelSrc::Virtual { v: dst, mods: Mods::default() } };
            let next = self.src(arg, k)?;
            self.emit(SelGroup {
                op: SelOp::Alu(op),
                ty: OpType::U32,
                dst: Some(SelDst::Virtual(dst)),
                srcs: [Some(acc), Some(next), None],
            })?;
        }
        Ok(())
    }

    /// A dot product, expanded here rather than below the seam.
    ///
    /// `Fdot3` has six external operands and `SelGroup::srcs` has three, so
    /// the builder cannot be handed one: it would need the component
    /// numbering, which is selection's. `ir.md` predicted this when it kept
    /// the dot products in the IR kernel for the GC7000's sake -- "on the USC
    /// an `Fdot*` scalarises into the same `Fmul`/`Ffma` chain the front end
    /// would have written". Ruled by the lead 2026-09-22.
    ///
    /// ```text
    ///   fmul r0, a.x, b.x
    ///   fmad r0, a.y, b.y, r0
    ///   fmad r0, a.z, b.z, r0
    /// ```
    ///
    /// **One register, accumulating into the destination** -- and that is a
    /// correction to what this file did first. I wrote the partial sums into
    /// the result value's own spare lanes, to avoid assuming that an `fmad`
    /// may read the register it writes, and pinned the caution in a test:
    /// "no group reads its own destination, until someone measures that it
    /// may". pvrgpu-platform measured it (a4a6935): **266,932 groups in the
    /// corpus read a register they also write**, with `fmad` accumulating
    /// into its destination as the common case. So the caution was wrong, in
    /// the direction that costs a register per dot, and the test now asserts
    /// the corpus fact instead.
    fn dot(&mut self, id: ir::InstrId, n: u32, args: &[ir::Src; 3]) -> Result<(), SelectError> {
        let v = ir::ValueId(id.0);
        let dst = Self::reg(v, 0);
        for k in 0..n {
            let a = self.src(args[0], k)?;
            let b = self.src(args[1], k)?;
            let g = if k == 0 {
                SelGroup {
                    op: SelOp::Alu(ir::AluOp::Fmul),
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(dst)),
                    srcs: [Some(a), Some(b), None],
                }
            } else {
                /* Accumulate into the destination. */
                let acc = SelSrc::Virtual { v: dst, mods: Mods::default() };
                SelGroup {
                    op: SelOp::Alu(ir::AluOp::Ffma),
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(dst)),
                    srcs: [Some(a), Some(b), Some(acc)],
                }
            };
            self.emit(g)?;
        }
        Ok(())
    }

    /// Walk a run of nodes.
    fn nodes(&mut self, r: ir::Range) -> Result<(), SelectError> {
        for n in self.m.nodes_of(r) {
            match *n {
                ir::Node::Instr(id) => {
                    let op = *self.m.instr(id).ok_or(SelectError::Unsupported("a node naming no instruction"))?;
                    self.instr(id, &op)?;
                }
                /* The end of the program, which the builder marks. */
                ir::Node::Return => {}
                ir::Node::If { cond, then_, else_ } => self.if_convert(cond, then_, else_)?,
                ir::Node::Loop { body, .. } if self.trips.iter().any(|t| t.first == body.first) => self.loop_(body)?,
                ir::Node::Loop { .. } | ir::Node::Break | ir::Node::Continue => {
                    return Err(SelectError::Unsupported(
                        "a loop or a jump: the USC half has no branch, and `SelGroup` carries no target",
                    ))
                }
            }
        }
        Ok(())
    }

    /// A loop the unroller kept (`unroll::Trip`): its body once, between a
    /// [`SelOp::LoopBegin`] and the back edge.
    ///
    /// ```text
    ///   h[l] = <local l>        every lane the body stores and that is live
    ///                           at the head or after the loop
    ///                           (`local_live`), carried
    ///   c = 0                   the loop's counter
    ///   LoopBegin
    ///   <body>                  reads h[l], stores fresh registers
    ///   h[l] = <local l>        the value the next iteration starts from
    ///   c = c + 1
    ///   b = (trip <= c)
    ///   LoopTest b              p0 = (b == 0), that is c < trip
    ///   LoopEnd                 br if(p0) to LoopBegin
    /// ```
    ///
    /// Every exit is a flag the unroller made, so the body is straight-line
    /// code under selects, and the branch reads the counter alone: the same
    /// in every instance (`verify_loops`). A carried register `h` is the one
    /// kind of register written twice; every pass that assumes one write
    /// leaves it alone because it counts writes.
    fn loop_(&mut self, body: ir::Range) -> Result<(), SelectError> {
        let (count, exit, divergent) = self
            .trips
            .iter()
            .find(|t| t.first == body.first)
            .map(|t| (t.count, t.exit, t.divergent))
            .ok_or(SelectError::Unsupported("a loop the unroller did not keep"))?;
        if self.stores_output(body) {
            return Err(SelectError::Unsupported("an output written inside a loop"));
        }
        let n = self.locals_in.len();
        let carried = self.arena.alloc_filled(n, false)?;
        self.mark_carried(body, carried);
        /* Only a lane live at the head or after the loop needs a home: one
         * the body writes before any read that matters, and that nothing
         * after the loop reads, is a temporary of one pass. Carrying every
         * written lane kept each temporary of an inlined function live over
         * the whole body (Qt Quick 3D's PrincipledMaterial: 497 temporaries
         * of 252, #7104). */
        for (idx, c) in carried.iter_mut().enumerate() {
            *c = *c && self.live.carried_by_loop(body.first, idx);
        }
        let homes = self.arena.alloc_filled(n, VReg(u32::MAX))?;
        let plain = |v: VReg| Some(SelSrc::Virtual { v, mods: Mods::default() });
        for idx in 0..n {
            if !carried[idx] {
                continue;
            }
            let h = VReg(self.next_vreg);
            self.next_vreg += 1;
            self.emit(SelGroup {
                op: SelOp::Copy,
                ty: OpType::F32,
                dst: Some(SelDst::Virtual(h)),
                srcs: [plain(self.locals_in[idx]), None, None],
            })?;
            self.locals_in[idx] = h;
            homes[idx] = h;
        }
        let c = VReg(self.next_vreg);
        self.next_vreg += 1;
        self.emit(SelGroup {
            op: SelOp::Copy,
            ty: OpType::U32,
            dst: Some(SelDst::Virtual(c)),
            srcs: [Some(SelSrc::Imm(0)), None, None],
        })?;
        /* A loop whose instances may leave at different passes runs under
         * the execution mask (pco's construction, `powervr::cf`): the mask
         * set up once, a loop level entered before the body. */
        let emc = if divergent {
            let emc = self.emc_reg()?;
            self.emit(SelGroup {
                op: SelOp::Machine(MachineOp::CndEnter),
                ty: OpType::U32,
                dst: Some(SelDst::Virtual(emc)),
                srcs: [plain(emc), None, None],
            })?;
            Some(emc)
        } else {
            None
        };
        self.emit(SelGroup { op: SelOp::LoopBegin, ty: OpType::U32, dst: None, srcs: [None; 3] })?;
        self.loop_depth += 1;
        self.nodes(body)?;
        self.loop_depth -= 1;
        for idx in 0..n {
            if !carried[idx] {
                continue;
            }
            if self.locals_in[idx] != homes[idx] {
                self.emit(SelGroup {
                    op: SelOp::Copy,
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(homes[idx])),
                    srcs: [plain(self.locals_in[idx]), None, None],
                })?;
            }
            self.locals_in[idx] = homes[idx];
        }
        self.emit(SelGroup {
            op: SelOp::Alu(ir::AluOp::Iadd),
            ty: op_type(ir::AluOp::Iadd),
            dst: Some(SelDst::Virtual(c)),
            srcs: [plain(c), Some(SelSrc::Imm(1)), None],
        })?;
        let b = VReg(self.next_vreg);
        self.next_vreg += 1;
        self.emit(SelGroup {
            op: SelOp::Alu(ir::AluOp::Ile),
            ty: op_type(ir::AluOp::Ile),
            dst: Some(SelDst::Virtual(b)),
            srcs: [Some(SelSrc::Imm(count)), plain(c), None],
        })?;
        /* A loop counted at run time (a uniform bound, capped at `count`,
         * unroll::UNIFORM_LOOP_CAP): it also leaves when its break flag --
         * every write of which the unroller traced to uniform values -- is
         * set. `leave = (count <= c) | flag`, the same in every instance. */
        let b = match exit {
            None => b,
            Some(flag) => {
                let f = *self
                    .locals_in
                    .get((flag.0 * LANES) as usize)
                    .ok_or(SelectError::Unsupported("a loop's exit flag that has no slot"))?;
                let e = VReg(self.next_vreg);
                self.next_vreg += 1;
                self.emit(SelGroup {
                    op: SelOp::Alu(ir::AluOp::Ior),
                    ty: op_type(ir::AluOp::Ior),
                    dst: Some(SelDst::Virtual(e)),
                    srcs: [plain(b), plain(f), None],
                })?;
                e
            }
        };
        self.emit(SelGroup {
            op: SelOp::Machine(MachineOp::LoopTest),
            ty: OpType::U32,
            dst: None,
            srcs: [plain(b), None, None],
        })?;
        /* Under the mask: p0 is clear where this instance is done (its
         * flag, or the cap); those instances leave the loop's level, and p0
         * is then set again where the instance is still in -- the back edge
         * is taken while any instance is. */
        if let Some(emc) = emc {
            for op in [MachineOp::CndLeave, MachineOp::CndLoopEnd] {
                self.emit(SelGroup {
                    op: SelOp::Machine(op),
                    ty: OpType::U32,
                    dst: Some(SelDst::Virtual(emc)),
                    srcs: [plain(emc), None, None],
                })?;
            }
        }
        self.emit(SelGroup { op: SelOp::LoopEnd, ty: OpType::U32, dst: None, srcs: [None; 3] })?;
        Ok(())
    }

    /// Does `r` store an output anywhere?
    fn stores_output(&self, r: ir::Range) -> bool {
        self.m.nodes_of(r).iter().any(|n| match *n {
            ir::Node::Instr(id) => matches!(self.m.instr(id), Some(ir::Op::StoreOutput { .. })),
            ir::Node::If { then_, else_, .. } => self.stores_output(then_) || self.stores_output(else_),
            ir::Node::Loop { body, .. } => self.stores_output(body),
            _ => false,
        })
    }

    /// Mark every local lane `r` stores (the discard flag's four for a
    /// `discard`): the lanes [`Sel::loop_`] may carry, of which it keeps the
    /// ones live at the loop's head.
    fn mark_carried(&self, r: ir::Range, carried: &mut [bool]) {
        for n in self.m.nodes_of(r) {
            match *n {
                ir::Node::Instr(id) => match self.m.instr(id) {
                    Some(ir::Op::StoreLocal { local, index, write_mask, .. }) => {
                        for lane in 0..LANES {
                            if index.is_some() || write_mask & (1 << lane) != 0 {
                                if let Some(c) = carried.get_mut((local.0 * LANES + lane) as usize) {
                                    *c = true;
                                }
                            }
                        }
                    }
                    Some(ir::Op::Discard) => {
                        if let Some(local) = self.discard_local() {
                            for lane in 0..LANES {
                                if let Some(c) = carried.get_mut((local.0 * LANES + lane) as usize) {
                                    *c = true;
                                }
                            }
                        }
                    }
                    _ => {}
                },
                ir::Node::If { then_, else_, .. } => {
                    self.mark_carried(then_, carried);
                    self.mark_carried(else_, carried);
                }
                ir::Node::Loop { body, .. } => self.mark_carried(body, carried),
                _ => {}
            }
        }
    }

    /// The execution mask counter (`powervr::cf`), set up where it is first
    /// needed (`cndst 1` from special 0, every instance active), as pco's
    /// `pco_emc_ref` does: one temporary for the whole program.
    fn emc_reg(&mut self) -> Result<VReg, SelectError> {
        if let Some(e) = self.emc {
            return Ok(e);
        }
        let e = VReg(self.next_vreg);
        self.next_vreg += 1;
        self.emit(SelGroup {
            op: SelOp::Machine(MachineOp::CndInit),
            ty: OpType::U32,
            dst: Some(SelDst::Virtual(e)),
            srcs: [Some(SelSrc::Fixed { bank: Bank::Special, reg: 0, mods: Mods::default() }), None, None],
        })?;
        self.emc = Some(e);
        Ok(e)
    }

    /// A branched `if`'s mask where an arm ended with no groups, once dead
    /// code is gone (an arm of copies alone leaves none): pco builds no
    /// interlogue for an `if` without an else body, so the `cndef` before
    /// an empty else arm goes; an `if` with no groups in either arm has
    /// nothing to branch past and keeps none of its mask (the predicated
    /// form's markers stay); and the set-up goes with the last group that
    /// used it. (An `if` whose then arm alone is empty keeps its `cndst
    /// p0_false` and `cndef` and loses only the then arm's branch, which
    /// the assembler leaves out: pco would invert the condition instead
    /// (`lower_if`, `invert_cond`, `cndst p0_true`), a form no program of
    /// its table or of its no_pred_cf output has -- NIR inverts such an
    /// `if` itself -- so it stays out, unattested.)
    fn drop_idle_masks(&mut self) {
        let op_at = |g: &AVec<'a, SelGroup>, i: usize| g.as_slice().get(i).map(|x| x.op);
        let mut i = 0;
        while i < self.groups.len() {
            if !matches!(op_at(&self.groups, i), Some(SelOp::Machine(MachineOp::CndIf | MachineOp::CndIfMasked))) {
                i += 1;
                continue;
            }
            /* CndIf, Pred(Then), then arm, Pred(Else), CndElse, else arm,
             * Pred(End), CndIfEnd (`if_convert`); the arms may hold `if`s */
            let Some((els, end)) = arm_markers(self.groups.as_slice(), i + 1) else { return };
            let then_empty = els == i + 2;
            let else_empty = end == els + 2;
            if else_empty && op_at(&self.groups, els + 1) == Some(SelOp::Machine(MachineOp::CndElse)) {
                vec_remove(&mut self.groups, els + 1);
                if then_empty {
                    /* Pred(End) now at els + 1, its CndIfEnd after it */
                    vec_remove(&mut self.groups, els + 2);
                    vec_remove(&mut self.groups, i);
                    continue;
                }
            }
            i += 1;
        }
        let used = self.groups.as_slice().iter().filter(|g| matches!(g.op, SelOp::Machine(m) if m.is_cnd())).count();
        if used == 1 {
            if let Some(k) = self.groups.as_slice().iter().position(|g| g.op == SelOp::Machine(MachineOp::CndInit)) {
                vec_remove(&mut self.groups, k);
                self.emc = None;
            }
        }
    }

    /// One execution-mask group on `emc` (`powervr::cf`).
    fn cnd(&mut self, op: MachineOp, emc: VReg) -> Result<(), SelectError> {
        self.emit(SelGroup {
            op: SelOp::Machine(op),
            ty: OpType::U32,
            dst: Some(SelDst::Virtual(emc)),
            srcs: [Some(SelSrc::Virtual { v: emc, mods: Mods::default() }), None, None],
        })
    }

    /// An `if` without a branch: the then arm writes its own registers and a
    /// `movc` picks at the join.
    ///
    /// The same design as the GC7000 side, arrived at there by measurement
    /// over the whole corpus, and there is no reason for the two machines to
    /// differ: `Bcsel` IS `movc` here (`builtins::shape` maps it), so the join
    /// costs one group per component per written slot and needs no seam change
    /// at all.
    ///
    /// ```text
    ///   <then arm>            its stores land in then[l]
    ///   <else arm>            its stores land in slot[l], which still holds
    ///                         the pre-`if` value because the then arm went
    ///                         elsewhere
    ///   movc slot[l], cond, then[l], slot[l]
    /// ```
    ///
    /// **A nested `if` too**, level by level: each `if` saves the local
    /// mapping in force before it and restores that (not the home registers)
    /// between its arms, so an inner join's result is what the outer join
    /// sees. The cost is a select per written component per level -- the
    /// GC7000 measured 60 temps against the reference's 10 on one shader this
    /// way and branches instead; here a level whose arms are arithmetic
    /// runs them predicated or, asked to, under a branch (below), and the
    /// one corpus program that outgrows the temps file is refused by the
    /// allocator by name. A loop or a jump inside an
    /// arm still refuses. Outputs stored in an arm are joined the same way.
    ///
    /// **A seed copy refuses** rather than being invented. An arm that reads
    /// the slot it writes, or writes only some of its components, needs its
    /// register to start as a copy of the slot -- and a copy is the one thing
    /// this file cannot emit until the seam has `mbyp`. It falls into the same
    /// named refusal as every other copy, so it is counted with them rather
    /// than hidden inside control flow.
    fn if_convert(&mut self, cond: ir::Src, then_: ir::Range, else_: ir::Range) -> Result<(), SelectError> {
        /* A nested `if` is if-converted too: both arms of every level run and
         * each level joins its locals with a select, which composes because
         * each level restores the mapping in force before it (below) rather
         * than the locals' home registers. Anything else in an arm -- a
         * loop, a jump -- needs a real branch. */
        if self.arm_has_non_if_flow(then_) || self.arm_has_non_if_flow(else_) {
            return Err(SelectError::Unsupported(
                "a loop or a jump inside an `if`: it needs a real branch, and `SelGroup` carries no target",
            ));
        }
        /* Both arms run, so an output stored in an arm is joined like a
         * local: the outputs as they stood before, each arm's, and a select
         * per component that differs (below). Stored unconditionally it would
         * take the else arm's value whatever the condition. */
        /* The copies below are the join's working state: each is given
         * back to the arena at the end of this `if` (`AVec::release`), which
         * reuses them for the next. Kept, they cost two copies of the local
         * map per `if` for the rest of the compile -- 14 KB each on a Qt
         * shape with a large local set, 156 of them past 2 MiB. */
        let mut outputs_before: AVec<'a, (ir::IoSlot, [Option<SelSrc>; 4])> = AVec::new();
        outputs_before.extend_from_slice(self.arena, self.outputs.as_slice())?;
        /* The mapping in force before this `if`. Each arm starts from it
         * and moves slots to the registers it stores (registers are
         * written once); the join selects between the two mappings. */
        let mut saved: AVec<'a, VReg> = AVec::new();
        saved.extend_from_slice(self.arena, self.locals_in)?;
        /* pco predicates an `if` it can (pco_cf.c can_pred_exec): a
         * tstz.p0 of the condition, the then arm's groups run where p0 is
         * clear, the else arm's where it is set. The arms' values are fresh
         * registers joined by the selects below on the same condition, so
         * an arm that does not run leaves only values nothing reads, and the
         * hardware passes over its groups at about no cost where no
         * instance runs them (gl_test 186/187: the whole fill_color gap). */
        let pred = self.predicable(then_) && self.predicable(else_);
        /* Or, asked to (`shaderc::IfLowering::Branch`), the same arms
         * under the execution mask, as pco_cf.c lower_if_cond_exec builds
         * them (pco's `no_pred_cf`): the emc set up where first needed, the
         * test, `cndst 1` keeping the then arm's instances, the then arm,
         * `cndef 1`, the else arm, `cndend 1`; the assembler puts a `br`
         * taken when no instance is active before each arm, past it. The
         * arms and the joins are the predicated form's: an instance the
         * mask leaves out writes nothing, as one a condition leaves out. */
        /* The default builds the branched form too and lets
         * `choose_if_lowering` take the mask out again, once the arms'
         * groups are final (after `prepare`), where `branch_pays` says the
         * branch cannot win. */
        let lowering = crate::shaderc::compile_if_lowering();
        /* Arms the predicated form cannot carry -- a nested `if`, a look-up,
         * a varying read, a derivative, a sine -- run under the execution
         * mask too, as pco runs every `if` it does not predicate
         * (pco_cf.c lower_if_cond_exec, at any depth: the emc counts the
         * levels): only the instances of the arm run its groups, and a
         * `br` passes over an arm none of them is in. Both arms of every
         * level ran before, joined by selects, whatever the condition (Qt
         * Quick 3D's light loops: 1,300 executed groups a light). A discard
         * or a kept loop in an arm keeps the flattened form. */
        let masked = !pred
            && lowering != crate::shaderc::IfLowering::Predicate
            && !self.arm_not_maskable(then_)
            && !self.arm_not_maskable(else_)
            && self.ir_instrs(then_) + self.ir_instrs(else_) > MASK_MIN_INSTRS;
        #[cfg(feature = "host-test")]
        if masked {
            MASKED_IFS.with(|c| c.set(c.get() + 1));
        }
        let branch = (pred && lowering != crate::shaderc::IfLowering::Predicate) || masked;
        let structured = pred || masked;
        if structured {
            let c = self.src(cond, 0)?;
            let emc = if branch { Some(self.emc_reg()?) } else { None };
            self.emit(SelGroup {
                op: SelOp::Machine(MachineOp::LoopTest),
                ty: OpType::U32,
                dst: None,
                srcs: [Some(c), None, None],
            })?;
            if let Some(emc) = emc {
                self.cnd(if masked { MachineOp::CndIfMasked } else { MachineOp::CndIf }, emc)?;
            }
            self.emit(SelGroup { op: SelOp::Pred(PredArm::Then), ty: OpType::U32, dst: None, srcs: [None; 3] })?;
        }
        let then_at = self.groups.len();
        let flat = if structured { None } else { Some(self.src(cond, 0)?) };
        if let Some(c) = flat {
            self.enter_flat_arm(c, true);
        }
        self.enter_masked_arm(masked);
        self.nodes(then_)?;
        self.leave_masked_arm(masked);
        if flat.is_some() {
            self.leave_flat_arm();
        }
        let mut then_map: AVec<'a, VReg> = AVec::new();
        then_map.extend_from_slice(self.arena, self.locals_in)?;
        self.locals_in.copy_from_slice(saved.as_slice());
        saved.release(self.arena);
        /* the then arm's outputs, taken rather than copied; the else arm
         * starts from the outputs as they stood before */
        let outputs_then = core::mem::replace(&mut self.outputs, outputs_before);

        let else_at = self.groups.len();
        if structured {
            self.emit(SelGroup { op: SelOp::Pred(PredArm::Else), ty: OpType::U32, dst: None, srcs: [None; 3] })?;
        }
        /* The other arm's mask (`drop_idle_masks` takes it out again where
         * the else arm ends with no groups). */
        let emc = self.emc.filter(|_| branch);
        if let Some(emc) = emc {
            self.cnd(MachineOp::CndElse, emc)?;
        }
        if let Some(c) = flat {
            self.enter_flat_arm(c, false);
        }
        self.enter_masked_arm(masked);
        self.nodes(else_)?;
        self.leave_masked_arm(masked);
        if flat.is_some() {
            self.leave_flat_arm();
        }
        let end_at = self.groups.len();
        if structured {
            self.emit(SelGroup { op: SelOp::Pred(PredArm::End), ty: OpType::U32, dst: None, srcs: [None; 3] })?;
        }
        if let Some(emc) = emc {
            self.cnd(MachineOp::CndIfEnd, emc)?;
        }

        /* The condition is a value from before the `if`, so the arms cannot
         * have changed what it reads. */
        let c = self.src(cond, 0)?;
        for (k, &t) in then_map.as_slice().iter().enumerate() {
            let e = self.locals_in[k];
            if t == e {
                continue;
            }
            let d = VReg(self.next_vreg);
            self.next_vreg += 1;
            /* Predicated arms that each compute the slot's new value write
             * one register, as pco's program does, and no select joins
             * them: an instance runs one arm, so the register holds what
             * that arm wrote (`one_register_from_both_arms`). */
            if pred && self.one_register_from_both_arms(t, e, d, [then_at, else_at, end_at], &then_map, &outputs_then) {
                self.locals_in[k] = d;
                continue;
            }
            self.emit(SelGroup {
                op: SelOp::Alu(ir::AluOp::Bcsel),
                ty: OpType::U32,
                dst: Some(SelDst::Virtual(d)),
                srcs: [
                    Some(c),
                    Some(SelSrc::Virtual { v: t, mods: Mods::default() }),
                    Some(SelSrc::Virtual { v: e, mods: Mods::default() }),
                ],
            })?;
            self.locals_in[k] = d;
        }

        /* The outputs: every component whose value differs between the two
         * arms (either may have left it as it was) becomes a select. A
         * component one side never wrote is undefined there in GLSL; zero
         * stands in, so nothing unwritten is read. */
        let lane_of = |list: &[(ir::IoSlot, [Option<SelSrc>; 4])], slot: ir::IoSlot, lane: usize| {
            list.iter().find(|(s, _)| *s == slot).and_then(|(_, c)| c[lane])
        };
        let mut slots: AVec<'a, ir::IoSlot> = AVec::new();
        for (sl, _) in outputs_then.as_slice().iter().chain(self.outputs.as_slice().iter()) {
            if !slots.as_slice().contains(sl) {
                slots.push(self.arena, *sl)?;
            }
        }
        for &sl in slots.as_slice() {
            for lane in 0..LANES as usize {
                let t = lane_of(outputs_then.as_slice(), sl, lane);
                let e = lane_of(self.outputs.as_slice(), sl, lane);
                if t == e {
                    continue;
                }
                let d = VReg(self.next_vreg);
                self.next_vreg += 1;
                self.emit(SelGroup {
                    op: SelOp::Alu(ir::AluOp::Bcsel),
                    ty: OpType::U32,
                    dst: Some(SelDst::Virtual(d)),
                    srcs: [Some(c), Some(t.unwrap_or(SelSrc::Imm(0))), Some(e.unwrap_or(SelSrc::Imm(0)))],
                })?;
                let joined = Some(SelSrc::Virtual { v: d, mods: Mods::default() });
                match self.outputs.as_mut_slice().iter_mut().find(|(s, _)| *s == sl) {
                    Some((_, comps)) => comps[lane] = joined,
                    None => {
                        let mut comps = [None; 4];
                        comps[lane] = joined;
                        self.outputs.push(self.arena, (sl, comps))?;
                    }
                }
            }
        }
        slots.release(self.arena);
        then_map.release(self.arena);
        outputs_then.release(self.arena);
        Ok(())
    }

    /// Join a slot's two arm values `t` (then) and `e` (else) of a
    /// predicated `if` in register `d` by writing `d` in both arms: the
    /// group that computes `t` in the then arm (`arms[0]..arms[1]`) and the
    /// one that computes `e` in the else arm (`arms[1] + 1..arms[2]`) write
    /// `d`, and the arms' reads of them read `d`. The hardware runs one arm
    /// per instance (pco_cf.c lower_if_pred_exec writes the arms' values to
    /// one register the same way), so `d` holds the arm's value where it
    /// ran. Only when each value is written only in its own arm (more than
    /// once is a sum built in place, a dot product's fmul then ffma), by
    /// single-register groups, and read nowhere else: not after the `if`
    /// (another slot or an output holding the same value would read the
    /// other arm's value there). Returns whether it rewrote.
    fn one_register_from_both_arms(
        &mut self,
        t: VReg,
        e: VReg,
        d: VReg,
        arms: [usize; 3],
        then_map: &AVec<'a, VReg>,
        outputs_then: &AVec<'a, (ir::IoSlot, [Option<SelSrc>; 4])>,
    ) -> bool {
        let [then_at, else_at, end_at] = arms;
        let groups = self.groups.as_slice();
        let reads = |v: VReg, g: &SelGroup| {
            g.srcs.iter().flatten().any(|s| matches!(s, SelSrc::Virtual { v: x, .. } if *x == v))
        };
        /* the first group writing `v`, when every group writing it is
         * inside `range`; each writes one register (a sample writes four) */
        let arm_defs = |v: VReg, range: core::ops::Range<usize>| -> Option<usize> {
            let mut first = None;
            for (i, g) in groups.iter().enumerate() {
                if g.dst == Some(SelDst::Virtual(v)) {
                    if !range.contains(&i) || matches!(g.op, SelOp::Sample { .. }) {
                        return None;
                    }
                    first = first.or(Some(i));
                }
            }
            first
        };
        let Some(ti) = arm_defs(t, then_at..else_at) else { return false };
        let Some(ei) = arm_defs(e, else_at + 1..end_at) else { return false };
        /* read only inside its own arm */
        let outside = |v: VReg, range: core::ops::Range<usize>| {
            groups.iter().enumerate().any(|(i, g)| !range.contains(&i) && reads(v, g))
        };
        if outside(t, then_at..else_at) || outside(e, else_at + 1..end_at) {
            return false;
        }
        /* held by this slot alone, and by no output: the other holders' joins
         * would read `d` */
        let holds = |map: &[VReg], v: VReg| map.iter().filter(|x| **x == v).count();
        let in_outputs = |list: &[(ir::IoSlot, [Option<SelSrc>; 4])], v: VReg| {
            list.iter()
                .flat_map(|(_, c)| c.iter().flatten())
                .any(|s| matches!(s, SelSrc::Virtual { v: x, .. } if *x == v))
        };
        if holds(then_map.as_slice(), t) != 1
            || holds(self.locals_in, e) != 1
            || in_outputs(outputs_then.as_slice(), t)
            || in_outputs(self.outputs.as_slice(), e)
            || self.discard.is_some_and(|s| matches!(s, SelSrc::Virtual { v, .. } if v == t || v == e))
        {
            return false;
        }
        let rename = |s: &mut SelSrc, from: VReg| {
            if let SelSrc::Virtual { v, .. } = s {
                if *v == from {
                    *v = d;
                }
            }
        };
        let groups = self.groups.as_mut_slice();
        for (from, arm) in [(t, ti..else_at), (e, ei..end_at)] {
            for g in &mut groups[arm] {
                g.srcs.iter_mut().flatten().for_each(|s| rename(s, from));
                if g.dst == Some(SelDst::Virtual(from)) {
                    g.dst = Some(SelDst::Virtual(d));
                }
            }
        }
        true
    }

    /// A shader that discards: pco's fragment epilogue in full mode, which
    /// reads the per-draw control word at the end of the uniform block
    /// (`pco_nir_pfo`, `pco_nir_lower_alpha_to_coverage`, Mesa
    /// `src/imagination/pco/pco_nir_pvfio.c`, MIT, read and transcribed, in
    /// the order pco's program computes it):
    ///
    /// ```text
    ///   alpha to coverage: a' = meta.a2c ? a : 1.0
    ///                      kill |= (pck.cov(a') & savmsk & 1 << samp_num) == 0
    ///   the sample mask:   kill |= (meta.sample_mask & savmsk & 1 << samp_num) == 0
    ///   alpha to one:      a = meta.a2one ? 1.0 : a
    /// ```
    ///
    /// Each field is `ubfe` guarded against a zero width by a select, as
    /// pco's `ubfe` lowering leaves it. With the driver's default word
    /// (`SHC_FS_META_DEFAULT`: no alpha to coverage, no alpha to one, every
    /// sample) all of it leaves the shader's own discard as the answer.
    fn discard_epilogue(&mut self) -> Result<(), SelectError> {
        let Some(local) = self.discard_local() else { return Ok(()) };
        let plain = Mods::default();
        let flag = SelSrc::Virtual { v: self.local_reg(local, 0)?, mods: plain };
        let meta = SelSrc::Fixed { bank: Bank::Shared, reg: meta_dword_at(self.m, self.top()), mods: plain };
        let alpha = self
            .outputs
            .as_slice()
            .iter()
            .find(|(s, _)| *s == ir::IoSlot::FragColor(0))
            .and_then(|(_, c)| c[3])
            .ok_or(SelectError::Unsupported("a shader that discards and writes no colour alpha"))?;
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let one = 1.0f32.to_bits();
        use ir::AluOp::{Bcsel, Iand, Ieq, Ine, Ior, Ishl};
        let op = Self::fresh_group;

        let e = self.meta_field(meta, META_ALPHA_TO_COVERAGE)?;
        let a2c = op(self, SelOp::Alu(Ine), [Some(e), imm(0), None])?;
        let a = op(self, SelOp::Alu(Bcsel), [Some(a2c), Some(alpha), imm(one)])?;
        let cov = op(self, SelOp::Machine(MachineOp::PckCov), [Some(a), None, None])?;
        let covered = op(self, SelOp::Machine(MachineOp::SavMsk), [None; 3])?;
        let samp = SelSrc::Fixed { bank: Bank::Special, reg: SR_SAMP_NUM, mods: plain };
        let bit = op(self, SelOp::Alu(Ishl), [imm(1), Some(samp), None])?;
        let t = op(self, SelOp::Alu(Iand), [Some(covered), Some(bit), None])?;
        let t = op(self, SelOp::Alu(Iand), [Some(cov), Some(t), None])?;
        let z = op(self, SelOp::Alu(Ieq), [Some(t), imm(0), None])?;
        let kill = op(self, SelOp::Alu(Ior), [Some(flag), Some(z), None])?;

        let mask = self.meta_field(meta, META_SAMPLE_MASK)?;
        let t = op(self, SelOp::Alu(Iand), [Some(mask), Some(covered), None])?;
        let t = op(self, SelOp::Alu(Iand), [Some(bit), Some(t), None])?;
        let z = op(self, SelOp::Alu(Ieq), [Some(t), imm(0), None])?;
        let kill = op(self, SelOp::Alu(Ior), [Some(kill), Some(z), None])?;

        let e = self.meta_field(meta, META_ALPHA_TO_ONE)?;
        let a2one = op(self, SelOp::Alu(Ine), [Some(e), imm(0), None])?;
        let a = op(self, SelOp::Alu(Bcsel), [Some(a2one), imm(one), Some(alpha)])?;
        if let Some((_, c)) = self.outputs.as_mut_slice().iter_mut().find(|(s, _)| *s == ir::IoSlot::FragColor(0)) {
            c[3] = Some(a);
        }
        self.alpha_to_one = Some((alpha, a2one));
        self.discard = Some(kill);
        Ok(())
    }

    /// `sin`/`cos` per component, as pco's `trans_trig` builds them:
    /// `fred` part A, part B, `fsinc`, `psel_trig`. The last writes the
    /// value's own register; the others fresh ones.
    fn trig(&mut self, id: ir::InstrId, t: Trig, arg: ir::Src) -> Result<(), SelectError> {
        for lane in 0..self.result_lanes(id) {
            let x = self.src(arg, lane)?;
            let a = self.fresh_group(SelOp::Machine(MachineOp::FredA(t)), [Some(x), None, None])?;
            let b = self.fresh_group(SelOp::Machine(MachineOp::FredB(t)), [Some(x), Some(a), None])?;
            let s = self.fresh_group(SelOp::Machine(MachineOp::Fsinc(t)), [Some(b), None, None])?;
            self.emit(SelGroup {
                op: SelOp::Machine(MachineOp::PselTrig),
                ty: OpType::F32,
                dst: Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane))),
                srcs: [Some(s), Some(b), None],
            })?;
        }
        Ok(())
    }

    /// Point `local`'s `lane` at `from`'s register, or at a fresh copy of
    /// it when it is not a plain register.
    fn store(&mut self, local: ir::LocalId, lane: u32, from: SelSrc) -> Result<(), SelectError> {
        let r = match from {
            SelSrc::Virtual { v, mods } if mods == Mods::default() => v,
            other => {
                let t = VReg(self.next_vreg);
                self.next_vreg += 1;
                self.emit(SelGroup {
                    op: SelOp::Copy,
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(t)),
                    srcs: [Some(other), None, None],
                })?;
                t
            }
        };
        let at = (local.0 * LANES + lane) as usize;
        *self.locals_in.get_mut(at).ok_or(SelectError::Unsupported("a local slot the module does not declare"))? = r;
        Ok(())
    }

    /// `x / y` and `x % y` on 32-bit signed integers, exactly, as pco
    /// computes them: Mesa `nir_lower_idiv.c`, `emit_idiv` over `emit_udiv`
    /// (MIT, read and transcribed), which pco runs for every integer divide
    /// (`pco_nir.c`). The IR's `Imod` is the remainder with the dividend's
    /// sign (`eval.rs`: `wrapping_rem`), NIR's `irem`.
    ///
    /// ```text
    ///   a = |x|, b = |y|
    ///   r = f2u(rcp(u2f(b)) * 4294966784.0)       a reciprocal estimate
    ///   r = r + umul_high(r, r * -b)              one Newton step
    ///   q = umul_high(a, r), m = a - q * b        quotient and remainder
    ///   twice: if m >= b { q += 1; m -= b }       the two refinements
    ///   x / y = sign(x ^ y) < 0 ? -q : q,  x % y = x < 0 ? -m : m
    /// ```
    ///
    /// A constant divisor takes the shared forms instead
    /// ([`Sel::const_divide`]). A zero divisor, and `INT_MIN / -1`, are
    /// undefined in GLSL; this computes whatever the sequence computes for
    /// them.
    fn idiv(&mut self, id: ir::InstrId, rem: bool, args: &[ir::Src; 3]) -> Result<(), SelectError> {
        for lane in 0..self.result_lanes(id) {
            let (x, mut y) = (self.src(args[0], lane)?, self.src(args[1], lane)?);
            for s in [x, y] {
                if matches!(s, SelSrc::Virtual { mods, .. } | SelSrc::Fixed { mods, .. } if mods != Mods::default()) {
                    return Err(SelectError::Unsupported("a float modifier on an integer divide's operand"));
                }
            }
            /* A negative constant reaches here as an `ineg` of one (`x /
             * -256`): it is the constant it negates, negated. */
            if let Some(&ir::Op::Alu(ir::AluOp::Ineg, [c, ..])) = self.m.def(args[1].val) {
                let pick = c.swizzle[args[1].swizzle[lane as usize % 4] as usize % 4] as usize % 4;
                if let Some(&ir::Op::ConstI32(v)) = self.m.def(c.val) {
                    y = SelSrc::Imm(v[pick].wrapping_neg() as u32);
                }
            }
            self.idiv_into(x, y, rem, SelDst::Virtual(Self::reg(ir::ValueId(id.0), lane)))?;
        }
        Ok(())
    }

    /// One lane of [`Sel::idiv`]: `x / y` (or `x % y` when `rem`) into `dst`.
    fn idiv_into(&mut self, x: SelSrc, y: SelSrc, rem: bool, dst: SelDst) -> Result<(), SelectError> {
        use ir::AluOp::*;
        if self.const_divide(x, y, if rem { ConstDiv::Irem } else { ConstDiv::Idiv }, dst)? {
            return Ok(());
        }
        let imm = |v: u32| Some(SelSrc::Imm(v));
        let a = self.fresh_group(SelOp::Machine(MachineOp::Iabs), [Some(x), None, None])?;
        let b = self.fresh_group(SelOp::Machine(MachineOp::Iabs), [Some(y), None, None])?;
        let res = self.udiv_value(a, b, rem)?;
        /* emit_idiv's sign: the quotient's is x ^ y's, the remainder's
         * the dividend's. */
        let sign_of = if rem { x } else { self.fresh_typed(SelOp::Alu(Ixor), OpType::U32, [Some(x), Some(y), None])? };
        let neg = self.fresh_typed(SelOp::Alu(Ilt), OpType::S32, [Some(sign_of), imm(0), None])?;
        let nres = self.fresh_typed(SelOp::Alu(Ineg), OpType::S32, [Some(res), None, None])?;
        self.emit(SelGroup {
            op: SelOp::Alu(Bcsel),
            ty: OpType::U32,
            dst: Some(dst),
            srcs: [Some(neg), Some(nres), Some(res)],
        })?;
        Ok(())
    }

    /// One lane of GLSL ES 3.00's unsigned `x / y` (or `x % y` when `rem`)
    /// into `dst`: nir_lower_idiv's `emit_udiv` on the operands as they are,
    /// or the shared form of a constant divisor ([`Sel::const_divide`]).
    fn udiv_into(&mut self, x: SelSrc, y: SelSrc, rem: bool, dst: SelDst) -> Result<(), SelectError> {
        if self.const_divide(x, y, if rem { ConstDiv::Umod } else { ConstDiv::Udiv }, dst)? {
            return Ok(());
        }
        let res = self.udiv_value(x, y, rem)?;
        self.emit(SelGroup { op: SelOp::Copy, ty: OpType::U32, dst: Some(dst), srcs: [Some(res), None, None] })
    }

    /// `x / y` or `x % y` by a constant `y` into `dst` with the forms every
    /// GPU shares (`online::idiv_const`, issue #31114: Mesa's
    /// `nir_opt_idiv_const`, which pco runs before `nir_lower_idiv`), in
    /// their shortest style and with the one multiply-high this machine has
    /// (`umul_high`, `imadd64`). False, and nothing emitted, where the
    /// general sequence stays: a divisor that is not a constant, or 0.
    ///
    /// Mapbox's line vertex shader divides by 256 eight times and by 3 and
    /// -256 (issues #29205, #31114).
    fn const_divide(&mut self, x: SelSrc, y: SelSrc, kind: ConstDiv, dst: SelDst) -> Result<bool, SelectError> {
        let SelSrc::Imm(d) = y else { return Ok(false) };
        let mut e = UscDivide(self);
        let built = match kind {
            ConstDiv::Udiv => idiv_const::udiv(&mut e, x, u64::from(d))?,
            ConstDiv::Umod => idiv_const::umod(&mut e, x, u64::from(d))?,
            ConstDiv::Idiv => idiv_const::idiv(&mut e, x, i64::from(d as i32))?,
            ConstDiv::Irem => idiv_const::irem(&mut e, x, i64::from(d as i32))?,
        };
        let Some(v) = built else { return Ok(false) };
        self.emit(SelGroup { op: SelOp::Copy, ty: OpType::U32, dst: Some(dst), srcs: [Some(v), None, None] })?;
        Ok(true)
    }

    /// nir_lower_idiv's `emit_udiv(a, b)` (MIT, transcribed): a reciprocal
    /// estimate, one umul_high refinement of it, the quotient and remainder
    /// from it, and two corrections. The quotient, or the remainder when
    /// `rem`.
    ///
    /// A constant divisor does not reach here: [`Sel::const_divide`] takes
    /// it first.
    fn udiv_value(&mut self, a: SelSrc, b: SelSrc, rem: bool) -> Result<SelSrc, SelectError> {
        use ir::AluOp::*;
        let imm = |v: u32| Some(SelSrc::Imm(v));
        let fb = self.fresh_group(SelOp::Machine(MachineOp::U2f), [Some(b), None, None])?;
        let fr = self.fresh_typed(SelOp::Alu(Frcp), OpType::F32, [Some(fb), None, None])?;
        let fr =
            self.fresh_typed(SelOp::Alu(Fmul), OpType::F32, [Some(fr), imm(4_294_966_784.0f32.to_bits()), None])?;
        let r = self.fresh_group(SelOp::Machine(MachineOp::F2u), [Some(fr), None, None])?;
        let nb = self.fresh_typed(SelOp::Alu(Ineg), OpType::S32, [Some(b), None, None])?;
        let rnb = self.fresh_typed(SelOp::Alu(Imul), OpType::S32, [Some(r), Some(nb), None])?;
        let hi = self.fresh_group(SelOp::Machine(MachineOp::UmulHi), [Some(r), Some(rnb), None])?;
        let r = self.fresh_typed(SelOp::Alu(Iadd), OpType::S32, [Some(r), Some(hi), None])?;
        let q = self.fresh_group(SelOp::Machine(MachineOp::UmulHi), [Some(a), Some(r), None])?;
        let qb = self.fresh_typed(SelOp::Alu(Imul), OpType::S32, [Some(q), Some(b), None])?;
        let nqb = self.fresh_typed(SelOp::Alu(Ineg), OpType::S32, [Some(qb), None, None])?;
        let mut m = self.fresh_typed(SelOp::Alu(Iadd), OpType::S32, [Some(a), Some(nqb), None])?;
        let mut q = q;
        for _ in 0..2 {
            let ge = self.fresh_group(SelOp::Machine(MachineOp::Uge), [Some(m), Some(b), None])?;
            if !rem {
                let q1 = self.fresh_typed(SelOp::Alu(Iadd), OpType::S32, [Some(q), imm(1), None])?;
                q = self.fresh_group(SelOp::Alu(Bcsel), [Some(ge), Some(q1), Some(q)])?;
            }
            let m1 = self.fresh_typed(SelOp::Alu(Iadd), OpType::S32, [Some(m), Some(nb), None])?;
            m = self.fresh_group(SelOp::Alu(Bcsel), [Some(ge), Some(m1), Some(m)])?;
        }
        Ok(if rem { m } else { q })
    }

    /// [`Sel::fresh_group`] with the operation's own type.
    fn fresh_typed(&mut self, op: SelOp, ty: OpType, srcs: [Option<SelSrc>; 3]) -> Result<SelSrc, SelectError> {
        let d = VReg(self.next_vreg);
        self.next_vreg += 1;
        self.emit(SelGroup { op, ty, dst: Some(SelDst::Virtual(d)), srcs })?;
        Ok(SelSrc::Virtual { v: d, mods: Mods::default() })
    }

    /// `gl_FragCoord.xy`, as pco reads it (Mesa `pco_trans_nir.c`,
    /// `trans_load_input_fs`, MIT, read and transcribed): the pixel centre's
    /// special registers `x_p`/`y_p` (97, 100), or `x_s`/`y_s` (98, 101)
    /// when the draw is multisampled, chosen at run time by
    /// `fs_is_single_sampled` -- the coverage mask of 1.0, shifted right by
    /// one, tested for zero. A special-class register is read through S1
    /// only (`movs1`). The +0.5 is already in them (gl_test case 82 on the
    /// AM62P, both targets).
    ///
    /// y is then `y * scale + offset` with the pair the driver writes per
    /// draw at [`ytf_dword`]: (-1, height) on a target it flips, the
    /// window, and (1, 0) otherwise -- case 82 measured only y mirrored on
    /// the window, and GL counts y up from the bottom.
    fn frag_coord_prologue(&mut self) -> Result<(), SelectError> {
        let Some(pair) = ytf_dword_at(self.m, self.top()) else { return Ok(()) };
        let plain = Mods::default();
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let special = |r: u16| Some(SelSrc::Fixed { bank: Bank::Special, reg: r, mods: plain });
        let mask = self.fresh_group(SelOp::Machine(MachineOp::PckCov), [imm(1.0f32.to_bits()), None, None])?;
        let half = self.fresh_group(SelOp::Machine(MachineOp::Ushr), [Some(mask), imm(1), None])?;
        let single = self.fresh_group(SelOp::Machine(MachineOp::Tstz), [Some(half), None, None])?;
        let mut xy = [None; 2];
        for (k, (p, smp)) in [(SR_X_P, SR_X_S), (SR_Y_P, SR_Y_S)].into_iter().enumerate() {
            let at_pixel = self.fresh_group(SelOp::Machine(MachineOp::MovS1), [special(p), None, None])?;
            let at_sample = self.fresh_group(SelOp::Machine(MachineOp::MovS1), [special(smp), None, None])?;
            xy[k] =
                Some(self.fresh_group(SelOp::Alu(ir::AluOp::Bcsel), [Some(single), Some(at_pixel), Some(at_sample)])?);
        }
        let shared = |r: u16| Some(SelSrc::Fixed { bank: Bank::Shared, reg: r, mods: plain });
        let y = VReg(self.next_vreg);
        self.next_vreg += 1;
        self.emit(SelGroup {
            op: SelOp::Alu(ir::AluOp::Ffma),
            ty: OpType::F32,
            dst: Some(SelDst::Virtual(y)),
            srcs: [xy[1], shared(pair), shared(pair + 1)],
        })?;
        let Some(SelSrc::Virtual { v: x, .. }) = xy[0] else { return Err(SelectError::OutOfScratch) };
        self.frag_coord = [Some(x), Some(y)];
        Ok(())
    }

    /// `gl_FrontFacing` as pco computes it (Mesa `pco_nir_pvfio.c`
    /// lower_front_face, MIT, read and transcribed): front is the ISP's
    /// `face_ccw` being zero, then the driver's op at [`ff_dword`] chooses,
    /// as `nir_select_from_ssa_def_array` builds it:
    ///
    /// ```text
    ///   r = front;  r = op == 1 ? !front : r;  r = op == 2 ? true : r
    /// ```
    ///
    /// 0 keeps the ISP's sense, 1 swaps it, 2 is every point and line
    /// (src/pvr/backend.rs, which writes it per draw).
    fn front_face_prologue(&mut self) -> Result<(), SelectError> {
        let Some(op) = ff_dword_at(self.m, self.top()) else { return Ok(()) };
        let plain = Mods::default();
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let special = Some(SelSrc::Fixed { bank: Bank::Special, reg: SR_FACE_CCW, mods: plain });
        let op = Some(SelSrc::Fixed { bank: Bank::Shared, reg: op, mods: plain });
        let face = self.fresh_group(SelOp::Machine(MachineOp::MovS1), [special, None, None])?;
        let front = self.fresh_group(SelOp::Machine(MachineOp::Tstz), [Some(face), None, None])?;
        let back = self.fresh_group(SelOp::Machine(MachineOp::Tstz), [Some(front), None, None])?;
        let swap = self.fresh_group(SelOp::Alu(ir::AluOp::Ieq), [op, imm(1), None])?;
        let r = self.fresh_group(SelOp::Alu(ir::AluOp::Bcsel), [Some(swap), Some(back), Some(front)])?;
        let always = self.fresh_group(SelOp::Alu(ir::AluOp::Ieq), [op, imm(2), None])?;
        let r = self.fresh_group(SelOp::Alu(ir::AluOp::Bcsel), [Some(always), imm(u32::MAX), Some(r)])?;
        let SelSrc::Virtual { v, .. } = r else { return Err(SelectError::OutOfScratch) };
        self.front_facing = Some(v);
        Ok(())
    }

    /// One epilogue group into a fresh register, which it returns.
    /// The first of the four registers a texture sample of `id` writes:
    /// its own value's, or [`Sel::tex_dst`] while a shadow look-up samples.
    fn tex_out(&self, id: ir::InstrId) -> VReg {
        self.tex_dst.unwrap_or(Self::reg(ir::ValueId(id.0), 0))
    }

    /// A shadow look-up's result from the sampled depth `d` and the
    /// reference `r` (ES 3.0.6 3.8.15.1, table 3.23): 1.0 when `r OP d`
    /// holds, else 0.0,
    /// into lane 0 of `id`.
    ///
    /// OP is read when the shader runs, from the sampler's descriptor:
    /// sampler meta word 0 (dword 12 of pvr_combined_image_sampler_descriptor,
    /// Mesa's PCO_SAMPLER_META_COMPARE_OP), which the backend fills with the
    /// compare function less GL_NEVER -- bit 0 "less", bit 1 "equal", bit 2
    /// "greater", so 0 is NEVER and 7 ALWAYS, the same bits as Vulkan's
    /// VkCompareOp that Mesa stores there. One program then serves every
    /// function, as a sampler object can change it without a recompile.
    ///
    /// The reference is clamped to [0, 1] when the depth is fixed-point
    /// (3.8.15.1): bit 3 of the same word. Mesa reads that from the image meta
    /// PCK_INFO (dword 7); here dword 7 is left as the table's programs read
    /// it, and depth is stored as floats whatever its internal format, so
    /// the GL core says which it was (GlesTextureBind::compare_op).
    ///
    /// `pcf`: the bilinear footprints' depths at the level(s) the filter
    /// reads ([`Self::pcf_taps`]). With them, the compare per texel (ES
    /// 3.0.6 3.8.15.1: "the comparison is done for each texel, and the
    /// filter then weights the comparison results"): each tap compared as
    /// above, the four results of a level bilinearly weighted by
    /// `fract(coord * size - 0.5)` at that level's size -- or, for a NEAREST
    /// filter within the level, the one tap the coordinate falls in, the
    /// weights rounded to 0 or 1 (floor(c * size) is i0 plus one where the
    /// fraction is at least 0.5) -- and the two levels' results mixed by the
    /// MIPMAP_LINEAR weight. The weights are those of the unwrapped
    /// coordinate under every wrap mode, MIRRORED_REPEAT included: the
    /// gather's taps are i0 and i0 + 1 each wrapped (pco's tg4 changes
    /// neither coordinate nor order, pco_nir_tex.c lower_tex_gather, and
    /// its sampler keeps the address modes, pvr_arch_sampler.c:220-232; dEQP
    /// tcuTexture.cpp sampleLinear2DCompare weights frac(u - 0.5) of the
    /// unwrapped u). Taken when sampler meta dword 13 bit 0 says so
    /// (`PCO_SAMPLER_META_RSVD0`, which pco never reads; the back end's
    /// `shadow_filter_word`), else the filtered depth's compare.
    ///
    /// `keyed`: the compile's key says the filter ([`shadow_filter`]) and
    /// that the compare mode is on. Then the look-up has one of `d` (NEAREST)
    /// and `pcf` (LINEAR, `nearest` `None`), and neither dword 13 nor bit 4
    /// is read. Else it has both, and `d` is also the result when the
    /// compare mode is NONE.
    fn shadow_compare(
        &mut self,
        id: ir::InstrId,
        sampler: u8,
        d: Option<SelSrc>,
        r: SelSrc,
        pcf: Option<Pcf>,
        keyed: bool,
    ) -> Result<(), SelectError> {
        use ir::AluOp::{Bcsel, Fadd, Ffma, Fle, Fmax, Fmin, Fmul, I2f, Iand, Ine};
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let word = |s: &mut Self, w: u8| s.fresh_group(SelOp::TexWord { binding: sampler, word: w }, [None; 3]);

        let op = word(self, 12)?;
        let fixed_bit = g(self, Iand, [Some(op), imm(8), None])?;
        let fixed = g(self, Ine, [Some(fixed_bit), imm(0), None])?;
        let lo = g(self, Fmax, [Some(r), f(0.0), None])?;
        let clamped = g(self, Fmin, [Some(lo), f(1.0), None])?;
        let r = g(self, Bcsel, [Some(fixed), Some(clamped), Some(r)])?;
        /* the key's function (`LodKey::compare_func`), only where the key
         * also says the filter and that the compare mode is on */
        let known = if keyed { crate::shaderc::compile_lod_key().compare_func_at(sampler) } else { None };
        /* else the function alone: `alphatst` reads bits 0..2 as a
         * VkCompareOp, and bits 3 and 4 are ours */
        let func = match known {
            Some(_) => None,
            None => Some(g(self, Iand, [Some(op), imm(7), None])?),
        };

        /* 1.0 when `r OP depth` holds, else 0.0. With the function known
         * (LESS .. GEQUAL, `LodKey::compare_func_at`), one float compare as
         * NIR's `slt`/`sge`/`seq`/`sne` reach pco (`scmp`), the operands
         * swapped for the other two orders. Else as pco compares
         * (pco_nir_tex.c lower_tex_shadow, pco_trans_nir.c lower_alphatst):
         * `alphatst` sets p0, the `wdf` it needs, `psel` reads p0 */
        let compare = |s: &mut Self, depth: SelSrc| -> Result<SelSrc, SelectError> {
            if let Some(known) = known {
                use super::sel::FloatTest::{Eq, Ge, Lt, Ne};
                let (test, a, b) = match known {
                    1 => (Lt, r, depth),
                    2 => (Eq, r, depth),
                    3 => (Ge, depth, r),
                    4 => (Lt, depth, r),
                    5 => (Ne, r, depth),
                    _ => (Ge, r, depth),
                };
                return s.fresh_typed(SelOp::Machine(MachineOp::Scmp(test)), OpType::F32, [Some(a), Some(b), None]);
            }
            s.emit(SelGroup {
                op: SelOp::Machine(MachineOp::AlphaTst),
                ty: OpType::F32,
                dst: None,
                srcs: [Some(depth), Some(r), func],
            })?;
            s.emit(SelGroup { op: SelOp::WaitData, ty: OpType::F32, dst: None, srcs: [None; 3] })?;
            s.fresh_typed(SelOp::Machine(MachineOp::PselOne), OpType::F32, [None; 3])
        };
        let plain = match d {
            Some(d) => Some(compare(self, d)?),
            None => None,
        };
        let mut per_texel = None;
        if let Some(Pcf { taps, corners, levels, t, nearest, uv: [u, v], square }) = pcf {
            /* mix(a, b, t) = ffma(t, b - a, a), as the front end lowers it */
            let mix = |s: &mut Self, a: SelSrc, b: SelSrc, t: SelSrc| -> Result<SelSrc, SelectError> {
                let na = s.modified(a, Mods { neg: true, abs: false, flr: false })?;
                let d = g(s, Fadd, [Some(b), Some(na), None])?;
                g(s, Ffma, [Some(t), Some(d), Some(a)])
            };
            let mut at_level = [SelSrc::Imm(0); 2];
            let n = if t.is_some() { 2 } else { 1 };
            for (k, (taps, level)) in taps.into_iter().zip(levels).enumerate().take(n) {
                /* the four compares: (i0, j0), (i1, j0), (i0, j1), (i1, j1) */
                let mut c = [SelSrc::Imm(0); 4];
                for (cj, tap) in c.iter_mut().zip(taps) {
                    *cj = compare(self, tap)?;
                }
                /* a cube's tap past a corner of the face: the mean of the
                 * other three compares (texref.rs, dEQP's
                 * getCubeLinearSamples), (sum - c) / 3; one tap at most */
                if let Some(corners) = corners {
                    let s01 = g(self, Fadd, [Some(c[0]), Some(c[1]), None])?;
                    let s23 = g(self, Fadd, [Some(c[2]), Some(c[3]), None])?;
                    let sum = g(self, Fadd, [Some(s01), Some(s23), None])?;
                    for (cj, corner) in c.iter_mut().zip(corners[k]) {
                        let nc = self.modified(*cj, Mods { neg: true, abs: false, flr: false })?;
                        let rest = g(self, Fadd, [Some(sum), Some(nc), None])?;
                        let mean = g(self, Fmul, [Some(rest), f(1.0 / 3.0), None])?;
                        *cj = g(self, Bcsel, [Some(corner), Some(mean), Some(*cj)])?;
                    }
                }
                /* the weights: fract(coord * size - 0.5) per axis, size at
                 * the level (the layer's for a native array, the stacked
                 * image's for a stacked one, the face's width both ways for
                 * a cube); fract(x) = x - floor(x), floor a source modifier
                 * on this machine; 0 or 1 for NEAREST (`nearest` `None`:
                 * LINEAR, the key says so) */
                let [w, h] = self.tex_size_2d(sampler, level)?;
                let h = if square { w } else { h };
                let mut fr = [SelSrc::Imm(0); 2];
                for (axis, (coord, n)) in [(u, w), (v, h)].into_iter().enumerate() {
                    let nf = g(self, I2f, [Some(n), None, None])?;
                    let s = g(self, Ffma, [Some(coord), Some(nf), f(-0.5)])?;
                    let fl = self.modified(s, Mods { neg: true, abs: false, flr: true })?;
                    let fract = g(self, Fadd, [Some(s), Some(fl), None])?;
                    fr[axis] = match nearest {
                        Some(nearest) => {
                            let upper = g(self, Fle, [f(0.5), Some(fract), None])?;
                            let step = g(self, Bcsel, [Some(upper), f(1.0), f(0.0)])?;
                            g(self, Bcsel, [Some(nearest), Some(step), Some(fract)])?
                        }
                        None => fract,
                    };
                }
                let x0 = mix(self, c[0], c[1], fr[0])?;
                let x1 = mix(self, c[2], c[3], fr[0])?;
                at_level[k] = mix(self, x0, x1, fr[1])?;
            }
            per_texel = Some(match t {
                Some(t) => mix(self, at_level[0], at_level[1], t)?,
                None => at_level[0],
            });
        }
        let dst = Some(SelDst::Virtual(Self::reg(ir::ValueId(id.0), 0)));
        if keyed {
            /* the key's one look-up, and the compare mode is on */
            let Some(compared) = plain.or(per_texel) else {
                return Err(SelectError::Unsupported("a keyed shadow look-up with neither a sample nor a footprint"));
            };
            return self.emit(SelGroup { op: SelOp::Copy, ty: OpType::F32, dst, srcs: [Some(compared), None, None] });
        }
        let (Some(d), Some(mut compared)) = (d, plain) else {
            return Err(SelectError::Unsupported("a shadow look-up without its depth sample"));
        };
        if let Some(pcf) = per_texel {
            let meta = word(self, 13)?;
            let pcf_bit = g(self, Iand, [Some(meta), imm(1), None])?;
            let on = g(self, Ine, [Some(pcf_bit), imm(0), None])?;
            compared = g(self, Bcsel, [Some(on), Some(pcf), Some(compared)])?;
        }
        /* bit 4: TEXTURE_COMPARE_MODE is NONE, and "r = Dt" (3.8.15.1) */
        let off_bit = g(self, Iand, [Some(op), imm(16), None])?;
        let off = g(self, Ine, [Some(off_bit), imm(0), None])?;
        self.emit(SelGroup {
            op: SelOp::Alu(Bcsel),
            ty: op_type(Bcsel),
            dst,
            srcs: [Some(off), Some(d), Some(compared)],
        })
    }

    /// The footprints a shadow look-up's compare per texel weighs
    /// ([`Self::shadow_compare`]), at the level(s) its filter reads, the
    /// filter as sampler meta dword 13 (the back end's `shadow_filter_word`)
    /// describes it when the shader runs:
    ///
    /// ```text
    /// lambda   = lod                         textureLod
    ///          = log2(rho) (+ bias)          otherwise; 0 in a vertex shader
    /// rho^2    = max(|duv/dx * size|^2, |duv/dy * size|^2), level 0's size,
    ///            the derivatives textureGrad's or the quad's (dFdx, dFdy)
    /// minified = lambda > 0                  (ES 3.0.6 3.8.11, c = 0)
    /// nearest  = minified ? bit 2 : bit 1    the filter within the level
    /// bit 3 (MIPMAP_NEAREST): d1 = d2 = clamp(ceil(lambda + 0.5) - 1, 0, top)
    /// bit 4 (MIPMAP_LINEAR):  l = clamp(lambda, 0, top), d1 = floor(l),
    ///                         d2 = min(d1 + 1, top), t = l - d1
    /// magnified, or neither:  d1 = d2 = 0, t = 0
    /// ```
    ///
    /// `top` is bits 8..11, the last level. dEQP's reference picks the same
    /// levels (tcuTexture.cpp sampleLevelArray2DCompare; texref.rs `levels`).
    /// A NaN lambda (a NaN derivative) is not minified, so every level word
    /// is a number: a NaN level stalled the TPU before (`smp_level`).
    ///
    /// Each footprint is a gather (pco's `tg4`: `smp` with `sbmode` rawdata,
    /// one channel, `lodm` replace) at `uv` and its level, with the
    /// look-up's lookup word and, for a native 2D array, its layer address
    /// `layer`: four consecutive registers, (i0, j0), (i1, j0), (i0, j1),
    /// (i1, j1). `duv` is the coordinate the quad's derivatives are taken
    /// of, and `v_scale` (1 / layers for a stacked array, whose `uv` is the
    /// stacked image's) scales the image height to its v.
    #[allow(clippy::too_many_arguments)]
    fn pcf_taps(
        &mut self,
        sampler: u8,
        lod: ir::TexLod,
        uv: [SelSrc; 2],
        duv: [SelSrc; 2],
        v_scale: Option<SelSrc>,
        layer: Option<(SelSrc, SelSrc)>,
        offset: Option<[i8; 3]>,
    ) -> Result<Pcf, SelectError> {
        use ir::AluOp::{F2i, Fddx, Fddy, Fmul, I2f};
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let ([d1, d2], t, nearest) = if mip_free(sampler) {
            /* one level, the base: no level of detail to compute */
            ([SelSrc::Imm(0); 2], None, None)
        } else {
            let grads = match lod {
                ir::TexLod::Grad { ddx, ddy } => {
                    let mut d = [[SelSrc::Imm(0); 2]; 2];
                    for (k, dd) in [ddx, ddy].into_iter().enumerate() {
                        for j in 0..2 {
                            d[k][j] = self.src(ir::Src::id(dd), j as u32)?;
                        }
                    }
                    Some(d)
                }
                ir::TexLod::Implicit | ir::TexLod::Bias(_) if self.m.stage == SHC_STAGE_FRAGMENT => {
                    let mut d = [[SelSrc::Imm(0); 2]; 2];
                    for (k, op) in [Fddx, Fddy].into_iter().enumerate() {
                        for j in 0..2 {
                            d[k][j] = g(self, op, [Some(duv[j]), None, None])?;
                        }
                    }
                    Some(d)
                }
                _ => None,
            };
            let lambda = self.pcf_lambda(lod, grads, |s| {
                let [w, h] = s.tex_size_2d(sampler, SelSrc::Imm(0))?;
                let wf = g(s, I2f, [Some(w), None, None])?;
                let mut hf = g(s, I2f, [Some(h), None, None])?;
                if let Some(r) = v_scale {
                    hf = g(s, Fmul, [Some(hf), Some(r), None])?;
                }
                Ok([wf, hf])
            })?;
            let (d, t, nearest) = self.pcf_levels(sampler, lambda)?;
            (d, Some(t), Some(nearest))
        };
        let n = if t.is_some() { 2 } else { 1 };

        let offset = offset.map(|[du, dv, _]| super::sel::lookup_word(du, dv));
        let mut taps = [[SelSrc::Imm(0); 4]; 2];
        for (tap, level) in taps.iter_mut().zip([d1, d2]).take(n) {
            if let Some((lo, hi)) = layer {
                self.emit(SelGroup {
                    op: SelOp::SampleAddr,
                    ty: OpType::U32,
                    dst: None,
                    srcs: [Some(lo), Some(hi), None],
                })?;
            }
            let at = VReg(self.next_vreg);
            self.next_vreg += LANES;
            self.emit(SelGroup {
                op: SelOp::Sample {
                    binding: sampler,
                    proj: false,
                    lod: SmpLod::Replace,
                    fetch: false,
                    offset,
                    cube: false,
                    layer: layer.is_some(),
                    gather: true,
                    ms: false,
                },
                ty: OpType::F32,
                dst: Some(SelDst::Virtual(at)),
                srcs: [Some(uv[0]), Some(uv[1]), Some(level)],
            })?;
            *tap = [0, 1, 2, 3].map(|j| SelSrc::Virtual { v: VReg(at.0 + j), mods: Mods::default() });
        }
        let levels = match t {
            Some(_) => [g(self, F2i, [Some(d1), None, None])?, g(self, F2i, [Some(d2), None, None])?],
            None => [SelSrc::Imm(0); 2],
        };
        Ok(Pcf { taps, corners: None, levels, t, nearest, uv, square: false })
    }

    /// A shadow look-up's level of detail for [`Self::pcf_taps`] and
    /// [`Self::pcf_cube_taps`]: `textureLod`'s level; else, with `grads`
    /// (`[[du/dx, dv/dx], [du/dy, dv/dy]]` in normalised coordinates),
    /// log2 of the longer gradient in texels of level 0 (`size`, floats,
    /// computed only then) plus a bias; else 0 (a vertex shader).
    fn pcf_lambda(
        &mut self,
        lod: ir::TexLod,
        grads: Option<[[SelSrc; 2]; 2]>,
        size: impl FnOnce(&mut Self) -> Result<[SelSrc; 2], SelectError>,
    ) -> Result<SelSrc, SelectError> {
        use ir::AluOp::{Ffma, Flog2, Fmax, Fmul};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        Ok(match (lod, grads) {
            (ir::TexLod::Lod(l), _) => self.src(l, 0)?,
            (_, Some(d)) => {
                let [wf, hf] = size(self)?;
                let mut len2 = [SelSrc::Imm(0); 2];
                for (k, [du, dv]) in d.into_iter().enumerate() {
                    let a = g(self, Fmul, [Some(du), Some(wf), None])?;
                    let b = g(self, Fmul, [Some(dv), Some(hf), None])?;
                    let aa = g(self, Fmul, [Some(a), Some(a), None])?;
                    len2[k] = g(self, Ffma, [Some(b), Some(b), Some(aa)])?;
                }
                let m = g(self, Fmax, [Some(len2[0]), Some(len2[1]), None])?;
                let l2 = g(self, Flog2, [Some(m), None, None])?;
                match lod {
                    ir::TexLod::Bias(b) => {
                        let b = self.src(b, 0)?;
                        g(self, Ffma, [Some(l2), f(0.5), Some(b)])?
                    }
                    _ => g(self, Fmul, [Some(l2), f(0.5), None])?,
                }
            }
            /* a vertex shader's implicit level: 0 */
            _ => self.fresh_typed(SelOp::Copy, OpType::F32, [f(0.0), None, None])?,
        })
    }

    /// The level(s) a shadow look-up's filter reads at level of detail
    /// `lambda` ([`Self::pcf_taps`]' table, sampler meta dword 13): the two
    /// levels as floats, the blend weight of the second, and whether the
    /// filter within the level is NEAREST.
    fn pcf_levels(&mut self, sampler: u8, lambda: SelSrc) -> Result<([SelSrc; 2], SelSrc, SelSrc), SelectError> {
        use ir::AluOp::{Bcsel, Fadd, Ffma, Flt, Fmax, Fmin, I2f, Iand, Ine};
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let meta = self.fresh_group(SelOp::TexWord { binding: sampler, word: 13 }, [None; 3])?;
        let bit = |s: &mut Self, b: u32| -> Result<SelSrc, SelectError> {
            let x = g(s, Iand, [Some(meta), imm(b), None])?;
            g(s, Ine, [Some(x), imm(0), None])
        };
        let minified = g(self, Flt, [f(0.0), Some(lambda), None])?;
        let (mag_nearest, min_nearest) = (bit(self, 2)?, bit(self, 4)?);
        let nearest = g(self, Bcsel, [Some(minified), Some(min_nearest), Some(mag_nearest)])?;
        let top = self.meta_field(meta, (8, 4))?;
        let top = g(self, I2f, [Some(top), None, None])?;
        /* MIPMAP_LINEAR: the clamped level of detail's two levels and the
         * fraction between them; floor a source modifier */
        let lo = g(self, Fmax, [Some(lambda), f(0.0), None])?;
        let clamped = g(self, Fmin, [Some(lo), Some(top), None])?;
        let neg_floor = self.modified(clamped, Mods { neg: true, abs: false, flr: true })?;
        let fraction = g(self, Fadd, [Some(clamped), Some(neg_floor), None])?;
        let first = self.modified(clamped, Mods { neg: false, abs: false, flr: true })?;
        let next = g(self, Fadd, [Some(first), f(1.0), None])?;
        let second = g(self, Fmin, [Some(next), Some(top), None])?;
        /* MIPMAP_NEAREST: ceil(lambda + 0.5) - 1 = -floor(-lambda - 0.5) - 1 */
        let q = g(self, Ffma, [Some(lambda), f(-1.0), f(-0.5)])?;
        let ceil = self.modified(q, Mods { neg: true, abs: false, flr: true })?;
        let below = g(self, Fadd, [Some(ceil), f(-1.0), None])?;
        let pos = g(self, Fmax, [Some(below), f(0.0), None])?;
        let nearest_level = g(self, Fmin, [Some(pos), Some(top), None])?;
        let (mip_nearest, mip_linear) = (bit(self, 8)?, bit(self, 16)?);
        let blend = g(self, Bcsel, [Some(minified), Some(mip_linear), imm(0)])?;
        let one = g(self, Bcsel, [Some(mip_nearest), Some(nearest_level), f(0.0)])?;
        let pick = g(self, Bcsel, [Some(mip_linear), Some(first), Some(one)])?;
        let d1 = g(self, Bcsel, [Some(minified), Some(pick), f(0.0)])?;
        let d2 = g(self, Bcsel, [Some(blend), Some(second), Some(d1)])?;
        let t = g(self, Bcsel, [Some(blend), Some(fraction), f(0.0)])?;
        Ok(([d1, d2], t, nearest))
    }

    /// The footprints a cube shadow look-up's compare per texel weighs
    /// ([`Self::shadow_compare`]), seamless as ES 3.0 filters a cube and as
    /// dEQP's reference compares one (texref.rs `sample_cube_compare`):
    ///
    /// - the face of the direction and (s, t) on it ([`Self::cube_face`]);
    ///   the level of detail from the gradients of (s, t) in texels of level
    ///   0's face (the quotient rule on the direction's gradients:
    ///   `textureGrad`'s or the quad's), and the level(s) the filter reads
    ///   ([`Self::pcf_levels`]), as [`Self::pcf_taps`] takes them;
    /// - at each level, of face width n, the bilinear footprint i0 =
    ///   floor(s n - 0.5), j0 likewise, and for each of its four taps the
    ///   texel it reads: the tap's centre on the face's plane
    ///   ([`Self::face_direction`]) selected and projected as any direction
    ///   is -- the tap itself inside the face, past one edge the neighbouring
    ///   face's edge texel along the same row or column (texref.rs
    ///   `seamless_texel`); past a corner (outside in both axes) the tap is
    ///   flagged, for the mean of the other three compares;
    /// - each texel read by a gather a quarter texel past its centre,
    ///   ((i + 0.75) / n, (j + 0.75) / n) on its face, whose first tap is
    ///   that texel: on the stacked image at (u, (face + v) / 6), on the
    ///   TPU's own cube (`native_cube`) at that point's direction.
    ///
    /// Eight gathers, four taps at each of the two levels.
    fn pcf_cube_taps(&mut self, sampler: u8, lod: ir::TexLod, coord: ir::Src) -> Result<Pcf, SelectError> {
        use ir::AluOp::{F2i, Fadd, Fddx, Fddy, Ffma, Fle, Flt, Fmax, Fmin, Fmul, Frcp, I2f, Iand, Ior};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let mut d = [SelSrc::Imm(0); 3];
        for (k, dk) in d.iter_mut().enumerate() {
            *dk = self.src(coord, k as u32)?;
        }
        /* one level, the base, for a sampler with no other to read
         * ([`mip_free`]): no gradients and no level of detail */
        let one = mip_free(sampler);
        let dd = match lod {
            _ if one => None,
            ir::TexLod::Grad { ddx, ddy } => {
                let mut dd = [[SelSrc::Imm(0); 3]; 2];
                for (j, v) in [ddx, ddy].into_iter().enumerate() {
                    for (k, x) in dd[j].iter_mut().enumerate() {
                        *x = self.src(ir::Src::id(v), k as u32)?;
                    }
                }
                Some(dd)
            }
            ir::TexLod::Implicit | ir::TexLod::Bias(_) if self.m.stage == SHC_STAGE_FRAGMENT => {
                let mut dd = [[SelSrc::Imm(0); 3]; 2];
                for (j, op) in [Fddx, Fddy].into_iter().enumerate() {
                    for (k, x) in dd[j].iter_mut().enumerate() {
                        *x = g(self, op, [Some(d[k]), None, None])?;
                    }
                }
                Some(dd)
            }
            _ => None,
        };
        let (face, st, grads) = self.cube_face(d, dd)?;
        let ([d1, d2], t, nearest) = if one {
            ([SelSrc::Imm(0); 2], None, None)
        } else {
            let lambda = self.pcf_lambda(lod, grads, |s| {
                let [w, _] = s.tex_size_2d(sampler, SelSrc::Imm(0))?;
                let wf = g(s, I2f, [Some(w), None, None])?;
                Ok([wf, wf])
            })?;
            let (d, t, nearest) = self.pcf_levels(sampler, lambda)?;
            (d, Some(t), Some(nearest))
        };
        let n = if t.is_some() { 2 } else { 1 };
        let native = crate::shaderc::native_cube_enabled();
        let mut taps = [[SelSrc::Imm(0); 4]; 2];
        let mut corners = [[SelSrc::Imm(0); 4]; 2];
        let mut levels = [SelSrc::Imm(0); 2];
        for (k, level) in [d1, d2].into_iter().enumerate().take(n) {
            if t.is_some() {
                levels[k] = g(self, F2i, [Some(level), None, None])?;
            }
            let [w, _] = self.tex_size_2d(sampler, levels[k])?;
            let n = g(self, I2f, [Some(w), None, None])?;
            let rn = g(self, Frcp, [Some(n), None, None])?;
            let last = g(self, Fadd, [Some(n), f(-1.0), None])?;
            /* a texel's centre on the plane, (2 i + 1) / n - 1 */
            let two_rn = g(self, Fadd, [Some(rn), Some(rn), None])?;
            let centre0 = g(self, Fadd, [Some(rn), f(-1.0), None])?;
            /* per axis: i0 = floor(s n - 0.5) and i0 + 1, whether each is
             * outside the face, and its centre */
            let mut out = [[SelSrc::Imm(0); 2]; 2];
            let mut centre = [[SelSrc::Imm(0); 2]; 2];
            for axis in 0..2 {
                let x = g(self, Ffma, [Some(st[axis]), Some(n), f(-0.5)])?;
                let i0 = self.modified(x, Mods { neg: false, abs: false, flr: true })?;
                let i1 = g(self, Fadd, [Some(i0), f(1.0), None])?;
                for (b, i) in [i0, i1].into_iter().enumerate() {
                    let below = g(self, Flt, [Some(i), f(0.0), None])?;
                    let above = g(self, Fle, [Some(n), Some(i), None])?;
                    out[axis][b] = g(self, Ior, [Some(below), Some(above), None])?;
                    centre[axis][b] = g(self, Ffma, [Some(i), Some(two_rn), Some(centre0)])?;
                }
            }
            for (j, (a, b)) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().enumerate() {
                corners[k][j] = g(self, Iand, [Some(out[0][a]), Some(out[1][b]), None])?;
                let p = self.face_direction(face, centre[0][a], centre[1][b])?;
                let (tap_face, tap_st, _) = self.cube_face(p, None)?;
                /* the texel the centre falls in, a quarter texel past its
                 * centre (clamped: a corner tap's point is anywhere) */
                let mut at = [SelSrc::Imm(0); 2];
                for (axis, x) in at.iter_mut().enumerate() {
                    let sn = g(self, Fmul, [Some(tap_st[axis]), Some(n), None])?;
                    let fl = self.modified(sn, Mods { neg: false, abs: false, flr: true })?;
                    let lo = g(self, Fmax, [Some(fl), f(0.0), None])?;
                    let i = g(self, Fmin, [Some(lo), Some(last), None])?;
                    let q = g(self, Fadd, [Some(i), f(0.75), None])?;
                    *x = g(self, Fmul, [Some(q), Some(rn), None])?;
                }
                let (u, v) = if native {
                    let sc = g(self, Ffma, [Some(at[0]), f(2.0), f(-1.0)])?;
                    let tc = g(self, Ffma, [Some(at[1]), f(2.0), f(-1.0)])?;
                    let [x, y, z] = self.face_direction(tap_face, sc, tc)?;
                    self.emit(SelGroup {
                        op: SelOp::SampleZ { vol: false },
                        ty: OpType::F32,
                        dst: None,
                        srcs: [Some(z), None, None],
                    })?;
                    (x, y)
                } else {
                    let vf = g(self, Fadd, [Some(at[1]), Some(tap_face), None])?;
                    (at[0], g(self, Fmul, [Some(vf), f(1.0 / 6.0), None])?)
                };
                let tap = VReg(self.next_vreg);
                self.next_vreg += LANES;
                self.emit(SelGroup {
                    op: SelOp::Sample {
                        binding: sampler,
                        proj: false,
                        lod: SmpLod::Replace,
                        fetch: false,
                        offset: None,
                        cube: native,
                        layer: false,
                        gather: true,
                        ms: false,
                    },
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(tap)),
                    srcs: [Some(u), Some(v), Some(level)],
                })?;
                taps[k][j] = SelSrc::Virtual { v: tap, mods: Mods::default() };
            }
        }
        Ok(Pcf { taps, corners: Some(corners), levels, t, nearest, uv: st, square: true })
    }

    /// A cube direction's face and its coordinates as [`Self::cube_uv`]
    /// selects and projects them (its major axis, ties and signs), without
    /// the stacked image's clamp: the face (0..5 as a float, GL's order),
    /// (s, t) in [0, 1] on it, and with `dd` (d/dx and d/dy of the
    /// direction) the gradients of (s, t), `[[ds/dx, dt/dx], [ds/dy,
    /// dt/dy]]` -- the quotient rule, (dsc - (sc / ma) dma) * 0.5 / ma, the
    /// major axis and signs chosen as for the direction.
    fn cube_face(
        &mut self,
        d: [SelSrc; 3],
        dd: Option<[[SelSrc; 3]; 2]>,
    ) -> Result<(SelSrc, [SelSrc; 2], Option<UvGradients>), SelectError> {
        use ir::AluOp::{Bcsel, Ffma, Fle, Flt, Fmul, Frcp, Iand};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let copy = |s: &mut Self, x: SelSrc| s.fresh_typed(SelOp::Copy, OpType::F32, [Some(x), None, None]);
        let neg = Mods { neg: true, abs: false, flr: false };
        /* each lane, its negation and its magnitude: a modifier is a source
         * modifier on this machine, so each is a move carrying it */
        let (mut v, mut n, mut a) = ([SelSrc::Imm(0); 3], [SelSrc::Imm(0); 3], [SelSrc::Imm(0); 3]);
        for k in 0..3 {
            v[k] = copy(self, d[k])?;
            n[k] = self.modified(v[k], neg)?;
            a[k] = self.modified(v[k], Mods { neg: false, abs: true, flr: false })?;
        }
        let y_le_x = g(self, Fle, [Some(a[1]), Some(a[0]), None])?;
        let z_le_x = g(self, Fle, [Some(a[2]), Some(a[0]), None])?;
        let x_major = g(self, Iand, [Some(y_le_x), Some(z_le_x), None])?;
        let y_major = g(self, Fle, [Some(a[2]), Some(a[1]), None])?;
        let mut pos = [SelSrc::Imm(0); 3];
        for k in 0..3 {
            pos[k] = g(self, Flt, [f(0.0), Some(v[k]), None])?;
        }
        let pick = |s: &mut Self, c: SelSrc, x: Option<SelSrc>, y: Option<SelSrc>| g(s, Bcsel, [Some(c), x, y]);
        let choose = |s: &mut Self, x: SelSrc, y: SelSrc, z: SelSrc| -> Result<SelSrc, SelectError> {
            let yz = pick(s, y_major, Some(y), Some(z))?;
            pick(s, x_major, Some(x), Some(yz))
        };
        /* each major axis: (face, sc, tc) */
        let fx = pick(self, pos[0], f(0.0), f(1.0))?;
        let ux = pick(self, pos[0], Some(n[2]), Some(v[2]))?;
        let fy = pick(self, pos[1], f(2.0), f(3.0))?;
        let vy = pick(self, pos[1], Some(v[2]), Some(n[2]))?;
        let fz = pick(self, pos[2], f(4.0), f(5.0))?;
        let uz = pick(self, pos[2], Some(v[0]), Some(n[0]))?;
        let ma = choose(self, a[0], a[1], a[2])?;
        let face = choose(self, fx, fy, fz)?;
        let sc = choose(self, ux, v[0], uz)?;
        let tc = choose(self, n[1], vy, n[1])?;
        let r = g(self, Frcp, [Some(ma), None, None])?;
        let mut q = [SelSrc::Imm(0); 2];
        let mut st = [SelSrc::Imm(0); 2];
        for (axis, c) in [sc, tc].into_iter().enumerate() {
            q[axis] = g(self, Fmul, [Some(c), Some(r), None])?;
            st[axis] = g(self, Ffma, [Some(q[axis]), f(0.5), f(0.5)])?;
        }
        let Some(dd) = dd else { return Ok((face, st, None)) };
        let half_r = g(self, Fmul, [Some(r), f(0.5), None])?;
        let mut out = [[SelSrc::Imm(0); 2]; 2];
        for (j, dj) in dd.into_iter().enumerate() {
            let (mut dv, mut dn) = ([SelSrc::Imm(0); 3], [SelSrc::Imm(0); 3]);
            for k in 0..3 {
                dv[k] = copy(self, dj[k])?;
                dn[k] = self.modified(dv[k], neg)?;
            }
            let dsc_x = pick(self, pos[0], Some(dn[2]), Some(dv[2]))?;
            let dsc_z = pick(self, pos[2], Some(dv[0]), Some(dn[0]))?;
            let dtc_y = pick(self, pos[1], Some(dv[2]), Some(dn[2]))?;
            let mut dma = [SelSrc::Imm(0); 3];
            for k in 0..3 {
                dma[k] = pick(self, pos[k], Some(dv[k]), Some(dn[k]))?;
            }
            let dsc = choose(self, dsc_x, dv[0], dsc_z)?;
            let dtc = choose(self, dn[1], dtc_y, dn[1])?;
            let dm = choose(self, dma[0], dma[1], dma[2])?;
            for (axis, ds) in [dsc, dtc].into_iter().enumerate() {
                let nq = self.modified(q[axis], neg)?;
                let t = g(self, Ffma, [Some(nq), Some(dm), Some(ds)])?;
                out[j][axis] = g(self, Fmul, [Some(t), Some(half_r), None])?;
            }
        }
        Ok((face, st, Some(out)))
    }

    /// The direction of the point (sc, tc) (each in [-1, 1] inside the
    /// face, past it beyond) on the plane of cube face `face` (0..5 as a
    /// float), the major axis at 1: the inverse of [`Self::cube_face`]'s
    /// projection (texref.rs `face_direction`), a select per face.
    fn face_direction(&mut self, face: SelSrc, sc: SelSrc, tc: SelSrc) -> Result<[SelSrc; 3], SelectError> {
        use ir::AluOp::{Bcsel, Feq};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let neg = Mods { neg: true, abs: false, flr: false };
        let (nsc, ntc) = (self.modified(sc, neg)?, self.modified(tc, neg)?);
        let mut is = [SelSrc::Imm(0); 5];
        for (k, x) in is.iter_mut().enumerate() {
            *x = g(self, Feq, [Some(face), f(k as f32), None])?;
        }
        let one = SelSrc::Imm(1.0f32.to_bits());
        let minus_one = SelSrc::Imm((-1.0f32).to_bits());
        /* +X, -X, +Y, -Y, +Z, -Z */
        let table = [
            [one, minus_one, sc, sc, sc, nsc],
            [ntc, ntc, one, minus_one, ntc, ntc],
            [nsc, sc, tc, ntc, one, minus_one],
        ];
        let mut out = [SelSrc::Imm(0); 3];
        for (o, row) in out.iter_mut().zip(table) {
            let mut acc = row[5];
            for k in (0..5).rev() {
                acc = g(self, Bcsel, [Some(is[k]), Some(row[k]), Some(acc)])?;
            }
            *o = acc;
        }
        Ok(out)
    }

    fn fresh_group(&mut self, op: SelOp, srcs: [Option<SelSrc>; 3]) -> Result<SelSrc, SelectError> {
        self.fresh_typed(op, OpType::U32, srcs)
    }

    /// A field of the control word: `ubfe`, then the select pco's `ubfe`
    /// lowering leaves against a zero width.
    fn meta_field(&mut self, meta: SelSrc, (off, bits): (u32, u32)) -> Result<SelSrc, SelectError> {
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let e = self.fresh_group(SelOp::Machine(MachineOp::Ubfe), [Some(meta), imm(off), imm(bits)])?;
        self.fresh_group(SelOp::Alu(ir::AluOp::Bcsel), [imm(bits), Some(e), imm(0)])
    }

    /// How a sample of `lod` chooses its level, and the data word that
    /// carries it: none for the implicit level, the level for `textureLod`
    /// (`lodm` replace), the bias for `texture(s, p, bias)` (`lodm` bias) --
    /// pco_nir_tex.c pco_emit_nir_smp puts either word after the
    /// coordinates, with `pplod`.
    fn smp_level(&self, lod: ir::TexLod) -> Result<(SmpLod, Option<SelSrc>), SelectError> {
        Ok(match lod {
            ir::TexLod::Implicit => (SmpLod::Implicit, None),
            ir::TexLod::Lod(l) => (SmpLod::Replace, Some(self.src(l, 0)?)),
            ir::TexLod::Bias(b) => (SmpLod::Bias, Some(self.src(b, 0)?)),
            _ => return Err(SelectError::Unsupported("a sample level that is neither implicit, replaced nor biased")),
        })
    }

    /// Lane `k` of a texelFetchOffset's integer coordinate `p` with the
    /// offset's lane added (ES 3.00 8.8: texelFetch(P + offset)); `p` itself
    /// without an offset or for a zero lane.
    fn fetch_offset(&mut self, p: SelSrc, offset: Option<[i8; 3]>, k: usize) -> Result<SelSrc, SelectError> {
        use ir::AluOp::Iadd;
        match offset {
            Some(o) if o[k] != 0 => self.fresh_typed(
                SelOp::Alu(Iadd),
                op_type(Iadd),
                [Some(p), Some(SelSrc::Imm(o[k] as i32 as u32)), None],
            ),
            _ => Ok(p),
        }
    }

    /// `textureSize(s, lod)` of a 2D image, width and height, as pco computes
    /// it (usclib/tex.cl usclib_tex_state_size, MIT, for two components):
    /// width and height less one from the image state's first pair (bits
    /// 34..47, 48..61), the base level (the second pair's bits 60..63) added
    /// to `lod` unless the image is a STRIDE one (textype 4, bits 0..2) --
    /// YakoGL's copy of it, which the table's programs were compiled with --
    /// each size shifted right by that level and at least 1.
    fn tex_size_2d(&mut self, sampler: u8, lod: SelSrc) -> Result<[SelSrc; 2], SelectError> {
        use ir::AluOp::{Bcsel, Iadd, Iand, Ieq};
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let word = |s: &mut Self, w: u8| s.fresh_group(SelOp::TexWord { binding: sampler, word: w }, [None; 3]);
        let (w0, w1, w3) = (word(self, 0)?, word(self, 1)?, word(self, 3)?);
        let textype = self.fresh_group(SelOp::Alu(Iand), [Some(w0), imm(7), None])?;
        let stride = self.fresh_group(SelOp::Alu(Ieq), [Some(textype), imm(4), None])?;
        let base = self.fresh_group(SelOp::Machine(MachineOp::Ushr), [Some(w3), imm(28), None])?;
        let plus = self.fresh_group(SelOp::Alu(Iadd), [Some(lod), Some(base), None])?;
        let level = self.fresh_group(SelOp::Alu(Bcsel), [Some(stride), Some(lod), Some(plus)])?;
        let mut out = [SelSrc::Imm(0); 2];
        for (lane, off) in [(0usize, 2u32), (1, 16)] {
            let less_one = self.meta_field(w1, (off, 14))?;
            let size = self.fresh_group(SelOp::Alu(Iadd), [Some(less_one), imm(1), None])?;
            let at = self.fresh_group(SelOp::Machine(MachineOp::Ushr), [Some(size), Some(level), None])?;
            let some = self.fresh_group(SelOp::Machine(MachineOp::Uge), [Some(at), imm(1), None])?;
            out[lane] = self.fresh_group(SelOp::Alu(Bcsel), [Some(some), Some(at), imm(1)])?;
        }
        Ok(out)
    }

    /// `max(x >> lod, 1)` for an unsigned size `x`: the size at level `lod`
    /// of a dimension that is `x` at level 0 (GLSL ES 3.00 8.8), as
    /// [`Self::tex_size_2d`] shifts the image word's fields.
    fn minify(&mut self, x: SelSrc, lod: SelSrc) -> Result<SelSrc, SelectError> {
        let at = self.fresh_group(SelOp::Machine(MachineOp::Ushr), [Some(x), Some(lod), None])?;
        self.at_least_one(at)
    }

    /// `max(x, 1)` for an unsigned `x`.
    fn at_least_one(&mut self, x: SelSrc) -> Result<SelSrc, SelectError> {
        let some = self.fresh_group(SelOp::Machine(MachineOp::Uge), [Some(x), Some(SelSrc::Imm(1)), None])?;
        self.fresh_group(SelOp::Alu(ir::AluOp::Bcsel), [Some(some), Some(x), Some(SelSrc::Imm(1))])
    }

    /// Where a cube look-up samples the stacked 2D image YakoGL keeps a cube
    /// in (six faces one above the other, +X first): glsl2usc's `pvr_cubeUV`
    /// (tools/yakogl-tools/src/glsl.rs EMU_HELPERS), which the table's
    /// programs sample through, one operation for one. The major axis and
    /// the face are chosen with selects where the helper branches (both
    /// compute every candidate the same way, so the values are the helper's):
    ///
    /// ```text
    /// x major (|x| >= |y| and |x| >= |z|): face 0 (-z, -y) if x > 0, else 1 (z, -y)
    /// else y major (|y| >= |z|):             face 2 (x, z)   if y > 0, else 3 (x, -z)
    /// else z major:                          face 4 (x, -y)  if z > 0, else 5 (-x, -y)
    /// uv = (uv / ma) * 0.5 + 0.5, clamped half a texel of the face's height
    /// (textureSize(s, 0).y / 6) in from its edges, v = (v + face) / 6
    /// ```
    ///
    /// With `grads` (a `textureGrad`'s d/dx and d/dy of the direction), also
    /// the gradients of the stacked image's u and v, `[[du/dx, du/dy],
    /// [dv/dx, dv/dy]]`, for [`Self::sample_grads`]: the quotient rule on
    /// the face's projection, the same major axis and signs chosen for the
    /// gradient as for the direction (the derivative of `sc / |ma|` is
    /// `(dsc - (sc / |ma|) d|ma|) / |ma|`), times 0.5, and dv also / 6 --
    /// the face's u spans the stack's width, its v a sixth of its height.
    fn cube_uv(
        &mut self,
        sampler: u8,
        coord: ir::Src,
        lod: Option<SelSrc>,
        grads: Option<(ir::ValueId, ir::ValueId)>,
    ) -> Result<(SelSrc, SelSrc, Option<UvGradients>), SelectError> {
        use ir::AluOp::{Bcsel, Fadd, Fceil, Fexp2, Ffma, Fle, Flt, Fmax, Fmin, Fmul, Frcp, I2f, Iand};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let mut d = [SelSrc::Imm(0); 3];
        for (k, dk) in d.iter_mut().enumerate() {
            let c = self.src(coord, k as u32)?;
            *dk = self.fresh_typed(SelOp::Copy, OpType::F32, [Some(c), None, None])?;
        }
        let mut abs = [SelSrc::Imm(0); 3];
        let mut neg = [SelSrc::Imm(0); 3];
        /* |d| and -d as values of their own: a modifier is a source
         * modifier on this machine, so each is a move carrying it. */
        let modded = |x: SelSrc, neg: bool, abs: bool| match x {
            SelSrc::Virtual { v, .. } => Some(SelSrc::Virtual { v, mods: Mods { neg, abs, flr: false } }),
            _ => None,
        };
        for k in 0..3 {
            abs[k] = self.fresh_typed(SelOp::Copy, OpType::F32, [modded(d[k], false, true), None, None])?;
            neg[k] = self.fresh_typed(SelOp::Copy, OpType::F32, [modded(d[k], true, false), None, None])?;
        }
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let y_le_x = g(self, Fle, [Some(abs[1]), Some(abs[0]), None])?;
        let z_le_x = g(self, Fle, [Some(abs[2]), Some(abs[0]), None])?;
        let x_major = g(self, Iand, [Some(y_le_x), Some(z_le_x), None])?;
        let y_major = g(self, Fle, [Some(abs[2]), Some(abs[1]), None])?;
        let mut pos = [SelSrc::Imm(0); 3];
        for k in 0..3 {
            pos[k] = g(self, Flt, [f(0.0), Some(d[k]), None])?;
        }
        let pick = |s: &mut Self, c: SelSrc, a: Option<SelSrc>, b: Option<SelSrc>| {
            s.fresh_typed(SelOp::Alu(Bcsel), op_type(Bcsel), [Some(c), a, b])
        };
        /* each major axis: (face, u, v) */
        let fx = pick(self, pos[0], f(0.0), f(1.0))?;
        let ux = pick(self, pos[0], Some(neg[2]), Some(d[2]))?;
        let fy = pick(self, pos[1], f(2.0), f(3.0))?;
        let vy = pick(self, pos[1], Some(d[2]), Some(neg[2]))?;
        let fz = pick(self, pos[2], f(4.0), f(5.0))?;
        let uz = pick(self, pos[2], Some(d[0]), Some(neg[0]))?;
        let choose = |s: &mut Self, x: SelSrc, y: SelSrc, z: SelSrc| -> Result<SelSrc, SelectError> {
            let yz = pick(s, y_major, Some(y), Some(z))?;
            pick(s, x_major, Some(x), Some(yz))
        };
        let ma = choose(self, abs[0], abs[1], abs[2])?;
        let face = choose(self, fx, fy, fz)?;
        let u = choose(self, ux, d[0], uz)?;
        let v = choose(self, neg[1], vy, neg[1])?;
        /* uv = (uv / ma) * 0.5 + 0.5 */
        let r = g(self, Frcp, [Some(ma), None, None])?;
        let mut uv = [u, v];
        let mut quot = [SelSrc::Imm(0); 2];
        for (c, qk) in uv.iter_mut().zip(quot.iter_mut()) {
            let q = g(self, Fmul, [Some(*c), Some(r), None])?;
            *qk = q;
            *c = g(self, Ffma, [Some(q), f(0.5), f(0.5)])?;
        }
        /* the gradients of u and v, for each of d/dx and d/dy: the
         * direction's derivative D picked as the direction is, then
         * (dsc - (sc / ma) dma) * 0.5 / ma (and / 6 for v) */
        let mut out_grads = None;
        if let Some((ddx, ddy)) = grads {
            let half_r = g(self, Fmul, [Some(r), f(0.5), None])?;
            let sixth_r = g(self, Fmul, [Some(r), f(0.5 / 6.0), None])?;
            let mut out = [[SelSrc::Imm(0); 2]; 2];
            for (j, dd) in [ddx, ddy].into_iter().enumerate() {
                let mut dv = [SelSrc::Imm(0); 3];
                let mut dn = [SelSrc::Imm(0); 3];
                for k in 0..3 {
                    let c = self.src(ir::Src::id(dd), k as u32)?;
                    dv[k] = self.fresh_typed(SelOp::Copy, OpType::F32, [Some(c), None, None])?;
                    dn[k] = self.fresh_typed(SelOp::Copy, OpType::F32, [modded(dv[k], true, false), None, None])?;
                }
                let dsc_x = pick(self, pos[0], Some(dn[2]), Some(dv[2]))?;
                let dsc_z = pick(self, pos[2], Some(dv[0]), Some(dn[0]))?;
                let dtc_y = pick(self, pos[1], Some(dv[2]), Some(dn[2]))?;
                let mut dma = [SelSrc::Imm(0); 3];
                for k in 0..3 {
                    dma[k] = pick(self, pos[k], Some(dv[k]), Some(dn[k]))?;
                }
                let dsc = choose(self, dsc_x, dv[0], dsc_z)?;
                let dtc = choose(self, dn[1], dtc_y, dn[1])?;
                let dm = choose(self, dma[0], dma[1], dma[2])?;
                for (k, (ds, scale)) in [(dsc, half_r), (dtc, sixth_r)].into_iter().enumerate() {
                    let nq = self.fresh_typed(SelOp::Copy, OpType::F32, [modded(quot[k], true, false), None, None])?;
                    let t = g(self, Ffma, [Some(nq), Some(dm), Some(ds)])?;
                    out[k][j] = g(self, Fmul, [Some(t), Some(scale), None])?;
                }
            }
            out_grads = Some(out);
        }
        /* h = float(textureSize(s, 0).y) / 6.0; clamp(uv, 0.5 / h, 1.0 - 0.5 / h)
         *
         * With an explicit level the face is that level's: h is taken at the
         * coarser of the two levels a trilinear filter reads,
         * h = max(h * exp2(-ceil(max(lod, 0.0))), 1.0) (glsl2usc's
         * pvr_cubeLod). Clamped at level 0 instead, a level where a face is
         * a texel or two tall blended the rows of the neighbouring faces:
         * dEQP texture_functions.vertex.texturecubelod on the AM62P drew a
         * gradient across the high-LOD corner where the level is one flat
         * colour (am62p-board, 30899c1f). An implicit level or a bias is
         * the hardware's to choose, and keeps the level-0 clamp.
         *
         * Only v is clamped. A face spans the stack's whole width, so the
         * sampler's own wrap in u stays inside the face and is the face's:
         * GLES2 cube maps are not seamless and REPEAT reads the opposite
         * edge of the same face (dEQP's reference, mapGLSampler with
         * seamlessCubeMap false). Clamping u at the level's inset took that
         * away and texture.vertex.cube.*_repeat failed by 18 over 16 on the
         * AM62P (am62p-board, a60104c2); the level-0 inset had hidden it
         * behind a sub-texel margin. As pvr_arrUV does for an array. */
        let [_, height] = self.tex_size_2d(sampler, SelSrc::Imm(0))?;
        let hf = g(self, I2f, [Some(height), None, None])?;
        let mut h = g(self, Fmul, [Some(hf), f(1.0 / 6.0), None])?;
        if let Some(l) = lod {
            let lp = g(self, Fmax, [Some(l), f(0.0), None])?;
            let e = g(self, Fceil, [Some(lp), None, None])?;
            let s = g(self, Fexp2, [modded(e, true, false), None, None])?;
            let hl = g(self, Fmul, [Some(h), Some(s), None])?;
            h = g(self, Fmax, [Some(hl), f(1.0), None])?;
        }
        let rh = g(self, Frcp, [Some(h), None, None])?;
        let lo = g(self, Fmul, [f(0.5), Some(rh), None])?;
        let nlo = self.fresh_typed(SelOp::Copy, OpType::F32, [modded(lo, true, false), None, None])?;
        let hi = g(self, Fadd, [f(1.0), Some(nlo), None])?;
        let m = g(self, Fmax, [Some(uv[1]), Some(lo), None])?;
        uv[1] = g(self, Fmin, [Some(m), Some(hi), None])?;
        /* v = (v + face) / 6.0 */
        let vf = g(self, Fadd, [Some(uv[1]), Some(face), None])?;
        let v = g(self, Fmul, [Some(vf), f(1.0 / 6.0), None])?;
        Ok((uv[0], v, out_grads))
    }

    /// The block dword the GL core writes sampler `binding`'s layer count to:
    /// the hidden uniform `pvr_layers_<sampler>` (the contract glsl2usc's
    /// stacked-texture emulation and draw.rs fill_stage_layer_uniforms
    /// share), found by name.
    fn layers_dword(&self, binding: u8) -> Result<u16, SelectError> {
        let sampler = self
            .m
            .uniforms
            .iter()
            .find(|u| u.binding == binding && u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK)
            .ok_or(SelectError::Unsupported("a stacked-texture look-up whose sampler has no uniform row"))?;
        self.m
            .uniforms
            .iter()
            .find(|u| {
                u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                    && u.name.strip_prefix("pvr_layers_") == Some(sampler.name)
            })
            .map(|u| u.dword_off)
            .ok_or(SelectError::Unsupported(
                "a 2D array or 3D look-up: the front end does not declare its pvr_layers_ uniform yet",
            ))
    }

    /// Where a 2D array look-up samples the stacked 2D image YakoGL keeps
    /// the array in (the layers one above the other): glsl2usc's
    /// `pvr_arrUV` (tools/yakogl-tools/src/glsl.rs EMU_HELPERS), one
    /// operation for one, the layer count from `pvr_layers_<sampler>`:
    ///
    /// ```text
    /// l = clamp(floor(c.z + 0.5), 0.0, layers - 1.0)
    /// h = float(textureSize(s, 0).y) / layers
    /// v = clamp(c.y, 0.5 / h, 1.0 - 0.5 / h)
    /// uv = (c.x, (v + l) / layers)
    /// ```
    fn array_uv(&mut self, sampler: u8, coord: ir::Src) -> Result<(SelSrc, SelSrc), SelectError> {
        use ir::AluOp::{Fadd, Fmax, Fmin, Fmul, Frcp, I2f};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let layers = SelSrc::Fixed { bank: Bank::Shared, reg: self.layers_dword(sampler)?, mods: Mods::default() };
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let u = self.src(coord, 0)?;
        let y = self.src(coord, 1)?;
        let z = self.src(coord, 2)?;
        /* floor is a source modifier on this machine: a move carrying it */
        let zh = g(self, Fadd, [Some(z), f(0.5), None])?;
        let SelSrc::Virtual { v: zv, .. } = zh else { return Err(SelectError::OutOfScratch) };
        let floored = SelSrc::Virtual { v: zv, mods: Mods { neg: false, abs: false, flr: true } };
        let fl = self.fresh_typed(SelOp::Copy, OpType::F32, [Some(floored), None, None])?;
        let last = g(self, Fadd, [Some(layers), f(-1.0), None])?;
        let lo0 = g(self, Fmax, [Some(fl), f(0.0), None])?;
        let l = g(self, Fmin, [Some(lo0), Some(last), None])?;
        let [_, height] = self.tex_size_2d(sampler, SelSrc::Imm(0))?;
        let hf = g(self, I2f, [Some(height), None, None])?;
        let rl = g(self, Frcp, [Some(layers), None, None])?;
        let h = g(self, Fmul, [Some(hf), Some(rl), None])?;
        let rh = g(self, Frcp, [Some(h), None, None])?;
        let lo = g(self, Fmul, [f(0.5), Some(rh), None])?;
        let SelSrc::Virtual { v: lov, .. } = lo else { return Err(SelectError::OutOfScratch) };
        let nlo = self.fresh_typed(
            SelOp::Copy,
            OpType::F32,
            [Some(SelSrc::Virtual { v: lov, mods: Mods { neg: true, abs: false, flr: false } }), None, None],
        )?;
        let hi = g(self, Fadd, [f(1.0), Some(nlo), None])?;
        let m = g(self, Fmax, [Some(y), Some(lo), None])?;
        let v = g(self, Fmin, [Some(m), Some(hi), None])?;
        let vl = g(self, Fadd, [Some(v), Some(l), None])?;
        let out_v = g(self, Fmul, [Some(vl), Some(rl), None])?;
        Ok((u, out_v))
    }

    /// A native 2D array's last layer index: the `depth` field of the image
    /// word (IMAGE_WORD1 bits 4..14, texstate.xml:292-314; descriptor
    /// dword 2 bits 4..14), which the backend fills with `layers - 1`
    /// (pvr_arch_tex_state.c:284-290) -- pco's `usclib_tex_state_array_max`
    /// (usclib/tex.cl:52-61).
    fn array_depth(&mut self, sampler: u8) -> Result<SelSrc, SelectError> {
        let w2 = self.fresh_group(SelOp::TexWord { binding: sampler, word: 2 }, [None; 3])?;
        self.meta_field(w2, (4, 11))
    }

    /// The address of the layer a native 2D array look-up reads, for `smp`'s
    /// texture address override (docs/es3/pvr-2darray.md sections 4.2 and
    /// 5): `(lo, hi)`, the 64-bit `base + clamp(layer, 0, depth) * layer_size`.
    ///
    /// The layer is `floor(z + 0.5)` for a float coordinate `z` (ES 3.0.6
    /// 3.8.9 for a 2D array: the nearest layer, halves rounding up -- not
    /// Mesa's round-to-nearest-even, pco_nir_tex.c:212-213), the integer
    /// itself for a `texelFetch`, clamped to `0 ..= depth`
    /// ([`Self::array_depth`]; pco_nir_tex.c:664-665 clamps a fetch too: an
    /// address outside the image is a TCU fault). The layer size is image
    /// meta dword 4 (`PCO_IMAGE_META_LAYER_SIZE`), the base the two meta
    /// dwords the driver publishes it in (5 and 6: Mesa's `BUFFER_ELEMS` and
    /// `Z_SLICE`, which no 2D array program reads), added with a carry --
    /// the heap sits at 0x80_0000_0000, so the high dword is never zero.
    fn array_layer_addr(&mut self, sampler: u8, z: SelSrc, integer: bool) -> Result<(SelSrc, SelSrc), SelectError> {
        use ir::AluOp::{Bcsel, F2i, Fadd, Fmax, Fmin, I2f, Iadd, Ilt, Imul};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let imm = |x: u32| Some(SelSrc::Imm(x));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let word = |s: &mut Self, w: u8| s.fresh_group(SelOp::TexWord { binding: sampler, word: w }, [None; 3]);
        let depth = self.array_depth(sampler)?;
        let layer = if integer {
            let below = self.fresh_group(SelOp::Alu(Ilt), [Some(z), imm(0), None])?;
            let at_least = self.fresh_group(SelOp::Alu(Bcsel), [Some(below), imm(0), Some(z)])?;
            let above = self.fresh_group(SelOp::Alu(Ilt), [Some(depth), Some(at_least), None])?;
            self.fresh_group(SelOp::Alu(Bcsel), [Some(above), Some(depth), Some(at_least)])?
        } else {
            /* floor is a source modifier on this machine: a move carrying
             * it; then the clamp in `array_uv`'s order (NaN included) */
            let zh = g(self, Fadd, [Some(z), f(0.5), None])?;
            let fl = self.modified(zh, Mods { neg: false, abs: false, flr: true })?;
            let depth_f = g(self, I2f, [Some(depth), None, None])?;
            let lo0 = g(self, Fmax, [Some(fl), f(0.0), None])?;
            let l = g(self, Fmin, [Some(lo0), Some(depth_f), None])?;
            g(self, F2i, [Some(l), None, None])?
        };
        let size = word(self, 4)?;
        let (base_lo, base_hi) = (word(self, 5)?, word(self, 6)?);
        let off = self.fresh_group(SelOp::Alu(Imul), [Some(layer), Some(size), None])?;
        let lo = self.fresh_group(SelOp::Alu(Iadd), [Some(base_lo), Some(off), None])?;
        /* the carry: the sum wrapped exactly when it is below the base */
        let no_carry = self.fresh_group(SelOp::Machine(MachineOp::Uge), [Some(lo), Some(base_lo), None])?;
        let hi1 = self.fresh_group(SelOp::Alu(Iadd), [Some(base_hi), imm(1), None])?;
        let hi = self.fresh_group(SelOp::Alu(Bcsel), [Some(no_carry), Some(base_hi), Some(hi1)])?;
        Ok((lo, hi))
    }

    /// The explicit gradients of `textureGrad` (`TexLod::Grad`), each read
    /// straight through at the coordinate's `n` lanes, as the
    /// [`SelOp::SampleGrad`] groups of a [`SmpLod::Gradients`] sample: d/dx
    /// then d/dy per coordinate, in coordinate order (pco_emit_nir_smp,
    /// pco_nir_tex.c:274-283). Nothing may come between them and the sample.
    fn explicit_gradients(&mut self, ddx: ir::ValueId, ddy: ir::ValueId, n: u32) -> Result<(), SelectError> {
        for k in 0..n {
            let dx = self.src(ir::Src::id(ddx), k)?;
            let dy = self.src(ir::Src::id(ddy), k)?;
            self.emit(SelGroup {
                op: SelOp::SampleGrad,
                ty: OpType::F32,
                dst: None,
                srcs: [Some(dx), Some(dy), None],
            })?;
        }
        Ok(())
    }

    /// Gradients computed in the shader, `[[du/dx, du/dy], [dv/dx, dv/dy]]`
    /// in the coordinates the sample takes (a stacked image's), as the
    /// [`SelOp::SampleGrad`] groups of a [`SmpLod::Gradients`] sample, in
    /// [`Self::explicit_gradients`]' order. Nothing may come between them
    /// and the sample.
    fn sample_grads(&mut self, d: &UvGradients) -> Result<(), SelectError> {
        for [dx, dy] in *d {
            self.emit(SelGroup {
                op: SelOp::SampleGrad,
                ty: OpType::F32,
                dst: None,
                srcs: [Some(dx), Some(dy), None],
            })?;
        }
        Ok(())
    }

    /// The first `n` lanes of a look-up's coordinate, divided by lane 3 (the
    /// IR's divisor lane) when the look-up is projective: the divide in
    /// the shader, as `shaderc::pvr_proj_divide` does for `texture2DProj`
    /// (one `frcp`, a `fmul` per lane), so that a projective look-up takes
    /// a level, a bias, a shadow reference or a vertex stage's implicit
    /// level 0 like any other -- the builder has no form holding both
    /// `smp`'s divisor word and a level word (`fragment::build_smp`). The
    /// TPU's implicit level then comes from the quotient's derivatives,
    /// which is the level ES 3.00 8.8 defines for it.
    fn tex_coords(&mut self, coord: ir::Src, n: u32, proj: bool) -> Result<[SelSrc; 3], SelectError> {
        Ok(self.tex_coords_r(coord, n, proj)?.0)
    }

    /// [`Self::tex_coords`], with the divisor's reciprocal 1/q when the
    /// look-up is projective ([`Self::proj_plane_gradients`] reuses it).
    fn tex_coords_r(
        &mut self,
        coord: ir::Src,
        n: u32,
        proj: bool,
    ) -> Result<([SelSrc; 3], Option<SelSrc>), SelectError> {
        use ir::AluOp::{Fmul, Frcp};
        let mut c = [SelSrc::Imm(0); 3];
        let r = if proj {
            let q = self.src(coord, 3)?;
            Some(self.fresh_typed(SelOp::Alu(Frcp), op_type(Frcp), [Some(q), None, None])?)
        } else {
            None
        };
        for (k, x) in c.iter_mut().enumerate().take(n as usize) {
            let p = self.src(coord, k as u32)?;
            *x = match r {
                Some(r) => self.fresh_typed(SelOp::Alu(Fmul), op_type(Fmul), [Some(p), Some(r), None])?,
                None => p,
            };
        }
        Ok((c, r))
    }

    /// A move of `x` carrying a source modifier (floor, negate): the value
    /// of the modifier on its own, which this machine has no operation for.
    fn modified(&mut self, x: SelSrc, mods: Mods) -> Result<SelSrc, SelectError> {
        let SelSrc::Virtual { v, .. } = x else { return Err(SelectError::OutOfScratch) };
        self.fresh_typed(SelOp::Copy, OpType::F32, [Some(SelSrc::Virtual { v, mods }), None, None])
    }

    /// A 3D texture's slice grid in integers, as glsl2usc's pvr_volSize and
    /// pvr_volFetch compute it: `cols = int(ceil(sqrt(layers - 0.5)))`,
    /// `rows = (int(layers) + cols - 1) / cols`, and one slice's size
    /// `textureSize(s, 0) / ivec2(cols, rows)`. Returns (cols, the slice's
    /// width and height, int(layers)).
    fn vol_grid(&mut self, sampler: u8, layers: SelSrc) -> Result<(SelSrc, [SelSrc; 2], SelSrc), SelectError> {
        use ir::AluOp::{F2i, Fadd, Fceil, Frcp, Frsq, Iadd};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let lm = g(self, Fadd, [Some(layers), f(-0.5), None])?;
        let rs = g(self, Frsq, [Some(lm), None, None])?;
        let sq = g(self, Frcp, [Some(rs), None, None])?;
        let cf = g(self, Fceil, [Some(sq), None, None])?;
        let cols = g(self, F2i, [Some(cf), None, None])?;
        let n = g(self, F2i, [Some(layers), None, None])?;
        let nc = g(self, Iadd, [Some(n), Some(cols), None])?;
        let nc1 = g(self, Iadd, [Some(nc), Some(SelSrc::Imm((-1i32) as u32)), None])?;
        let div = |s: &mut Self, x: SelSrc, y: SelSrc| -> Result<SelSrc, SelectError> {
            let d = VReg(s.next_vreg);
            s.next_vreg += 1;
            s.idiv_into(x, y, false, SelDst::Virtual(d))?;
            Ok(SelSrc::Virtual { v: d, mods: Mods::default() })
        };
        let rows = div(self, nc1, cols)?;
        let [w, h] = self.tex_size_2d(sampler, SelSrc::Imm(0))?;
        let sw = div(self, w, cols)?;
        let sh = div(self, h, rows)?;
        Ok((cols, [sw, sh], n))
    }

    /// A 3D texture's slice grid in floats, as glsl2usc's pvr_volUV computes
    /// it: `cols = ceil(sqrt(layers - 0.5))`, `rows = ceil(layers / cols)`.
    /// Returns (cols, 1 / cols, 1 / rows).
    fn vol_cells(&mut self, layers: SelSrc) -> Result<(SelSrc, SelSrc, SelSrc), SelectError> {
        use ir::AluOp::{Fadd, Fceil, Fmul, Frcp, Frsq};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let lm = g(self, Fadd, [Some(layers), f(-0.5), None])?;
        /* sqrt is frcp(frsq(x)), as pco lowers it (nir lower_fsqrt) */
        let rs = g(self, Frsq, [Some(lm), None, None])?;
        let sq = g(self, Frcp, [Some(rs), None, None])?;
        let cols = g(self, Fceil, [Some(sq), None, None])?;
        let rcols = g(self, Frcp, [Some(cols), None, None])?;
        let lc = g(self, Fmul, [Some(layers), Some(rcols), None])?;
        let rows = g(self, Fceil, [Some(lc), None, None])?;
        let rrows = g(self, Frcp, [Some(rows), None, None])?;
        Ok((cols, rcols, rrows))
    }

    /// Slice `k` of a 3D texture, at `(u, v)`, in the stacked 2D image YakoGL
    /// keeps it in (the slices in a grid, `cols` across): glsl2usc's
    /// `pvr_volUV` (tools/yakogl-tools/src/glsl.rs EMU_HELPERS), one
    /// operation for one:
    ///
    /// ```text
    /// cols = ceil(sqrt(layers - 0.5)); rows = ceil(layers / cols)
    /// sz = vec2(textureSize(s, 0)) / vec2(cols, rows)
    /// st = clamp(uv, 0.5 / sz, 1.0 - 0.5 / sz)
    /// (vec2(mod(k, cols), floor(k / cols)) + st) / vec2(cols, rows)
    /// ```
    fn vol_uv(&mut self, sampler: u8, layers: SelSrc, uv: [SelSrc; 2], k: SelSrc) -> Result<[SelSrc; 2], SelectError> {
        use ir::AluOp::{Fadd, Ffma, Fmax, Fmin, Fmul, Frcp, I2f};
        let f = |x: f32| Some(SelSrc::Imm(x.to_bits()));
        let g = |s: &mut Self, op: ir::AluOp, x: [Option<SelSrc>; 3]| s.fresh_typed(SelOp::Alu(op), op_type(op), x);
        let flr = Mods { neg: false, abs: false, flr: true };
        let neg = Mods { neg: true, abs: false, flr: false };
        let (cols, rcols, rrows) = self.vol_cells(layers)?;
        let size = self.tex_size_2d(sampler, SelSrc::Imm(0))?;
        let mut st = [SelSrc::Imm(0); 2];
        for (lane, r) in [(0usize, rcols), (1, rrows)] {
            let whf = g(self, I2f, [Some(size[lane]), None, None])?;
            let sz = g(self, Fmul, [Some(whf), Some(r), None])?;
            let rsz = g(self, Frcp, [Some(sz), None, None])?;
            let lo = g(self, Fmul, [f(0.5), Some(rsz), None])?;
            let nlo = self.modified(lo, neg)?;
            let hi = g(self, Fadd, [f(1.0), Some(nlo), None])?;
            let m = g(self, Fmax, [Some(uv[lane]), Some(lo), None])?;
            st[lane] = g(self, Fmin, [Some(m), Some(hi), None])?;
        }
        /* mod(k, cols) = k - cols * floor(k / cols) */
        let kc = g(self, Fmul, [Some(k), Some(rcols), None])?;
        let row = self.modified(kc, flr)?;
        let ncols = self.modified(cols, neg)?;
        let col = g(self, Ffma, [Some(ncols), Some(row), Some(k)])?;
        let cu = g(self, Fadd, [Some(col), Some(st[0]), None])?;
        let cv = g(self, Fadd, [Some(row), Some(st[1]), None])?;
        Ok([g(self, Fmul, [Some(cu), Some(rcols), None])?, g(self, Fmul, [Some(cv), Some(rrows), None])?])
    }

    /// Give zero to every local slot register the program can read before
    /// anything writes it.
    ///
    /// GLSL leaves a local's value undefined until it is assigned, and
    /// if-conversion reads a slot's "before" value on both sides of every
    /// `if`: a slot first assigned inside an arm (an inlined function's
    /// return value, a variable declared in the arm) is read unwritten by the
    /// join, and on the hardware that read returns whatever the register
    /// last held -- another invocation's data. The select never PICKS it on
    /// a path where it matters, but that is a property of the conditions,
    /// which the corpus check cannot see (SaturationLightness.frag's nested
    /// early returns). A zero costs one move per such register and makes the
    /// program read nothing it did not write.
    fn zero_unwritten_locals(&mut self) -> Result<(), SelectError> {
        let lo = self.m.instrs.len() as u32 * LANES;
        let hi = lo + Self::slots(self.m) * LANES;
        let is_home = |v: VReg| (lo..hi).contains(&v.0);
        /* One flag per home register, written and already listed, instead of
         * searching two growing lists: this ran once per operand over every
         * group, quadratic on dEQP's tmp_array shapes (a 40-element local
         * array, thousands of home writes). All given back at the end. */
        let span = (hi - lo) as usize;
        let mut written_v = filled_vec(self.arena, span, false)?;
        let mut listed_v = filled_vec(self.arena, span, false)?;
        let (written, listed) = (written_v.as_mut_slice(), listed_v.as_mut_slice());
        let at = |v: u32| (v - lo) as usize;
        let mut need: AVec<'a, u32> = AVec::new();
        for g in self.groups.as_slice() {
            for src in g.srcs.iter().flatten() {
                if let SelSrc::Virtual { v, .. } = src {
                    if is_home(*v) && !written[at(v.0)] && !listed[at(v.0)] {
                        listed[at(v.0)] = true;
                        need.push(self.arena, v.0)?;
                    }
                }
            }
            if let Some(SelDst::Virtual(v)) = g.dst {
                if is_home(v) {
                    written[at(v.0)] = true;
                }
            }
        }
        /* A vertex shader's varying component that holds a slot lane no
         * group on any path writes is undefined everywhere, and pco writes
         * no output for it (NIR sees an undef): Qt's particle shaders set
         * `spriteData.x` and never `.y`. Drop the write rather than zero it,
         * so the program writes the dwords pco's does. */
        if self.m.stage != SHC_STAGE_FRAGMENT {
            for (slot, comps) in self.outputs.as_mut_slice().iter_mut() {
                if !matches!(slot, ir::IoSlot::Varying(_)) {
                    continue;
                }
                for c in comps.iter_mut() {
                    if let Some(SelSrc::Virtual { v, .. }) = c {
                        if is_home(*v) && !written[at(v.0)] {
                            *c = None;
                        }
                    }
                }
            }
        }
        /* The outputs and the discard flag are read too, by the builder
         * after the last group: a slot lane no path wrote reaches them
         * directly now that a store moves the slot rather than writing its
         * register (`Sel::store`). */
        for src in
            self.outputs.as_slice().iter().flat_map(|(_, comps)| comps.iter().flatten()).chain(self.discard.iter())
        {
            if let SelSrc::Virtual { v, .. } = src {
                if is_home(*v) && !written[at(v.0)] && !listed[at(v.0)] {
                    listed[at(v.0)] = true;
                    need.push(self.arena, v.0)?;
                }
            }
        }
        if need.is_empty() {
            need.release(self.arena);
            listed_v.release(self.arena);
            written_v.release(self.arena);
            return Ok(());
        }
        let mut out: AVec<'a, SelGroup> = AVec::with_capacity(self.arena, need.len() + self.groups.len())?;
        for &v in need.as_slice() {
            out.push(
                self.arena,
                SelGroup {
                    op: SelOp::Copy,
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(VReg(v))),
                    srcs: [Some(SelSrc::Imm(0)), None, None],
                },
            )?;
        }
        out.extend_from_slice(self.arena, self.groups.as_slice())?;
        need.release(self.arena);
        listed_v.release(self.arena);
        written_v.release(self.arena);
        core::mem::replace(&mut self.groups, out).release(self.arena);
        Ok(())
    }

    /// Does this arm, at any depth, hold control flow other than `if` and a
    /// loop kept as a loop? Such a loop runs whichever arm it is in, as the
    /// arm's instructions do, and the join keeps or drops what it computed:
    /// it stores no output (`loop_` refuses one) and ends at its count.
    /// May this arm of an `if` run predicated (pco_cf.c can_pred_exec)? Only
    /// straight-line arithmetic: no nested `if` or loop, no jump, and no
    /// operation whose groups read or write p0 or need every instance of
    /// the quad -- a look-up (its data fence takes no condition), a varying
    /// read (the iteration), a derivative, sine and cosine (`fsinc` writes
    /// p0, `psel_trig` reads it), a discard, an indexed uniform read.
    fn predicable(&self, r: ir::Range) -> bool {
        use ir::AluOp::{Fcos, Fddx, Fddy, Fsin};
        self.m.nodes_of(r).iter().all(|n| match *n {
            ir::Node::Instr(id) => match self.m.instr(id) {
                Some(ir::Op::Alu(Fsin | Fcos | Fddx | Fddy, _)) => false,
                Some(
                    ir::Op::Tex { .. }
                    | ir::Op::TexSize { .. }
                    | ir::Op::Discard
                    | ir::Op::LoadInput { .. }
                    | ir::Op::LoadUniformIdx { .. },
                ) => false,
                Some(_) => true,
                None => false,
            },
            _ => false,
        })
    }

    /// The IR instructions of `r`, nested `if`s included: each is at least
    /// one group, so a count is a lower bound on the arm's groups.
    fn ir_instrs(&self, r: ir::Range) -> usize {
        self.m
            .nodes_of(r)
            .iter()
            .map(|n| match *n {
                ir::Node::Instr(_) => 1,
                ir::Node::If { then_, else_, .. } => self.ir_instrs(then_) + self.ir_instrs(else_),
                ir::Node::Loop { body, .. } => self.ir_instrs(body),
                _ => 0,
            })
            .sum()
    }

    /// Does `r` discard or hold a kept loop, at any depth? Such an arm
    /// keeps the flattened form (`if_convert`): the discard flag's join is
    /// the flattened one, and a loop's edges and mask levels are not placed
    /// inside a masked arm (`assemble`).
    fn arm_not_maskable(&self, r: ir::Range) -> bool {
        self.m.nodes_of(r).iter().any(|n| match *n {
            ir::Node::Instr(id) => matches!(self.m.instr(id), Some(ir::Op::Discard)),
            ir::Node::If { then_, else_, .. } => self.arm_not_maskable(then_) || self.arm_not_maskable(else_),
            ir::Node::Loop { .. } => true,
            _ => false,
        })
    }

    fn arm_has_non_if_flow(&self, r: ir::Range) -> bool {
        self.m.nodes_of(r).iter().any(|n| match n {
            ir::Node::Instr(_) => false,
            ir::Node::If { then_, else_, .. } => self.arm_has_non_if_flow(*then_) || self.arm_has_non_if_flow(*else_),
            ir::Node::Loop { body, .. } => self.arm_has_non_if_flow(*body),
            _ => true,
        })
    }

    /// `bcsel(c1, a, bcsel(c2, a, b))` as `bcsel(c1 | c2, a, b)`: a select
    /// whose other arm is a select of the same value, as an unrolled loop's
    /// guards nest them (a value carried past a `break` is kept when the loop
    /// had already left OR leaves now). `bcsel` tests its condition against
    /// zero (`tst z` on u32), so the or of two conditions is the condition
    /// either one is; the or of one pair of flags serves every value the
    /// pair guards, and the inner select, read by nothing else, is dead.
    ///
    /// Every operand that moves from the inner select to the outer one is a
    /// virtual register written once or an immediate, so it reads the same
    /// value at the outer select as at the inner.
    fn merge_nested_selects(&mut self) -> Result<(), SelectError> {
        let n = self.next_vreg as usize;
        /* Every table here is given back at the end (they are sized by all
         * the registers and the whole program: 650 KB of a 2 MiB arena on
         * dEQP's tmp_array shapes when they were kept). */
        let mut defs_v = filled_vec(self.arena, n, 0u8)?;
        let mut def_at_v = filled_vec(self.arena, n, u32::MAX)?;
        let mut uses_v = filled_vec(self.arena, n, 0u8)?;
        let (defs, def_at, uses) = (defs_v.as_mut_slice(), def_at_v.as_mut_slice(), uses_v.as_mut_slice());
        let bcsel = SelOp::Alu(ir::AluOp::Bcsel);
        for (i, g) in self.groups.as_slice().iter().enumerate() {
            if let Some(SelDst::Virtual(v)) = g.dst {
                let width = g.op.dst_width();
                for r in v.0..v.0 + width {
                    if let (Some(d), Some(at)) = (defs.get_mut(r as usize), def_at.get_mut(r as usize)) {
                        *d = d.saturating_add(1);
                        *at = i as u32;
                    }
                }
            }
        }
        let reads = self.groups.as_slice().iter().flat_map(|g| g.srcs.iter().flatten());
        let roots = self.outputs.as_slice().iter().flat_map(|(_, c)| c.iter().flatten()).chain(self.discard.iter());
        for s in reads.chain(roots) {
            if let SelSrc::Virtual { v, .. } = s {
                if let Some(u) = uses.get_mut(v.0 as usize) {
                    *u = u.saturating_add(1);
                }
            }
        }
        let defs: &[u8] = defs;
        let groups = self.groups.as_slice();
        /* An operand read at group `to` reads what it read at `from` when no
         * group between them writes it: always for a register written once,
         * and for a loop's carried register (written before the loop and at
         * the end of its body) between two points of one pass of the body. */
        let unchanged = |s: SelSrc, from: usize, to: usize| match s {
            SelSrc::Virtual { v, mods } => {
                mods == Mods::default()
                    && groups.get(from + 1..to.max(from + 1)).is_some_and(|between| {
                        !between.iter().any(|x| match x.dst {
                            Some(SelDst::Virtual(d)) => {
                                let width = if matches!(x.op, SelOp::Sample { .. }) { 4 } else { 1 };
                                (d.0..d.0 + width).contains(&v.0)
                            }
                            _ => false,
                        })
                    })
            }
            SelSrc::Imm(_) => true,
            SelSrc::Fixed { .. } => false,
        };
        /* Sized once: a merge adds at most one `or` per select, and an AVec
         * grown by doubling leaves every smaller buffer behind in the arena. */
        let selects = groups.iter().filter(|g| g.op == bcsel).count();
        if selects < 2 {
            uses_v.release(self.arena);
            def_at_v.release(self.arena);
            defs_v.release(self.arena);
            return Ok(());
        }
        let mut out: AVec<'a, SelGroup> = AVec::with_capacity(self.arena, groups.len() + selects)?;
        /* Each or made: its two conditions, its register and where it was
         * made. */
        let mut ors: AVec<'a, (SelSrc, SelSrc, VReg, usize)> = AVec::new();
        let mut merged = 0usize;
        /* Where each group of the program landed in `out`: the inner select
         * is read as already rewritten, so a chain of three merges into one. */
        let mut placed_v = filled_vec(self.arena, groups.len(), usize::MAX)?;
        let placed = placed_v.as_mut_slice();
        for (i, g) in groups.iter().enumerate() {
            let mut g = *g;
            if let (true, [Some(c1), Some(a), Some(SelSrc::Virtual { v, mods })]) = (g.op == bcsel, g.srcs) {
                let j = def_at.get(v.0 as usize).map_or(usize::MAX, |j| *j as usize);
                let inner = placed.get(j).and_then(|k| out.as_slice().get(*k)).copied();
                let inner = inner.as_ref();
                let only = defs.get(v.0 as usize) == Some(&1) && uses.get(v.0 as usize) == Some(&1);
                if let Some(&SelGroup { op, ty, srcs: [Some(c2), Some(a2), Some(b)], .. }) = inner {
                    /* c2, a and b move from the inner select to this one; c1
                     * is read here either way. */
                    if only
                        && mods == Mods::default()
                        && op == bcsel
                        && ty == g.ty
                        && a2 == a
                        && j < i
                        && unchanged(c1, i, i)
                        && [c2, a, b].into_iter().all(|x| unchanged(x, j, i))
                    {
                        let found = ors
                            .as_slice()
                            .iter()
                            .find(|(x, y, _, at)| {
                                *x == c1 && *y == c2 && unchanged(c1, *at, i) && unchanged(c2, *at, i)
                            })
                            .map(|o| o.2);
                        let c = match found {
                            Some(c) => c,
                            None => {
                                let c = VReg(self.next_vreg);
                                self.next_vreg += 1;
                                out.push(
                                    self.arena,
                                    SelGroup {
                                        op: SelOp::Alu(ir::AluOp::Ior),
                                        ty: OpType::U32,
                                        dst: Some(SelDst::Virtual(c)),
                                        srcs: [Some(c1), Some(c2), None],
                                    },
                                )?;
                                ors.push(self.arena, (c1, c2, c, i))?;
                                c
                            }
                        };
                        g.srcs = [Some(SelSrc::Virtual { v: c, mods: Mods::default() }), Some(a), Some(b)];
                        merged += 1;
                    }
                }
            }
            placed[i] = out.len();
            out.push(self.arena, g)?;
        }
        ors.release(self.arena);
        placed_v.release(self.arena);
        uses_v.release(self.arena);
        def_at_v.release(self.arena);
        defs_v.release(self.arena);
        /* The list that is not kept goes back too: the old one when
         * anything merged, the copy otherwise. */
        if merged > 0 {
            core::mem::replace(&mut self.groups, out).release(self.arena);
        } else {
            out.release(self.arena);
        }
        Ok(())
    }

    /// Operations on constants are computed when compiling, exactly as the
    /// IR defines them (eval.rs), as Mesa folds them in NIR
    /// (nir_opt_constant_folding) and as a GLSL `const` initializer is
    /// evaluated. On the USC they ran: `sqrt` is `frcp(frsq(x))` (pco's
    /// lowering, `prepare.rs`), two roundings even on an exact model, so
    /// `sqrt(12.25)` was 3.4999998 and dEQP random all_features.fragment.53's
    /// `const int n = ivec2(exp(o), sqrt(float(12.25)) + (-1.5)).g` truncated
    /// to 1, not 2: the branch dEQP's reference takes was skipped (AM62P,
    /// the same case and cause the V3D fixed in `fold::fold_float`,
    /// which this uses). The hardware's `frcp`/`frsq`/`fexp`/`flog` and the
    /// `fred`/`fsinc` chain are not exact either, and constants built from
    /// them feed integer conversions and equality tests in these shaders
    /// (vertex.39: `sin(0.0) == 0.0`, `int(sqrt(9.0))`,
    /// `int(inversesqrt(exp(0.0)))`).
    ///
    /// A register is a constant when exactly one group defines it and that
    /// group's operands are constants at that point, in program order: a
    /// value written once is the same wherever it is read after its
    /// definition (a read before it, at a loop's head, is left alone), and a
    /// local's home written at several joins is never one. Only what
    /// `fold_float` (and the integer and boolean rules here) compute exactly
    /// is folded; anything else, a NaN, an infinity or a denormal included,
    /// stays on the machine.
    ///
    /// Only a value an approximate unit would compute -- that unit's own
    /// result, or anything computed from one -- is REPLACED by a move of the
    /// constant; its readers keep reading the register. Constant arithmetic
    /// the machine computes exactly anyway (IEEE add and multiply, integer
    /// operations, conversions of exact values) is tracked but left as it
    /// was: replacing it too made many unrelated expressions the same
    /// immediate move, which `prepare::share_common` then shares from its
    /// first definition to its last read, and dEQP light_amount's 14omni and
    /// the pre-run's two largest shaders ran out of temporaries (253 and 289
    /// needed).
    fn fold_constants(&mut self) -> Result<(), SelectError> {
        use ir::AluOp::*;
        let n = self.next_vreg as usize;
        let mut defs_v = filled_vec(self.arena, n, 0u8)?;
        let mut def_at_v = filled_vec(self.arena, n, u32::MAX)?;
        let mut known_v = filled_vec(self.arena, n, None::<u32>)?;
        /* Computed, in part, by an approximate unit. */
        let mut inexact_v = filled_vec(self.arena, n, false)?;
        let (defs, def_at, known) = (defs_v.as_mut_slice(), def_at_v.as_mut_slice(), known_v.as_mut_slice());
        let inexact = inexact_v.as_mut_slice();
        for (i, g) in self.groups.as_slice().iter().enumerate() {
            if let Some(SelDst::Virtual(v)) = g.dst {
                let width = g.op.dst_width();
                for r in v.0..v.0 + width {
                    if let (Some(d), Some(at)) = (defs.get_mut(r as usize), def_at.get_mut(r as usize)) {
                        *d = d.saturating_add(1);
                        *at = i as u32;
                    }
                }
            }
        }
        /* A declared input is written before the first group. */
        for v in self.inputs.as_slice().iter().flat_map(|(_, lanes)| lanes.iter().flatten()) {
            if let Some(d) = defs.get_mut(v.0 as usize) {
                *d = d.saturating_add(1);
            }
        }
        let b = |c: bool| if c { u32::MAX } else { 0 };
        let groups = self.groups.as_mut_slice();
        for i in 0..groups.len() {
            let g = groups[i];
            let Some(SelDst::Virtual(d)) = g.dst else { continue };
            if defs.get(d.0 as usize) != Some(&1) {
                continue;
            }
            let val = |s: Option<SelSrc>| known_value(s, known);
            let folded = match g.op {
                SelOp::Copy => val(g.srcs[0]),
                SelOp::Alu(Bcsel) => val(g.srcs[0]).and_then(|c| val(if c != 0 { g.srcs[1] } else { g.srcs[2] })),
                SelOp::Alu(o) => (|| {
                    let x = val(g.srcs[0])?;
                    let y = if o.arity() >= 2 { val(g.srcs[1])? } else { 0 };
                    let z = if o.arity() >= 3 { val(g.srcs[2])? } else { 0 };
                    if let Some(r) = crate::shaderc::online::fold::fold_float(o, x, y, z) {
                        return Some(r);
                    }
                    let (xi, yi) = (x as i32, y as i32);
                    Some(match o {
                        Iadd => x.wrapping_add(y),
                        Imul => x.wrapping_mul(y),
                        Ineg => x.wrapping_neg(),
                        Iand => x & y,
                        Ior => x | y,
                        Ixor => x ^ y,
                        Ilt => b(xi < yi),
                        Ile => b(xi <= yi),
                        Ieq => b(x == y),
                        Ine => b(x != y),
                        I2b => b(x != 0),
                        B2i => u32::from(x != 0),
                        Bnot => !x,
                        _ => return None,
                    })
                })(),
                /* sin(0) and cos(0), the only exact ones (`fold_float`):
                 * the chain's `fred` part B holds x. */
                SelOp::Machine(MachineOp::PselTrig) => (|| {
                    let SelSrc::Virtual { v: pb, mods } = g.srcs[1]? else { return None };
                    let at = *def_at.get(pb.0 as usize)? as usize;
                    let SelOp::Machine(MachineOp::FredB(t)) = groups.get(at)?.op else { return None };
                    if mods != Mods::default() || defs.get(pb.0 as usize) != Some(&1) {
                        return None;
                    }
                    let x = val(groups[at].srcs[0])?;
                    let o = if t == Trig::Sin { Fsin } else { Fcos };
                    crate::shaderc::online::fold::fold_float(o, x, 0, 0)
                })(),
                _ => None,
            };
            /* `x * 1.0` is x on every input (-0.0 and NaN included): the
             * group becomes a copy of x, which `forward_copies` then lets
             * its readers read through. NIR folds `fmul(a, 1.0)` the same
             * way; a matrix times a vector with a 1.0 component made one a
             * lane (fill_color's `scissorMat * vec3(p, 1.0)`, gl_test 186). */
            if folded.is_none() && g.op == SelOp::Alu(Fmul) && g.ty == OpType::F32 {
                let one = 1.0f32.to_bits();
                let other = if val(g.srcs[1]) == Some(one) {
                    g.srcs[0]
                } else if val(g.srcs[0]) == Some(one) {
                    g.srcs[1]
                } else {
                    None
                };
                if let Some(x) = other {
                    groups[i] = SelGroup { op: SelOp::Copy, ty: OpType::F32, dst: g.dst, srcs: [Some(x), None, None] };
                    continue;
                }
            }
            if let Some(step) = step_of(groups, i, defs, def_at) {
                groups[i] = step;
            }
            let Some(k) = folded else { continue };
            known[d.0 as usize] = Some(k);
            let unit =
                matches!(g.op, SelOp::Alu(Frcp | Frsq | Fsqrt | Fexp2 | Flog2) | SelOp::Machine(MachineOp::PselTrig));
            let from_unit = g.srcs.iter().flatten().any(|s| match s {
                SelSrc::Virtual { v, .. } => inexact.get(v.0 as usize).copied().unwrap_or(false),
                _ => false,
            });
            if unit || from_unit {
                inexact[d.0 as usize] = true;
                groups[i] =
                    SelGroup { op: SelOp::Copy, ty: OpType::F32, dst: g.dst, srcs: [Some(SelSrc::Imm(k)), None, None] };
            }
        }
        inexact_v.release(self.arena);
        self.fold_zero_sums(defs, known)?;
        known_v.release(self.arena);
        def_at_v.release(self.arena);
        defs_v.release(self.arena);
        Ok(())
    }

    /// `x + 0.0` is x, but for x = -0.0, whose sum is +0.0. It becomes a copy
    /// of x, which [`Self::forward_copies`] lets its readers read through,
    /// where x is never -0.0 or where nothing sees the sign of a zero sum.
    /// NIR folds `fadd(a, 0.0)` too, but only where the sum need not keep
    /// the sign of a zero; `round` ends in such a sum for that sign
    /// (builtin_call.rs).
    ///
    /// Two facts a value, over the whole program:
    ///
    /// - [`NEVER_NEG_ZERO`], from the sources down. Each sum that may be
    ///   folded counts as the copy it may become, so the fact holds
    ///   whichever of them are.
    /// - [`ZERO_SIGN_SEEN`], from the readers up: some reader's result
    ///   depends on which zero the value is. A comparison and an `abs` do
    ///   not see it, nor does a sum whose other operand is never -0.0; a
    ///   product, a sum, a minimum or maximum, a select and a move see it
    ///   when their own reader does. Everything else sees it: a reciprocal,
    ///   an integer operation on the bits, a texture coordinate, and an
    ///   output: a float target or a transform feedback buffer keeps it.
    ///
    /// A colour output is not one of those where the target is unsigned
    /// normalised ([`select_unorm`]), unless it is declared invariant or an
    /// integer, which may be the bits of a float.
    ///
    /// The sum of a product stays: it is one `fmad` with the product
    /// (`prepare::fusion_pairs`), so the copy saves nothing, and a sum that
    /// read the product through it could fuse this product in place of its
    /// own, which rounds differently.
    ///
    /// `defs` counts each register's definitions and `known` holds the
    /// constants, as `fold_constants` found them.
    fn fold_zero_sums(&mut self, defs: &[u8], known: &[Option<u32>]) -> Result<(), SelectError> {
        use ir::AluOp::*;
        /* The operand `x` of a sum `x + 0.0` a copy may replace. Not one
         * whose copy is no shorter: a floor, which the sum computes
         * (`Ffract`), a constant, and a modified operand outside the
         * temporaries, which takes two moves. */
        let zero_sum = |g: &SelGroup| -> Option<SelSrc> {
            if g.op != SelOp::Alu(Fadd) || g.ty != OpType::F32 {
                return None;
            }
            let is_zero = |s: Option<SelSrc>| known_value(s, known) == Some(0);
            let x = if is_zero(g.srcs[1]) {
                g.srcs[0]
            } else if is_zero(g.srcs[0]) {
                g.srcs[1]
            } else {
                None
            }?;
            let short = match x {
                SelSrc::Virtual { mods, .. } => !mods.flr && known_value(Some(x), known).is_none(),
                SelSrc::Fixed { mods, .. } => mods == Mods::default(),
                SelSrc::Imm(_) => false,
            };
            short.then_some(x)
        };
        let once = |v: VReg| defs.get(v.0 as usize) == Some(&1);
        if !self.groups.as_slice().iter().any(|g| zero_sum(g).is_some()) {
            return Ok(());
        }
        let mut facts_v = filled_vec(self.arena, self.next_vreg as usize, 0u8)?;
        let facts = facts_v.as_mut_slice();
        let never = |s: Option<SelSrc>, facts: &[u8]| -> bool {
            if let Some(k) = known_value(s, known) {
                return k != 0x8000_0000;
            }
            match s {
                Some(SelSrc::Virtual { mods, .. } | SelSrc::Fixed { mods, .. }) if mods.abs => !mods.neg,
                Some(SelSrc::Virtual { v, mods }) if !mods.neg => {
                    facts.get(v.0 as usize).is_some_and(|f| f & NEVER_NEG_ZERO != 0)
                }
                _ => false,
            }
        };
        /* what a sum reading `s` could take into an `fmad` */
        let is_product = |s: Option<SelSrc>, facts: &[u8]| match s {
            Some(SelSrc::Virtual { v, mods }) if !mods.abs && !mods.flr => {
                facts.get(v.0 as usize).is_some_and(|f| f & PRODUCT != 0)
            }
            _ => false,
        };
        for g in self.groups.as_slice() {
            let Some(SelDst::Virtual(d)) = g.dst else { continue };
            if !once(d) {
                continue;
            }
            let holds = match g.op {
                _ if zero_sum(g).is_some() => never(zero_sum(g), facts),
                SelOp::Copy => never(g.srcs[0], facts),
                SelOp::Alu(Fadd) => never(g.srcs[0], facts) || never(g.srcs[1], facts),
                SelOp::Alu(Fmin | Fmax) => never(g.srcs[0], facts) && never(g.srcs[1], facts),
                SelOp::Alu(Bcsel) => never(g.srcs[1], facts) && never(g.srcs[2], facts),
                SelOp::Alu(B2f | I2f) | SelOp::Machine(MachineOp::Scmp(_)) => true,
                _ => false,
            };
            let product = match g.op {
                SelOp::Alu(Fmul) => g.ty == OpType::F32,
                SelOp::Copy => is_product(g.srcs[0], facts),
                _ => false,
            };
            if let Some(f) = facts.get_mut(d.0 as usize) {
                *f |= if holds { NEVER_NEG_ZERO } else { 0 } | if product { PRODUCT } else { 0 };
            }
        }
        let see = |v: VReg, facts: &mut [u8]| -> bool {
            match facts.get_mut(v.0 as usize) {
                Some(f) if *f & ZERO_SIGN_SEEN == 0 => {
                    *f |= ZERO_SIGN_SEEN;
                    true
                }
                _ => false,
            }
        };
        let is_float = |t: u16| {
            use crate::gl::consts::{GL_FLOAT, GL_FLOAT_VEC2, GL_FLOAT_VEC3, GL_FLOAT_VEC4};
            matches!(u32::from(t), GL_FLOAT | GL_FLOAT_VEC2 | GL_FLOAT_VEC3 | GL_FLOAT_VEC4)
        };
        let hidden = |slot: ir::IoSlot| {
            self.unorm_colour
                && matches!(slot, ir::IoSlot::FragColor(_))
                && !self.m.outputs.iter().any(|o| o.slot() == slot && (o.is_invariant() || !is_float(o.gl_type)))
        };
        let shown = self.outputs.as_slice().iter().filter(|(slot, _)| !hidden(*slot));
        let side = shown.flat_map(|(_, c)| c.iter().flatten().copied());
        for s in side.chain(self.discard).chain(self.alpha_to_one.iter().flat_map(|(x, f)| [*x, *f])) {
            if let SelSrc::Virtual { v, .. } = s {
                see(v, facts);
            }
        }
        /* Backwards once is the whole answer for straight-line code; a loop
         * reads at its head what its body writes, so until nothing changes. */
        let mut changed = true;
        while changed {
            changed = false;
            for g in self.groups.as_slice().iter().rev() {
                let dst_seen = match g.dst {
                    Some(SelDst::Virtual(d)) => facts.get(d.0 as usize).is_none_or(|f| f & ZERO_SIGN_SEEN != 0),
                    _ => true,
                };
                let float = g.ty == OpType::F32;
                let sees = match g.op {
                    SelOp::Alu(Flt | Fle | Feq | Fne | F2b) | SelOp::Machine(MachineOp::Scmp(_)) => [false; 3],
                    SelOp::Alu(Fadd) if float => {
                        [dst_seen && !never(g.srcs[1], facts), dst_seen && !never(g.srcs[0], facts), false]
                    }
                    SelOp::Alu(Ffma) if float => {
                        let product = dst_seen && !never(g.srcs[2], facts);
                        [product, product, dst_seen]
                    }
                    SelOp::Copy | SelOp::Alu(Fmul | Fmin | Fmax) => [dst_seen; 3],
                    SelOp::Alu(Bcsel) => [true, dst_seen, dst_seen],
                    _ => [true; 3],
                };
                for (slot, s) in g.srcs.iter().enumerate() {
                    let Some(SelSrc::Virtual { v, mods }) = *s else { continue };
                    if !sees[slot] || mods.abs {
                        continue;
                    }
                    for k in 0..g.op.src_width(slot).max(1) {
                        changed |= see(VReg(v.0 + k), facts);
                    }
                }
            }
        }
        for g in self.groups.as_mut_slice() {
            let (Some(x), Some(SelDst::Virtual(d))) = (zero_sum(g), g.dst) else { continue };
            let seen = facts.get(d.0 as usize).is_none_or(|f| f & ZERO_SIGN_SEEN != 0);
            if once(d) && (!seen || never(Some(x), facts)) && !is_product(Some(x), facts) {
                *g = SelGroup { op: SelOp::Copy, ty: OpType::F32, dst: g.dst, srcs: [Some(x), None, None] };
            }
        }
        facts_v.release(self.arena);
        Ok(())
    }

    /// Readers of a copy read its source instead, where the source is a
    /// value nothing rewrites: a virtual register written once (or a
    /// declared input), a uniform, a special register or vertex input, or
    /// an immediate one of the constant registers holds. A uniform or
    /// another immediate is forwarded only to a copy's single reader:
    /// `prepare` moves an operand a form cannot take, one move per reader,
    /// so a copy read twice is kept as the one move. A reader's modifiers
    /// and the copy's compose when one of the two sets is empty; otherwise
    /// the reader keeps reading the copy. The copy itself stays and
    /// `eliminate_dead` drops it once nothing reads it.
    ///
    /// fill_color's `mat3(frag[0].xyz, ...)` and `vec3(p, 1.0)` went
    /// through local copies, and `x * 1.0` (`fold_constants`) is one: the
    /// table's program has none of those moves (gl_test 186).
    fn forward_copies(&mut self) -> Result<(), SelectError> {
        let n = self.next_vreg as usize;
        let mut defs_v = filled_vec(self.arena, n, 0u8)?;
        let mut reads_v = filled_vec(self.arena, n, 0u8)?;
        let mut to_v = filled_vec(self.arena, n, None::<SelSrc>)?;
        let (defs, reads, to) = (defs_v.as_mut_slice(), reads_v.as_mut_slice(), to_v.as_mut_slice());
        let bump = |t: &mut [u8], v: VReg, by: u8| {
            if let Some(c) = t.get_mut(v.0 as usize) {
                *c = c.saturating_add(by);
            }
        };
        for g in self.groups.as_slice() {
            if let Some(SelDst::Virtual(v)) = g.dst {
                let width = g.op.dst_width();
                for k in 0..width {
                    bump(defs, VReg(v.0 + k), 1);
                }
            }
            for s in g.srcs.iter().flatten() {
                if let SelSrc::Virtual { v, .. } = s {
                    bump(reads, *v, 1);
                }
            }
        }
        for v in self.inputs.as_slice().iter().flat_map(|(_, lanes)| lanes.iter().flatten()) {
            bump(defs, *v, 1);
        }
        /* outputs, the discard and alpha-to-one read too, and count as two:
         * a colour output reads through a copy of a register or of a constant
         * one of the constant registers holds, below, and nothing else is
         * forwarded into them (`prepare` places what they read) */
        let side = self.outputs.as_slice().iter().flat_map(|(_, c)| c.iter().flatten().copied());
        for s in side.chain(self.discard).chain(self.alpha_to_one.iter().flat_map(|(x, f)| [*x, *f])) {
            if let SelSrc::Virtual { v, .. } = s {
                bump(reads, v, 2);
            }
        }
        let compose = |s: SelSrc, outer: Mods| -> Option<SelSrc> {
            match s {
                SelSrc::Virtual { v, mods } if mods == Mods::default() => Some(SelSrc::Virtual { v, mods: outer }),
                SelSrc::Virtual { .. } if outer == Mods::default() => Some(s),
                /* |-x| is |x|: `abs(0.0 - x)`, its sum folded (glmark2's blur) */
                SelSrc::Virtual { v, mods } if outer.abs && !outer.flr && !mods.flr => {
                    Some(SelSrc::Virtual { v, mods: outer })
                }
                SelSrc::Fixed { bank, reg, mods } if mods == Mods::default() => {
                    Some(SelSrc::Fixed { bank, reg, mods: outer })
                }
                SelSrc::Fixed { .. } if outer == Mods::default() => Some(s),
                SelSrc::Imm(k) if outer == Mods::default() => Some(SelSrc::Imm(k)),
                _ => None,
            }
        };
        for g in self.groups.as_mut_slice().iter_mut() {
            for s in g.srcs.iter_mut().flatten() {
                if let SelSrc::Virtual { v, mods } = *s {
                    if let Some(f) = to.get(v.0 as usize).copied().flatten().and_then(|f| compose(f, mods)) {
                        *s = f;
                    }
                }
            }
            if g.op != SelOp::Copy {
                continue;
            }
            let (Some(SelDst::Virtual(d)), Some(src)) = (g.dst, g.srcs[0]) else { continue };
            if defs.get(d.0 as usize) != Some(&1) {
                continue;
            }
            let one_reader = reads.get(d.0 as usize) == Some(&1);
            let stable = match src {
                SelSrc::Virtual { v, .. } => defs.get(v.0 as usize) == Some(&1),
                SelSrc::Fixed { bank: Bank::Special | Bank::VtxIn, .. } => true,
                SelSrc::Fixed { bank: Bank::Shared, .. } => one_reader,
                SelSrc::Fixed { .. } => false,
                SelSrc::Imm(k) => super::prepare::const_reg(k).is_some() || one_reader,
            };
            if stable {
                to[d.0 as usize] = Some(src);
            }
        }
        /* A colour output reads through its copies. The builder's tail packs
         * four lanes in consecutive temporaries where they are and moves all
         * four otherwise, and four values made for the output alone usually
         * are consecutive: reading through some of them would save those and
         * add four moves. So only where that cannot lose: all four lanes are
         * copies, or two are one value, whose copies are one register in the
         * end (`prepare::share_common`) and never a run. */
        for (slot, comps) in self.outputs.as_mut_slice() {
            if !matches!(slot, ir::IoSlot::FragColor(_)) {
                continue;
            }
            let through = comps.map(|s| match s {
                Some(SelSrc::Virtual { v, mods }) if mods == Mods::default() => {
                    to.get(v.0 as usize).copied().flatten().filter(|f| match f {
                        SelSrc::Virtual { mods, .. } => *mods == Mods::default(),
                        SelSrc::Imm(k) => super::prepare::const_reg(*k).is_some(),
                        SelSrc::Fixed { .. } => false,
                    })
                }
                _ => None,
            });
            let mut lanes = *comps;
            for (s, f) in lanes.iter_mut().zip(through) {
                *s = f.or(*s);
            }
            let twice = (1..4).any(|k| lanes[k].is_some() && lanes[..k].contains(&lanes[k]));
            if twice || through.iter().all(Option::is_some) {
                *comps = lanes;
            }
        }
        to_v.release(self.arena);
        reads_v.release(self.arena);
        defs_v.release(self.arena);
        Ok(())
    }

    /// How many components this instruction's result has.
    ///
    /// The front end records it (es100-frontend, `Module::comps_of`, 1a2c75c)
    /// so this no longer estimates. Exact on the component-wise paths and on
    /// the reductions, where the rule lives on the opcode; 4 where nothing
    /// was recorded, which is the old over-estimate and is never a narrow
    /// answer that would mask a lane away.
    /// Delete groups nothing reads.
    ///
    /// This machine is scalar and selection gives every value four registers,
    /// one per component, whether the shader uses four or one. A `vec4`
    /// expression whose `.x` alone is read therefore costs four groups and
    /// three of them compute a number no one asks for. The GC7000 side, a
    /// vector machine, has no such arithmetic: there one instruction covers
    /// the four lanes and a narrower write mask is the whole of the saving.
    ///
    /// So the same pass is worth a different amount on each machine, and on
    /// this one it is structural rather than incidental.
    ///
    /// What may go is narrow on purpose:
    ///
    /// * only a write to a VIRTUAL register. A `SelDst::Fixed` is a register
    ///   the generator chose for a reason this file cannot see.
    /// * **never a register an OUTPUT names.** `Selected::outputs` carries a
    ///   `SelSrc` per component that the BUILDER reads -- no group reads it --
    ///   so a liveness that counted only group operands would delete every
    ///   value the shader actually produces and leave a program that computes
    ///   nothing. That is the one way this pass can be catastrophically
    ///   wrong, and the test named after it is the guard.
    /// * a group that reads its own destination (a dot product accumulates
    ///   into it) is not a reader of itself: `j != i`.
    ///
    /// Iterated to a fixed point, because deleting one group can make the
    /// group that produced its operand dead in turn -- which is exactly what
    /// a dot product's chain does. Bounded by the group count so a bug
    /// cannot hang the compiler.
    fn eliminate_dead(&mut self) -> Result<(), SelectError> {
        let n = self.groups.len();
        if n == 0 {
            return Ok(());
        }
        /* One backward pass over straight-line code (control flow is
         * converted or refused): a register is live between a read and the
         * definition before it. A group whose result nothing reads before
         * the next definition of the same register is dead.
         *
         * This used to ask "does ANY group read this register", which is
         * exact for a value written once and not for a local's home
         * register, written at every `if` that joins it: a read BEFORE a
         * definition kept it alive, so the joins of lanes 1..3 of every
         * scalar local fed each other to the end and SaturationLightness.frag
         * needed 270 temporaries. */
        let live = self.arena.alloc_filled(self.next_vreg as usize, false)?;
        let dead = self.arena.alloc_filled(n, false)?;
        fn mark(live: &mut [bool], v: VReg, on: bool) {
            if let Some(x) = live.get_mut(v.0 as usize) {
                *x = on;
            }
        }
        /* The outputs, the discard flag and alpha-to-one's pair (a blend
         * variant blends that alpha) are read by the builder, after the last
         * group. */
        let a2one = self.alpha_to_one.iter().flat_map(|(x, f)| [*x, *f]);
        let side = self.outputs.as_slice().iter().flat_map(|(_, comps)| comps.iter().flatten().copied());
        for s in side.chain(self.discard).chain(a2one) {
            if let SelSrc::Virtual { v, .. } = s {
                mark(live, v, true);
            }
        }
        /* A register both arms of a predicated `if` write
         * (`one_register_from_both_arms`): the else arm's write is a write
         * where the else arm runs only, so the then arm's write before it
         * is still read after the `if`; its life ends at the then arm's
         * write. Exactly those: a group of an else arm whose register the
         * same `if`'s then arm writes. (A register written twice in one
         * arm -- a dot product's sum, fmul then ffma into it -- is an
         * ordinary rewrite.) */
        let partial = self.arena.alloc_filled(n, false)?;
        {
            let groups = self.groups.as_slice();
            for (t0, g) in groups.iter().enumerate() {
                if g.op != SelOp::Pred(PredArm::Then) {
                    continue;
                }
                let Some((els, end)) = arm_markers(groups, t0) else {
                    return Err(SelectError::Unsupported("a predicated arm's end with no then or else"));
                };
                let (t, e) = (t0 + 1, els + 1);
                for k in e..end {
                    partial[k] |= groups[k].dst.is_some_and(|d| groups[t..e - 1].iter().any(|x| x.dst == Some(d)));
                }
            }
        }
        for i in (0..n).rev() {
            let g = self.groups.as_slice()[i];
            /* The end of a loop: the next iteration reads whatever the body
             * reads, so all of it is live here, whatever comes after. */
            if g.op == SelOp::LoopEnd {
                let body = self.groups.as_slice()[..i].iter().rev().take_while(|x| x.op != SelOp::LoopBegin);
                for s in body.flat_map(|x| x.srcs.iter().flatten()) {
                    if let SelSrc::Virtual { v, .. } = s {
                        mark(live, *v, true);
                    }
                }
            }
            /* A cube sample's third coordinate is an OPERAND of the cube
             * sample right after it, carried in a group of its own only
             * because a group has three sources (`SelOp::SampleZ`). It has
             * no destination, so the rule below would keep it as an effect,
             * and with it the z it reads, after the sample it belongs to
             * was deleted: the chain then found no sample to fold it into
             * and the assembler refused the program (dEQP
             * shaders.random.*, a textureCube whose result nothing reads,
             * native cube on; am62p 2026-09-25). It lives and dies with its
             * sample, as a NIR tex's vec3 coordinate does. */
            if matches!(g.op, SelOp::SampleZ { .. }) {
                let next = self.groups.as_slice().get(i + 1);
                if !matches!(next.map(|x| x.op), Some(SelOp::Sample { cube: true, .. })) {
                    return Err(SelectError::Unsupported("a cube coordinate with no cube sample after it"));
                }
                if dead[i + 1] {
                    dead[i] = true;
                    continue;
                }
            }
            /* A sample's gradients likewise (`SelOp::SampleGrad`, before the
             * cube's z or the array's address when there is one): they die
             * with the sample. */
            if g.op == SelOp::SampleGrad {
                let next = self.groups.as_slice().get(i + 1);
                if !matches!(
                    next.map(|x| x.op),
                    Some(
                        SelOp::SampleGrad
                            | SelOp::SampleZ { .. }
                            | SelOp::SampleAddr
                            | SelOp::Sample { lod: SmpLod::Gradients, .. }
                    )
                ) {
                    return Err(SelectError::Unsupported("gradients with no gradient sample after them"));
                }
                if dead[i + 1] {
                    dead[i] = true;
                    continue;
                }
            }
            /* A 2D array sample's layer address likewise (`SelOp::SampleAddr`,
             * right before its sample): it dies with the sample. */
            if g.op == SelOp::SampleAddr {
                let next = self.groups.as_slice().get(i + 1);
                if !matches!(next.map(|x| x.op), Some(SelOp::Sample { layer: true, .. })) {
                    return Err(SelectError::Unsupported("a layer address with no array sample after it"));
                }
                if dead[i + 1] {
                    dead[i] = true;
                    continue;
                }
            }
            /* A shadow compare's `alphatst` and its `wdf`
             * (`Sel::shadow_compare`) die with the `psel` after them that
             * reads the p0 they set. */
            let next = self.groups.as_slice().get(i + 1).map(|x| x.op);
            let after_test = i.checked_sub(1).map(|k| self.groups.as_slice()[k].op);
            if g.op == SelOp::WaitData && after_test == Some(SelOp::Machine(MachineOp::AlphaTst)) {
                if next != Some(SelOp::Machine(MachineOp::PselOne)) {
                    return Err(SelectError::Unsupported("an alpha test with no p0 select after its wait"));
                }
                if dead[i + 1] {
                    dead[i] = true;
                    continue;
                }
            }
            if g.op == SelOp::Machine(MachineOp::AlphaTst) {
                if next != Some(SelOp::WaitData) {
                    return Err(SelectError::Unsupported("an alpha test with no wait after it"));
                }
                if dead[i + 1] {
                    dead[i] = true;
                    continue;
                }
            }
            /* A block member's `wdf` (`Sel::load_run`, right after its
             * `ld`) dies with the `ld`: nothing writes between them, so
             * the run is live here exactly when it is after the `ld`. */
            if g.op == SelOp::WaitData {
                if let Some(SelGroup { op: op @ SelOp::Ld { .. }, dst: Some(SelDst::Virtual(run)), .. }) =
                    i.checked_sub(1).map(|k| self.groups.as_slice()[k])
                {
                    if !(run.0..run.0 + op.dst_width()).any(|r| live.get(r as usize).copied().unwrap_or(false)) {
                        dead[i] = true;
                        continue;
                    }
                }
            }
            /* The execution mask's groups decide which instances run what
             * follows: effects, whether or not a later one reads the emc
             * they write (the `cndend` closing a branched `if` is read by
             * nothing). */
            if let (SelOp::Machine(m), Some(SelDst::Virtual(v))) = (g.op, g.dst) {
                if m.is_cnd() {
                    mark(live, v, false);
                    for s in g.srcs.iter().flatten() {
                        if let SelSrc::Virtual { v, .. } = s {
                            mark(live, *v, true);
                        }
                    }
                    continue;
                }
            }
            if let Some(SelDst::Virtual(v0)) = g.dst {
                /* A sample defines FOUR registers from its destination
                 * (`SelOp::Sample`); a shader reading only `.w` of a fetch
                 * reads none of lane 0, and judging the group by lane 0
                 * deleted the fetch and left `.w` read from nothing
                 * (8bittextmask_a.frag, caught by the survey). */
                let width = g.op.dst_width();
                let regs = v0.0..v0.0 + width;
                let used = regs.clone().any(|r| live.get(r as usize).copied().unwrap_or(false));
                if !used {
                    dead[i] = true;
                    continue;
                }
                for r in regs.filter(|_| !partial[i]) {
                    mark(live, VReg(r), false);
                }
            }
            /* A group with no result or a fixed one (an index register, an
             * output) is an effect and stays. */
            for s in g.srcs.iter().flatten() {
                if let SelSrc::Virtual { v, .. } = s {
                    mark(live, *v, true);
                }
            }
        }
        /* What is still live at the program's start is read before any
         * group writes it: only a declared input may be. Anything else is a
         * register nothing writes, and the program would read whatever it
         * held -- a lane of a one-lane value a vector read without a splat
         * (faceforward's condition, dEQP constant_expressions.faceforward_
         * vec2..4). Refused, where it used to draw a wrong value.
         *
         * Only without a kept loop: a loop's end marks every read in its
         * body live, dead groups' included, so there the pass over-reports
         * (51 of the Qt lit materials, all refused by allocation anyway) and
         * this check would refuse sound programs. A lane read past its value
         * inside a loop is not caught. */
        let straight = !self.groups.as_slice().iter().any(|g| g.op == SelOp::LoopBegin);
        for (r, _) in live.iter().enumerate().filter(|(_, l)| straight && **l) {
            let declared = self.inputs.as_slice().iter().any(|(_, lanes)| lanes.contains(&Some(VReg(r as u32))));
            if !declared {
                return Err(SelectError::Unsupported("a register read that nothing writes"));
            }
        }
        let gone = dead.iter().filter(|d| **d).count();
        if gone == 0 {
            return Ok(());
        }
        /* Compact in place. There are no branch targets to remap here --
         * control flow is refused in this back end -- so an index into the
         * group list is nobody's fixed reference and dropping the tail is
         * the whole of it. */
        let slice = self.groups.as_mut_slice();
        let mut w = 0;
        for r in 0..n {
            if !dead[r] {
                slice[w] = slice[r];
                w += 1;
            }
        }
        while self.groups.len() > w {
            self.groups.pop();
        }
        Ok(())
    }

    fn result_lanes(&self, id: ir::InstrId) -> u32 {
        u32::from(self.m.comps_of(ir::ValueId(id.0))).clamp(1, LANES)
    }
}

/// The masked cost of an `if` arm, by arm size: what one group of an arm
/// no instance runs costs a frame when it is issued predicated, in
/// microseconds on gl_test 194's AM62P workload (16 full-screen quads at
/// 1024x600, femtovg's fill_color; RESULTS.md at 275bb1519, 2026-10-06). Each
/// row is (the arm's last group, the cost of each group up to it): 194's
/// marginal costs between its N, at the arm sizes those N give (31 groups
/// at N = 0, 31 + N + 2 above: the N fmad and two copies). The first rate,
/// 0.107 ms from N = 0 to 8, stands for the arm's own 31 groups too, which
/// 194 does not separate. Only ratios to [`BRANCH_FIXED_US`] matter, which
/// was measured on the same workload.
const MASKED_US_PER_GROUP: [(usize, u32); 10] = [
    (41, 107),
    (49, 122),
    (57, 162),
    (65, 204),
    (81, 257),
    (97, 307),
    (129, 346),
    (161, 367),
    (225, 378),
    (usize::MAX, 384),
];

/// The masked cost of an arm of `n` groups (`MASKED_US_PER_GROUP`).
pub fn masked_cost_us(n: usize) -> u32 {
    let (mut cost, mut from) = (0u32, 0usize);
    for &(to, rate) in &MASKED_US_PER_GROUP {
        if n <= from {
            break;
        }
        cost = cost.saturating_add((n.min(to) - from) as u32 * rate);
        from = to;
    }
    cost
}

/// What a branched `if` costs a frame over the same `if` predicated, before
/// what it saves: the six control groups and the branch taken (gl_test 195
/// on the AM62P, 2026-10-06, N = 0, fill_color.nodiscard's 31-group then
/// arm and 23-group else arm, 3D busy per frame):
///
/// - arm off (radius 0): branch - predicate = 55338 - 54563 = 775 us, and
///   the branch no longer issues the 31 masked groups, 31 x 107 = 3317 us:
///   fixed cost 4092 us;
/// - arm taken (radius 4): 61921 - 59046 = 2875 us, plus the 23 masked
///   groups of the else arm, 23 x 107 = 2461 us: 5336 us.
///
/// The larger, so that the rule never loses whichever arm runs. An executed
/// group costs about 786 us on the same workload (radius 4, predicated,
/// N = 0 to 8 adds 10 executed groups: (66907 - 59046) / 10), so this is
/// about 6.8 executed groups (5.2 with the arm off).
pub const BRANCH_FIXED_US: u32 = 5336;

/// May the default branch an `if` whose arms are `then_groups` and
/// `else_groups` groups long? Only when skipping EITHER arm saves more than
/// the branch costs: which arm a uniform `if` skips is not known when the
/// shader compiles, and this rule never loses to predication whichever it
/// is. It is crossed at 49 groups an arm (48 x the rates: 5240 us, 49:
/// 5362 us).
pub fn branch_pays(then_groups: usize, else_groups: usize) -> bool {
    masked_cost_us(then_groups) > BRANCH_FIXED_US && masked_cost_us(else_groups) > BRANCH_FIXED_US
}

/// The default's choice for every branched `if` of `sel` (`if_convert`
/// builds the branched form under `IfLowering::Default`), once its arms are
/// final: run after `prepare`, whose copies, moves and fusions change the
/// arms' group counts, and before allocation. An `if` where
/// [`branch_pays`] says no loses its mask groups (`cndst`, `cndef`,
/// `cndend`), which leaves exactly the predicated form; the mask's set-up
/// moves to where its first remaining user wants it, or goes. `IfLowering::Branch` keeps every
/// branched `if`, and `IfLowering::Predicate` built none.
pub fn choose_if_lowering<'a>(sel: Selected<'a>, arena: &'a Arena<'a>) -> Result<Selected<'a>, SelectError> {
    if crate::shaderc::compile_if_lowering() != crate::shaderc::IfLowering::Default {
        return Ok(sel);
    }
    let g = sel.groups;
    if !g.iter().any(|x| x.op == SelOp::Machine(MachineOp::CndIf)) {
        return Ok(sel);
    }
    let mut gone_v = filled_vec(arena, g.len(), false)?;
    /* A `CndIfMasked` `if` keeps its mask: its arms are not ones the
     * predicated form can carry. */
    for i in (0..g.len()).filter(|&i| g[i].op == SelOp::Machine(MachineOp::CndIf)) {
        let Some((els, end)) = arm_markers(g, i + 1) else {
            return Err(SelectError::Unsupported("a branched `if` with no else marker or end"));
        };
        let cndef = g[els + 1].op == SelOp::Machine(MachineOp::CndElse);
        /* CndIf, Pred(Then), the then arm, Pred(Else), [CndElse], the
         * else arm, Pred(End), CndIfEnd */
        let then_groups = els - i - 2;
        let else_groups = end - els - 1 - usize::from(cndef);
        if branch_pays(then_groups, else_groups) {
            continue;
        }
        if g.get(end + 1).map(|x| x.op) != Some(SelOp::Machine(MachineOp::CndIfEnd)) {
            return Err(SelectError::Unsupported("a branched `if` with no `cndend` after its end"));
        }
        let d = gone_v.as_mut_slice();
        d[i] = true;
        d[end + 1] = true;
        if cndef {
            d[els + 1] = true;
        }
    }
    let d = gone_v.as_slice();
    /* The mask's set-up goes where selection would have put it for the
     * first group still using it -- right before a loop's `cndst 2`, or
     * before a kept `if`'s test -- or nowhere when none is left, so a
     * program whose `if`s all stay predicated is the one
     * `IfLowering::Predicate` builds. */
    let init = g.iter().position(|x| x.op == SelOp::Machine(MachineOp::CndInit));
    let first_user =
        (0..g.len()).find(|&k| !d[k] && matches!(g[k].op, SelOp::Machine(m) if m.is_cnd() && m != MachineOp::CndInit));
    let init_at = first_user.map(|k| {
        if matches!(g[k].op, SelOp::Machine(MachineOp::CndIf | MachineOp::CndIfMasked)) {
            k - 1
        } else {
            k
        }
    });
    let mut out: AVec<'a, SelGroup> = AVec::with_capacity(arena, g.len())?;
    for (k, (x, gone)) in g.iter().zip(d).enumerate() {
        if let (Some(i), Some(at)) = (init, init_at) {
            if k == at {
                out.push(arena, g[i])?;
            }
        }
        if !*gone && Some(k) != init {
            out.push(arena, *x)?;
        }
    }
    Ok(Selected { groups: out.into_slice(), ..sel })
}

/// An `if` whose arms cannot be predicated runs under the execution mask
/// only when its two arms together are longer than this many IR
/// instructions, each at least one group: the branch's fixed cost is about
/// 6.8 executed groups ([`BRANCH_FIXED_US`]), and the flattened form it
/// replaces runs every group of both arms. Past it the mask cannot lose.
pub const MASK_MIN_INSTRS: usize = 7;

#[cfg(feature = "host-test")]
std::thread_local! {
    /// `if`s selection put under the execution mask (`if_convert`'s masked
    /// form) on this thread: the host survey counts them apart.
    static MASKED_IFS: core::cell::Cell<u32> = const { core::cell::Cell::new(0) };
}

/// Host tests: the masked `if`s selected on this thread since the last call.
#[cfg(feature = "host-test")]
pub fn take_masked_ifs() -> u32 {
    MASKED_IFS.with(|c| c.replace(0))
}

/// The else and end markers of the `if` whose then marker is at `then_at`,
/// matched by depth: a nested `if`'s markers inside either arm are skipped.
/// Every `if` selection emits has all three markers.
pub(crate) fn arm_markers(g: &[SelGroup], then_at: usize) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut els = None;
    for (k, x) in g.iter().enumerate().skip(then_at + 1) {
        match x.op {
            SelOp::Pred(PredArm::Then) => depth += 1,
            SelOp::Pred(PredArm::Else) if depth == 0 => els = Some(k),
            SelOp::Pred(PredArm::End) if depth == 0 => return els.map(|e| (e, k)),
            SelOp::Pred(PredArm::End) => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Take group `i` out of `groups`, keeping the order of the rest.
fn vec_remove(groups: &mut AVec<'_, SelGroup>, i: usize) {
    groups.as_mut_slice().copy_within(i + 1.., i);
    groups.pop();
}

/// A source read through an outer swizzle: lane *i* of the result takes the
/// inner source's `swizzle[outer[i]]`.
fn swizzle_through(inner: ir::Src, outer: [u8; 4]) -> ir::Src {
    let mut sw = [0u8; 4];
    for (i, o) in outer.iter().enumerate() {
        sw[i] = inner.swizzle[*o as usize % 4];
    }
    ir::Src { val: inner.val, swizzle: sw }
}

/// How many terms a dot product sums.
fn terms(o: ir::AluOp) -> u32 {
    match o {
        ir::AluOp::Fdot2 => 2,
        ir::AluOp::Fdot3 => 3,
        _ => 4,
    }
}

/// Which division [`Sel::const_divide`] builds.
#[derive(Clone, Copy)]
enum ConstDiv {
    Udiv,
    Umod,
    Idiv,
    Irem,
}

/// The selection as the shared division forms' emitter
/// (`online::idiv_const`): 32-bit values, the shortest forms, `umul_high`
/// as the one multiply-high (no `imul_high`, no `uadd_sat`). A boolean is
/// all ones, so `b2i` is a mask of bit 0.
struct UscDivide<'s, 'a>(&'s mut Sel<'a>);

impl idiv_const::Emit for UscDivide<'_, '_> {
    type V = SelSrc;
    type E = SelectError;

    fn bits(&self, _: SelSrc) -> u32 {
        32
    }

    fn imm(&mut self, _: u32, v: u64) -> Result<SelSrc, SelectError> {
        Ok(SelSrc::Imm(v as u32))
    }

    fn op(&mut self, op: idiv_const::Op, s: &[SelSrc]) -> Result<SelSrc, SelectError> {
        use idiv_const::Op as D;
        use ir::AluOp as A;
        let srcs = [s.first().copied(), s.get(1).copied(), s.get(2).copied()];
        let (sel, ty) = match op {
            D::Ushr => (SelOp::Machine(MachineOp::Ushr), OpType::U32),
            D::Iabs => (SelOp::Machine(MachineOp::Iabs), OpType::U32),
            D::Uge => (SelOp::Machine(MachineOp::Uge), OpType::U32),
            D::UmulHigh => (SelOp::Machine(MachineOp::UmulHi), OpType::U32),
            D::Isub => {
                let n = self.0.fresh_typed(SelOp::Alu(A::Ineg), OpType::S32, [srcs[1], None, None])?;
                return self.0.fresh_typed(SelOp::Alu(A::Iadd), OpType::S32, [srcs[0], Some(n), None]);
            }
            D::B2i(_) => {
                return self.0.fresh_typed(SelOp::Alu(A::Iand), OpType::U32, [srcs[0], Some(SelSrc::Imm(1)), None])
            }
            D::Ishr => (SelOp::Alu(A::Ishr), op_type(A::Ishr)),
            D::Ishl => (SelOp::Alu(A::Ishl), op_type(A::Ishl)),
            D::Iand => (SelOp::Alu(A::Iand), op_type(A::Iand)),
            D::Ior => (SelOp::Alu(A::Ior), op_type(A::Ior)),
            D::Iadd => (SelOp::Alu(A::Iadd), op_type(A::Iadd)),
            D::Ineg => (SelOp::Alu(A::Ineg), op_type(A::Ineg)),
            D::Inot => (SelOp::Alu(A::Inot), op_type(A::Inot)),
            D::Imul => (SelOp::Alu(A::Imul), op_type(A::Imul)),
            D::Ieq => (SelOp::Alu(A::Ieq), op_type(A::Ieq)),
            D::Ilt => (SelOp::Alu(A::Ilt), op_type(A::Ilt)),
            D::Ult => (SelOp::Alu(A::Ult), op_type(A::Ult)),
            D::Bcsel => (SelOp::Alu(A::Bcsel), op_type(A::Bcsel)),
            D::Ige | D::UaddSat | D::ImulHigh => {
                return Err(SelectError::Unsupported("a division form this machine has no operation for"))
            }
        };
        self.0.fresh_typed(sel, ty, srcs)
    }

    fn mesa(&self) -> bool {
        false
    }

    fn has(&self, op: idiv_const::Op) -> bool {
        op == idiv_const::Op::UmulHigh
    }
}

/// The `tst_type` an operation's operands are read as.
///
/// Float unless the operation is about integers or booleans. The USC spells
/// this in three bits with seven values and NOT the GC7000's eight, which is
/// why the two machines' `OpType` are two types.
fn op_type(o: ir::AluOp) -> OpType {
    use ir::AluOp::*;
    match o {
        Iadd | Imul | Idiv | Imod | Ineg | Ishl | Ishr | Ilt | Ile | Ieq | Ine | F2i | Imin | Imax => OpType::S32,
        Iand | Ior | Ixor | Bnot | Bany | Ball | B2f | B2i | Bcsel | I2b => OpType::U32,
        Udiv | Umod | Ushr | Ult | Ule | Umin | Umax | Inot | F2u => OpType::U32,
        _ => OpType::F32,
    }
}

/// Refuse a program whose back edge could be driven by anything but its
/// loop's own counter.
///
/// The builder emits `br if(p0)` for a [`SelOp::LoopEnd`] and nothing else,
/// and a plain branch is only sound when every instance takes it or none
/// does: pco's `cnd*` execution-mask machinery exists for the divergent
/// case, and this path does not use it. So p0 at the back edge must come
/// from a value the same in every instance -- the loop's counter -- and this
/// checks the exact shape [`Sel::loop_`] emits, so that a later change that
/// breaks it fails here, by name, before a board sees it:
///
/// ```text
///   c = 0                   before the LoopBegin; c written nowhere else
///   LoopBegin               (no second one before the end)
///   ...
///   c = c + 1               Iadd(c, Imm 1)
///   b = (N <= c)            Ile(Imm N, c), N a constant; b written once
///   LoopTest b
///   LoopEnd
/// ```
fn verify_loops(groups: &[SelGroup]) -> Result<(), SelectError> {
    const WHY: &str = "a back edge not driven by its loop's counter alone";
    let bad = || SelectError::Unsupported(WHY);
    let plain = |s: Option<SelSrc>| match s {
        Some(SelSrc::Virtual { v, mods }) if mods == Mods::default() => Some(v),
        _ => None,
    };
    let writes = |v: VReg| groups.iter().filter(|g| g.dst == Some(SelDst::Virtual(v))).count();
    /* The open loops' tops, innermost last: a kept loop may sit inside
     * another (as many as the assembler's and the allocator's stacks). */
    let mut open: [usize; 4] = [0; 4];
    let mut depth = 0usize;
    for (i, g) in groups.iter().enumerate() {
        match g.op {
            SelOp::LoopBegin => {
                *open.get_mut(depth).ok_or(SelectError::Unsupported("loops kept as loops nested too deeply"))? = i;
                depth += 1;
            }
            SelOp::LoopEnd => {
                depth = depth.checked_sub(1).ok_or_else(bad)?;
                let top = open[depth];
                /* Under the execution mask the test is followed by the
                 * instances' leaving and the loop's end (`cndsm`, `cndlt`),
                 * both on the one emc, which then drives the back edge. */
                let mut end = i;
                if let [.., leave, lt] = groups[..i] {
                    let masked = leave.op == SelOp::Machine(MachineOp::CndLeave)
                        && lt.op == SelOp::Machine(MachineOp::CndLoopEnd);
                    if masked {
                        let emc = plain(leave.srcs[0]).ok_or_else(bad)?;
                        let on_emc =
                            |x: &SelGroup| plain(x.srcs[0]) == Some(emc) && x.dst == Some(SelDst::Virtual(emc));
                        if !on_emc(&leave) || !on_emc(&lt) {
                            return Err(bad());
                        }
                        end = i - 2;
                    }
                }
                let [.., before_cmp, cmp_or_inc, or_or_cmp, test] = groups[..end] else { return Err(bad()) };
                let b = plain(test.srcs[0]).filter(|_| test.op == SelOp::Machine(MachineOp::LoopTest));
                let b = b.ok_or_else(bad)?;
                /* Two shapes: the counter's compare alone, or (a loop counted
                 * at run time, unroll::UNIFORM_LOOP_CAP) that compare or-ed
                 * with the loop's break flag -- a flag whose every write the
                 * unroller found uniform (`uniform_exits.rs`), so
                 * the or is the same in every instance too. */
                let (inc, cmp) = if or_or_cmp.op == SelOp::Alu(ir::AluOp::Ior) {
                    let e = or_or_cmp.dst == Some(SelDst::Virtual(b)) && writes(b) == 1;
                    let from_cmp =
                        plain(or_or_cmp.srcs[0]).zip(cmp_or_inc.dst).is_some_and(|(x, d)| d == SelDst::Virtual(x));
                    if !e || !from_cmp || plain(or_or_cmp.srcs[1]).is_none() {
                        return Err(bad());
                    }
                    (before_cmp, cmp_or_inc)
                } else {
                    (cmp_or_inc, or_or_cmp)
                };
                let Some(SelDst::Virtual(bc)) = cmp.dst else { return Err(bad()) };
                if cmp.op != SelOp::Alu(ir::AluOp::Ile) || writes(bc) != 1 {
                    return Err(bad());
                }
                if or_or_cmp.op != SelOp::Alu(ir::AluOp::Ior) && bc != b {
                    return Err(bad());
                }
                let (Some(SelSrc::Imm(_)), Some(c)) = (cmp.srcs[0], plain(cmp.srcs[1])) else { return Err(bad()) };
                let counts = inc.op == SelOp::Alu(ir::AluOp::Iadd)
                    && inc.dst == Some(SelDst::Virtual(c))
                    && plain(inc.srcs[0]) == Some(c)
                    && inc.srcs[1] == Some(SelSrc::Imm(1));
                /* Its only other write: zero, before the loop. */
                let init = groups[..top].iter().rposition(|x| x.dst == Some(SelDst::Virtual(c)));
                let zeroed =
                    init.is_some_and(|k| groups[k].op == SelOp::Copy && groups[k].srcs[0] == Some(SelSrc::Imm(0)));
                if !counts || !zeroed || writes(c) != 2 {
                    return Err(bad());
                }
            }
            /* A test sets p0 for the back edge, the masked leave, or an
             * `if`'s arms, predicated or entered under the mask
             * (`if_convert`); the loop's own test
             * right before its back edge sets p0 again after any `if`. */
            SelOp::Machine(MachineOp::LoopTest)
                if !matches!(
                    groups.get(i + 1).map(|x| x.op),
                    Some(
                        SelOp::LoopEnd
                            | SelOp::Machine(MachineOp::CndLeave | MachineOp::CndIf | MachineOp::CndIfMasked)
                            | SelOp::Pred(PredArm::Then)
                    )
                ) =>
            {
                return Err(bad());
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(bad());
    }
    Ok(())
}

/// Select USC groups for `m`.
/// `n` copies of `v`, in a vector the caller can give back to the arena with
/// [`AVec::release`] (a slice from `alloc_filled` cannot be).
fn filled_vec<'a, T: Copy>(a: &Arena<'a>, n: usize, v: T) -> Result<AVec<'a, T>, ArenaError> {
    let mut x = AVec::with_capacity(a, n)?;
    for _ in 0..n {
        x.push(a, v)?;
    }
    Ok(x)
}

pub fn select<'a>(m: &'a ir::Module<'a>, arena: &'a Arena<'a>) -> Result<Selected<'a>, SelectError> {
    select_in(m, arena, None)
}

/// [`select`] with the stage's block members read with `ld` from the
/// address pair `layout` places ([`SharedLayout`]); `None` is [`select`].
pub fn select_in<'a>(
    m: &'a ir::Module<'a>,
    arena: &'a Arena<'a>,
    layout: Option<SharedLayout<'a>>,
) -> Result<Selected<'a>, SelectError> {
    select_with(m, arena, layout, false)
}

/// [`select_in`] for a fragment shader whose colour goes to an unsigned
/// normalised target, which keeps no sign of a zero
/// ([`Sel::fold_zero_sums`]).
pub fn select_unorm<'a>(
    m: &'a ir::Module<'a>,
    arena: &'a Arena<'a>,
    layout: Option<SharedLayout<'a>>,
) -> Result<Selected<'a>, SelectError> {
    select_with(m, arena, layout, true)
}

fn select_with<'a>(
    m: &'a ir::Module<'a>,
    arena: &'a Arena<'a>,
    layout: Option<SharedLayout<'a>>,
    unorm_colour: bool,
) -> Result<Selected<'a>, SelectError> {
    if m.stage != SHC_STAGE_VERTEX && m.stage != SHC_STAGE_FRAGMENT {
        return Err(SelectError::Unsupported("a stage that is neither vertex nor fragment"));
    }
    /* The vertex-input registers, from the module as it was given: the
     * record places the attributes the SOURCE module reads (chain.rs,
     * `abi::attribs_placed`, `abi::vs_id_regs`) and the vertex fetch follows
     * the record. The unroller below resolves an `if` on a constant and
     * drops the arm not taken with its loads, so placed over what it
     * leaves, an attribute read only there took no registers here and every
     * attribute after it was read that many registers early. */
    let attribs_read = super::abi::attribs_placed(m).unwrap_or(0);
    let id_regs = super::abi::vs_id_regs(m);
    /* Loops first: expanded into their iterations (`unroll.rs`), so
     * nothing below meets one. Here alone a uniform array read at an index
     * that is then known is a direct read: the V3D keeps its own rules. */
    let (m, trips) = match super::unroll::unroll_with(m, arena, super::unroll::Rules::KnownIndex) {
        Ok(Some(u)) => (u.module, u.trips),
        Ok(None) => (m, &[][..]),
        Err(e) => return Err(SelectError::Unsupported(e.message())),
    };
    /* The slots each kept loop must carry: those live at its head, the exit
     * flag `loop_` tests at the back edge counted as a read there. */
    let live = crate::shaderc::online::local_live::analyse(m, arena, |first| {
        trips.iter().find(|t| t.first == first).and_then(|t| t.exit)
    })?;
    let locals_in = arena.alloc_filled(Sel::slots(m) as usize * LANES as usize, VReg(0))?;
    for (i, e) in locals_in.iter_mut().enumerate() {
        *e = Sel::local_home(m, i as u32 / LANES, i as u32 % LANES);
    }
    /* After the values, the slots and the varyings: scratch this file invents
     * for an `if`'s arms starts where those end. */
    let next_vreg = (m.instrs.len() as u32 + Sel::slots(m) + m.inputs.len() as u32) * LANES;
    let loaded = arena.alloc_filled(m.instrs.len() * LANES as usize, UNLOADED)?;
    let mut s = Sel {
        m,
        attribs_read,
        id_regs,
        arena,
        live,
        locals_in,
        loaded,
        next_vreg,
        tex_dst: None,
        flat_arms: [FlatArm { cond: SelSrc::Imm(0), then: false, active: None }; MAX_FLAT_ARMS],
        flat_depth: 0,
        guards: [None; GUARD_CACHE],
        guards_next: 0,
        groups: AVec::new(),
        inputs: AVec::new(),
        outputs: AVec::new(),
        discard: None,
        alpha_to_one: None,
        trips,
        frag_coord: [None; 2],
        point_coord: [None; 2],
        emc: None,
        front_facing: None,
        frag_zw: [None; 2],
        loop_depth: 0,
        mask_depth: 0,
        grad_w: None,
        grad_cache: [None; 4],
        layout,
        unorm_colour,
    };
    s.declare_inputs()?;
    s.frag_coord_prologue()?;
    s.front_face_prologue()?;
    s.nodes(m.body)?;
    s.discard_epilogue()?;
    s.zero_unwritten_locals()?;
    s.fold_constants()?;
    s.forward_copies()?;
    s.merge_nested_selects()?;
    s.eliminate_dead()?;
    s.drop_idle_masks();
    s.prune_frag_zw();
    verify_loops(s.groups.as_slice())?;
    /* Unchanged by the deletion: `vregs` is the bound the allocator sizes its
     * map from, not a count of what survives, and a register that no longer
     * has a definition simply never appears. */
    let vregs = s.next_vreg;
    Ok(Selected {
        groups: s.groups.into_slice(),
        vregs,
        inputs: s.inputs.into_slice(),
        outputs: s.outputs.into_slice(),
        discard: s.discard,
        alpha_to_one: s.alpha_to_one,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaderc::online::store;

    /// `text`'s fragment shader lowered as the PowerVR's front end lowers it:
    /// with its matrix-product order ([`super::super::MAT_TIMES_VEC_ORDER`]),
    /// not the build's GPU's. A Mali build sums `m * v` in Mesa's order
    /// (`ir::MatOrder::MesaGlsl`), which gives this selector other groups
    /// than the PowerVR gets.
    fn pvr_ir<'a>(
        a: &crate::shaderc::online::arena::Arena<'a>,
        text: &'a str,
    ) -> crate::shaderc::online::lower::Lowered<'a> {
        use crate::shaderc::online::{lower, sema::Stage};
        lower::compile_to_ir_ordered(a, Stage::Fragment, text, super::super::MAT_TIMES_VEC_ORDER)
            .map_err(|e| e.msg)
            .unwrap()
    }

    /// A loop that leaves on data that may differ between instances (a
    /// varying) is one body between a `LoopBegin` and a back edge driven by
    /// its counter alone, and `verify_loops` refuses every way the back edge
    /// could come to depend on anything else. With a uniform bound instead,
    /// the back edge also reads the loop's break flag (unroll.rs: a counted
    /// loop leaves early on a uniform break), `leave = (7 <= c) | flag`, and
    /// `verify_loops` takes that.
    /// The groups `src`'s fragment shader selects to.
    /// A look-up in a flattened `if` arm reaches the TPU with its level or
    /// bias selected through the arm's condition, and its
    /// coordinates too where the arm computes the level or the sampler is a
    /// cube: `Sel::guard_sample`. Without it the arm's level is whatever its
    /// arithmetic made of the other path (Qt's prefilter: NaN,
    /// docs/notes/pvr-prefilter-stall.md). Every sampler kind and level form
    /// selection takes, in a then arm, an else arm and a nested arm; the
    /// controls (the same look-up outside any `if`, an implicit level's
    /// coordinates, a constant level's, an input read as it is) are not
    /// guarded.
    #[test]
    #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn a_sample_in_a_flattened_arm_is_guarded_by_the_arms_condition() {
        let src = |body: &str| {
            std::format!(
                "#version 300 es
precision highp float;
uniform sampler2D s;
uniform highp samplerCube sc;
uniform highp sampler2DArray sa;
uniform highp sampler3D s3;
uniform float k;
in vec2 uv;
in vec3 dir;
out vec4 colour;
void main() {{ colour = vec4(0.0); {body} }}
"
            )
        };
        let def = |gs: &[SelGroup], x: SelSrc| match x {
            SelSrc::Virtual { v, .. } => gs.iter().find(|g| g.dst == Some(SelDst::Virtual(v))).copied(),
            _ => None,
        };
        /* `x` is bcsel(active, _, safe), or bcsel(inactive, safe, _) */
        let guarded = |gs: &[SelGroup], x: Option<SelSrc>, safe: f32| {
            let safe = Some(SelSrc::Imm(safe.to_bits()));
            x.and_then(|x| def(gs, x))
                .is_some_and(|g| g.op == SelOp::Alu(ir::AluOp::Bcsel) && (g.srcs[2] == safe || g.srcs[1] == safe))
        };
        let samples = |gs: &[SelGroup]| {
            gs.iter()
                .enumerate()
                .filter(|(_, g)| matches!(g.op, SelOp::Sample { .. }))
                .map(|(i, g)| (i, *g))
                .collect::<std::vec::Vec<_>>()
        };
        /* a 2D array or 3D look-up needs the hidden layer count the front
         * end declares only for the PowerVR (reflect.rs, `pvr_layers_`) */
        let stacked = |look: &str| look.contains("(sa,") || look.contains("(s3,");
        let built = |look: &str| cfg!(feature = "gpu-powervr") || !stacked(look);
        let arms = [
            ("if (k > 0.5) { colour = ", "; }"),
            ("if (k > 0.5) { colour = vec4(1.0); } else { colour = ", "; }"),
            ("if (k > 0.5) { if (k < 0.9) { colour = ", "; } }"),
        ];
        /* the arm computes the level: level and coordinates guarded */
        let explicit = [
            ("textureLod(s, uv * k, log2(k))", (0.0f32, 0.0f32), false),
            ("textureLod(sc, dir * k, log2(k))", (1.0, 0.0), true),
            ("textureLod(sa, vec3(uv * k, 1.0), log2(k))", (0.0, 0.0), false),
            /* a texel's centre, as every fetch samples */
            ("texelFetch(s, ivec2(uv * k), int(k))", (0.5, 0.5), false),
            ("textureProjLod(s, vec3(uv, k), log2(k))", (0.0, 0.0), false),
        ];
        for (open, close) in arms {
            for (look, (x_safe, y_safe), cube) in explicit.into_iter().filter(|(l, _, _)| built(l)) {
                let gs = selected_fs(&src(&std::format!("{open}{look}{close}")));
                let all = samples(&gs);
                assert!(!all.is_empty(), "{look}: no sample");
                for (i, g) in all {
                    assert!(matches!(g.op, SelOp::Sample { lod: SmpLod::Replace, .. }), "{look}: {g:?}");
                    assert!(guarded(&gs, g.srcs[2], 0.0), "{open}{look}: the level is not guarded: {g:?}");
                    assert!(
                        guarded(&gs, g.srcs[0], x_safe) && guarded(&gs, g.srcs[1], y_safe),
                        "{open}{look}: the coordinates are not guarded: {g:?}"
                    );
                    if cube {
                        let z = gs[i - 1];
                        assert!(
                            matches!(z.op, SelOp::SampleZ { .. }) && guarded(&gs, z.srcs[0], 0.0),
                            "{look}: z: {z:?}"
                        );
                    }
                }
                let plain = selected_fs(&src(&std::format!("colour = {look};")));
                for (_, g) in samples(&plain) {
                    assert!(!guarded(&plain, g.srcs[2], 0.0), "{look}: a look-up outside an if is guarded: {g:?}");
                }
            }
        }
        /* a constant level: the coordinates of a 2D, array or 3D look-up
         * are left as they are; a cube's direction is guarded */
        for look in [
            "textureLod(s, uv * k, 0.0)",
            "textureLod(sa, vec3(uv * k, 1.0), 0.0)",
            "textureLod(s3, vec3(uv, k), log2(k))",
        ]
        .into_iter()
        .filter(|l| built(l))
        {
            let gs = selected_fs(&src(&std::format!("if (k > 0.5) {{ colour = {look}; }}")));
            for (_, g) in samples(&gs) {
                assert!(!guarded(&gs, g.srcs[0], 0.0) && !guarded(&gs, g.srcs[1], 0.0), "{look}: {g:?}");
            }
        }
        let gs = selected_fs(&src("if (k > 0.5) { colour = textureLod(sc, dir * k, 0.0); }"));
        let (_, g) = samples(&gs)[0];
        assert!(guarded(&gs, g.srcs[0], 1.0) && guarded(&gs, g.srcs[1], 0.0), "a cube's direction: {g:?}");
        /* a bias: the word guarded, the coordinates (the TPU's own level
         * comes from them across the quad) not */
        let gs = selected_fs(&src("if (k > 0.5) { colour = texture(s, uv * k, log2(k)); }"));
        let (_, g) = samples(&gs)[0];
        assert!(matches!(g.op, SelOp::Sample { lod: SmpLod::Bias, .. }), "{g:?}");
        assert!(guarded(&gs, g.srcs[2], 0.0), "the bias is not guarded: {g:?}");
        assert!(!guarded(&gs, g.srcs[0], 0.0), "an implicit level's coordinate is guarded: {g:?}");
        /* the implicit level: nothing to guard */
        let gs = selected_fs(&src("if (k > 0.5) { colour = texture(s, uv * k); }"));
        let (_, g) = samples(&gs)[0];
        assert!(matches!(g.op, SelOp::Sample { lod: SmpLod::Implicit, .. }), "{g:?}");
        assert!(!guarded(&gs, g.srcs[0], 0.0), "an implicit level's coordinate is guarded: {g:?}");
        /* exact gradients of a varying (`plane_gradients`): the gradients
         * and the direction are made of the varying alone, the same either
         * way, and left */
        let gs = selected_fs(&src("if (k > 0.5) { colour = texture(sc, dir); }"));
        let (i, g) = samples(&gs)[0];
        assert!(matches!(g.op, SelOp::Sample { lod: SmpLod::Gradients, cube: true, .. }), "{g:?}");
        assert!(!guarded(&gs, g.srcs[0], 1.0) && !guarded(&gs, g.srcs[1], 0.0), "an input is guarded: {g:?}");
        assert!(matches!(gs[i - 1].op, SelOp::SampleZ { .. }), "{:?}", gs[i - 1]);
        let grads: std::vec::Vec<_> = gs[..i - 1].iter().rev().take_while(|x| x.op == SelOp::SampleGrad).collect();
        assert_eq!(grads.len(), 3, "the cube's three gradient pairs");
        for x in grads {
            assert!(!guarded(&gs, x.srcs[0], 0.0) && !guarded(&gs, x.srcs[1], 0.0), "a gradient is guarded: {x:?}");
        }
        /* one guarded register for a coordinate an arm's look-ups share */
        let gs = selected_fs(&src(
            "if (k > 0.5) { vec2 p = uv * k; float l = log2(k); colour = textureLod(s, p, l) + textureLod(s, p, l + 1.0); }",
        ));
        let all = samples(&gs);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].1.srcs[0], all[1].1.srcs[0], "the shared coordinate is guarded twice");
        assert!(guarded(&gs, all[0].1.srcs[0], 0.0));
    }

    /// A native 2D-array look-up in a flattened `if` arm keeps its layer
    /// address group ([`SelOp::SampleAddr`]) right before its sample:
    /// `guard_sample` takes it off with the sample's other leading groups and
    /// puts it back, so the groups it makes for the guard come before it.
    /// With native arrays off there is no address group and the look-up is
    /// the stacked one.
    #[test]
    #[cfg(all(feature = "gpu-powervr", not(feature = "report-es2")))]
    fn a_native_array_sample_in_an_arm_keeps_its_address_group() {
        let src = |body: &str| {
            std::format!(
                "#version 300 es
precision highp float;
uniform highp sampler2DArray sa;
uniform float k;
in vec2 uv;
out vec4 colour;
void main() {{ colour = vec4(0.0); {body} }}
"
            )
        };
        let select_with = |text: &str, native: bool| {
            let _l = store::test_lock();
            struct Put(i32, crate::shaderc::IfLowering);
            impl Drop for Put {
                fn drop(&mut self) {
                    crate::shaderc::pvr_set_native_array(self.0);
                    crate::shaderc::set_compile_if_lowering(self.1);
                }
            }
            /* the arms predicated, which is where look-ups are guarded */
            let lowering = crate::shaderc::set_compile_if_lowering(crate::shaderc::IfLowering::Predicate);
            let _put = Put(i32::from(crate::shaderc::native_array_enabled()), lowering);
            crate::shaderc::pvr_set_native_array(i32::from(native));
            let mut out = std::vec::Vec::new();
            store::with_scratch(|a| {
                let text = a.alloc_str(text).unwrap();
                let l = pvr_ir(a, text);
                out = select(&l.module, a).expect("selects").groups.to_vec();
            })
            .unwrap();
            out
        };
        let arms = [
            ("if (k > 0.5) { colour = ", "; }"),
            ("if (k > 0.5) { colour = vec4(1.0); } else { colour = ", "; }"),
            ("if (k > 0.5) { if (k < 0.9) { colour = ", "; } }"),
        ];
        for (open, close) in arms {
            for look in ["textureLod(sa, vec3(uv * k, 1.0), log2(k))", "texture(sa, vec3(uv * k, 1.0))"] {
                let text = src(&std::format!("{open}{look}{close}"));
                let on = select_with(&text, true);
                let smp: std::vec::Vec<usize> =
                    (0..on.len()).filter(|&i| matches!(on[i].op, SelOp::Sample { layer: true, .. })).collect();
                assert!(!smp.is_empty(), "{open}{look}: no layer sample");
                for i in smp {
                    assert!(
                        i > 0 && on[i - 1].op == SelOp::SampleAddr,
                        "{open}{look}: the address is apart from {:?}",
                        on[i]
                    );
                }
                let off = select_with(&text, false);
                assert!(
                    !off.iter().any(|g| g.op == SelOp::SampleAddr),
                    "{open}{look}: an address with native arrays off"
                );
                assert!(
                    off.iter().any(|g| matches!(g.op, SelOp::Sample { layer: false, .. })),
                    "{open}{look}: stacked look-up missing"
                );
            }
        }
    }

    /// Selection's program for a fragment shader, its `if`s predicated
    /// (under the default, selection builds the branched form and
    /// `choose_if_lowering` decides after `prepare`).
    fn selected_fs(src: &str) -> std::vec::Vec<SelGroup> {
        selected_fs_with(src, crate::shaderc::IfLowering::Predicate)
    }

    /// [`selected_fs`] with an `if` lowering asked for (put back after,
    /// under the lock every compile here takes).
    fn selected_fs_with(src: &str, lowering: crate::shaderc::IfLowering) -> std::vec::Vec<SelGroup> {
        let _l = store::test_lock();
        struct Put(crate::shaderc::IfLowering);
        impl Drop for Put {
            fn drop(&mut self) {
                crate::shaderc::set_compile_if_lowering(self.0);
            }
        }
        let _put = Put(crate::shaderc::set_compile_if_lowering(lowering));
        let mut out = std::vec::Vec::new();
        store::with_scratch(|a| {
            let text = a.alloc_str(src).unwrap();
            let l = pvr_ir(a, text);
            out = select(&l.module, a).expect("selects").groups.to_vec();
        })
        .unwrap();
        out
    }

    /// `x * 1.0` is x: a matrix times a vector with a 1.0 lane keeps the
    /// products of the other lanes and reads that column as it is
    /// (fill_color's `scissorMat * vec3(p, 1.0)`; gl_test 189), and a
    /// negated column lane reaches its reader as the modifier. A lane that
    /// is not 1.0 keeps its product.
    #[test]
    fn a_product_by_one_is_read_as_its_other_operand() {
        let fs = |v: &str| {
            selected_fs(&format!(
                "precision highp float; uniform vec3 a, b, c; void main() {{ \
                 gl_FragColor = vec4(mat3(a, b, -c) * vec3({v}), 1.0); }}"
            ))
        };
        let count = |g: &[SelGroup], op: ir::AluOp| g.iter().filter(|x| x.op == SelOp::Alu(op)).count();
        let (with_one, without) = (fs("0.5, 0.25, 1.0"), fs("0.5, 0.25, 2.0"));
        /* 2.0: a product per row, then two fused products on it */
        assert_eq!((count(&without, ir::AluOp::Fmul), count(&without, ir::AluOp::Ffma)), (3, 6), "{without:?}");
        /* 1.0: the column is the first fused product's addend, as pco's */
        assert_eq!((count(&with_one, ir::AluOp::Fmul), count(&with_one, ir::AluOp::Ffma)), (0, 6), "{with_one:?}");
        let negated_addend = |x: &&SelGroup| {
            x.op == SelOp::Alu(ir::AluOp::Ffma)
                && matches!(x.srcs[2], Some(SelSrc::Fixed { bank: Bank::Shared, mods, .. }) if mods.neg)
        };
        assert_eq!(with_one.iter().filter(negated_addend).count(), 3, "-c read as the addends: {with_one:?}");
    }

    /// What the builder reads after the last group -- the outputs, the
    /// discard flag and alpha-to-one's alpha and flag -- keeps its
    /// definition. With a constant colour, alpha-to-one's alpha is the copy
    /// of 1.0 whose group readers `forward_copies` sends to the immediate:
    /// nothing but the builder reads it then, and stencil.frag's blend
    /// variants blended an undefined alpha (`tests/usc_limits.rs`, 14 of
    /// them against pco) until `eliminate_dead` counted the pair.
    #[test]
    fn the_values_the_builder_reads_keep_their_definitions() {
        /* through a local, as stencil.frag's `result`: the local's copy */
        let src = "precision mediump float; uniform float u; void main() { \
                   vec4 r; if (u < 0.5) discard; r = vec4(1.0); gl_FragColor = r; }";
        let _l = store::test_lock();
        store::with_scratch(|a| {
            let text = a.alloc_str(src).unwrap();
            let l = pvr_ir(a, text);
            let s = select(&l.module, a).expect("selects");
            let defined = |x: SelSrc| match x {
                SelSrc::Virtual { v, .. } => s.groups.iter().any(|g| g.dst == Some(SelDst::Virtual(v))),
                _ => true,
            };
            let (alpha, flag) = s.alpha_to_one.expect("a shader that discards has alpha-to-one's pair");
            assert!(defined(alpha), "alpha-to-one's alpha {alpha:?} has no group: {:?}", s.groups);
            assert!(defined(flag), "alpha-to-one's flag {flag:?} has no group");
            assert!(defined(s.discard.expect("discards")), "the discard flag has no group");
            for c in s.outputs.iter().flat_map(|(_, c)| c.iter().flatten()) {
                assert!(defined(*c), "an output {c:?} has no group");
            }
        })
        .unwrap();
    }

    /// An `if` on a uniform whose arms are arithmetic runs predicated, as
    /// pco runs it (pco_cf.c lower_if_pred_exec): the condition's tstz.p0,
    /// the then arm, the else arm, the end, and only then the joins: the
    /// selects on the same condition, one per component that differs. The
    /// arms hold arithmetic only. (gl_test 186/187: the table's predicated
    /// arms were the whole of the fill_color gap.)
    #[test]
    fn a_uniform_if_with_arithmetic_arms_runs_them_predicated() {
        let g = selected_fs(
            "precision mediump float; uniform vec4 u; void main() { vec4 c; \
             if (u.x > 0.0) { c = u * 2.0; } else { c = u + 1.0; } gl_FragColor = c; }",
        );
        let at = |m: PredArm| g.iter().position(|x| x.op == SelOp::Pred(m)).expect("the marker");
        let (then_, else_, end) = (at(PredArm::Then), at(PredArm::Else), at(PredArm::End));
        assert!(then_ < else_ && else_ < end, "in order: {g:?}");
        assert_eq!(
            g[then_ - 1].op,
            SelOp::Machine(MachineOp::LoopTest),
            "the condition's test right before the then arm"
        );
        for x in g[then_ + 1..else_].iter().chain(&g[else_ + 1..end]) {
            assert!(matches!(x.op, SelOp::Alu(_) | SelOp::Copy), "only arithmetic in an arm: {x:?}");
        }
        assert!(else_ > then_ + 1 && end > else_ + 1, "both arms compute: {g:?}");
        /* Each component of c, computed in both arms, is one register both
         * arms write (pco's form): no select after the end. */
        let joins = g[end + 1..].iter().filter(|x| x.op == SelOp::Alu(ir::AluOp::Bcsel)).count();
        assert_eq!(joins, 0, "no select after the end: {g:?}");
        let dsts = |r: core::ops::Range<usize>| g[r].iter().map(|x| x.dst).collect::<std::vec::Vec<_>>();
        assert_eq!(dsts(then_ + 1..else_), dsts(else_ + 1..end), "the arms write the same registers: {g:?}");
        assert_eq!(g.iter().filter(|x| matches!(x.op, SelOp::Pred(_))).count(), 3, "one `if`");
        /* An arm that leaves c as it was before the `if`: that value is not
         * the arm's to write, so a select per component joins them. */
        let g = selected_fs(
            "precision mediump float; uniform vec4 u; void main() { vec4 c = u + 0.5; \
             if (u.x > 0.0) { c = u * 2.0; } gl_FragColor = c; }",
        );
        let end = g.iter().position(|x| x.op == SelOp::Pred(PredArm::End)).expect("predicated, the end");
        let joins = g[end + 1..].iter().filter(|x| x.op == SelOp::Alu(ir::AluOp::Bcsel)).count();
        assert_eq!(joins, 4, "a select per component, the else side from before the `if`: {g:?}");
        /* An arm whose sum rewrites its own register (a dot product: fmul,
         * then ffma into the same register) beside a value both arms write:
         * that rewrite is not a both-arms write, so nothing is read before
         * it is written (a vertex shader's `scale` was refused so). */
        let g = selected_fs(
            "precision mediump float; uniform vec4 u; void main() { float c; \
             if (u.x > 0.0) { c = u.w * 2.0; } else { c = dot(u.yz, u.yz); } gl_FragColor = vec4(c); }",
        );
        let at = |m: PredArm| g.iter().position(|x| x.op == SelOp::Pred(m)).expect("predicated");
        let (then_, else_, end) = (at(PredArm::Then), at(PredArm::Else), at(PredArm::End));
        let then_dst = g[then_ + 1..else_].last().and_then(|x| x.dst).expect("the then value");
        assert!(g[else_ + 1..end].iter().any(|x| x.dst == Some(then_dst)), "c written by both arms: {g:?}");
        assert_eq!(g[end + 1..].iter().filter(|x| x.op == SelOp::Alu(ir::AluOp::Bcsel)).count(), 0, "{g:?}");
    }

    /// Asked to branch (`IfLowering::Branch`), the same `if` runs its arms
    /// under the execution mask, as pco_cf.c lower_if_cond_exec builds it:
    /// the emc set up right before the test, `cndst` (CndIf) right after
    /// it, the then arm, `cndef` (CndElse) right after the else marker, the
    /// else arm, `cndend` (CndIfEnd) right after the end, all on one emc;
    /// the arms and the joins are the predicated form's. An `if` with no
    /// else arm has no `cndef`; one with no groups in either arm takes no
    /// mask at all; a second `if` reuses the emc. The default selects the
    /// branched form too (`choose_if_lowering` decides after `prepare`);
    /// `Predicate` selects the predicated one.
    #[test]
    fn a_predicable_if_asked_to_branch_runs_its_arms_under_the_mask() {
        use crate::shaderc::IfLowering;
        let both = "precision mediump float; uniform vec4 u; void main() { vec4 c; \
                    if (u.x > 0.0) { c = u * 2.0; } else { c = u + 1.0; } gl_FragColor = c; }";
        let pred = selected_fs_with(both, IfLowering::Predicate);
        let g = selected_fs_with(both, IfLowering::Branch);
        assert_eq!(selected_fs_with(both, IfLowering::Default), g, "the default selects the branched form");
        let at =
            |g: &[SelGroup], op: SelOp| g.iter().position(|x| x.op == op).unwrap_or_else(|| panic!("{op:?}: {g:?}"));
        let m = |op| SelOp::Machine(op);
        let (init, test, enter) =
            (at(&g, m(MachineOp::CndInit)), at(&g, m(MachineOp::LoopTest)), at(&g, m(MachineOp::CndIf)));
        let (then_, else_, end) =
            (at(&g, SelOp::Pred(PredArm::Then)), at(&g, SelOp::Pred(PredArm::Else)), at(&g, SelOp::Pred(PredArm::End)));
        let (ef, leave) = (at(&g, m(MachineOp::CndElse)), at(&g, m(MachineOp::CndIfEnd)));
        assert_eq!([test, enter, then_, ef, leave], [init + 1, init + 2, init + 3, else_ + 1, end + 1], "{g:?}");
        let emc = g[init].dst;
        for i in [enter, ef, leave] {
            assert_eq!(g[i].dst, emc, "one emc: {g:?}");
            assert_eq!(
                g[i].srcs[0],
                emc.map(|d| match d {
                    SelDst::Virtual(v) => SelSrc::Virtual { v, mods: Mods::default() },
                    SelDst::Fixed { .. } => unreachable!(),
                })
            );
        }
        let mask = |x: &SelGroup| matches!(x.op, SelOp::Machine(o) if o.is_cnd());
        /* (the emc takes the first fresh register, so the arms' are one on) */
        let ops = |g: &[SelGroup]| g.iter().filter(|x| !mask(x)).map(|x| x.op).collect::<std::vec::Vec<_>>();
        assert_eq!(ops(&g), ops(&pred), "the predicated program around the mask: {g:?}");
        /* no else arm: no `cndef` */
        let no_else = "precision mediump float; uniform vec4 u; void main() { vec4 c = u + 0.5; \
                       if (u.x > 0.0) { c = u * 2.0; } gl_FragColor = c; }";
        let g = selected_fs_with(no_else, IfLowering::Branch);
        let count = |g: &[SelGroup], op| g.iter().filter(|x| x.op == m(op)).count();
        assert_eq!(
            [MachineOp::CndInit, MachineOp::CndIf, MachineOp::CndElse, MachineOp::CndIfEnd].map(|o| count(&g, o)),
            [1, 1, 0, 1],
            "{g:?}"
        );
        /* no groups in either arm (a select of two values from before it):
         * the predicated form, no mask */
        let empty = "precision mediump float; uniform vec4 u; void main() { vec4 a = u * 2.0; vec4 c; \
                     if (u.x > 0.0) { c = a; } else { c = u; } gl_FragColor = c; }";
        let g = selected_fs_with(empty, IfLowering::Branch);
        assert!(g.iter().any(|x| x.op == SelOp::Pred(PredArm::Then)), "an `if` there: {g:?}");
        assert!(!g.iter().any(mask), "no mask: {g:?}");
        assert_eq!(ops(&g), ops(&selected_fs_with(empty, IfLowering::Predicate)), "nothing to branch past");
        /* two `if`s: one emc, set up once */
        let two = "precision mediump float; uniform vec4 u; void main() { vec4 c = u; \
                   if (u.x > 0.0) { c = u * 2.0; } if (u.y > 0.0) { c = c * 3.0; } gl_FragColor = c; }";
        let g = selected_fs_with(two, IfLowering::Branch);
        assert_eq!(
            [MachineOp::CndInit, MachineOp::CndIf, MachineOp::CndIfEnd].map(|o| count(&g, o)),
            [1, 2, 2],
            "{g:?}"
        );
    }

    /// The default's rule, with gl_test 194/195's constants: the masked
    /// cost by arm size is 194's curve (0.107 ms a group for a small arm,
    /// 0.384 past 225 groups), the branch's fixed cost 5336 us, and the
    /// default branches only when skipping either arm would pay for it: at
    /// 49 groups an arm and up (fill_color's 31 and 23 stay predicated, and
    /// so does an arm of any size beside a 23-group one).
    #[test]
    fn the_default_branches_only_when_skipping_either_arm_pays() {
        assert_eq!(masked_cost_us(0), 0);
        assert_eq!(masked_cost_us(31), 31 * 107);
        assert_eq!(masked_cost_us(41), 41 * 107);
        assert_eq!(masked_cost_us(49), 41 * 107 + 8 * 122);
        assert_eq!(masked_cost_us(300), masked_cost_us(225) + 75 * 384);
        /* gl_test 195 at N = 0: the fixed cost from both radii */
        assert_eq!(BRANCH_FIXED_US, (61921 - 59046) + 23 * 107);
        assert!((55338 - 54563) + masked_cost_us(31) <= BRANCH_FIXED_US, "the arm-off estimate is the smaller");
        assert!(masked_cost_us(48) <= BRANCH_FIXED_US && masked_cost_us(49) > BRANCH_FIXED_US, "49 groups");
        assert!(branch_pays(49, 49) && !branch_pays(48, 400) && !branch_pays(400, 48));
        assert!(!branch_pays(31, 23), "fill_color's scissor `if`");
        assert!(!branch_pays(161, 23), "gl_test 193/195's N = 128: the 23-group else arm decides");
    }

    /// Through the whole chain, the default gives the predicated program
    /// for an `if` with short arms and the branched one where both arms are
    /// past the crossover (15 vec4 steps each: 60 groups an arm).
    #[test]
    fn the_default_lowering_is_chosen_on_the_arms_final_groups() {
        use crate::shaderc::IfLowering;
        let image = |src: &str, l: IfLowering| -> std::vec::Vec<u32> {
            let _l = store::test_lock();
            struct Put(IfLowering);
            impl Drop for Put {
                fn drop(&mut self) {
                    crate::shaderc::set_compile_if_lowering(self.0);
                }
            }
            let _put = Put(crate::shaderc::set_compile_if_lowering(l));
            store::with_scratch(|a| {
                let _keep = store::begin_keep().expect("keep");
                let text = a.alloc_str(src).unwrap();
                let lw = pvr_ir(a, text);
                let rec = super::super::chain::compile_fragment(&lw.module, &lw.reflection, a).expect("compiles");
                // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
                unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) }.to_vec()
            })
            .unwrap()
        };
        let steps = |k: usize, c: &str| std::format!("c = c * u.{c} + u.w; ").repeat(k);
        let src = |k: usize| {
            std::format!(
                "precision mediump float; uniform vec4 u; void main() {{ vec4 c; \
                 if (u.x > 0.0) {{ c = u * 2.0; {} }} else {{ c = u + 1.0; {} }} gl_FragColor = c; }}",
                steps(k, "y"),
                steps(k, "z")
            )
        };
        let short = src(1);
        let (d, p, b) = (
            image(&short, IfLowering::Default),
            image(&short, IfLowering::Predicate),
            image(&short, IfLowering::Branch),
        );
        assert_eq!(d, p, "short arms: predicated");
        assert_ne!(p, b);
        let long = src(15);
        let (d, p, b) =
            (image(&long, IfLowering::Default), image(&long, IfLowering::Predicate), image(&long, IfLowering::Branch));
        assert_eq!(d, b, "60-group arms: branched");
        assert_ne!(p, b);
    }

    /// Arms that read or write p0 or need every instance -- a look-up, a
    /// sine, a derivative -- are if-converted as before (no marker), and of
    /// two nested `if`s only the inner one, whose arms are arithmetic, runs
    /// predicated (pco_cf.c can_pred_exec skips nesting).
    #[test]
    fn arms_that_cannot_run_predicated_are_if_converted() {
        for (what, body) in [
            ("a look-up", "c = texture2D(t, u.xy);"),
            ("a sine", "c = vec4(sin(u.x));"),
            ("a derivative", "c = vec4(dFdx(v.x));"),
        ] {
            let g = selected_fs(&format!(
                "#extension GL_OES_standard_derivatives : enable\nprecision mediump float; uniform vec4 u; \
                 uniform sampler2D t; varying vec4 v; void main() {{ vec4 c = u; if (u.x > 0.0) {{ {body} }} \
                 gl_FragColor = c; }}"
            ));
            assert!(!g.iter().any(|x| matches!(x.op, SelOp::Pred(_))), "{what}: if-converted");
            assert!(g.iter().any(|x| x.op == SelOp::Alu(ir::AluOp::Bcsel)), "{what}: the `if` is there, as selects");
        }
        let g = selected_fs(
            "precision mediump float; uniform vec4 u; void main() { vec4 c = u; \
             if (u.x > 0.0) { c = u * 3.0; if (u.y > 0.0) { c = u * 2.0; } } gl_FragColor = c; }",
        );
        assert_eq!(g.iter().filter(|x| x.op == SelOp::Pred(PredArm::Then)).count(), 1, "the inner `if` alone: {g:?}");
    }

    #[test]
    fn the_back_edge_is_driven_by_the_loop_counter_and_nothing_else() {
        let _l = store::test_lock();
        store::with_scratch(|a| {
            let text = a
                .alloc_str(
                    "precision mediump float; uniform vec4 u; varying vec4 v; void main(){ float s = 0.0; \
                     for (float i = 1.0; i <= 6.0; i += 1.0) { if (i >= v.x) { break; } s += i * u.y; } \
                     gl_FragColor = vec4(s); }",
                )
                .unwrap();
            let l = pvr_ir(a, text);
            let s = select(&l.module, a).expect("selects");
            let g: std::vec::Vec<SelGroup> = s.groups.to_vec();
            let count = |op: SelOp| g.iter().filter(|x| x.op == op).count();
            assert_eq!((count(SelOp::LoopBegin), count(SelOp::LoopEnd)), (1, 1), "one loop, kept");
            let end = g.iter().position(|x| x.op == SelOp::LoopEnd).unwrap();
            assert_eq!(g[end - 1].op, SelOp::Machine(MachineOp::LoopTest));
            assert_eq!(g[end - 2].srcs[0], Some(SelSrc::Imm(7)), "6 iterations and the entry that breaks");
            assert_eq!(verify_loops(&g), Ok(()));

            let refused = |g: &[SelGroup]| verify_loops(g).is_err();
            /* The test reading a data value (the loop's own break compare). */
            let data = g.iter().find(|x| x.op == SelOp::Alu(ir::AluOp::Fle)).and_then(|x| x.dst).unwrap();
            let SelDst::Virtual(dv) = data else { panic!("a fixed compare") };
            let mut bad = g.clone();
            bad[end - 1].srcs[0] = Some(SelSrc::Virtual { v: dv, mods: Mods::default() });
            assert!(refused(&bad), "a back edge on a data value");
            /* The counter written once more, inside the body. */
            let Some(SelDst::Virtual(c)) = g[end - 3].dst else { panic!("no counter") };
            let mut bad = g.clone();
            let top = g.iter().position(|x| x.op == SelOp::LoopBegin).unwrap();
            bad.insert(
                top + 1,
                SelGroup {
                    op: SelOp::Copy,
                    ty: OpType::U32,
                    dst: Some(SelDst::Virtual(c)),
                    srcs: [Some(SelSrc::Imm(5)), None, None],
                },
            );
            assert!(refused(&bad), "a counter something else writes");
            /* No test before the back edge. */
            let mut bad = g.clone();
            bad.remove(end - 1);
            assert!(refused(&bad), "a back edge with no test before it");
            /* A trip count that is not a constant. */
            let mut bad = g.clone();
            bad[end - 2].srcs[0] = Some(SelSrc::Virtual { v: dv, mods: Mods::default() });
            assert!(refused(&bad), "a bound read from a register");

            /* the uniform bound: the counter's test or'd with the flag */
            let text = a
                .alloc_str(
                    "precision mediump float; uniform vec4 u; void main(){ float s = 0.0; \
                     for (float i = 1.0; i <= 6.0; i += 1.0) { if (i >= u.x) { break; } s += i * u.y; } \
                     gl_FragColor = vec4(s); }",
                )
                .unwrap();
            let l = pvr_ir(a, text);
            let s = select(&l.module, a).expect("selects");
            let g: std::vec::Vec<SelGroup> = s.groups.to_vec();
            let end = g.iter().position(|x| x.op == SelOp::LoopEnd).unwrap();
            assert_eq!(g[end - 1].op, SelOp::Machine(MachineOp::LoopTest));
            assert_eq!(g[end - 2].op, SelOp::Alu(ir::AluOp::Ior), "the counter's test or the flag");
            assert_eq!(g[end - 3].srcs[0], Some(SelSrc::Imm(7)), "the same count");
            assert_eq!(verify_loops(&g), Ok(()));
        })
        .unwrap();
    }

    /// A 2D shadow look-up computes `ref OP depth` for every compare
    /// function the sampler can hold, read from descriptor dword 12 as the
    /// function less GL_NEVER (bit 0 less, 1 equal, 2 greater), with the
    /// reference clamped to [0, 1] only when bit 3 says the depth is
    /// fixed-point. The selected groups are evaluated at the selection
    /// level: the sample returns `depth` in lane 0, dword 12 comes from the
    /// arguments, and no other descriptor word may be read.
    #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    #[test]
    fn a_shadow_look_up_compares_the_reference_with_the_depth_by_the_samplers_function() {
        use std::collections::BTreeMap;
        let _l = store::test_lock();
        /* (dword 12, depth) -> the output's lane 0, for the look-up `call`;
         * every sample's (u, v) is pushed to `uv` */
        let uv = core::cell::RefCell::new(std::vec::Vec::new());
        /* how many `alphatst`s the programs run */
        let tests = core::cell::Cell::new(0usize);
        let run_call = |call: &str, cases: &[(u32, f32)]| -> std::vec::Vec<f32> {
            store::with_scratch(|a| {
                let src = std::format!(
                    "#version 300 es\nprecision mediump float; uniform mediump sampler2DShadow s; \
                     layout(location = 0) out vec4 o; \
                     void main(){{ o = vec4({call}, 0.0, 0.0, 1.0); }}"
                );
                let text = a.alloc_str(&src).unwrap();
                let l = pvr_ir(a, text);
                let sel = select(&l.module, a).expect("selects");
                let out = sel.outputs.iter().find_map(|(_, c)| c[0]).expect("an output");
                cases
                    .iter()
                    .map(|&(op, depth)| {
                        let mut v: BTreeMap<u32, u32> = BTreeMap::new();
                        /* a modifier as the machine applies it: floor, then
                         * the sign bits (the PCF arm's fract and mix) */
                        let read = |s: &SelSrc, v: &BTreeMap<u32, u32>| match *s {
                            SelSrc::Virtual { v: r, mods } => {
                                let mut x = f32::from_bits(v[&r.0]);
                                if mods.flr {
                                    x = x.floor();
                                }
                                if mods.abs {
                                    x = x.abs();
                                }
                                if mods.neg {
                                    x = -x;
                                }
                                if mods == Mods::default() {
                                    v[&r.0]
                                } else {
                                    x.to_bits()
                                }
                            }
                            SelSrc::Imm(b) => b,
                            ref f => panic!("an unexpected source {f:?}"),
                        };
                        let fl = |x: u32| f32::from_bits(x);
                        let mut p0 = false;
                        for g in sel.groups {
                            let x: std::vec::Vec<u32> = g.srcs.iter().flatten().map(|s| read(s, &v)).collect();
                            let r = match g.op {
                                /* the compare: p0 = `r OP d`, the function
                                 * in bits 0..2 (`MachineOp::AlphaTst`) */
                                SelOp::Machine(MachineOp::AlphaTst) => {
                                    let (d, r, f) = (fl(x[0]), fl(x[1]), x[2]);
                                    assert_eq!(f & !7, 0, "only the compare function reaches alphatst");
                                    p0 = (f & 1 != 0 && r < d) || (f & 2 != 0 && r == d) || (f & 4 != 0 && r > d);
                                    tests.set(tests.get() + 1);
                                    continue;
                                }
                                /* the keyed function's float compare */
                                SelOp::Machine(MachineOp::Scmp(t)) => {
                                    let (a, b) = (fl(x[0]), fl(x[1]));
                                    let holds = match t {
                                        super::super::sel::FloatTest::Lt => a < b,
                                        super::super::sel::FloatTest::Ge => a >= b,
                                        super::super::sel::FloatTest::Eq => a == b,
                                        super::super::sel::FloatTest::Ne => a != b,
                                    };
                                    if holds {
                                        1.0f32.to_bits()
                                    } else {
                                        0
                                    }
                                }
                                SelOp::WaitData => continue,
                                SelOp::Machine(MachineOp::PselOne) => {
                                    if p0 {
                                        1.0f32.to_bits()
                                    } else {
                                        0
                                    }
                                }
                                SelOp::Sample { proj, gather, .. } => {
                                    /* the coordinate the TPU samples at: its own
                                     * divide by the third word when `proj` */
                                    let q = if proj { fl(x[2]) } else { 1.0 };
                                    uv.borrow_mut().push((fl(x[0]) / q, fl(x[1]) / q));
                                    let Some(SelDst::Virtual(d)) = g.dst else { panic!("a fixed sample") };
                                    /* a gather's four taps all at `depth`, so
                                     * the compare per texel is one compare */
                                    for lane in 0..LANES {
                                        v.insert(d.0 + lane, if lane == 0 || gather { depth.to_bits() } else { 0 });
                                    }
                                    continue;
                                }
                                SelOp::TexWord { word: 12, .. } => op,
                                /* the PCF arm's words: meta word 1 (13) with
                                 * the per-texel bit clear, so the gather's
                                 * result is discarded, and the image words
                                 * `textureSize` reads for the weights (0) */
                                SelOp::TexWord { word: 13, .. } => 0,
                                SelOp::TexWord { word: 0 | 1 | 3, .. } => 0,
                                SelOp::Copy => x[0],
                                SelOp::Alu(ir::AluOp::Flt) => u32::from(fl(x[0]) < fl(x[1])),
                                SelOp::Alu(ir::AluOp::Feq) => u32::from(fl(x[0]) == fl(x[1])),
                                SelOp::Alu(ir::AluOp::Fmax) => fl(x[0]).max(fl(x[1])).to_bits(),
                                SelOp::Alu(ir::AluOp::Fmin) => fl(x[0]).min(fl(x[1])).to_bits(),
                                SelOp::Alu(ir::AluOp::Frcp) => (1.0 / fl(x[0])).to_bits(),
                                SelOp::Alu(ir::AluOp::Fmul) => (fl(x[0]) * fl(x[1])).to_bits(),
                                SelOp::Alu(ir::AluOp::Fadd) => (fl(x[0]) + fl(x[1])).to_bits(),
                                SelOp::Alu(ir::AluOp::Ffma) => (fl(x[0]) * fl(x[1]) + fl(x[2])).to_bits(),
                                SelOp::Alu(ir::AluOp::I2f) => (x[0] as i32 as f32).to_bits(),
                                /* the PCF arm's level of detail: the
                                 * coordinate is a constant, so its quad
                                 * derivatives are 0 */
                                SelOp::Alu(ir::AluOp::Fddx | ir::AluOp::Fddy) => 0,
                                SelOp::Alu(ir::AluOp::Flog2) => fl(x[0]).log2().to_bits(),
                                SelOp::Alu(ir::AluOp::Fle) => u32::from(fl(x[0]) <= fl(x[1])),
                                SelOp::Alu(ir::AluOp::F2i) => (fl(x[0]) as i32) as u32,
                                SelOp::Alu(ir::AluOp::Iadd) => x[0].wrapping_add(x[1]),
                                SelOp::Alu(ir::AluOp::Ieq) => u32::from(x[0] == x[1]),
                                SelOp::Machine(MachineOp::Ubfe) => (x[0] >> x[1]) & ((1u32 << x[2]) - 1),
                                SelOp::Machine(MachineOp::Ushr) => x[0].checked_shr(x[1]).unwrap_or(0),
                                SelOp::Machine(MachineOp::Uge) => u32::from(x[0] >= x[1]),
                                SelOp::Alu(ir::AluOp::Iand) => x[0] & x[1],
                                SelOp::Alu(ir::AluOp::Ior) => x[0] | x[1],
                                SelOp::Alu(ir::AluOp::Ine) => u32::from(x[0] != x[1]),
                                SelOp::Alu(ir::AluOp::Bcsel) => {
                                    if x[0] != 0 {
                                        x[1]
                                    } else {
                                        x[2]
                                    }
                                }
                                o => panic!("{o:?} is not in this evaluator"),
                            };
                            let Some(SelDst::Virtual(d)) = g.dst else { panic!("a fixed destination") };
                            v.insert(d.0, r);
                        }
                        f32::from_bits(read(&out, &v))
                    })
                    .collect()
            })
            .unwrap()
        };
        let run =
            |refv: f32, cases: &[(u32, f32)]| run_call(&std::format!("texture(s, vec3(0.25, 0.75, {refv:?}))"), cases);
        const FIXED: u32 = 8; /* a fixed-point depth: the reference is clamped */
        let want = |bits: u32, r: f32, d: f32| -> f32 {
            let hold = (bits & 1 != 0 && r < d) || (bits & 2 != 0 && r == d) || (bits & 4 != 0 && r > d);
            if hold {
                1.0
            } else {
                0.0
            }
        };
        for refv in [0.25f32, 0.5, 0.75] {
            let mut cases = std::vec::Vec::new();
            for bits in 0..8u32 {
                cases.push((bits | FIXED, 0.5f32));
            }
            let got = run(refv, &cases);
            let exp: std::vec::Vec<f32> = (0..8).map(|b| want(b, refv, 0.5)).collect();
            assert_eq!(got, exp, "reference {refv} against depth 0.5, functions NEVER..ALWAYS");
        }
        /* A reference past 1.0 is clamped for a fixed-point depth (1.5 ->
         * 1.0, equal to a depth of 1.0) and not for a float one. */
        let got = run(1.5, &[(2 | FIXED, 1.0), (2, 1.0), (4 | FIXED, 1.0), (4, 1.0)]);
        assert_eq!(got, [1.0, 0.0, 0.0, 1.0], "EQUAL / GREATER with and without the fixed-point clamp");
        /* TEXTURE_COMPARE_MODE NONE (bit 4): the depth itself, "r = Dt"
         * (ES 3.0.6 3.8.15.1), whatever the function bits */
        let got = run(0.25, &[(16, 0.625), (16 | 7, 0.625), (16 | FIXED, 0.375)]);
        assert_eq!(got, [0.625, 0.625, 0.375], "no compare: the sampled depth");
        /* textureProj on the shadow sampler: s, t and the reference r all
         * divided by q (ES 3.00 8.8) -- the coordinate by the TPU (the
         * plain projective look-up's `smp` proj) or in the shader, the
         * reference in the shader: (0.5, 1.5, 2 r, 2) samples at (0.25,
         * 0.75) and compares r. Revert check: with the reference read
         * undivided (lane 2) the first reference, 0.25, fails. */
        for refv in [0.25f32, 0.375, 0.75] {
            uv.borrow_mut().clear();
            let cases: std::vec::Vec<(u32, f32)> = (0..8u32).map(|b| (b | FIXED, 0.5f32)).collect();
            let got = run_call(&std::format!("textureProj(s, vec4(0.5, 1.5, {:?}, 2.0))", 2.0 * refv), &cases);
            let exp: std::vec::Vec<f32> = (0..8).map(|b| want(b, refv, 0.5)).collect();
            assert_eq!(got, exp, "projective: reference {refv} against depth 0.5");
            assert!(uv.borrow().iter().all(|&p| p == (0.25, 0.75)), "sampled at s / q, t / q: {:?}", uv.borrow());
        }
        /* The NEAREST variant (`shadow_filter`: `LodKey::mip_free` without
         * `shadow_linear` at a shadow binding): the plain sample alone and
         * its compare, the clamp as in the base program, and neither
         * dword 13 nor the compare-off bit read (the key says the compare
         * mode is on, so bit 4 is never set with it). Revert check: without
         * `shadow_filter` each look-up samples three times, and bit 4 gives
         * the depth. */
        struct Back(crate::shaderc::LodKey);
        impl Drop for Back {
            fn drop(&mut self) {
                crate::shaderc::set_compile_lod_key(self.0);
            }
        }
        let _back = Back(crate::shaderc::set_compile_lod_key(crate::shaderc::LodKey {
            mip_free: 1,
            ..crate::shaderc::LodKey::NONE
        }));
        for refv in [0.25f32, 0.5, 0.75] {
            uv.borrow_mut().clear();
            let cases: std::vec::Vec<(u32, f32)> = (0..8u32).map(|b| (b | FIXED, 0.5f32)).collect();
            let got = run(refv, &cases);
            let exp: std::vec::Vec<f32> = (0..8).map(|b| want(b, refv, 0.5)).collect();
            assert_eq!(got, exp, "NEAREST variant: reference {refv} against depth 0.5");
            assert_eq!(uv.borrow().len(), cases.len(), "NEAREST variant: one sample a look-up");
        }
        let got = run(1.5, &[(2 | FIXED, 1.0), (2, 1.0), (4 | FIXED, 1.0), (4, 1.0)]);
        assert_eq!(got, [1.0, 0.0, 0.0, 1.0], "NEAREST variant: the fixed-point clamp");
        assert_eq!(run(0.25, &[(16 | 7, 0.625)]), [1.0], "NEAREST variant: bit 4 is not read");
        assert!(tests.get() > 0, "the function read when the shader runs is compared by alphatst");

        /* The function in the key too (`LodKey::compare_func`), NEAREST and
         * LINEAR: each of the six it keys (LESS .. GEQUAL) is one float
         * compare (`scmp`), never an `alphatst`, and gives `ref OP depth`
         * for a reference below, equal to and above the depth, with the
         * fixed-point clamp still read from bit 3. Dword 12 holds another
         * function in bits 0..2 (7 - f), which the variant must not read.
         * Revert check: with `shadow_compare` ignoring the key, the
         * function comes from dword 12 and the results are 7 - f's. */
        use crate::gl::consts::GL_NEVER;
        for linear in [0, 1] {
            for f in 1..7u32 {
                let _key = Back(crate::shaderc::set_compile_lod_key(crate::shaderc::LodKey {
                    mip_free: 1,
                    shadow_linear: linear,
                    compare_func: crate::shaderc::LodKey::compare_func_of(0, GL_NEVER + f),
                    ..crate::shaderc::LodKey::NONE
                }));
                tests.set(0);
                let what = std::format!("function {f}, linear {linear}");
                for (refv, depth) in [(0.25f32, 0.5f32), (0.5, 0.5), (0.75, 0.5)] {
                    let got = run(refv, &[((7 - f) | FIXED, depth), (7 - f, depth)]);
                    let w = want(f, refv, depth);
                    assert_eq!(got, [w, w], "{what}: reference {refv} against depth {depth}");
                }
                /* the clamp: 1.5 -> 1.0 against a depth of 1.0 for a
                 * fixed-point depth, 1.5 for a float one */
                let got = run(1.5, &[((7 - f) | FIXED, 1.0), (7 - f, 1.0)]);
                assert_eq!(got, [want(f, 1.0, 1.0), want(f, 1.5, 1.0)], "{what}: the fixed-point clamp");
                assert_eq!(tests.get(), 0, "{what}: no alphatst");
            }
        }
    }

    /// A cube and a 2D array shadow look-up select too: the depth through
    /// the plain look-up's arm, the reference from lane 3.
    #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    #[test]
    fn cube_and_array_shadow_look_ups_select() {
        let _l = store::test_lock();
        for (decl, call) in [
            ("samplerCubeShadow", "texture(s, vec4(0.1, 0.2, 0.9, 0.5))"),
            ("sampler2DArrayShadow", "texture(s, vec4(0.1, 0.2, 1.0, 0.5))"),
            ("sampler2DShadow", "textureLod(s, vec3(0.1, 0.2, 0.5), 1.0)"),
            /* a smooth varying as the coordinate: the plain look-up takes
             * exact plane gradients (`gradients_for`), and the W plane they
             * divide by is iterated for the shadow look-up too (dEQP
             * texture_functions' sampler2dshadow_fragment was refused for
             * want of it, "exact gradients without the W plane") */
            ("sampler2DShadow", "texture(s, v3)"),
            ("sampler2DShadow", "textureProj(s, v4)"),
            ("sampler2DShadow", "textureProjLod(s, v4, 1.0)"),
        ] {
            /* a 2D array needs its hidden pvr_layers_ uniform, which the
             * front end declares on a PowerVR build only (reflect.rs) */
            if decl == "sampler2DArrayShadow" && cfg!(not(feature = "gpu-powervr")) {
                continue;
            }
            store::with_scratch(|a| {
                let src = std::format!(
                    "#version 300 es\nprecision mediump float; uniform mediump {decl} s; \
                     in vec3 v3; in vec4 v4; layout(location = 0) out vec4 o; void main(){{ o = vec4({call}); }}"
                );
                let text = a.alloc_str(&src).unwrap();
                let l = pvr_ir(a, text);
                let sel = select(&l.module, a).unwrap_or_else(|e| panic!("{decl}: {e:?}"));
                let words: std::vec::Vec<u8> = sel
                    .groups
                    .iter()
                    .filter_map(|g| if let SelOp::TexWord { word, .. } = g.op { Some(word) } else { None })
                    .collect();
                assert!(
                    words.iter().filter(|w| **w == 12).count() == 1 && !words.contains(&7),
                    "{decl}: the compare word is read once, the pack info not at all: {words:?}"
                );
                assert!(
                    sel.groups.iter().any(|g| matches!(g.op, SelOp::Sample { .. })),
                    "{decl}: the depth is sampled"
                );
            })
            .unwrap();
        }
    }

    /// An integer cube, 3D texture and 2D array look-up selects `smp`
    /// groups of the sampler's integer type (S32 for `isampler*`, U32 for
    /// `usampler*`), never F32; and an integer 3D implicit look-up is one
    /// sample at the nearest slice, not the two a float one mixes.
    #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    #[test]
    fn integer_cube_3d_and_array_lookups_select_as_integer_smp() {
        let _l = store::test_lock();
        /* the hidden pvr_layers_ uniform of a 3D texture and a 2D array is
         * declared on a PowerVR build only (reflect.rs) */
        if cfg!(not(feature = "gpu-powervr")) {
            return;
        }
        /* the native 3D texture is its own arm (float only, default off);
         * the integer sampler takes the stacked one either way, so the
         * float contrast is the stacked mix */
        let stacked_3d = !crate::shaderc::native_3d_enabled();
        for (decl, call, ty, samples) in [
            ("isamplerCube", "texture(s, v3)", OpType::S32, 1),
            ("usamplerCube", "textureLod(s, v3, 1.0)", OpType::U32, 1),
            ("isampler3D", "texture(s, v3)", OpType::S32, 1),
            ("usampler3D", "textureLod(s, v3, 1.0)", OpType::U32, 1),
            ("usampler3D", "texelFetch(s, ivec3(1, 2, 3), 0)", OpType::U32, 1),
            ("isampler2DArray", "texture(s, v3)", OpType::S32, 1),
            ("usampler2DArray", "texelFetch(s, ivec3(1, 2, 1), 0)", OpType::U32, 1),
            /* the float 3D look-up is the contrast: the two slices it mixes */
            ("sampler3D", "texture(s, v3)", OpType::F32, if stacked_3d { 2 } else { 1 }),
        ] {
            store::with_scratch(|a| {
                let src = std::format!(
                    "#version 300 es\nprecision mediump float; precision mediump int; \
                     uniform mediump {decl} s; in vec3 v3; layout(location = 0) out vec4 o; \
                     void main(){{ o = vec4({call}); }}"
                );
                let text = a.alloc_str(&src).unwrap();
                let l = pvr_ir(a, text);
                let sel = select(&l.module, a).unwrap_or_else(|e| panic!("{decl} {call}: {e:?}"));
                let smps: std::vec::Vec<OpType> =
                    sel.groups.iter().filter(|g| matches!(g.op, SelOp::Sample { .. })).map(|g| g.ty).collect();
                assert_eq!(smps.len(), samples, "{decl} {call}: the samples");
                assert!(smps.iter().all(|t| *t == ty), "{decl} {call}: sample types {smps:?}, want {ty:?}");
            })
            .unwrap();
        }
    }

    /// A value carried past a `break` on data is selected once per
    /// iteration, on the or of the two flags, not twice: no select is left
    /// whose other arm is a select of the same value, and the ors exist.
    #[test]
    fn a_value_kept_past_a_break_is_one_select_on_the_or_of_its_guards() {
        let _l = store::test_lock();
        store::with_scratch(|a| {
            let text = a
                .alloc_str(
                    "precision mediump float; uniform vec4 u; void main(){ float s = 0.0; \
                     for (float i = 1.0; i <= 6.0; i += 1.0) { if (i >= u.x) { break; } s += i * u.y; } \
                     gl_FragColor = vec4(s); }",
                )
                .unwrap();
            let l = pvr_ir(a, text);
            let s = select(&l.module, a).expect("selects");
            let bcsel = SelOp::Alu(ir::AluOp::Bcsel);
            let def = |v: VReg| s.groups.iter().find(|g| g.dst == Some(SelDst::Virtual(v)));
            let nested = s.groups.iter().filter(|g| g.op == bcsel).filter(|g| match g.srcs {
                [_, Some(t), Some(SelSrc::Virtual { v, .. })] => {
                    def(v).is_some_and(|inner| inner.op == bcsel && inner.srcs[1] == Some(t))
                }
                _ => false,
            });
            assert_eq!(nested.count(), 0, "{:?}", s.groups);
            assert!(s.groups.iter().any(|g| g.op == SelOp::Alu(ir::AluOp::Ior)), "no guard was merged");
        })
        .unwrap();
    }

    /// A modifier on a constant is applied to the constant, bit-exactly,
    /// in the order a source modifier applies (floor, abs, negate).
    #[test]
    fn a_modifier_on_a_constant_is_folded_into_it() {
        let f =
            |x: f32, neg: bool, abs: bool, flr: bool| f32::from_bits(fold_mods(x.to_bits(), Mods { neg, abs, flr }));
        assert_eq!(f(1.0, true, false, false), -1.0, "x - 1.0 arrives as x + neg(1.0)");
        assert_eq!(f(-2.5, false, true, false), 2.5);
        assert_eq!(f(2.5, true, true, false), -2.5);
        assert_eq!(f(-0.5, false, false, true), -1.0);
        assert_eq!(f(0.5, false, false, true), 0.0);
        assert_eq!(f(-3.0, false, false, true), -3.0);
        assert_eq!(f(1.0e9, false, false, true), 1.0e9);
        assert_eq!(fold_mods((-0.0f32).to_bits(), Mods { flr: true, ..Mods::default() }), (-0.0f32).to_bits());
        assert_eq!(f(-0.25, true, false, true), 1.0, "floor first, then negate");
        assert!(f(f32::NAN, false, false, true).is_nan());
        for x in [-7.75f32, -1.0, -0.1, 0.0, 0.1, 3.999, 12345.5] {
            assert_eq!(f(x, false, false, true), x.floor(), "{x}");
        }
    }

    fn sel<'r>(m: &ir::Module<'_>, f: impl FnOnce(Result<Selected<'_>, SelectError>) -> &'r str) -> &'r str {
        let _s = store::test_lock();
        store::with_scratch(|a| f(select(m, a))).unwrap()
    }

    /// One declared slot, so that a test about some other refusal does not
    /// trip the malformed-IR one instead.
    const ONE_SLOT: &[ir::VarDecl] = &[ir::VarDecl { name: "c", ty: ir::Type::F32X4, array_len: 1 }];

    fn vs<'a>(instrs: &'a [ir::Op], nodes: &'a [ir::Node]) -> ir::Module<'a> {
        ir::Module {
            instrs,
            nodes,
            locals: ONE_SLOT,
            body: ir::Range { first: 0, len: nodes.len() as u32 },
            uniform_dwords: 8,
            ..ir::Module::empty(SHC_STAGE_VERTEX)
        }
    }

    fn body(n: usize) -> Vec<ir::Node> {
        (0..n).map(|i| ir::Node::Instr(ir::InstrId(i as u32))).collect()
    }

    /// A vector select whose condition is a dot product read at lanes 1..3
    /// without a splat -- the shape faceforward's lowering had -- reads
    /// registers nothing writes, and is refused rather than drawn. The same
    /// program with the condition splatted goes through.
    #[test]
    fn a_lane_of_a_one_lane_value_read_unsplatted_is_refused() {
        let splat = ir::Src { val: ir::ValueId(1), swizzle: [0; 4] };
        for (cond, refused) in [(ir::Src::id(ir::ValueId(1)), true), (splat, false)] {
            let instrs = [
                ir::Op::LoadInput { slot: ir::IoSlot::Attrib(0), comps: 4 },
                ir::Op::Alu(ir::AluOp::Fdot4, [ir::Src::id(ir::ValueId(0)); 3]),
                ir::Op::Alu(ir::AluOp::Bcsel, [cond, ir::Src::id(ir::ValueId(0)), ir::Src::id(ir::ValueId(0))]),
                ir::Op::StoreOutput { slot: ir::IoSlot::Position, src: ir::Src::id(ir::ValueId(2)) },
            ];
            let nodes = body(instrs.len());
            let m = vs(&instrs, &nodes);
            let got = sel(&m, |r| match r {
                Err(SelectError::Unsupported(s)) => s,
                Ok(_) => "",
                other => panic!("{:?}", other.map(|_| ())),
            });
            if refused {
                assert_eq!(got, "a register read that nothing writes");
            } else {
                assert_eq!(got, "", "the splatted condition goes through");
            }
        }
    }

    /// One group per component, which is the whole difference from the
    /// GC7000: there a `vec4` add is one instruction with a write mask.
    #[test]
    fn a_vector_operation_becomes_one_group_per_component() {
        let instrs = [
            ir::Op::LoadInput { slot: ir::IoSlot::Attrib(0), comps: 4 },
            ir::Op::Alu(ir::AluOp::Fadd, [ir::Src::id(ir::ValueId(0)); 3]),
            ir::Op::StoreOutput { slot: ir::IoSlot::Position, src: ir::Src::id(ir::ValueId(1)) },
        ];
        let nodes = body(3);
        let m = vs(&instrs, &nodes);
        let _s = store::test_lock();
        store::with_scratch(|a| {
            let s = select(&m, a).expect("selects");
            assert_eq!(s.groups.len(), 4, "four components, four groups");
            for (lane, g) in s.groups.iter().enumerate() {
                assert_eq!(g.op, SelOp::Alu(ir::AluOp::Fadd));
                assert_eq!(g.dst, Some(SelDst::Virtual(VReg(LANES + lane as u32))));
                /* The attribute is read straight out of the vertex-input
                 * bank: location 0 component `lane`. */
                assert_eq!(
                    g.srcs[0],
                    Some(SelSrc::Fixed { bank: Bank::VtxIn, reg: lane as u16, mods: Mods::default() })
                );
            }
            /* The output is not a group: `uvsw_write` is a backend
             * operation, so the builder emits it from this list. */
            assert_eq!(s.outputs.len(), 1);
            assert_eq!(s.outputs[0].0, ir::IoSlot::Position);
            assert!(s.outputs[0].1.iter().all(|c| c.is_some()), "all four components of a position are written");
        })
        .unwrap();
    }

    /// An arm that writes nothing still needs the slot's value.
    ///
    /// The same defect the GC7000 side had, in the same shape and found the
    /// same way: the join selects from the then arm's register for every slot
    /// EITHER arm writes, and the seed that fills that register only ran when
    /// the then arm could observe the slot. `if (c) { } else { v = b; }` then
    /// selected a register nobody wrote.
    ///
    /// Asserted as a property over the whole program -- every virtual
    /// register a group reads is written by an earlier group, or is a varying
    /// the builder fills before the program runs -- because the defect is "a
    /// register nobody wrote" and naming the select's operand would pin the
    /// symptom instead.
    #[test]
    fn an_arm_that_writes_nothing_still_needs_the_slots_value() {
        let locals = [ir::VarDecl { name: "v", ty: ir::Type::F32X4, array_len: 1 }];
        let instrs = [
            ir::Op::LoadUniform { dword_off: 0, comps: 1 },
            ir::Op::LoadInput { slot: ir::IoSlot::Attrib(0), comps: 4 },
            ir::Op::StoreLocal {
                local: ir::LocalId(0),
                index: None,
                src: ir::Src::id(ir::ValueId(1)),
                write_mask: 0b1111,
            },
            ir::Op::LoadInput { slot: ir::IoSlot::Attrib(1), comps: 4 },
            ir::Op::StoreLocal {
                local: ir::LocalId(0),
                index: None,
                src: ir::Src::id(ir::ValueId(3)),
                write_mask: 0b1111,
            },
            ir::Op::LoadLocal { local: ir::LocalId(0), index: None, comps: 4 },
            ir::Op::StoreOutput { slot: ir::IoSlot::Position, src: ir::Src::id(ir::ValueId(5)) },
        ];
        let nodes = [
            ir::Node::Instr(ir::InstrId(0)),
            ir::Node::Instr(ir::InstrId(1)),
            ir::Node::Instr(ir::InstrId(2)),
            ir::Node::If {
                cond: ir::Src::id(ir::ValueId(0)),
                then_: ir::Range::EMPTY,
                else_: ir::Range { first: 6, len: 2 },
            },
            ir::Node::Instr(ir::InstrId(5)),
            ir::Node::Instr(ir::InstrId(6)),
            ir::Node::Instr(ir::InstrId(3)),
            ir::Node::Instr(ir::InstrId(4)),
        ];
        let m = ir::Module {
            instrs: &instrs,
            nodes: &nodes,
            locals: &locals,
            body: ir::Range { first: 0, len: 6 },
            uniform_dwords: 8,
            ..ir::Module::empty(SHC_STAGE_VERTEX)
        };
        let _s = store::test_lock();
        store::with_scratch(|a| {
            let s = select(&m, a).expect("selects");
            let mut written: Vec<VReg> = Vec::new();
            for (_, comps) in s.inputs.iter() {
                for v in comps.iter().flatten() {
                    written.push(*v);
                }
            }
            for (i, g) in s.groups.iter().enumerate() {
                for src in g.srcs.iter().flatten() {
                    if let SelSrc::Virtual { v, .. } = src {
                        assert!(written.contains(v), "group {i} ({:?}) reads {v:?}, which nothing has written", g.op);
                    }
                }
                if let Some(SelDst::Virtual(v)) = g.dst {
                    written.push(v);
                }
            }
        })
        .unwrap();
    }

    /// A component nothing reads costs no group, and one only an OUTPUT
    /// reads is not dead.
    ///
    /// The two halves of `eliminate_dead`, in the order they can go wrong.
    /// The first is what the pass is for: this machine is scalar, selection
    /// gives every value four registers, and a `vec4` sum whose `.y` alone is
    /// wanted computes three numbers nobody asks for.
    ///
    /// The second is the way the pass can be catastrophically wrong, which is
    /// why it is asserted beside it. An output's components are carried in
    /// `Selected::outputs` for the BUILDER to write -- no group reads them --
    /// so a liveness counting only group operands would find every final
    /// value unread and delete the entire shader, leaving a program that
    /// computes nothing and still assembles. Removing the `outputs` check
    /// from the pass makes this test fail rather than the corpus shrink to
    /// nothing quietly.
    #[test]
    fn a_component_nothing_reads_costs_no_group_and_an_output_is_a_reader() {
        let instrs = [
            ir::Op::LoadInput { slot: ir::IoSlot::Attrib(0), comps: 4 },
            /* A four-component sum ... */
            ir::Op::Alu(ir::AluOp::Fadd, [ir::Src::id(ir::ValueId(0)); 3]),
            /* ... of which one component is read, and by an output only. */
            ir::Op::StoreOutput {
                slot: ir::IoSlot::PointSize,
                src: ir::Src { val: ir::ValueId(1), swizzle: [1, 1, 1, 1] },
            },
        ];
        let nodes = body(3);
        let m = ir::Module {
            outputs: &[ir::IoDecl {
                name: "gl_PointSize",
                kind: ir::IoKind::PointSize,
                location: 0,
                components: 1,
                interp: ir::INTERP_SMOOTH,
                gl_type: 0,
                invariant: ir::Invariance::No,
                prec: ir::Prec::None,
                precision: ir::GlslPrecision::None,
                array: false,
            }],
            ..vs(&instrs, &nodes)
        };
        let _s = store::test_lock();
        store::with_scratch(|a| {
            let s = select(&m, a).expect("selects");
            assert_eq!(s.groups.len(), 1, "one component is read, so three of the four groups are dead");
            /* And it is the component the output named, not just any one. */
            assert_eq!(s.groups[0].dst, Some(SelDst::Virtual(VReg(LANES + 1))));
            assert_eq!(s.outputs.len(), 1);
            assert_eq!(s.outputs[0].1[0], Some(SelSrc::Virtual { v: VReg(LANES + 1), mods: Mods::default() }));
        })
        .unwrap();
    }

    /// `Fneg`, `Fabs` and `Ffloor` are source modifiers on this machine, so
    /// they cost no group at all -- and getting that wrong costs an `mbyp`
    /// per use, which the corpus does not have.
    #[test]
    fn a_modifier_costs_no_group_and_rides_its_consumer() {
        let instrs = [
            ir::Op::LoadUniform { dword_off: 4, comps: 1 },
            ir::Op::Alu(ir::AluOp::Fneg, [ir::Src::id(ir::ValueId(0)); 3]),
            ir::Op::Alu(
                ir::AluOp::Fmul,
                [ir::Src::id(ir::ValueId(1)), ir::Src::id(ir::ValueId(0)), ir::Src::id(ir::ValueId(0))],
            ),
            ir::Op::StoreOutput { slot: ir::IoSlot::PointSize, src: ir::Src::id(ir::ValueId(2)) },
        ];
        let nodes = body(4);
        let m = vs(&instrs, &nodes);
        let _s = store::test_lock();
        store::with_scratch(|a| {
            let s = select(&m, a).expect("selects");
            /* The claim is that the NEGATE costs nothing, not how many
             * components the multiply has.
             *
             * es100-frontend's 0132a89 made `comps_of` ask the instruction
             * before falling back to 4, so a `LoadUniform { comps: 1 }` or a
             * reduction now answers exactly even in hand-built IR. An
             * ordinary `Alu` still answers 4, and SHOULD: its width is the
             * checker's type and only the front end has that. In a real
             * compile the table is filled and the multiply is one lane; here
             * it costs three groups in a test and nothing in a shader, which
             * is the right way round for an over-estimate to fail. */
            assert!(
                s.groups.iter().all(|g| g.op == SelOp::Alu(ir::AluOp::Fmul)),
                "the negate is free; only the multiply is a group"
            );
            let g = &s.groups[0];
            /* The uniform read is folded too: a shared-file register, with
             * the negate on the operand. */
            assert_eq!(
                g.srcs[0],
                Some(SelSrc::Fixed { bank: Bank::Shared, reg: 4, mods: Mods { neg: true, ..Mods::default() } })
            );
            assert_eq!(g.srcs[1], Some(SelSrc::Fixed { bank: Bank::Shared, reg: 4, mods: Mods::default() }));
        })
        .unwrap();
    }

    /// A dot product is `fmul` then one `fmad` per further term, and the last
    /// one writes the result's lane 0.
    #[test]
    fn a_dot_product_is_a_multiply_then_an_accumulate_per_term() {
        let instrs = [
            ir::Op::LoadInput { slot: ir::IoSlot::Attrib(0), comps: 4 },
            ir::Op::Alu(ir::AluOp::Fdot3, [ir::Src::id(ir::ValueId(0)); 3]),
            ir::Op::StoreOutput { slot: ir::IoSlot::PointSize, src: ir::Src::id(ir::ValueId(1)) },
        ];
        let nodes = body(3);
        let m = vs(&instrs, &nodes);
        let _s = store::test_lock();
        store::with_scratch(|a| {
            let s = select(&m, a).expect("selects");
            assert_eq!(s.groups.len(), 3, "three terms, three groups");
            assert_eq!(s.groups[0].op, SelOp::Alu(ir::AluOp::Fmul));
            assert_eq!(s.groups[1].op, SelOp::Alu(ir::AluOp::Ffma));
            assert_eq!(s.groups[2].op, SelOp::Alu(ir::AluOp::Ffma));
            /* ONE register: every term writes the result and each accumulate
             * reads it back. */
            let r = VReg(LANES); // lane 0 of value 1's block
            for g in s.groups {
                assert_eq!(g.dst, Some(SelDst::Virtual(r)), "every term writes the result register");
            }
            assert_eq!(s.groups[1].srcs[2], Some(SelSrc::Virtual { v: r, mods: Mods::default() }));
            assert_eq!(s.groups[2].srcs[2], Some(SelSrc::Virtual { v: r, mods: Mods::default() }));
            /* Every accumulate READS the register it writes. This asserted
             * the opposite until pvrgpu-platform measured the corpus
             * (a4a6935): 266,932 groups read a register they also write, and
             * `fmad` into its own destination is the ordinary case. The
             * caution cost a register per dot. */
            for g in s.groups.iter().filter(|g| g.op == SelOp::Alu(ir::AluOp::Ffma)) {
                let Some(SelDst::Virtual(d)) = g.dst else { panic!("an accumulate writes a register") };
                assert!(
                    g.srcs.iter().flatten().any(|x| matches!(x, SelSrc::Virtual { v, .. } if *v == d)),
                    "the accumulate must read its own destination"
                );
            }
        })
        .unwrap();
    }

    /// A varying is iterated once by the builder and read as a register, and
    /// one the shader never reads is not iterated at all.
    #[test]
    fn a_varying_is_one_register_block_however_often_it_is_read() {
        let inputs = [
            ir::IoDecl {
                name: "v_read",
                kind: ir::IoKind::Varying,
                location: 0,
                components: 2,
                interp: 0,
                gl_type: 0,
                invariant: ir::Invariance::No,
                prec: ir::Prec::None,
                precision: ir::GlslPrecision::None,
                array: false,
            },
            ir::IoDecl {
                name: "v_unread",
                kind: ir::IoKind::Varying,
                location: 1,
                components: 4,
                interp: 0,
                gl_type: 0,
                invariant: ir::Invariance::No,
                prec: ir::Prec::None,
                precision: ir::GlslPrecision::None,
                array: false,
            },
        ];
        let instrs = [
            ir::Op::LoadInput { slot: ir::IoSlot::Varying(0), comps: 2 },
            ir::Op::LoadInput { slot: ir::IoSlot::Varying(0), comps: 2 },
            /* .xyxy: a vec2 read as four lanes names only its two */
            ir::Op::Alu(
                ir::AluOp::Fadd,
                [
                    ir::Src { val: ir::ValueId(0), swizzle: [0, 1, 0, 1] },
                    ir::Src { val: ir::ValueId(1), swizzle: [0, 1, 0, 1] },
                    ir::Src { val: ir::ValueId(0), swizzle: [0, 1, 0, 1] },
                ],
            ),
            ir::Op::StoreOutput { slot: ir::IoSlot::FragColor(0), src: ir::Src::id(ir::ValueId(2)) },
        ];
        let nodes = body(4);
        let m = ir::Module {
            instrs: &instrs,
            nodes: &nodes,
            inputs: &inputs,
            body: ir::Range { first: 0, len: 4 },
            ..ir::Module::empty(SHC_STAGE_FRAGMENT)
        };
        let _s = store::test_lock();
        store::with_scratch(|a| {
            let s = select(&m, a).expect("selects");
            assert_eq!(s.inputs.len(), 1, "the unread varying is not iterated");
            assert_eq!(s.inputs[0].0, ir::IoSlot::Varying(0));
            assert_eq!(s.inputs[0].1[0..2].iter().filter(|r| r.is_some()).count(), 2, "two components");
            assert!(s.inputs[0].1[2].is_none(), "and only two");
            /* Both reads name the same registers: one iterator, not two. */
            let block = s.inputs[0].1[0].expect("component 0 has a register");
            assert!(
                s.groups.iter().any(|g| g
                    .srcs
                    .iter()
                    .flatten()
                    .any(|x| matches!(x, SelSrc::Virtual { v, .. } if *v == block))),
                "the add reads the iterated register"
            );
        })
        .unwrap();
    }

    /// Every refusal names its own open question rather than saying "not
    /// supported", because each of these is a decision somebody has to make
    /// and a shared message hides which one.
    #[test]
    fn each_refusal_names_the_question_behind_it() {
        let cases: &[(&[ir::Op], &str)] = &[
            (
                &[
                    ir::Op::LoadInput { slot: ir::IoSlot::FrontFacing, comps: 1 },
                    ir::Op::Alu(ir::AluOp::Fadd, [ir::Src::id(ir::ValueId(0)); 3]),
                ],
                "built-in fragment input",
            ),
            /* a shadow look-up on a 3D texture: still refused, the
             * catch-all's example (an integer cube, 3D texture or array
             * selects since the stacked arms take the sampler's return
             * type) */
            (
                &[ir::Op::Tex {
                    dim: ir::TexDim::D3,
                    shadow: true,
                    proj: false,
                    ret: ir::ScalarType::F32,
                    sampler: 0,
                    coord: ir::Src::id(ir::ValueId(0)),
                    lod: ir::TexLod::Implicit,
                    offset: None,
                }],
                "texture fetch",
            ),
        ];
        for (instrs, want) in cases {
            let nodes = body(instrs.len());
            let m = vs(instrs, &nodes);
            let got = sel(&m, |r| match r {
                Err(SelectError::Unsupported(s)) => s,
                other => panic!("expected a named refusal, got {:?}", other.map(|_| ())),
            });
            assert!(got.contains(want), "refusal for {want:?} reads {got:?}");
        }
    }

    /// A leaf `if` is if-converted into a select per component of every
    /// slot an arm writes, and so is a nested one: each level joins its own
    /// arms, the outer select reading the inner's result as its then-value.
    /// A loop that leaves on data refuses, because this machine has no
    /// branch to fall back to.
    ///
    /// The GC7000 side measured that if-converting a nested `if` is
    /// quadratic and branches instead. The corpus's nested `if`s are one or
    /// two levels deep (a select per written component per level); the
    /// meaning is checked against the IR run with real branches in
    /// tests/usc_limits.rs, with every `if` driven both ways.
    #[test]
    fn a_leaf_if_and_a_nested_one_become_selects_and_an_unbounded_loop_runs_to_the_cap() {
        let locals = [ir::VarDecl { name: "c", ty: ir::Type::F32X4, array_len: 1 }];
        let instrs = [
            ir::Op::LoadInput { slot: ir::IoSlot::Attrib(0), comps: 4 },
            /* Computed, not folded: a store of a uniform read would be a
             * plain copy, which is the refusal this test is not about. */
            ir::Op::Alu(ir::AluOp::Fadd, [ir::Src::id(ir::ValueId(0)); 3]),
            ir::Op::StoreLocal {
                local: ir::LocalId(0),
                index: None,
                src: ir::Src::id(ir::ValueId(1)),
                write_mask: 0b1111,
            },
            ir::Op::LoadLocal { local: ir::LocalId(0), index: None, comps: 4 },
            ir::Op::StoreOutput { slot: ir::IoSlot::Position, src: ir::Src::id(ir::ValueId(3)) },
        ];
        /* 0..1 is the arm (the uniform read and the store); the body is the
         * attribute read, the `if`, the load and the output store. */
        let leaf = [
            ir::Node::Instr(ir::InstrId(1)),
            ir::Node::Instr(ir::InstrId(2)),
            ir::Node::Instr(ir::InstrId(0)),
            ir::Node::If {
                cond: ir::Src::id(ir::ValueId(0)),
                then_: ir::Range { first: 0, len: 2 },
                else_: ir::Range::EMPTY,
            },
            ir::Node::Instr(ir::InstrId(3)),
            ir::Node::Instr(ir::InstrId(4)),
        ];
        let m = ir::Module {
            instrs: &instrs,
            nodes: &leaf,
            locals: &locals,
            body: ir::Range { first: 2, len: 4 },
            uniform_dwords: 8,
            ..ir::Module::empty(SHC_STAGE_VERTEX)
        };
        let _s = store::test_lock();
        store::with_scratch(|a| {
            let s = select(&m, a).expect("a leaf `if` is if-converted");
            let sels = s.groups.iter().filter(|g| g.op == SelOp::Alu(ir::AluOp::Bcsel)).count();
            assert_eq!(sels, 4, "one select per component of the one written slot");
            /* Each select takes the then arm's register (the stored value's
             * own: a store moves the slot, it does not copy) and, as its
             * false operand, the slot's value from before the `if` (the
             * else arm left it), into a fresh register -- nothing is
             * written twice. */
            for (lane, g) in s.groups.iter().filter(|g| g.op == SelOp::Alu(ir::AluOp::Bcsel)).enumerate() {
                let lane = lane as u32;
                let v = |r: u32| Some(SelSrc::Virtual { v: VReg(r), mods: Mods::default() });
                assert_eq!(g.srcs[1], v(LANES + lane), "the then arm's value, value 1 lane {lane}");
                /* nothing stored to the slot before the `if`: its zero
                 * fill, read through the fill's copy (`forward_copies`) */
                assert_eq!(g.srcs[2], Some(SelSrc::Imm(0)), "the slot before the `if`");
                let Some(SelDst::Virtual(d)) = g.dst else { panic!("a select writes a register") };
                assert!(d.0 >= s.vregs - 16, "a fresh register");
            }
        })
        .unwrap();

        /* The same `if`, now inside another one's arm. */
        let nested = [
            ir::Node::Instr(ir::InstrId(1)),
            ir::Node::Instr(ir::InstrId(2)),
            ir::Node::If {
                cond: ir::Src::id(ir::ValueId(0)),
                then_: ir::Range { first: 0, len: 2 },
                else_: ir::Range::EMPTY,
            },
            ir::Node::Instr(ir::InstrId(0)),
            ir::Node::If {
                cond: ir::Src::id(ir::ValueId(0)),
                then_: ir::Range { first: 2, len: 1 },
                else_: ir::Range::EMPTY,
            },
            ir::Node::Instr(ir::InstrId(3)),
            ir::Node::Instr(ir::InstrId(4)),
        ];
        let m = ir::Module { nodes: &nested, body: ir::Range { first: 3, len: 4 }, ..m };
        store::with_scratch(|a| {
            let s = select(&m, a).expect("a nested `if` is if-converted");
            let sels: Vec<&SelGroup> = s.groups.iter().filter(|g| g.op == SelOp::Alu(ir::AluOp::Bcsel)).collect();
            assert_eq!(sels.len(), 8, "four selects for the inner `if`, four for the outer");
            /* The outer join's then-value is the inner join's result: what
             * the slot holds after the inner `if`, not its pre-`if` value. */
            for (inner, outer) in sels[..4].iter().zip(&sels[4..]) {
                let Some(SelDst::Virtual(d)) = inner.dst else { panic!("a select writes a register") };
                assert_eq!(outer.srcs[1], Some(SelSrc::Virtual { v: d, mods: Mods::default() }));
            }
        })
        .unwrap();

        /* A loop in the arm instead. A loop with a known trip count is
         * unrolled before selection (`unroll.rs`), one that also leaves on
         * data under flags; one with no bound at all (the body only breaks on
         * data) is counted at run time: kept as ONE loop, up to
         * UNIFORM_LOOP_CAP passes, inside the arm (both arms run, the join
         * keeps or drops what it computed). It was refused as "too long to
         * unroll" until loops could sit in an arm (the loops design, step 4). */
        let looped = [
            ir::Node::Break,
            ir::Node::Instr(ir::InstrId(1)),
            ir::Node::Instr(ir::InstrId(2)),
            ir::Node::If {
                cond: ir::Src::id(ir::ValueId(0)),
                then_: ir::Range { first: 0, len: 1 },
                else_: ir::Range::EMPTY,
            },
            ir::Node::Loop { body: ir::Range { first: 1, len: 3 }, do_while: false },
            ir::Node::Instr(ir::InstrId(0)),
            ir::Node::If {
                cond: ir::Src::id(ir::ValueId(0)),
                then_: ir::Range { first: 4, len: 1 },
                else_: ir::Range::EMPTY,
            },
            ir::Node::Instr(ir::InstrId(3)),
            ir::Node::Instr(ir::InstrId(4)),
        ];
        let m = ir::Module { nodes: &looped, body: ir::Range { first: 5, len: 4 }, ..m };
        store::with_scratch(|a| {
            let s = select(&m, a).expect("an unbounded loop in an arm runs to the cap");
            let count = |op: SelOp| s.groups.iter().filter(|g| g.op == op).count();
            assert_eq!((count(SelOp::LoopBegin), count(SelOp::LoopEnd)), (1, 1), "one loop, kept, not expanded");
            let cap = s.groups.iter().any(|g| {
                g.op == SelOp::Alu(ir::AluOp::Ile)
                    && g.srcs[0] == Some(SelSrc::Imm(crate::shaderc::online::powervr::unroll::UNIFORM_LOOP_CAP))
            });
            assert!(cap, "its back edge is bounded by the cap");
        })
        .unwrap();
    }
}
