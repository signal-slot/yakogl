// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2024 Imagination Technologies Ltd.
// Derived from Mesa 26.2.1 src/imagination/pco/pco_nir_pvfio.c (MIT).
// The upstream part stays under its licence (LICENSES/MIT.txt); our
// changes are Apache-2.0. See NOTICE.
//! The whole USC path for one shader, in one place: selection, preparation,
//! allocation, the output writes and the bytes.
//!
//! Every caller -- the surveys, the USC-2 diff, and the back end the GL core
//! calls -- goes through this function, so a measurement is always a
//! measurement of the path that ships. Before it existed each test composed
//! the stages itself, and a stage one of them skipped (the output addresses)
//! was a stage the others had no way to notice.

use super::alloc::{allocate, boundary_of, AllocError, Limits};
use super::assemble::{build_shader, vertex_output_writes, BuildError, OutWrite};
use super::prepare::{
    constants_in_place, index_high_shared, prepare_fused, share_common_with, ConstRoom, PrepareError, PrepareStats,
};
use super::scalar_share::share_scalars;
use super::sel::{SelGroup, VReg};
use super::select::{select_in, select_unorm, SelectError, Selected, SharedLayout};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::ir;
use crate::shaderc::SHC_STAGE_VERTEX;

/// Where the chain stopped, and why.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChainError {
    /// `build_vertex` was handed a fragment shader, or `build_fragment` a
    /// vertex shader.
    WrongStage,
    Select(SelectError),
    Prepare(PrepareError),
    Alloc(AllocError),
    Build(BuildError),
    /// A fragment shader that reads a varying: the iterators that evaluate
    /// one are not built.
    FragmentInputsNotBuilt,
    /// A fragment shader reading more than 16 varying vectors (each array
    /// element and each matrix column counts as one): the iterator tables
    /// hold 16.
    TooManyFragmentVaryings,
    /// A fragment shader writing anything but one `gl_FragColor` vec4: the
    /// only output path built is one RGBA8 colour.
    FragmentOutputsNotBuilt,
    /// The program built but cannot be described to the runtime.
    Record(super::abi::UscAbiError),
    OutOfScratch,
}

/// A built vertex shader, borrowing the scratch arena it was built in.
#[derive(Clone, Copy)]
pub struct Built<'a> {
    /// Bytes of `buf` the shader occupies.
    pub len: usize,
    pub temps: u16,
    pub shared: u16,
    pub vtx_in: u16,
    pub coeff: u16,
    /// The prepared program before allocation, and after.
    pub prepared: &'a [SelGroup],
    pub groups: &'a [SelGroup],
    /// The epilogue's writes, in the order it emits them.
    pub writes: &'a [OutWrite],
    /// What `prepare` rewrote.
    pub prep: PrepareStats,
    /// The sampler bindings the program samples, in descriptor order (the
    /// record lists these samplers; the driver places their descriptors
    /// before the uniform block).
    pub sampled: &'a [u8],
    /// The record's `native_cube` byte ([`native_flags`]), read off the
    /// selected program before its samples expand.
    pub native_cube: u8,
    /// A stage that declares a uniform block: the shared prefix and the
    /// address pair for its `ld` reads ([`UboPlace`]), whether or not a
    /// member read survives.
    pub ubo: Option<UboPlace>,
    /// The constants the program reads from the shared registers right past
    /// its uniforms ([`constants_to_shared`]).
    pub consts: &'a [u32],
}

/// Move `sel`'s constants to the shared registers right past the stage's
/// uniform array, `array` dwords from `base` (the descriptors' size), for
/// the reads that can name them there (`prepare::constants_in_place`).
/// Returns their values, which the draw appends to the array
/// (`shaderc::compiler_constants`); none when
///
/// - nobody has promised to append them (`shaderc::constants_appended`);
/// - the stage has no uniform and no texture: its draw uploads nothing, and
///   a few groups less would cost it a transfer program;
/// - the stage declares a uniform block (`blocks`), whose address pairs
///   follow the array's prefix, or reads one of the driver's words, which
///   sit where the constants would.
fn constants_to_shared<'a>(
    sel: Selected<'a>,
    a: &'a Arena<'a>,
    base: u16,
    array: u16,
    blocks: bool,
) -> Result<(Selected<'a>, &'a [u32]), ChainError> {
    use super::sel::{Bank, SelSrc};
    let end = u32::from(base) + u32::from(array);
    let past = |s: &SelSrc| matches!(s, SelSrc::Fixed { bank: Bank::Shared, reg, .. } if u32::from(*reg) >= end);
    if !crate::shaderc::constants_appended()
        || end == 0
        || blocks
        || end >= u32::from(super::prepare::SHARED_DIRECT_LIMIT)
        || sel.discard.is_some()
        || sel.groups.iter().any(|g| g.srcs.iter().flatten().any(past))
    {
        return Ok((sel, &[]));
    }
    let room = ConstRoom { first: end as u16, max: crate::shaderc::COMPILER_CONSTANTS_MAX as u16 };
    constants_in_place(sel, a, room).map_err(ChainError::Prepare)
}

/// Where a stage that declares a uniform block keeps what the back end
/// writes (docs/notes/pvr-ubo-memory-load.md §8.4, §9): the
/// default-block prefix the shared registers hold, `[0, prefix)` of the
/// stage's flat array from the first register past the descriptors (the
/// record's `uniform_sh_dwords`); the address pairs' first register,
/// absolute (the record's `ubo_addr_off1` less one), right after it: the
/// flat array's pair, then one pair for each of `blocks` blocks; and the
/// dwords of the flat array the code reads at all, `array_dwords`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UboPlace {
    pub prefix: u16,
    pub pair: u16,
    pub blocks: u16,
    pub array_dwords: u16,
}

/// What a PowerVR online record carries beside its `ShcShader`, in the
/// record's keep extent behind its `priv_` (`backend::codegen_priv`; read
/// back with `backend::pvr_ubo_record`), for a stage that declares a
/// uniform block (docs/notes/pvr-ubo-memory-load.md §8.4, §9):
///
/// - `ubo_addr_off1`: the first address pair's register plus one, absolute.
///   That pair holds the address of the draw's copy of the flat array; the
///   pair of block `k` (of the stage's block table) follows at
///   `ubo_addr_off1 - 1 + 2 + 2 * k`, `blocks` of them, each the address of
///   the range bound to that block. The back end writes all of them with
///   one DMA kick.
/// - `array_dwords`: the flat array's dwords the code reads, from dword 0:
///   every default row, and the blend constants of a variant that reads
///   them. Block member rows past them are not read: the code reads the
///   members in the bound buffers. Member rows below the last default row
///   are in it, but no read names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct UboRecord {
    pub ubo_addr_off1: u16,
    pub blocks: u16,
    pub array_dwords: u16,
}

/// What the chain leaves behind a record's `priv_`
/// (`backend::codegen_priv`), for a stage that has any of it.
#[derive(Clone, Copy, Debug)]
pub struct PrivRecord {
    /// A stage that declares a uniform block (`backend::pvr_ubo_record`).
    pub ubo: Option<UboRecord>,
    /// The numbers the code reads from the shared registers right past the
    /// `ShcShader::uniform_dwords` dwords of its array
    /// (`shaderc::compiler_constants`).
    pub consts: &'static [u32],
}

/// The shared layout of a stage that declares a uniform block
/// ([`SharedLayout`]), whether or not a member read survives; `None` only
/// when it declares none: then every uniform dword is a shared register and
/// the layout is today's.
///
/// A stage that declares a block and reads none of it is laid out too: the
/// record's `uniform_sh_dwords` 0 means the whole array (the back end's
/// `uniform_split`), and a 16384-byte block's dwords do not fit the 2048
/// shared registers. Laying the pair with no member read surviving
/// ([`ubo_place`]'s fallback) keeps the whole-array rule to block-free
/// stages.
///
/// The prefix the shared registers hold ends at the last default row before
/// the first member row: the front end places rows in declaration order, so
/// a default uniform declared after a block sits past the block's rows, and
/// the prefix must not take the block with it (a 16384-byte block would not
/// fit the shared registers). Selection reads a default row past the prefix
/// with `ld` too. Two things are read from the shared registers by place,
/// not through a uniform load: a stacked sampler's `pvr_layers_` count and,
/// in a blend variant that reads them, the blend constants the GL core
/// appends to the array (`blend_consts`, at `m.uniform_dwords`). When one
/// of them lies past that prefix, the prefix takes every default row and
/// those constants, the shared registers' extent before this layout.
///
/// A block member is read in place from its block's bound range, through
/// that block's address pair (§9): one pair for every block the stage
/// declares, after the flat array's pair. A stage that declares more than
/// [`crate::backend::GLES_MAX_STAGE_UBOS`] blocks, the most a draw hands
/// ranges for (and the `MAX_*_UNIFORM_BLOCKS` the GL core reports), is
/// refused.
fn shared_layout<'a>(
    m: &ir::Module<'_>,
    reflection: &crate::shaderc::online::reflect::Reflection<'_>,
    a: &'a Arena<'a>,
    blend_consts: bool,
) -> Result<Option<SharedLayout<'a>>, ChainError> {
    use super::ubo_rows::{MemberLoads, Row, UboRows};
    if reflection.block_members.is_empty() {
        return Ok(None);
    }
    if reflection.blocks.len() > crate::backend::GLES_MAX_STAGE_UBOS {
        return Err(ChainError::Build(BuildError::Unsupported(
            "a stage with more uniform blocks than MAX_VERTEX_UNIFORM_BLOCKS / MAX_FRAGMENT_UNIFORM_BLOCKS",
        )));
    }
    let rows = UboRows::build(a, reflection).map_err(|_| ChainError::OutOfScratch)?;
    let member = |d: u16| rows.row(u32::from(d)) != Row::Default;
    let first_member = reflection
        .block_members
        .iter()
        .filter_map(|bm| reflection.uniforms.get(usize::from(bm.row)))
        .map(|u| u32::from(u.dword_off))
        .min()
        .unwrap_or(u32::MAX);
    let defaults = || {
        m.uniforms
            .iter()
            .filter(|u| u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK && !member(u.dword_off))
            .map(|u| (u, u32::from(u.dword_off) + u32::from(u.dwords)))
    };
    let mut prefix = defaults().map(|(_, end)| end).filter(|&end| end <= first_member).max().unwrap_or(0);
    let by_place = defaults()
        .filter(|(u, _)| u.name.starts_with("pvr_layers_"))
        .map(|(_, end)| end)
        .chain(blend_consts.then_some(u32::from(m.uniform_dwords) + 4))
        .max()
        .unwrap_or(0);
    if by_place > prefix {
        prefix = defaults().map(|(_, end)| end).chain([by_place]).max().unwrap_or(0);
    }
    let pair = u16::try_from(prefix).map_err(|_| ChainError::OutOfScratch)?;
    let blocks = reflection.blocks.len() as u16;
    /* the flat array's dwords the code reads: every default row (a read
     * past the prefix is `ld` from the draw's copy of the array) and the
     * by-place constants; never a member row past them */
    let array_dwords = defaults().map(|(_, end)| end).chain([by_place, prefix]).max().unwrap_or(0);
    let array_dwords = u16::try_from(array_dwords).map_err(|_| ChainError::OutOfScratch)?;
    Ok(Some(SharedLayout { rows, loads: MemberLoads { on: true, pair, blocks }, array_dwords }))
}

/// The address pairs' absolute first register: `base`, the descriptors'
/// size `expand_samples` moved every shared read by, plus the relative
/// pair. Every `add64_32` reads one of the pairs there: checked, so the
/// record cannot name pairs the code does not read.
fn ubo_place(
    groups: &[SelGroup],
    layout: Option<&SharedLayout<'_>>,
    base: u16,
) -> Result<Option<UboPlace>, ChainError> {
    use super::sel::{Bank, SelOp, SelSrc};
    let Some(l) = layout else { return Ok(None) };
    let pair = base + l.loads.pair;
    let end = base + l.loads.end();
    for g in groups.iter().filter(|g| g.op == SelOp::Add64) {
        let ok = matches!(g.srcs[0], Some(SelSrc::Fixed { bank: Bank::Shared, reg, .. })
            if (pair..end).contains(&reg) && (reg - pair).is_multiple_of(2));
        if !ok {
            return Err(ChainError::Build(BuildError::Unsupported("an ld address outside the uniform address pairs")));
        }
    }
    Ok(Some(UboPlace { prefix: l.loads.pair, pair, blocks: l.loads.blocks, array_dwords: l.array_dwords }))
}

/// Every `ld` and every sample waits on its `wdf` before its runs are
/// touched (`verify::check_ld_waits`), before allocation and after. A
/// program that broke the rule would read data that never landed or have
/// its registers overwritten by the TPU: it is refused instead.
fn check_waits(groups: &[SelGroup]) -> Result<(), ChainError> {
    super::verify::check_ld_waits(groups).map_err(|_| {
        ChainError::Build(BuildError::Unsupported("an ld or a sample whose registers are touched before its wdf"))
    })
}

/// Build `m` into `buf`.
pub fn build_vertex<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
) -> Result<Built<'a>, ChainError> {
    build_vertex_in(m, None, limits, a, buf)
}

/// `build`, which shares the samples' data blocks when it is given `true`
/// and leaves there whether it shared any (`prepare::share_sample_data`). A
/// shared block holds its registers longer: a program that does not fit for
/// it is built again with a block for each sample, in the same scratch.
fn with_shared_blocks<T>(
    a: &Arena<'_>,
    mut build: impl FnMut(&mut bool) -> Result<T, ChainError>,
) -> Result<T, ChainError> {
    let mark = a.used();
    let mut blocks = true;
    match build(&mut blocks) {
        Err(ChainError::Alloc(AllocError::OutOfRegisters { .. })) if blocks => {
            // SAFETY: the failed build returned no reference into the arena
            // (its error holds none), and what it was given lies below
            // `mark`.
            unsafe { a.reset_to(mark) };
            build(&mut false)
        }
        r => r,
    }
}

/// [`build_vertex`] with the block members read with `ld` ([`SharedLayout`]).
fn build_vertex_in<'a>(
    m: &'a ir::Module<'a>,
    layout: Option<SharedLayout<'a>>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
) -> Result<Built<'a>, ChainError> {
    with_shared_blocks(a, |blocks| build_vertex_once(m, layout, limits, a, buf, blocks))
}

fn build_vertex_once<'a>(
    m: &'a ir::Module<'a>,
    layout: Option<SharedLayout<'a>>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
    blocks: &mut bool,
) -> Result<Built<'a>, ChainError> {
    let m = super::abi::with_matrix_varyings_split(m, a).map_err(|_| ChainError::OutOfScratch)?;
    if m.stage != SHC_STAGE_VERTEX {
        return Err(ChainError::WrongStage);
    }
    let sel = select_in(m, a, layout).map_err(ChainError::Select)?;
    /* Samples, as in a fragment shader: the data and result runs, the
     * uniform block moved past the descriptors. */
    let native_cube = native_flags(sel.groups);
    let (sel, sampled) = expand_samples(sel, m.uniforms, a)?;
    let ubo = ubo_place(sel.groups, layout.as_ref(), TEX_DESC_DWORDS * sampled.len() as u16)?;
    let invariant = invariant_slots(m, a)?;
    let (sel, prep): (Selected<'a>, PrepareStats) = prepare_fused(&sel, a, invariant).map_err(ChainError::Prepare)?;
    let sel = share_common_with(&sel, a, blocks).map_err(ChainError::Prepare)?;
    let base = TEX_DESC_DWORDS * sampled.len() as u16;
    let (sel, consts) = constants_to_shared(sel, a, base, m.uniform_dwords, layout.is_some())?;
    let sel = index_high_shared(&sel, a).map_err(ChainError::Prepare)?;
    /* the default's branch-or-predicate, on the arms' final groups */
    let sel = super::select::choose_if_lowering(sel, a).map_err(ChainError::Select)?;
    let bbuf =
        a.alloc_filled(4 * (sel.inputs.len() + sel.outputs.len()), VReg(0)).map_err(|_| ChainError::OutOfScratch)?;
    let boundary = boundary_of(&sel, bbuf).map_err(ChainError::Alloc)?;
    let al = allocate(sel.groups, limits, [], boundary, a).map_err(ChainError::Alloc)?;
    check_waits(sel.groups)?;
    check_waits(al.groups)?;

    let n_comp: usize = sel.outputs.iter().map(|(_, c)| c.iter().flatten().count()).sum();
    let wbuf = a
        .alloc_filled(n_comp, OutWrite { bank: super::sel::Bank::Temp, reg: 0, addr: 0 })
        .map_err(|_| ChainError::OutOfScratch)?;
    let outputs = super::abi::written_outputs(m, a).map_err(|_| ChainError::OutOfScratch)?;
    let nw = vertex_output_writes(sel.outputs, al.assignment, outputs, wbuf).map_err(ChainError::Build)?;
    let writes: &'a [OutWrite] = &wbuf[..nw];

    let len = build_shader(al.groups, writes, buf).map_err(ChainError::Build)?;
    Ok(Built {
        len,
        temps: al.temps,
        shared: al.shared,
        vtx_in: al.vtx_in,
        coeff: al.coeff,
        prepared: sel.groups,
        groups: al.groups,
        writes,
        prep,
        sampled,
        native_cube,
        ubo,
        consts,
    })
}

/// The output slots `m` declares invariant (section 4.6.1), which
/// [`prepare_fused`] computes without contraction.
fn invariant_slots<'a>(m: &ir::Module<'_>, a: &'a Arena<'a>) -> Result<&'a [ir::IoSlot], ChainError> {
    let n = m.outputs.iter().filter(|o| o.is_invariant()).count();
    let out = a.alloc_filled(n, ir::IoSlot::Position).map_err(|_| ChainError::OutOfScratch)?;
    for (o, d) in out.iter_mut().zip(m.outputs.iter().filter(|o| o.is_invariant())) {
        *o = d.slot();
    }
    Ok(out)
}

/// The largest shader image the chain builds into, in bytes. It was 16 KiB,
/// four times the vertex corpus peak (574 dwords); pco's own program for
/// sceneeffects' bloom (96bc0c44f5554256.frag) is 30,096 bytes with no loop
/// in it, so the online program for it is at least that long. It was then
/// 64 KiB, until dEQP-GLES3 `uniform_api.random.83`'s vertex shader (50
/// struct-array uniforms of matrices and samplers, each compared in line)
/// built to 75,832 bytes and `encode_closed` refused it ("the shader does
/// not fit the buffer"; tests/es3_uniform_random83_pvr.rs). Each compile takes the
/// buffer from the 4 MiB scratch arena, which that program still fits.
pub const MAX_IMAGE_BYTES: usize = 128 << 10;

/// The register-file bounds the product builds against. `temps` is the PDS
/// DOUTU field's measured 252. `shared` is what an operand can address: the
/// widest shared-register index field any source or destination form has is
/// 11 bits (`3b11i`, isa_tables.rs), 2048 registers. It was 1024 from
/// Mesa's rogue_hw_defs.h ROGUE_MAX_PIXEL_SHARED_REGISTERS, which Mesa uses
/// to size the device's coefficient pool, not as a per-program bound:
/// pco's own program for a Qt lit material (0259850a5e89b258.frag, light
/// arrays and matrices in its block) uses 1460 shared registers, and the
/// table path renders such materials on the board (principledmaterial,
/// board-verified). Before that it was a stand-in of 256 above the ES 1.00
/// corpus peak (79). The other two are stand-ins above every corpus peak
/// (vtx_in 21, coeff 0), asserted against those peaks in
/// `tests/usc_limits.rs`.
pub const LIMITS: Limits = Limits { temps: super::abi::USC_MAX_TEMPS, shared: 2048, vtx_in: 64, coeff: 64 };

/// A vertex shader all the way to its record: what the GL core receives.
/// The code is copied into `keep` by the record; everything else lives in
/// `a` and dies with it.
pub fn compile_vertex<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
) -> Result<crate::shaderc::ShcShader, ChainError> {
    compile_vertex_with(m, reflection, reflection.attribs, a)
}

/// [`compile_vertex`] with the attribute rows given apart from the rest of
/// the reflection: the link's layout moves them (`abi::with_attrib_map`).
pub fn compile_vertex_with<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    attribs: &'a [crate::shaderc::online::reflect::AttribRow<'a>],
    a: &'a Arena<'a>,
) -> Result<crate::shaderc::ShcShader, ChainError> {
    compile_vertex_named(m, reflection, attribs, a).map(|(sh, _)| sh)
}

pub use crate::shaderc::online::codegen::Named;

/// [`compile_vertex_with`], with the whole names of the rows it wrote.
pub fn compile_vertex_named<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    attribs: &'a [crate::shaderc::online::reflect::AttribRow<'a>],
    a: &'a Arena<'a>,
) -> Result<Named<'a>, ChainError> {
    let m = super::abi::with_matrix_varyings_split(m, a).map_err(|_| ChainError::OutOfScratch)?;
    let image = a.alloc_filled(MAX_IMAGE_BYTES, 0u8).map_err(|_| ChainError::OutOfScratch)?;
    let layout = shared_layout(m, reflection, a, false)?;
    let b = build_vertex_in(m, layout, LIMITS, a, image)?;
    /* Whole dwords: the shader closes on an 8-byte boundary. */
    let words = a.alloc_filled(b.len / 4, 0u32).map_err(|_| ChainError::OutOfScratch)?;
    for (w, c) in words.iter_mut().zip(image[..b.len].as_chunks::<4>().0) {
        *w = u32::from_le_bytes(*c);
    }
    let uniforms = uniform_rows_sampling(reflection, b.sampled, a)?;
    super::abi::assemble_named(&super::abi::UscProgram {
        stage: SHC_STAGE_VERTEX,
        code: words,
        temps: b.temps,
        io_out: super::abi::written_outputs(m, a).map_err(|_| ChainError::OutOfScratch)?,
        io_in: &[],
        attribs,
        attribs_read: super::abi::attribs_placed(m).map_err(ChainError::Record)?,
        uniforms,
        uniform_dwords: reflection.uniform_dwords,
        meta_off: None,
    })
    .map_err(ChainError::Record)
    .and_then(|(mut sh, names)| {
        record_vs_ids(&mut sh, m)?;
        /* a vertex shader that samples a cube as the TPU's own, or a 2D
         * array by its layer address */
        sh.native_cube = b.native_cube;
        record_priv(&mut sh, b.ubo, b.consts)?;
        Ok((sh, names))
    })
}

/// A stage that declares a uniform block: the record's
/// `uniform_sh_dwords`, the prefix the back end DMAs to the shared
/// registers, and its `ubo_addr_off1` ([`UboRecord`]). Every other record
/// (declares no block) keeps both as they were (0: the whole array, and no
/// pair). And the constants the stage reads from the shared registers
/// ([`constants_to_shared`]). A stage with neither has no [`PrivRecord`].
fn record_priv(sh: &mut crate::shaderc::ShcShader, ubo: Option<UboPlace>, consts: &[u32]) -> Result<(), ChainError> {
    if ubo.is_none() && consts.is_empty() {
        return Ok(());
    }
    if let Some(u) = ubo {
        sh.uniform_sh_dwords = u.prefix;
    }
    let keep = crate::shaderc::online::store::keep();
    let full = |_| ChainError::Record(super::abi::UscAbiError::OutOfMemory { left: keep.left() });
    let ubo = ubo.map(|u| UboRecord { ubo_addr_off1: u.pair + 1, blocks: u.blocks, array_dwords: u.array_dwords });
    let consts: &'static [u32] = if consts.is_empty() { &[] } else { keep.alloc_copy(consts).map_err(full)? };
    let rec = keep.alloc_copy(&[PrivRecord { ubo, consts }]).map_err(full)?;
    sh.priv_ = crate::shaderc::online::backend::codegen_priv(rec.as_ptr().cast());
    Ok(())
}

/// The record's `native_cube` byte for a program of `groups`: bit 0, it
/// samples a cube as the TPU's own (`smp` 3d, the draw binds the twiddled
/// copy of `gl::native_cube`); bit 1, it samples a 2D array by layer
/// address (`smp` `tao`, the draw binds the twiddled layer-major copy of
/// `gl::native_array`); bit 2, it samples a sampler3D as the TPU's own 3D
/// texture (`smp` 3d over a volume, the draw binds the twiddled copy of
/// `gl::native_vol`). All are decided after dead-code removal: a dead
/// look-up takes its sample with it and sets nothing. A `textureSize`
/// compiled for the TPU's own kind (`SelOp::NativeSize`) sets its kind's
/// bit too: it reads the copy's image word (one face's or one layer's size,
/// the depth field), which the stacked image's word does not hold.
pub fn native_flags(groups: &[SelGroup]) -> u8 {
    use super::sel::SelOp;
    use crate::shaderc::online::ir::TexDim;
    let (mut cube, mut array, mut vol) = (false, false, false);
    for (i, g) in groups.iter().enumerate() {
        match g.op {
            SelOp::Sample { cube: true, .. } => {
                /* a native 3D sample is a `dmn` 3d sample whose third
                 * coordinate is the volume's */
                if i > 0 && matches!(groups[i - 1].op, SelOp::SampleZ { vol: true }) {
                    vol = true;
                } else {
                    cube = true;
                }
            }
            SelOp::Sample { layer: true, .. } | SelOp::NativeSize(TexDim::D2Array) => array = true,
            SelOp::NativeSize(TexDim::D3) => vol = true,
            SelOp::NativeSize(TexDim::Cube) => cube = true,
            _ => {}
        }
    }
    u8::from(cube) | (u8::from(array) << 1) | (u8::from(vol) << 2)
}

/// ES 3.00 section 7.2: the depth a fragment shader writes is clamped to
/// [0, 1] when it reaches the depth test. `fsat` on the written value, as
/// the one new group after the program's own, and the output now names it --
/// the clamp Mesa's pco builds in front of the depth-feedback write
/// (`pco_nir_pvfio.c` :465 `nir_fsat`, feeding `O_DEPTHF`).
///
/// Mesa fuses the two into one group (pco_map.py group_map(O_DEPTHF) wires
/// the fsat result straight from `w0`); this builder keeps them apart -- the
/// clamp lands in a temporary the following group loads into `s0` through
/// its srcs section, as the kill path's test and the pixel write load their
/// temporaries.
fn clamp_depth_output<'a>(sel: Selected<'a>, a: &'a Arena<'a>) -> Result<Selected<'a>, ChainError> {
    use super::sel::{MachineOp, OpType, SelDst, SelGroup, SelOp, SelSrc};
    use crate::shaderc::online::arena::AVec;
    let oom = |_| ChainError::OutOfScratch;
    let mut groups: AVec<'a, SelGroup> = AVec::with_capacity(a, sel.groups.len() + 1).map_err(oom)?;
    for g in sel.groups {
        groups.push(a, *g).map_err(oom)?;
    }
    let v = VReg(sel.vregs);
    let mut outs: AVec<'a, (ir::IoSlot, [Option<SelSrc>; 4])> =
        AVec::with_capacity(a, sel.outputs.len()).map_err(oom)?;
    for &(slot, comps) in sel.outputs {
        if slot != ir::IoSlot::FragDepth {
            outs.push(a, (slot, comps)).map_err(oom)?;
            continue;
        }
        let x = comps[0].ok_or(ChainError::FragmentOutputsNotBuilt)?;
        groups
            .push(
                a,
                SelGroup {
                    op: SelOp::Machine(MachineOp::Fsat),
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(v)),
                    srcs: [Some(x), None, None],
                },
            )
            .map_err(oom)?;
        outs.push(a, (slot, [Some(SelSrc::Virtual { v, mods: super::sel::Mods::default() }), None, None, None]))
            .map_err(oom)?;
    }
    Ok(Selected { groups: groups.into_slice(), vregs: sel.vregs + 1, outputs: outs.into_slice(), ..sel })
}

/// A vertex record's `gl_VertexID` / `gl_InstanceID` fields: where the
/// vertex fetch writes them (`abi::vs_id_regs`), plus one; 0 when the shader
/// reads none -- as pco's records carry them.
pub fn record_vs_ids(sh: &mut crate::shaderc::ShcShader, m: &ir::Module<'_>) -> Result<(), ChainError> {
    let (vid, iid) = super::abi::vs_id_regs(m);
    let reg1 = |r: Option<u16>| -> Result<u8, ChainError> {
        r.map_or(Ok(0), |r| {
            u8::try_from(r + 1)
                .map_err(|_| ChainError::Record(super::abi::UscAbiError::AttribOutOfRange { index: r as usize }))
        })
    };
    sh.vs_vertex_id_reg1 = reg1(vid)?;
    sh.vs_instance_id_reg1 = reg1(iid)?;
    Ok(())
}

/// A built fragment shader: its bytes' length, its temporaries, and the
/// varyings it reads in the order their coefficients are laid out -- the
/// order the record must list them in.
pub struct BuiltFragment<'a> {
    pub len: usize,
    pub temps: u16,
    pub varyings: &'a [ir::IoDecl<'a>],
    /// The sampler bindings the program samples, in descriptor-slot order.
    pub sampled: &'a [u8],
    /// A shader that discards: where its epilogue reads the per-draw
    /// control word (absolute), for the record.
    pub meta_off: Option<u16>,
    /// A shader that reads `gl_FragCoord`: where its prologue reads the
    /// driver's y pair (scale, offset), absolute, for the record's
    /// `fragcoord_ytf_off`.
    pub ytf_off: Option<u16>,
    /// The program iterates `gl_FragCoord.z` (the record's `uses_z`) and
    /// `.w` (which needs W's set whatever the varyings: `uses_w`).
    pub frag_z: bool,
    pub frag_w: bool,
    /// The program samples a cube as the TPU's own (`smp` 3d, bit 0) or a
    /// 2D array by layer address (`smp` `tao`, bit 1): the record's
    /// `native_cube` byte ([`native_flags`]).
    pub native_cube: u8,
    /// The program writes `gl_FragDepth`: `clamp_depth_output` clamped it and
    /// the tail feeds it back with `depthf`, so the record sets
    /// [`ShcShader::writes_depth`](crate::shaderc::ShcShader::writes_depth)
    /// and the draw runs the DEPTH_FEEDBACK pass.
    pub depth_out: bool,
    /// A shader that reads `gl_FrontFacing`: where its prologue reads the
    /// driver's front-face op, absolute (the record's `fs_front_face_off1`
    /// less one).
    pub ff_off: Option<u16>,
    /// The program iterates `gl_PointCoord`, which the driver must set up
    /// (a point-sprite iterator) for the record's `uses_pntc`.
    pub uses_pntc: bool,
    /// A blend variant: its blend (whether it reads the pixel, for
    /// `uses_fbfetch`, and its target class, for `num_outputs`).
    pub blend: Option<super::blend::Blend>,
    /// Where it reads the blend colour, in dwords from the start of the
    /// uniform block (the record's `blend_consts_off`), when it does.
    pub blend_consts: Option<u16>,
    /// The pixel output registers the colours span (the record's
    /// `num_outputs`), when more than one output is written: the highest
    /// output location plus one. `None` for one output, which the record
    /// counts from its target class.
    pub output_regs: Option<u8>,
    /// An integer render target's variant (`ShcIntRt`): the pixel output
    /// dwords its packed colour takes (the record's `num_outputs`).
    pub int_dwords: Option<u8>,
    /// Targets stored to tile buffers, and the shared register of the first
    /// buffer's address pair (the record's `num_tile_buffers` and
    /// `tile_buffer_sh`), when a per-target list spills.
    pub tile_buffers: Option<(u8, u16)>,
    /// Block members read with `ld` ([`UboPlace`]).
    pub ubo: Option<UboPlace>,
    /// A multi key's program reads the pixel of some draw buffer (a blend
    /// or a colour mask that needs it, [`build_fragment_multi`]): the
    /// record's `uses_fbfetch`.
    pub multi_reads_pixel: bool,
    /// As [`Built::consts`], past the blend colour when the program reads it.
    pub consts: &'a [u32],
}

/// A fragment shader that writes one `gl_FragColor` and reads smooth
/// varyings, built into `buf`.
///
/// Each varying the program reads is evaluated into consecutive temporaries
/// before anything else runs (`fragment::iterate_group`), packed from
/// temporary 0 in declaration order. Selection names those values as
/// virtual registers; here every use becomes the fixed temporary the
/// iterator writes, and those temporaries are pinned so the allocator places
/// nothing else on them.
pub fn build_fragment<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
) -> Result<BuiltFragment<'a>, ChainError> {
    build_fragment_for(m, limits, a, buf, 0)
}

/// [`build_fragment`] for the blend variant `blend_key` (`blend.rs`): the
/// blend lowered into the program's tail. 0 is the shader as written.
pub fn build_fragment_for<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
    blend_key: u32,
) -> Result<BuiltFragment<'a>, ChainError> {
    if let Some((t, n)) = mixed_key_targets(blend_key) {
        return build_fragment_with(m, limits, a, buf, 0, Some(&t[..n]), None, None, None);
    }
    build_fragment_with(m, limits, a, buf, blend_key, None, None, None, None)
}

/// The per-target list a mixed key (`crate::target_key`,
/// docs/notes/pvr-int-mixed-targets.md section 2.2) carries, draw buffer
/// `i` at `[i]`, and how many; `None` for every other key, which compiles
/// as before. A per-target key is an integer target's key
/// ([`TargetPack::Int`]) or a one-class key ([`TargetPack::Class`]):
/// `shc_blend_key_rt(class)`, or the sRGB slot's
/// `shc_blend_key_target(SHC_RT_SRGB, 0)` (slot code 0x04), whose class
/// [`crate::shaderc::shc_blend_key_class`] reads from the sRGB tag -- the
/// class bits [30:31] alone would say F16.
pub fn mixed_key_targets(blend_key: u32) -> Option<([TargetPack; MAX_PACK_TARGETS], usize)> {
    let (keys, n) = crate::target_key::shc_blend_key_mixed_targets(blend_key)?;
    let mut t = [TargetPack::Class(crate::shaderc::SHC_RT_RGBA8); MAX_PACK_TARGETS];
    for (p, &k) in t.iter_mut().zip(&keys[..n]) {
        *p = match crate::shaderc::ShcIntRt::of_key(k) {
            Some(rt) => TargetPack::Int(rt),
            None => TargetPack::Class(crate::shaderc::shc_blend_key_class(k)),
        };
    }
    Some((t, n))
}

/// One draw buffer of a multi key ([`MultiKey`]): its target and the
/// channels `glColorMask` disables (bit 0 R .. 3 A, only channels the target
/// has).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MultiSlot {
    pub target: TargetPack,
    pub masked: u32,
}

impl MultiSlot {
    /// The channels the target has, as mask bits.
    pub const fn channels(&self) -> u32 {
        match self.target {
            TargetPack::Int(rt) => (1 << rt.channels) - 1,
            TargetPack::Class(crate::shaderc::SHC_RT_F16 | crate::shaderc::SHC_RT_F32) => 1,
            TargetPack::Class(_) => 0xf,
        }
    }

    /// Every channel disabled: the slot writes nothing (Mesa removes the
    /// store, nir_lower_blend.c:1052-1058), so its register keeps the pixel.
    pub const fn writes_nothing(&self) -> bool {
        self.masked == self.channels()
    }
}

/// A decoded 64-bit multi key (`crate::target_key::shc_blend_key_multi`,
/// docs/notes/pvr-blend-multi.md section 3.2): the blend word every float
/// target shares (0: the replace state) and draw buffer `i`'s slot at
/// `slots[i]`, `None` for no target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MultiKey {
    pub word: u32,
    pub slots: [Option<MultiSlot>; crate::target_key::SHC_MULTI_SLOTS],
}

impl MultiKey {
    /// The multi key `key` decodes to; `None` for any key that is not a
    /// canonical multi key (`shc_blend_key_multi_slots`).
    pub fn decode(key: u64) -> Option<MultiKey> {
        let (word, raw) = crate::target_key::shc_blend_key_multi_slots(key)?;
        let mut slots = [None; crate::target_key::SHC_MULTI_SLOTS];
        for (s, &v) in slots.iter_mut().zip(&raw) {
            let code = v & 0x1f;
            if code == 0 {
                continue;
            }
            /* the slot codes of src/core/target_key.rs: an integer layout's key
             * bits [5:9], or 0x10 | class << 2 */
            let target = if code & 3 != 0 {
                TargetPack::Int(crate::shaderc::ShcIntRt::of_key(code << 5)?)
            } else {
                TargetPack::Class((code >> 2) & 3)
            };
            *s = Some(MultiSlot { target, masked: v >> 5 });
        }
        Some(MultiKey { word, slots })
    }

    /// The present draw buffers as a dense per-target list (draw buffer `i`
    /// at `[i]`) and how many. Refused by name: no target at all, and a
    /// target after a gap, whose registers depend on the GL_NONE draw
    /// buffer's attachment, which the key does not carry (`pvr-r09`).
    pub fn targets(&self) -> Result<([TargetPack; MAX_PACK_TARGETS], usize), ChainError> {
        let unsupported = |why| ChainError::Build(BuildError::Unsupported(why));
        let n = self.slots.iter().take_while(|s| s.is_some()).count();
        if self.slots[n..].iter().any(Option::is_some) {
            return Err(unsupported("a multi key with a target after a GL_NONE draw buffer"));
        }
        if n == 0 || n > MAX_PACK_TARGETS {
            return Err(unsupported("a multi key with no target"));
        }
        let mut t = [TargetPack::Class(crate::shaderc::SHC_RT_RGBA8); MAX_PACK_TARGETS];
        for (p, s) in t.iter_mut().zip(self.slots.iter().flatten()) {
            *p = s.target;
        }
        Ok((t, n))
    }

    /// The channels each draw buffer's mask disables, 0 past the slots.
    pub fn masks(&self) -> [u32; MAX_PACK_TARGETS] {
        core::array::from_fn(|i| self.slots.get(i).copied().flatten().map_or(0, |s| s.masked))
    }

    /// Draw buffer `i`'s blend: the shared word with its class and mask
    /// ([`super::blend::Blend::for_slot`]); `None` for no target, an
    /// integer target (only masked), one drawn as written, and one that
    /// writes nothing.
    pub fn blend_of(&self, i: usize) -> Result<Option<super::blend::Blend>, ChainError> {
        match self.slots.get(i).copied().flatten() {
            Some(s @ MultiSlot { target: TargetPack::Class(class), masked }) if !s.writes_nothing() => {
                super::blend::Blend::for_slot(self.word, class, masked)
                    .map_err(|e| ChainError::Build(BuildError::Unsupported(e)))
            }
            _ => Ok(None),
        }
    }

    /// Does a blended slot read the blend colour (`glBlendColor`)?
    pub fn reads_constants(&self) -> bool {
        (0..self.slots.len()).any(|i| self.blend_of(i).ok().flatten().is_some_and(|b| b.reads_constants()))
    }
}

/// [`build_fragment`] for the 64-bit multi key `key` ([`MultiKey`],
/// docs/notes/pvr-blend-multi.md section 4): draw buffer `i` written from
/// output location `i` at its registers by the mrt layout, as
/// [`build_fragment_targets`] writes it, each float target blended with the
/// shared blend word for its own class and masked by its own mask
/// (`blend::step` reading its pixel from its own registers), each integer
/// target only masked (its masked fields kept from the pixel's packed
/// dwords), a target with every channel disabled not written at all.
///
/// Refused by name: a key that is not a canonical multi key, a target after
/// a gap, a blended or masked target spilled to a tile buffer, and
/// [`build_fragment_targets`]'s refusals.
pub fn build_fragment_multi<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
    key: u64,
) -> Result<BuiltFragment<'a>, ChainError> {
    let mk = MultiKey::decode(key).ok_or(ChainError::Build(BuildError::Unsupported("not a multi key")))?;
    build_fragment_with(m, limits, a, buf, 0, None, None, None, Some(&mk))
}

/// [`build_fragment`] for colour attachments of different classes, the
/// per-target list `targets` (up to [`MAX_PACK_TARGETS`], draw buffer `i`
/// written from output location `i`): each output packed for its own
/// target (`pack_target_outputs`) and written to the pixel output
/// registers the end-of-tile emit reads that attachment from
/// ([`target_out_regs`]); `output_regs` is the registers they span (the
/// record's `num_outputs`). A target [`target_layout`] spills is stored to
/// its tile buffer, whose address the driver puts in the shared registers
/// the record names (`tile_buffer_sh`, two per buffer). A written
/// gl_FragDepth is fed back before the writes, and a discard's kill test and
/// feedback come before them, as for one output (output 0's alpha keeps the
/// control word's alpha-to-one select, which ES 3.0 never turns on). No
/// blend applies and none is decoded here.
///
/// Refused by name: `pack_target_outputs`'s refusals.
pub fn build_fragment_targets<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
    targets: &[TargetPack],
) -> Result<BuiltFragment<'a>, ChainError> {
    build_fragment_with(m, limits, a, buf, 0, Some(targets), None, None, None)
}

/// The class of a plain replace key (`SHC_BLEND_KEY_REPLACE` with no colour
/// mask) for a float class other than RGBA8: F16X4, F16 or F32. A shader
/// with several colour outputs compiles such a key per target
/// ([`build_fragment_with`]); `None` for every other key.
fn replace_class(blend_key: u32) -> Option<u32> {
    use crate::shaderc::{shc_blend_key_rt, SHC_BLEND_KEY_REPLACE, SHC_RT_F16, SHC_RT_F16X4, SHC_RT_F32};
    [SHC_RT_F16X4, SHC_RT_F16, SHC_RT_F32]
        .into_iter()
        .find(|&c| blend_key == SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(c))
}

/// Whether `blend_key` names an RGBA8 target: the default program (key 0,
/// whose tail packs `u8888`) or a blend variant of that class.
fn unorm_key(blend_key: u32) -> bool {
    blend_key == 0
        || crate::shaderc::ShcIntRt::of_key(blend_key).is_none()
            && matches!(super::blend::Blend::from_key(blend_key),
                Ok(Some(b)) if b.class == crate::shaderc::SHC_RT_RGBA8)
}

/// One build's part in the feature `pvr-fetch-gang` (`fetch_gang.rs`): `on`
/// asks for the program with its independent fetches behind shared waits;
/// `found` is left saying whether the program has such fetches. Without the
/// feature nothing reads it.
#[derive(Clone, Copy, Default)]
#[cfg_attr(not(feature = "pvr-fetch-gang"), allow(dead_code))]
struct FetchGang {
    on: bool,
    found: bool,
}

/// [`build_fragment_for`]'s body, and [`build_fragment_targets`]'s when
/// `targets` is given (`blend_key` is then 0), and [`build_fragment_multi`]'s
/// when `multi` is (`blend_key` 0, `targets` `None`: the key's present draw
/// buffers are the list).
///
/// With the feature `pvr-fetch-gang`, a program of at least
/// `fetch_gang::MIN_GROUPS` groups that has independent fetches is built
/// again with them behind shared waits, and that program is kept when it is
/// shorter and as many pixel tasks fit the store (`fetch_gang.rs`); one that
/// takes more, or no longer fits the temporaries, is built as it was.
fn build_fragment_with<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
    blend_key: u32,
    targets: Option<&[TargetPack]>,
    layout: Option<SharedLayout<'a>>,
    rewrite: Option<SelectedRewrite>,
    multi: Option<&MultiKey>,
) -> Result<BuiltFragment<'a>, ChainError> {
    let build = |buf: &mut [u8], gang: &mut FetchGang| {
        build_fragment_scalars(m, limits, a, buf, blend_key, targets, layout, rewrite, multi, gang)
    };
    #[cfg(not(feature = "pvr-fetch-gang"))]
    {
        build(buf, &mut FetchGang::default())
    }
    #[cfg(feature = "pvr-fetch-gang")]
    {
        use super::fetch_gang::{resident_tasks, MIN_GROUPS};
        let size = |b: &Result<BuiltFragment<'a>, ChainError>, buf: &[u8]| {
            let b = b.as_ref().ok()?;
            Some((super::decode::for_each_group(buf.get(..b.len)?, |_, _| Ok(())).ok()?, b.temps))
        };
        let mark = a.used();
        let mut gang = FetchGang::default();
        let plain = build(buf, &mut gang);
        let Some(was) = size(&plain, buf).filter(|w| gang.found && w.0 >= MIN_GROUPS) else {
            return plain;
        };
        // SAFETY: of the build only the two numbers in `was` are kept, and
        // what it was given lies below `mark`.
        unsafe { a.reset_to(mark) };
        let ganged = build(buf, &mut FetchGang { on: true, found: false });
        if size(&ganged, buf).is_some_and(|n| n.0 < was.0 && resident_tasks(n.1) >= resident_tasks(was.1)) {
            return ganged;
        }
        // SAFETY: as above, and `ganged` is not read again.
        unsafe { a.reset_to(mark) };
        build(buf, &mut FetchGang::default())
    }
}

/// [`build_fragment_with`]'s build: the program as it is, or with its
/// repeated scalars merged.
#[allow(clippy::too_many_arguments)]
fn build_fragment_scalars<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
    blend_key: u32,
    targets: Option<&[TargetPack]>,
    layout: Option<SharedLayout<'a>>,
    rewrite: Option<SelectedRewrite>,
    multi: Option<&MultiKey>,
    gang: &mut FetchGang,
) -> Result<BuiltFragment<'a>, ChainError> {
    let mut build = |buf: &mut [u8], scalars: &mut bool| {
        let merge = *scalars;
        with_shared_blocks(a, |blocks| {
            *scalars = merge;
            build_fragment_once(m, limits, a, buf, blend_key, targets, layout, rewrite, multi, blocks, scalars, gang)
        })
    };
    let size = |b: &Result<BuiltFragment<'a>, ChainError>, buf: &[u8]| {
        let b = b.as_ref().ok()?;
        Some((super::decode::for_each_group(buf.get(..b.len)?, |_, _| Ok(())).ok()?, b.temps))
    };
    /* The program as it is, then with its repeated scalars merged
     * (`scalar_share.rs`) if it has any: the merged one is kept when it has
     * fewer groups and no more temporaries. */
    let mark = a.used();
    let mut scalars = false;
    let plain = build(buf, &mut scalars);
    if !scalars {
        return plain;
    }
    let was = size(&plain, buf);
    // SAFETY: of the build only the two numbers in `was` are kept, and what
    // it was given lies below `mark`.
    unsafe { a.reset_to(mark) };
    let merged = build(buf, &mut true);
    let now = size(&merged, buf);
    if now.is_some_and(|n| was.is_none_or(|w| n.0 < w.0 && n.1 <= w.1)) {
        return merged;
    }
    // SAFETY: as above, and `merged` is not read again.
    unsafe { a.reset_to(mark) };
    build(buf, &mut false)
}

/// `scalars`: merge the scalars the program repeats; when not, it is left
/// saying whether any arithmetic is repeated (`share_scalars`).
#[allow(clippy::too_many_arguments)]
fn build_fragment_once<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
    blend_key: u32,
    targets: Option<&[TargetPack]>,
    layout: Option<SharedLayout<'a>>,
    rewrite: Option<SelectedRewrite>,
    multi: Option<&MultiKey>,
    blocks: &mut bool,
    scalars: &mut bool,
    gang: &mut FetchGang,
) -> Result<BuiltFragment<'a>, ChainError> {
    #[cfg(not(feature = "pvr-fetch-gang"))]
    let _ = gang;
    let multi_list = match multi {
        Some(_) if blend_key != 0 || targets.is_some() => {
            return Err(ChainError::Build(BuildError::Unsupported("a multi key beside another key")));
        }
        Some(mk) => Some(mk.targets()?),
        None => None,
    };
    let targets = match &multi_list {
        Some((t, n)) => Some(&t[..*n]),
        None => targets,
    };
    let masks = multi.map_or([0; MAX_PACK_TARGETS], MultiKey::masks);
    /* A multi key's draw buffer 0 blended: its tail blends the alpha from
     * before alpha-to-one and applies the flag last, as one target's does,
     * so the pair is kept for it. */
    let keep_a2one = match multi {
        Some(mk) => mk.blend_of(0)?.is_some(),
        None => false,
    };
    let m = super::abi::with_matrix_varyings_split(m, a).map_err(|_| ChainError::OutOfScratch)?;
    use super::fragment::{coefficient_offsets, IterMode, Iterated};
    use super::sel::{Bank, Mods, SelDst, SelSrc};
    use crate::shaderc::online::arena::AVec;
    use crate::shaderc::online::ir::{IoKind, IoSlot};
    let oom = |_| ChainError::OutOfScratch;
    if m.stage != crate::shaderc::SHC_STAGE_FRAGMENT {
        return Err(ChainError::WrongStage);
    }
    let unorm = targets.is_none() && rewrite.is_none() && unorm_key(blend_key);
    let sel = if unorm { select_unorm(m, a, layout) } else { select_in(m, a, layout) }.map_err(ChainError::Select)?;
    /* An internal program's change to what selection made, before anything
     * reads it ([`compile_fragment_rewritten`]). */
    let sel = match rewrite {
        Some(f) => f(sel, a)?,
        None => sel,
    };
    /* Where the driver's words start: past the whole array, or past the
     * shared prefix and the address pair when members are read with `ld`
     * (docs/notes/pvr-ubo-memory-load.md §8.4). */
    let top = super::select::driver_top(m, layout.as_ref());
    /* Several colour outputs under the plain replace key of one class other
     * than RGBA8 (three R16F or RGBA16F attachments, dEQP's
     * `fragment_out.array.float`): every attachment is of that class, so
     * the draw is the per-target list [Class(c); n] with no blend, laid out
     * as a mixed key's ([`target_layout`]: three RGBA16F at r0-1, r2-3 and
     * tile buffer 0), which is where the end-of-tile emit reads each
     * attachment from. A blend variant still blends one colour and stays
     * refused below. */
    let mut class_list = [TargetPack::Class(crate::shaderc::SHC_RT_RGBA8); MAX_PACK_TARGETS];
    let (targets, blend_key) = match (targets, replace_class(blend_key)) {
        (None, Some(class)) => {
            let locs = sel.outputs.iter().filter_map(|(slot, _)| match *slot {
                ir::IoSlot::FragColor(loc) => Some(usize::from(loc)),
                _ => None,
            });
            let n = locs.clone().max().map_or(0, |l| l + 1);
            if locs.count() > 1 && n <= MAX_PACK_TARGETS {
                class_list[..n].fill(TargetPack::Class(class));
                (Some(&class_list[..n]), 0)
            } else {
                (None, blend_key)
            }
        }
        (t, _) => (t, blend_key),
    };
    /* Several colour outputs under one integer layout's key (no colour
     * mask) whose packed dwords pass the pixel's four output registers
     * (three RG32UI or RGBA16I attachments, dEQP's
     * `fragment_out.array.{int,uint}`; two RGBA32UI, its shader executor's
     * `modf` of `vec3`/`vec4`; three RGBA32UI; and the executor's matrix
     * results, a column an output: four RG32UI for `mat4x2`, four RGBA32UI
     * for `mat4x3` and `mat4`): every attachment is of that layout, so the
     * draw is the per-target list [Int(rt); n], laid out as a mixed key's
     * ([`target_layout`]: three RG32UI at r0-1, r2-3 and tile buffer 0; two
     * RGBA32UI at r0-3 and tile buffer 0; three or four at r0-3 and tile
     * buffers 0, 1, 2), which is where the end-of-tile emit reads each
     * attachment from. Outputs that fit the registers stay
     * [`pack_int_output`]'s, so their programs are unchanged; so does a
     * masked key's, which it refuses by name. */
    let mut int_list = [TargetPack::Class(crate::shaderc::SHC_RT_RGBA8); MAX_PACK_TARGETS];
    let (targets, blend_key) = match (targets, crate::shaderc::ShcIntRt::of_key(blend_key)) {
        (None, Some(rt)) if blend_key == crate::shaderc::shc_blend_key_int_rt(rt) => {
            let n = sel.outputs.len();
            let consecutive =
                (0..n).all(|loc| sel.outputs.iter().any(|(slot, _)| *slot == ir::IoSlot::FragColor(loc as u8)));
            let spills = n > 1 && n <= MAX_PACK_TARGETS && consecutive && n as u32 * rt.dwords() > 4 && {
                int_list[..n].fill(TargetPack::Int(rt));
                target_layout(&int_list[..n]).is_some()
            };
            if spills {
                (Some(&int_list[..n]), 0)
            } else {
                (None, blend_key)
            }
        }
        (t, _) => (t, blend_key),
    };
    /* Attachments of different classes: each integer target's output packed
     * here, the float and normalised ones at the tail; a written depth is
     * clamped below and fed back before the writes, as for one target. A
     * shader that discards carries alpha-to-one's pair; output 0's alpha
     * already has the control word's select applied (`select.rs`), and only
     * a blend variant reads the pair, so it is dropped here unless a multi
     * key blends draw buffer 0. A multi key's integer target is packed under
     * its own colour mask. */
    let sel = match targets {
        Some(t) => {
            let alpha_to_one = if keep_a2one { sel.alpha_to_one } else { None };
            pack_target_outputs(Selected { alpha_to_one, ..sel }, t, &masks[..t.len()], a)?
        }
        None => sel,
    };
    /* An integer render target: the output packed for its layout here, and
     * no blend from the key, which carries the layout instead. */
    let int_rt = crate::shaderc::ShcIntRt::of_key(blend_key);
    /* A written gl_FragDepth is neither packed as an integer colour nor
     * encoded with the sRGB curve: both rewrites treat every output as
     * colour, and both reset the key that the later refusal in the fragment
     * build reads, so the refusal is here, by name. */
    if sel.outputs.iter().any(|(slot, _)| *slot == ir::IoSlot::FragDepth) {
        if int_rt.is_some() {
            return Err(ChainError::Build(BuildError::Unsupported("gl_FragDepth with an integer render target")));
        }
        if blend_key == crate::shaderc::SHC_BLEND_KEY_SRGB_ENCODED {
            return Err(ChainError::Build(BuildError::Unsupported("gl_FragDepth with several sRGB attachments")));
        }
    }
    let mut int_dwords = None;
    let (sel, blend_key) = match int_rt {
        Some(rt) => {
            let (sel, n) = pack_int_output(sel, rt, (blend_key >> 26) & 0xf, a)?;
            int_dwords = Some(n);
            (sel, 0)
        }
        None if sel.outputs.iter().any(|(slot, _)| *slot == ir::IoSlot::FragDepth) => {
            (clamp_depth_output(sel, a)?, blend_key)
        }
        None => (sel, blend_key),
    };
    /* Several sRGB attachments: every output encoded here, then written as
     * RGBA8 bytes, as for RGBA8 attachments (no blend from the key). */
    let (sel, blend_key) = if blend_key == crate::shaderc::SHC_BLEND_KEY_SRGB_ENCODED {
        (encode_srgb_outputs(sel, a)?, 0)
    } else {
        (sel, blend_key)
    };

    /* The varyings read, in declaration order, and where each lands. */
    let mut listed: AVec<'a, ir::IoDecl<'a>> = AVec::new();
    for io in m.inputs.iter().filter(|io| io.kind == IoKind::Varying) {
        if sel.inputs.iter().any(|(slot, c)| *slot == IoSlot::Varying(io.location) && c.iter().any(Option::is_some)) {
            /* Smooth, iterated; centroid, iterated at the centroid;
             * flat, read from its plane's constant
             * (`fragment::Iterated::flat`). Noperspective is not
             * transcribed. */
            if !matches!(io.interp, ir::INTERP_SMOOTH | ir::INTERP_CENTROID | ir::INTERP_FLAT) {
                return Err(ChainError::FragmentInputsNotBuilt);
            }
            listed.push(a, *io).map_err(oom)?;
        }
    }
    if sel.inputs.iter().any(|(slot, _)| !matches!(slot, IoSlot::Varying(_) | IoSlot::PointCoord | IoSlot::FragCoord)) {
        return Err(ChainError::FragmentInputsNotBuilt);
    }
    /* `gl_PointCoord`, as pco lays it out: iterated with no divide
     * (`ditr`), in the eight coefficients straight after W's four when the
     * program iterates W, from 0 when it does not, before every varying
     * (pco_shc build-new, 2026-09-23: `ditr coff=0` alone, `coff=4` and a
     * varying at 12 beside one; Mesa vulkan/pco_shc.c allocates it right
     * after Z/W). */
    let pntc = sel.inputs.iter().find(|(slot, _)| *slot == IoSlot::PointCoord).map(|(_, r)| *r);
    let listed: &'a [ir::IoDecl<'a>] = listed.into_slice();
    let mut comps = [0u8; 16];
    let mut coffs = [0u16; 16];
    if listed.len() > comps.len() {
        return Err(ChainError::TooManyFragmentVaryings);
    }
    for (c, io) in comps.iter_mut().zip(listed) {
        *c = io.components;
    }
    coefficient_offsets(&comps[..listed.len()], &mut coffs).map_err(ChainError::Build)?;
    let mut iterated: AVec<'a, Iterated> = AVec::new();
    let mut dest = 0u16;
    /* `gl_FragCoord.z` / `.w`, as pco lays them out (pco_shc build-new,
     * 2026-09-24: `fs_in POS(z/w)` at cf0, one coefficient set each, Z
     * before W; a varying after both from cf8): Z's set first when .z is
     * read (the record's `uses_z`), then W's -- present when .w is read or
     * any varying is listed (`uses_w`) -- and each plane iterated with no
     * divide, as `gl_PointCoord` is. */
    let zw = sel.inputs.iter().find(|(slot, _)| *slot == IoSlot::FragCoord).map_or([None; 2], |(_, l)| [l[2], l[3]]);
    let z_set = if zw[0].is_some() { 4 } else { 0 };
    let has_w = zw[1].is_some() || !listed.is_empty();
    if zw[0].is_some() {
        iterated.push(a, Iterated { dest, coff: 0, woff: z_set, count: 1, mode: IterMode::Linear }).map_err(oom)?;
        dest += 1;
    }
    if zw[1].is_some() {
        iterated.push(a, Iterated { dest, coff: z_set, woff: z_set, count: 1, mode: IterMode::Linear }).map_err(oom)?;
        dest += 1;
    }
    /* The record iterates W exactly when it lists a varying (`abi.rs`,
     * `uses_w`) or the program reads gl_FragCoord.w. */
    let w = z_set + if has_w { 4 } else { 0 };
    let shift = z_set + if pntc.is_some() { 8 } else { 0 };
    if pntc.is_some() {
        iterated.push(a, Iterated { dest, coff: w, woff: z_set, count: 2, mode: IterMode::Linear }).map_err(oom)?;
        dest += 2;
    }
    for (i, io) in listed.iter().enumerate() {
        let mode = match io.interp {
            ir::INTERP_FLAT => IterMode::Flat,
            ir::INTERP_CENTROID => IterMode::Centroid,
            _ => IterMode::Perspective,
        };
        iterated
            .push(a, Iterated { dest, coff: coffs[i] + shift, woff: z_set, count: io.components, mode })
            .map_err(oom)?;
        dest += io.components as u16;
    }
    let iterated: &'a [Iterated] = iterated.into_slice();
    let pinned_n = dest;

    /* Every read of an input value becomes its fixed temporary. */
    let fixed_of = |v: VReg| -> Option<u16> {
        for (slot, lanes) in sel.inputs {
            for (lane, x) in lanes.iter().enumerate() {
                if *x == Some(v) {
                    /* the iterators in order: z, w, the point coordinate,
                     * the varyings */
                    let planes = usize::from(zw[0].is_some()) + usize::from(zw[1].is_some());
                    if *slot == IoSlot::FragCoord {
                        return Some(iterated[usize::from(lane == 3 && zw[0].is_some())].dest);
                    }
                    if *slot == IoSlot::PointCoord {
                        return Some(iterated[planes].dest + lane as u16);
                    }
                    let IoSlot::Varying(loc) = slot else { return None };
                    let i = listed.iter().position(|io| io.location == *loc)?;
                    return Some(iterated[planes + i + usize::from(pntc.is_some())].dest + lane as u16);
                }
            }
        }
        None
    };
    let rewrite = |s: SelSrc| -> SelSrc {
        match s {
            SelSrc::Virtual { v, mods } => match fixed_of(v) {
                Some(r) => SelSrc::Fixed { bank: Bank::Temp, reg: r, mods },
                None => s,
            },
            other => other,
        }
    };
    /* Where a smooth varying component's plane starts in the coefficient
     * file (`SelOp::PlaneCoeff`): its iterator's `coff`, four per
     * component. */
    let plane_of = |v: VReg| -> Option<u16> {
        let planes = usize::from(zw[0].is_some()) + usize::from(zw[1].is_some()) + usize::from(pntc.is_some());
        for (slot, lanes) in sel.inputs {
            let IoSlot::Varying(loc) = slot else { continue };
            let Some(lane) = lanes.iter().position(|x| *x == Some(v)) else { continue };
            let i = listed.iter().position(|io| io.location == *loc)?;
            let it = iterated.get(planes + i)?;
            return (it.mode == IterMode::Perspective).then_some(it.coff + 4 * lane as u16);
        }
        None
    };
    let groups = a.alloc_copy(sel.groups).map_err(oom)?;
    for g in groups.iter_mut() {
        if let Some(SelDst::Virtual(v)) = g.dst {
            if fixed_of(v).is_some() {
                return Err(ChainError::FragmentInputsNotBuilt);
            }
        }
        /* A plane's A or B coefficient: a move from its register -- W's
         * set at `z_set` (W is iterated whenever a varying is), or the
         * varying component's. */
        if let super::sel::SelOp::PlaneCoeff { term } = g.op {
            let base = match g.srcs[0] {
                None if has_w => z_set,
                Some(SelSrc::Virtual { v, .. }) => plane_of(v).ok_or(ChainError::FragmentInputsNotBuilt)?,
                _ => return Err(ChainError::FragmentInputsNotBuilt),
            };
            g.op = super::sel::SelOp::Copy;
            g.ty = super::sel::OpType::F32;
            g.srcs = [
                Some(SelSrc::Fixed { bank: Bank::Coeff, reg: base + u16::from(term), mods: Mods::default() }),
                None,
                None,
            ];
            continue;
        }
        for s in g.srcs.iter_mut().flatten() {
            *s = rewrite(*s);
        }
    }
    let outputs = a.alloc_copy(sel.outputs).map_err(oom)?;
    for (_, c) in outputs.iter_mut() {
        for s in c.iter_mut().flatten() {
            *s = rewrite(*s);
        }
    }
    let discard = sel.discard.map(rewrite);
    let alpha_to_one = sel.alpha_to_one.map(|(x, f)| (rewrite(x), rewrite(f)));
    /* Every read names its register now: what is left of the list is the
     * iterations to issue, the first run of smooth varyings as one. */
    let iterated = super::fragment::widen_first_run(a.alloc_copy(iterated).map_err(oom)?);
    /* before the samples expand: a native 3D sample is told from a cube's by
     * the coordinate group in front of it, which the expansion consumes */
    let native_cube = native_flags(groups);
    let sel = Selected { groups, vregs: sel.vregs, outputs, inputs: &[], discard, alpha_to_one };
    let (sel, sampled) = expand_samples(sel, m.uniforms, a)?;
    let ubo = ubo_place(sel.groups, layout.as_ref(), TEX_DESC_DWORDS * sampled.len() as u16)?;

    let invariant = invariant_slots(m, a)?;
    let sel: Selected<'a> = prepare_fused(&sel, a, invariant).map_err(ChainError::Prepare)?.0;
    let sel = if *scalars {
        share_scalars(&sel, a).map_err(ChainError::Prepare)?.0
    } else {
        let mark = a.used();
        *scalars = share_scalars(&sel, a).is_ok_and(|(_, merged)| merged > 0);
        // SAFETY: nothing of the merged program is kept but the count.
        unsafe { a.reset_to(mark) };
        sel
    };
    let sel = share_common_with(&sel, a, blocks).map_err(ChainError::Prepare)?;
    /* The front-face op only when the program still reads it: a
     * gl_FrontFacing whose value nothing used is gone, and pco's record then
     * asks for no op either (8ad4bf6d52933374.frag). */
    let read_at = |d: u16| {
        let at = TEX_DESC_DWORDS * sampled.len() as u16 + d;
        sel.groups.iter().any(|g| {
            g.srcs.iter().flatten().any(|s| matches!(s, SelSrc::Fixed { bank: Bank::Shared, reg, .. } if *reg == at))
        })
    };
    let ff_live = super::select::ff_dword_at(m, top).filter(|&d| read_at(d));
    /* gl_FragCoord's y pair likewise: a shader reading only .z or .w reads
     * no pair. */
    let ytf_live = super::select::ytf_dword_at(m, top).filter(|&d| read_at(d));
    /* The blend colour takes the four dwords past the uniforms. */
    let blend_colour = super::blend::Blend::from_key(blend_key).ok().flatten().is_some_and(|b| b.reads_constants())
        || multi.is_some_and(MultiKey::reads_constants);
    let array = m.uniform_dwords + if blend_colour { 4 } else { 0 };
    let base = TEX_DESC_DWORDS * sampled.len() as u16;
    let (sel, consts) = constants_to_shared(sel, a, base, array, layout.is_some())?;
    /* After the two scans above: they look for direct reads of those words. */
    let sel = index_high_shared(&sel, a).map_err(ChainError::Prepare)?;
    /* the default's branch-or-predicate, on the arms' final groups */
    let sel = super::select::choose_if_lowering(sel, a).map_err(ChainError::Select)?;
    /* Independent fetches behind one wait, on the groups the allocator
     * places (`fetch_gang.rs`). */
    #[cfg(feature = "pvr-fetch-gang")]
    let sel = {
        let (sel, gangs) = super::fetch_gang::gang_fetches(sel, a, gang.on).map_err(oom)?;
        gang.found |= gangs > 0;
        sel
    };
    /* A shader that writes nothing (it computes locals and stores none):
     * pco's program is one control `nop` that ends it.
     * Everything else it computed is dead. */
    if sel.outputs.is_empty() && sel.discard.is_none() && sel.groups.is_empty() && iterated.is_empty() {
        let len = super::assemble::build_empty_fragment_shader(buf).map_err(ChainError::Build)?;
        return Ok(BuiltFragment {
            len,
            temps: 0,
            varyings: listed,
            sampled,
            meta_off: None,
            ytf_off: None,
            ff_off: None,
            frag_z: false,
            frag_w: false,
            native_cube: 0,
            depth_out: false,
            uses_pntc: false,
            /* It writes no colour, so there is nothing to blend. */
            blend: None,
            blend_consts: None,
            output_regs: None,
            int_dwords: None,
            tile_buffers: None,
            ubo: None,
            multi_reads_pixel: false,
            consts: &[],
        });
    }
    /* One gl_FragColor, or several outputs (`layout(location = n) out`,
     * gl_FragData[n]), each at its own location. */
    /* A written gl_FragDepth is the clamped value `clamp_depth_output`
     * left, handed to the ISP before the one colour's write -- pco places
     * its depth feedback ahead of the first colour store
     * (`pco_nir_pvfio.c` `pvfio_emit_feedback`). */
    let depth_comps = sel.outputs.iter().find(|(slot, _)| *slot == ir::IoSlot::FragDepth).map(|(_, c)| c);
    let n_colour = sel.outputs.len() - usize::from(depth_comps.is_some());
    let single = n_colour == 1 && sel.outputs.iter().any(|(slot, _)| *slot == ir::IoSlot::FragColor(0));
    if !sel.outputs.iter().all(|(slot, _)| matches!(slot, ir::IoSlot::FragColor(_) | ir::IoSlot::FragDepth)) {
        return Err(ChainError::FragmentOutputsNotBuilt);
    }
    let bbuf = a.alloc_filled(4 * sel.outputs.len() + 3, VReg(0)).map_err(oom)?;
    let boundary = boundary_of(&sel, bbuf).map_err(ChainError::Alloc)?;
    let al =
        allocate(sel.groups, limits, (0..pinned_n).map(|r| (Bank::Temp, r)), boundary, a).map_err(ChainError::Alloc)?;
    check_waits(sel.groups)?;
    check_waits(al.groups)?;
    let resolve = |comps: &[Option<SelSrc>; 4]| -> Result<[(Bank, u16); 4], ChainError> {
        let mut colour = [(Bank::Temp, 0u16); 4];
        for (c, s) in colour.iter_mut().zip(comps.iter()) {
            *c = match s {
                Some(SelSrc::Virtual { v, mods }) if *mods == Mods::default() => {
                    let r = *al.assignment.get(v.0 as usize).ok_or(ChainError::FragmentOutputsNotBuilt)?;
                    if r == super::alloc::UNASSIGNED {
                        return Err(ChainError::FragmentOutputsNotBuilt);
                    }
                    (Bank::Temp, r)
                }
                Some(SelSrc::Fixed { bank, reg, mods }) if *mods == Mods::default() => (*bank, *reg),
                _ => return Err(ChainError::FragmentOutputsNotBuilt),
            };
        }
        Ok(colour)
    };
    let mut colour = match sel.outputs.iter().find(|(slot, _)| matches!(slot, ir::IoSlot::FragColor(_))) {
        Some((_, comps)) if single => resolve(comps)?,
        _ => [(Bank::Temp, 0u16); 4],
    };
    /* The depth's register: `resolve` takes four components, and the clamped
     * depth is one, given four times. */
    let depth = match depth_comps {
        Some(c) => Some(resolve(&[c[0]; 4])?[0].1),
        None => None,
    };
    /* The discard flag's register, for the feedback test. */
    let discard = match sel.discard {
        None => None,
        Some(SelSrc::Virtual { v, .. }) => {
            let r = *al.assignment.get(v.0 as usize).ok_or(ChainError::FragmentOutputsNotBuilt)?;
            if r == super::alloc::UNASSIGNED {
                return Err(ChainError::FragmentOutputsNotBuilt);
            }
            Some(r)
        }
        Some(_) => return Err(ChainError::FragmentOutputsNotBuilt),
    };
    /* Alpha-to-one's pair, for a blend variant: the alpha before it, and
     * the flag the tail applies after the blend. */
    let reg_of = |s: SelSrc| -> Result<u16, ChainError> {
        let SelSrc::Virtual { v, .. } = s else { return Err(ChainError::FragmentOutputsNotBuilt) };
        let r = *al.assignment.get(v.0 as usize).ok_or(ChainError::FragmentOutputsNotBuilt)?;
        if r == super::alloc::UNASSIGNED {
            return Err(ChainError::FragmentOutputsNotBuilt);
        }
        Ok(r)
    };
    let alpha_to_one = match sel.alpha_to_one {
        Some((x, f)) => Some((reg_of(x)?, reg_of(f)?)),
        None => None,
    };
    /* Selection reads the control word at the end of the block, and
     * `expand_samples` moved the block past the descriptors: the same sum
     * gives the absolute register the driver DMAs to. */
    let base = TEX_DESC_DWORDS * sampled.len() as u16;
    let meta_off = discard.map(|_| base + super::select::meta_dword_at(m, top));
    let ytf_off = ytf_live.map(|d| base + d);
    let ff_off = ff_live.map(|d| base + d);
    let free = al.temps.max(pinned_n);
    /* A blend variant: the constants (`glBlendColor`), when a factor reads
     * them, are four dwords the GL core appends to the uniform block, as it
     * does for pco's variants -- where the control word and gl_FragCoord's
     * pair also sit, so those are refused together for now. */
    let blend = super::blend::Blend::from_key(blend_key).map_err(|e| ChainError::Build(BuildError::Unsupported(e)))?;
    /* A multi key's constants are the same four words, read by every
     * blended draw buffer. */
    let reads_constants = blend.is_some_and(|b| b.reads_constants()) || multi.is_some_and(MultiKey::reads_constants);
    let blend_consts = match reads_constants {
        true => {
            if discard.is_some() || ytf_off.is_some() || ff_off.is_some() {
                return Err(ChainError::Build(BuildError::Unsupported(
                    "a constant-colour blend in a shader that discards or reads gl_FragCoord or gl_FrontFacing",
                )));
            }
            /* The tail reads the four words straight from the shared file,
             * after `index_high_shared` ran: refuse what it cannot name. */
            if u32::from(base) + u32::from(m.uniform_dwords) + 3 >= u32::from(super::prepare::SHARED_DIRECT_LIMIT) {
                return Err(ChainError::Build(BuildError::Unsupported(
                    "blend constants past sh255 (the blend tail has no indexed read built)",
                )));
            }
            Some(m.uniform_dwords)
        }
        false => None,
    };
    /* A blend variant blends the alpha from before alpha-to-one, and the
     * tail applies the flag to the blended colour (pco's order). */
    let mut a2one_flag = None;
    if let (Some(_), Some((alpha, flag))) = (blend, alpha_to_one) {
        colour[3] = (Bank::Temp, alpha);
        a2one_flag = Some(flag);
    }
    let mut output_regs = None;
    let mut multi_reads_pixel = false;
    let mut tile_buffers = None;
    let (len, temps) = if let Some(t) = targets {
        /* Attachments of different classes: output i at target i's
         * registers or tile buffer, packed for it (`pack_target_outputs`
         * packed the integer ones already). */
        use super::assemble::{TargetOut, TargetPlace};
        let lay = target_layout(t).ok_or(ChainError::FragmentOutputsNotBuilt)?;
        /* The tile buffers' address pairs: after everything else the
         * program reads from the shared file (pco_shc's
         * `data.common.shareds`), so the driver appends them to the block it
         * DMAs; the stores name them directly. */
        let sh = if lay.tile_buffers != 0 {
            let end = [
                u32::from(base) + u32::from(top),
                u32::from(al.shared),
                meta_off.map_or(0, |o| u32::from(o) + 1),
                ff_off.map_or(0, |o| u32::from(o) + 1),
                ytf_off.map_or(0, |o| u32::from(o) + 2),
            ]
            .into_iter()
            .max()
            .unwrap_or(0);
            if end + 2 * u32::from(lay.tile_buffers) > u32::from(super::prepare::SHARED_DIRECT_LIMIT) {
                return Err(ChainError::Build(BuildError::Unsupported(
                    "tile-buffer addresses past sh255 (the store names them directly)",
                )));
            }
            tile_buffers = Some((lay.tile_buffers, end as u16));
            end as u16
        } else {
            0
        };
        let mut outs =
            [(TargetPlace::Register(0), TargetOut::Packed { dwords: [(Bank::Temp, 0); 4], n: 1 }); MAX_PACK_TARGETS];
        let mut placed = 0;
        for (i, (target, &(slot, n))) in t.iter().zip(lay.place.iter()).enumerate() {
            let Some((_, comps)) = sel.outputs.iter().find(|(slot, _)| *slot == ir::IoSlot::FragColor(i as u8)) else {
                continue;
            };
            /* A multi key's draw buffer: one with every channel disabled
             * is not written; a float one blended and masked by its tail; an
             * integer one was packed under its mask (reading the pixel when
             * the mask is partial). */
            let mslot = multi.and_then(|mk| mk.slots[i]);
            if mslot.is_some_and(|s| s.writes_nothing()) {
                continue;
            }
            let slot_blend = match multi {
                Some(mk) => mk.blend_of(i)?,
                None => None,
            };
            let out = match (*target, slot_blend) {
                (TargetPack::Int(_), _) => {
                    multi_reads_pixel |= mslot.is_some_and(|s| s.masked != 0);
                    TargetOut::Packed { dwords: resolve(comps)?, n }
                }
                (TargetPack::Class(_), Some(b)) => {
                    multi_reads_pixel |= b.reads_pixel();
                    let mut colour = resolve(comps)?;
                    /* draw buffer 0's alpha from before alpha-to-one, the
                     * flag applied after the blend (`keep_a2one`) */
                    let mut a2one = None;
                    if let (0, Some((alpha, flag))) = (i, alpha_to_one) {
                        colour[3] = (Bank::Temp, alpha);
                        a2one = Some(flag);
                    }
                    TargetOut::Blended { blend: b, colour, consts: blend_consts.map(|c| base + c), a2one }
                }
                /* an sRGB target's colour, clamped by `pack_target_outputs`,
                 * is packed as RGBA16F's halves */
                (TargetPack::Class(crate::shaderc::SHC_RT_SRGB), None) => {
                    TargetOut::Colour { class: crate::shaderc::SHC_RT_F16X4, colour: resolve(comps)? }
                }
                (TargetPack::Class(class), None) => TargetOut::Colour { class, colour: resolve(comps)? },
            };
            let place = match slot {
                TargetSlot::Register { first } => TargetPlace::Register(u16::from(first)),
                TargetSlot::TileBuffer { index } => TargetPlace::TileBuffer { sh: sh + 2 * u16::from(index) },
            };
            outs[placed] = (place, out);
            placed += 1;
        }
        /* a multi key may disable every channel of every draw buffer: the
         * program then writes no colour */
        if placed == 0 && multi.is_none() {
            return Err(ChainError::FragmentOutputsNotBuilt);
        }
        output_regs = Some(lay.output_regs);
        super::assemble::build_fragment_shader_targets(iterated, al.groups, &outs[..placed], discard, depth, free, buf)
            .map_err(ChainError::Build)?
    } else if let Some(n) = int_dwords {
        /* the packed dwords, written as they are (`pack_int_output`) */
        let dwords = &colour[..usize::from(n)];
        super::assemble::build_fragment_shader_packed(iterated, al.groups, dwords, discard, free, buf)
            .map_err(ChainError::Build)?
    } else if single {
        let blend_arg = blend.map(|b| (b, blend_consts.map(|c| base + c), a2one_flag));
        let build = |free: u16, buf: &mut [u8]| {
            super::assemble::build_fragment_shader_blended(
                iterated, al.groups, colour, discard, free, blend_arg, depth, buf,
            )
            .map_err(ChainError::Build)
        };
        let (len, temps) = build(free, buf)?;
        /* YAKOGL_FRAGMENT_TAIL_LOW=1 (host tests): take the relocation path
         * for every shader, so the differential tests prove it computes
         * what the ordinary tail does. */
        #[cfg(feature = "host-test")]
        let force_low = std::env::var_os("YAKOGL_FRAGMENT_TAIL_LOW").is_some();
        #[cfg(not(feature = "host-test"))]
        let force_low = false;
        if (temps > limits.temps || force_low) && temps > free {
            /* The tail (the colour copies, the pack, a blend's scratch, the
             * depth feedback) normally takes fresh temporaries above
             * everything the allocator placed, which costs a shader at the
             * top of the file the few it does not have (Qt Quick 3D's
             * environment-map prefilter: 250 placed, 255 declared, 252 the
             * file). By the tail every temporary but the colour, the kill
             * flag, a written depth's register and alpha-to-one's pair is
             * dead (its `depthf` reads that register through the tail's srcs
             * load, so the reused run must leave it where the allocator
             * placed it), so the lowest run of temporaries that avoids those
             * and the pinned iterator temporaries (0..pinned_n) serves the
             * same program. The declared count
             * stays the allocator's high-water mark, which the arithmetic
             * reaches. Only a shader that would otherwise be refused takes
             * this path, so every other program's words are unchanged. */
            let tail = temps - free;
            let avoid = |r: u16| {
                colour.iter().any(|(b, x)| *b == Bank::Temp && *x == r)
                    || discard == Some(r)
                    || depth == Some(r)
                    || alpha_to_one.is_some_and(|(a, f)| a == r || f == r)
                    || r < pinned_n
            };
            let run = (0..free.saturating_sub(tail)).find(|&k| (k..k + tail).all(|r| !avoid(r)));
            match run {
                Some(k) => {
                    let (len, t) = build(k, buf)?;
                    (len, free.max(t))
                }
                None => (len, temps),
            }
        } else {
            (len, temps)
        }
    } else {
        /* Several outputs: RGBA8 attachments, one pixel output register
         * each, in location order (src/pvr/backend.rs emits attachment i
         * from register i when every attachment is 8-bit, and when every one
         * is sRGB, whose colours `encode_srgb_outputs` encoded). A 32-bit
         * blend key carries one target's class and mask, so it is refused
         * here: several blended or masked outputs take a 64-bit multi key
         * ([`build_fragment_multi`], which never reaches this branch). So is
         * alpha-to-one, which only a blend variant applies. */
        use super::assemble::MAX_RGBA8_OUTPUTS;
        let unsupported = |why| ChainError::Build(BuildError::Unsupported(why));
        if blend.is_some() {
            return Err(unsupported("a blend variant of a shader with more than one colour output"));
        }
        if alpha_to_one.is_some() {
            return Err(unsupported("alpha-to-one in a shader with more than one colour output"));
        }
        if n_colour > MAX_RGBA8_OUTPUTS {
            return Err(unsupported("more colour outputs than the pixel's four output registers"));
        }
        let mut outs = [(0u16, [(Bank::Temp, 0u16); 4]); MAX_RGBA8_OUTPUTS];
        let mut placed = 0;
        for (slot, comps) in sel.outputs.iter() {
            let ir::IoSlot::FragColor(loc) = *slot else { continue };
            outs[placed] = (u16::from(loc), resolve(comps)?);
            placed += 1;
        }
        let outs = &mut outs[..placed];
        outs.sort_unstable_by_key(|(loc, _)| *loc);
        output_regs = outs.last().map(|(loc, _)| *loc as u8 + 1);
        super::assemble::build_fragment_shader_outputs(iterated, al.groups, outs, discard, depth, free, buf)
            .map_err(ChainError::Build)?
    };
    /* YAKOGL_FRAGMENT_TEMPS_DUMP=1 (host tests): where a fragment program's
     * temporaries go, for a shader near the top of the file. */
    #[cfg(feature = "host-test")]
    if std::env::var_os("YAKOGL_FRAGMENT_TEMPS_DUMP").is_some() {
        std::eprintln!(
            "fragment chain: allocator temps {} (shared {}), first free temp {}, built temps {} (limit {}), blend {}, single {}",
            al.temps, al.shared, free, temps, limits.temps, blend.is_some(), single
        );
    }
    if temps > limits.temps {
        return Err(ChainError::Alloc(AllocError::OutOfRegisters {
            file: super::alloc::RegFile::Temp,
            needed: temps as usize,
        }));
    }
    Ok(BuiltFragment {
        len,
        temps,
        varyings: listed,
        sampled,
        meta_off,
        ytf_off,
        ff_off,
        frag_z: zw[0].is_some(),
        frag_w: zw[1].is_some(),
        native_cube,
        depth_out: depth.is_some(),
        uses_pntc: pntc.is_some(),
        blend,
        blend_consts,
        output_regs,
        int_dwords,
        tile_buffers,
        ubo,
        multi_reads_pixel,
        consts,
    })
}

/// The colour of a fragment shader drawn into an integer render target,
/// packed into the target's dwords: what Mesa's pco does for a pure integer
/// format (pco_nir_pvfio.c `pack_to_format`, :149-218) -- a 32-bit channel
/// is its own dword, unchanged (:180-182); narrower channels are bit-inserted
/// into the dword they share, each masked to its width and shifted to its
/// place (`nir_bitfield_insert_imm`, :184-198), never converted, rounded or
/// clamped: 16-bit channels two to a dword (R | G << 16, B | A << 16), 8-bit
/// four (R | G << 8 | B << 16 | A << 24), RGB10_A2UI one dword of
/// 10/10/10/2. A channel the target lacks is dropped. The groups are added
/// after the program's own, and the output's components become the packed
/// dwords, which [`super::assemble::build_fragment_shader_packed`] writes to
/// pixel outputs 0.. as they are.
///
/// Several colour outputs (dEQP's shader executor writes modf's `out0` and
/// `out1` to two integer attachments of one layout): each is packed for the
/// key's layout, output `n` into the pixel's dwords from `n * d`, `d` the
/// layout's dword count -- the registers `src/pvr/backend.rs` emits
/// attachment `n` from when every attachment has that layout (a 64-bit
/// source then starts at an even register, as the emit asks). The key
/// carries one layout: attachments of different layouts are the caller's to
/// refuse. Returned with the dwords written (the record's `num_outputs`).
///
/// A colour mask on the target's channels (`mask`, the key's [26:29], bit
/// k set: channel k is not written) keeps those channels' stored bits, as
/// the blend variants keep a masked float channel (`blend.rs`): the program
/// reads the pixel's packed dwords from the pixel output registers (`mbyp`
/// with `olchk`, the read pco's blend variants make; the record says
/// `uses_fbfetch`, [`int_rt_reads_pixel`]), and each dword it writes is
/// `(old & keep) | new`, `keep` the bits of its masked fields and `new` the
/// unmasked fields bit-inserted as above. A dword whose fields are all
/// masked (a masked 32-bit channel, or the whole target masked) is the old
/// dword as it is. The GL core keys a mask of every channel of the target
/// only when some channel it lacks is still written (`gl::draw`
/// current_blend_key); that program writes the pixel back unchanged.
///
/// Refused by name: a shader that writes anything but colour outputs at the
/// consecutive locations 0.., and outputs that take more than the pixel's
/// four output registers.
fn pack_int_output<'a>(
    sel: Selected<'a>,
    rt: crate::shaderc::ShcIntRt,
    mask: u32,
    a: &'a Arena<'a>,
) -> Result<(Selected<'a>, u8), ChainError> {
    use super::sel::{OpType, SelDst, SelOp, SelSrc};
    use crate::shaderc::online::arena::AVec;
    let unsupported = |why| ChainError::Build(BuildError::Unsupported(why));
    let oom = |_| ChainError::OutOfScratch;
    let mask = mask & ((1u32 << rt.channels) - 1);
    /* output n is sel.outputs[at[n]]; every location 0..count is written */
    let count = sel.outputs.len();
    let mut at = [0usize; 4];
    let not_consecutive = || unsupported("an integer render target written from other than colour outputs 0..");
    if count == 0 || count > at.len() {
        return Err(not_consecutive());
    }
    let mut seen = 0u32;
    for (i, (slot, _)) in sel.outputs.iter().enumerate() {
        match *slot {
            ir::IoSlot::FragColor(loc) if usize::from(loc) < count && seen & (1 << loc) == 0 => {
                seen |= 1 << loc;
                at[usize::from(loc)] = i;
            }
            _ => return Err(not_consecutive()),
        }
    }
    let per = rt.dwords();
    if per * count as u32 > 4 {
        return Err(unsupported("integer colour outputs past the pixel's four output registers"));
    }
    let mut groups: AVec<'a, SelGroup> = AVec::with_capacity(a, sel.groups.len() + 15 * count).map_err(oom)?;
    for g in sel.groups {
        groups.push(a, *g).map_err(oom)?;
    }
    let mut vregs = sel.vregs;
    let mut emit = |op: SelOp, ty: OpType, srcs: [Option<SelSrc>; 3]| -> Result<SelSrc, ChainError> {
        let v = VReg(vregs);
        vregs += 1;
        groups.push(a, SelGroup { op, ty, dst: Some(SelDst::Virtual(v)), srcs }).map_err(oom)?;
        Ok(SelSrc::Virtual { v, mods: super::sel::Mods::default() })
    };
    let mut packed: [Option<SelSrc>; 4] = [None; 4];
    for (o, &i) in at[..count].iter().enumerate() {
        let at = (o as u32 * per) as usize;
        let out = &mut packed[at..at + per as usize];
        insert_int_channels(&sel.outputs[i].1, rt, mask, &mut emit, out)?;
        keep_masked_fields(rt, mask, at as u16, &mut emit, out)?;
    }
    let n = (per * count as u32) as usize;
    let first = packed[0].ok_or(ChainError::FragmentOutputsNotBuilt)?;
    /* the components past the packed dwords are never written; they repeat
     * the first so the output reads as complete */
    let comps = core::array::from_fn(|k| if k < n { packed[k] } else { Some(first) });
    let outputs = a.alloc_copy(&[(ir::IoSlot::FragColor(0), comps)]).map_err(oom)?;
    Ok((Selected { groups: groups.into_slice(), vregs, outputs, alpha_to_one: None, ..sel }, n as u8))
}

/// The fields of an integer target's channels that `mask` disables (bit k:
/// channel k), kept from the pixel: each dword of `packed` (one output's,
/// [`insert_int_channels`] filled it) that holds such a field becomes
/// `(old & keep) | new`, `old` the pixel's dword read from pixel output
/// register `reg0 + dword` and `keep` the masked fields' bits; a dword whose
/// fields are all masked becomes `old` as it is. Nothing for a zero mask.
fn keep_masked_fields(
    rt: crate::shaderc::ShcIntRt,
    mask: u32,
    reg0: u16,
    emit: &mut impl FnMut(
        super::sel::SelOp,
        super::sel::OpType,
        [Option<super::sel::SelSrc>; 3],
    ) -> Result<super::sel::SelSrc, ChainError>,
    packed: &mut [Option<super::sel::SelSrc>],
) -> Result<(), ChainError> {
    use super::sel::{Bank, OpType, SelOp, SelSrc};
    use ir::AluOp::{Iand, Ior};
    /* the bits of each dword that its masked fields hold */
    let mut keep = [0u32; 4];
    for c in (0..u32::from(rt.channels)).filter(|c| mask & (1 << c) != 0) {
        let (dword, offset, width) = int_field(rt, c);
        keep[dword as usize] |= if width == 32 { u32::MAX } else { ((1u32 << width) - 1) << offset };
    }
    for (dword, &bits) in keep[..packed.len()].iter().enumerate().filter(|(_, b)| **b != 0) {
        let pixout = SelSrc::Fixed {
            bank: Bank::Special,
            reg: super::assemble::PIXOUT0 + reg0 + dword as u16,
            mods: super::sel::Mods::default(),
        };
        let old = emit(SelOp::Copy, OpType::U32, [Some(pixout), None, None])?;
        let d = &mut packed[dword];
        *d = Some(match *d {
            /* every field of the dword masked */
            None => old,
            Some(new) => {
                let kept = emit(SelOp::Alu(Iand), OpType::U32, [Some(old), Some(SelSrc::Imm(bits)), None])?;
                emit(SelOp::Alu(Ior), OpType::U32, [Some(new), Some(kept), None])?
            }
        });
    }
    Ok(())
}

/// Channel `c` of an integer target's packed value: (dword, bit offset,
/// width), as [`pack_int_output`] lays the channels out.
fn int_field(rt: crate::shaderc::ShcIntRt, c: u32) -> (u32, u32, u32) {
    match rt.bits {
        32 => (c, 0, 32),
        16 => (c / 2, 16 * (c % 2), 16),
        8 => (0, 8 * c, 8),
        _ => (0, 10 * c, if c == 3 { 2 } else { 10 }),
    }
}

/// One colour output's channels bit-inserted into an integer target's
/// dwords `packed` (`None` until a channel lands in one), skipping those
/// `mask` names (bit k: channel k): a 32-bit channel copied, a narrower one
/// masked to its width, shifted to its place and or-ed in. The groups go
/// through `emit`, in channel order ([`pack_int_output`],
/// [`pack_target_outputs`]).
fn insert_int_channels(
    comps: &[Option<super::sel::SelSrc>; 4],
    rt: crate::shaderc::ShcIntRt,
    mask: u32,
    emit: &mut impl FnMut(
        super::sel::SelOp,
        super::sel::OpType,
        [Option<super::sel::SelSrc>; 3],
    ) -> Result<super::sel::SelSrc, ChainError>,
    packed: &mut [Option<super::sel::SelSrc>],
) -> Result<(), ChainError> {
    use super::sel::{OpType, SelOp, SelSrc};
    use ir::AluOp::{Iand, Ior, Ishl};
    for c in 0..u32::from(rt.channels) {
        let x = comps[c as usize].ok_or(ChainError::FragmentOutputsNotBuilt)?;
        if mask & (1 << c) != 0 {
            continue;
        }
        let (dword, offset, width) = int_field(rt, c);
        let v = if width == 32 {
            /* its own register: the output's value moved there as it is */
            emit(SelOp::Copy, OpType::U32, [Some(x), None, None])?
        } else {
            /* masked unless the shift drops the bits above the field */
            let v = if offset + width < 32 {
                emit(SelOp::Alu(Iand), OpType::U32, [Some(x), Some(SelSrc::Imm((1 << width) - 1)), None])?
            } else {
                x
            };
            if offset != 0 {
                emit(SelOp::Alu(Ishl), OpType::S32, [Some(v), Some(SelSrc::Imm(offset)), None])?
            } else {
                v
            }
        };
        let d = &mut packed[dword as usize];
        *d = Some(match *d {
            None => v,
            Some(acc) => emit(SelOp::Alu(Ior), OpType::U32, [Some(acc), Some(v), None])?,
        });
    }
    Ok(())
}

/// The most colour attachments a per-target list ([`TargetPack`]) names:
/// one per draw buffer, the pixel's four output registers shared among them
/// (RC14: the four draw buffers of `src/core/gpu/pvr/mrt_layout.rs`, four one-dword
/// targets at registers 0..3).
pub const MAX_PACK_TARGETS: usize = crate::backend::GLES_MAX_TARGETS;

/// What one colour attachment of a draw into attachments of different
/// classes takes from its fragment output: draw buffer `i` is written from
/// output location `i`, packed for its own target, at the pixel output
/// registers [`target_out_regs`] gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetPack {
    /// A pure integer target: the output bit-inserted into its layout's
    /// dwords with no conversion, as `pack_int_output` packs it.
    Int(crate::shaderc::ShcIntRt),
    /// A float or normalised target of class `SHC_RT_RGBA8`, `_F16X4`,
    /// `_F16` or `_F32` (`gles_surf_rt_class`): packed as the single-class
    /// program packs it with no blend. `SHC_RT_SRGB`, an SRGB8_ALPHA8
    /// target beside an integer one: its colour clamped to [0, 1] (`fsat`)
    /// and packed as RGBA16F's four halves, which the PBE encodes on store,
    /// as the one-target sRGB replace variant writes it.
    Class(u32),
}

impl TargetPack {
    /// The pixel output dwords the target's source takes: what
    /// src/pvr/backend.rs `surf_out_dwords` counts for its format (an
    /// integer layout's packed dwords, two for RGBA16F and for sRGB's
    /// halves, one otherwise).
    pub const fn dwords(&self) -> u32 {
        match *self {
            TargetPack::Int(rt) => rt.dwords(),
            TargetPack::Class(crate::shaderc::SHC_RT_F16X4 | crate::shaderc::SHC_RT_SRGB) => 2,
            TargetPack::Class(_) => 1,
        }
    }
}

/// Where each target of `targets` takes its source in the pixel's four
/// output registers, (first register, dwords) per target and (0, 0) past
/// the list: the rule of the end-of-tile emit in src/pvr/backend.rs, which
/// reads attachment `i` from there -- the targets in order, each straight
/// after the one before, but a source of two dwords or more starting on an
/// even register (pbe2_in_xe), so one register may be skipped. `None` for
/// an empty list, one longer than [`MAX_PACK_TARGETS`], or one that runs
/// past the fourth register (the emit stores no such attachment from the
/// output registers).
pub fn target_out_regs(targets: &[TargetPack]) -> Option<[(u8, u8); MAX_PACK_TARGETS]> {
    if targets.is_empty() || targets.len() > MAX_PACK_TARGETS {
        return None;
    }
    let mut regs = [(0u8, 0u8); MAX_PACK_TARGETS];
    let mut out = 0u32;
    for (r, t) in regs.iter_mut().zip(targets) {
        let n = t.dwords();
        let start = if n >= 2 && out & 1 != 0 { out + 1 } else { out };
        if start + n > 4 {
            return None;
        }
        *r = (start as u8, n as u8);
        out = start + n;
    }
    Some(regs)
}

/// Where one target of a per-target list goes ([`target_layout`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetSlot {
    /// Pixel output registers `first..first + dwords`.
    Register { first: u8 },
    /// Tile buffer `index` (the index-th spilled target), from dword 0.
    TileBuffer { index: u8 },
}

/// The placement of a per-target list's colour targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetLayout {
    /// Each target's place and dwords (`targets` of them are meaningful).
    pub place: [(TargetSlot, u8); MAX_PACK_TARGETS],
    pub targets: u8,
    /// Output registers the register targets span (the record's
    /// `num_outputs`).
    pub output_regs: u8,
    /// Spilled targets: the last `tile_buffers` (the record's
    /// `num_tile_buffers`).
    pub tile_buffers: u8,
}

/// Where each target of `targets` takes its dwords: `src/core/gpu/pvr/mrt_layout.rs`
/// `layout` ("layout B", the rule the end-of-tile programs and the back end
/// read; the copy here is the compiler's, built without the back end, and
/// `tests/es3_pvr_mrt4.rs` holds it to `layout` for every list). The targets
/// in order, each at the next free output register, one of two dwords or
/// more on an even one, never back-filled; the first that does not fit and
/// every one after it spilled to tile buffers 0, 1, 2. `None` for an empty
/// list and one longer than [`MAX_PACK_TARGETS`]: every spill of up to four
/// targets has its captured end-of-tile program (two targets with the second
/// spilled and three with the last two since `eot2_tb1` and `eot3_tb12`).
pub fn target_layout(targets: &[TargetPack]) -> Option<TargetLayout> {
    if targets.is_empty() || targets.len() > MAX_PACK_TARGETS {
        return None;
    }
    let mut place = [(TargetSlot::Register { first: 0 }, 0u8); MAX_PACK_TARGETS];
    let (mut next, mut spilled) = (0u32, 0u8);
    for (p, t) in place.iter_mut().zip(targets) {
        let d = t.dwords();
        let first = if d >= 2 { (next + 1) & !1 } else { next };
        *p = if spilled == 0 && first + d <= 4 {
            next = first + d;
            (TargetSlot::Register { first: first as u8 }, d as u8)
        } else {
            spilled += 1;
            (TargetSlot::TileBuffer { index: spilled - 1 }, d as u8)
        };
    }
    let n = targets.len() as u8;
    Some(TargetLayout { place, targets: n, output_regs: next as u8, tile_buffers: spilled })
}

/// The colour outputs of a fragment shader drawn into the per-target list
/// `targets`: output location `i` is target `i`'s, and each output for an
/// integer target ([`TargetPack::Int`]) becomes its packed dwords (the
/// components past them repeat the first), bit-inserted as
/// [`pack_int_output`] does with no colour mask; an output for a float or
/// normalised target stays the colour, which
/// [`super::assemble::build_fragment_shader_targets`] packs. A target the
/// shader writes no output for gets none.
///
/// A written gl_FragDepth passes through untouched.
///
/// `masks[i]` (a multi key's, empty for none) is the channels
/// `glColorMask` disables on target `i`: an integer target's masked fields
/// are kept from the pixel at its registers ([`keep_masked_fields`], as
/// [`pack_int_output`] keeps them), and one with every channel disabled is
/// left unpacked (it is not written).
///
/// An sRGB target's ([`TargetPack::Class`] `SHC_RT_SRGB`) four channels are
/// each clamped to [0, 1] here (`fsat`, as pco's `nir_fsat` before the F16
/// pack of an sRGB format), and the tail packs them as RGBA16F's halves.
///
/// A colour output at a location past the list (a draw buffer with no
/// attachment, ES 3.0 4.2.1) is dropped: the program writes nothing for it.
///
/// Refused by name: a class outside RGBA8, F16X4, F16, F32 and sRGB, a list
/// that [`target_layout`] cannot lay out (empty or too long), an output that
/// is neither the depth nor a colour, and a masked integer target spilled to
/// a tile buffer.
fn pack_target_outputs<'a>(
    sel: Selected<'a>,
    targets: &[TargetPack],
    masks: &[u32],
    a: &'a Arena<'a>,
) -> Result<Selected<'a>, ChainError> {
    use super::sel::SelDst;
    use crate::shaderc::online::arena::AVec;
    use crate::shaderc::{SHC_RT_F16, SHC_RT_F16X4, SHC_RT_F32, SHC_RT_RGBA8, SHC_RT_SRGB};
    let unsupported = |why| ChainError::Build(BuildError::Unsupported(why));
    let oom = |_| ChainError::OutOfScratch;
    if targets.iter().any(|t| {
        matches!(t, TargetPack::Class(c) if !matches!(*c, SHC_RT_RGBA8 | SHC_RT_F16X4 | SHC_RT_F16 | SHC_RT_F32 | SHC_RT_SRGB))
    }) {
        return Err(unsupported("a per-target class other than RGBA8, F16X4, F16, F32 or sRGB"));
    }
    if target_layout(targets).is_none() {
        return Err(unsupported("attachments of different classes with no layout (none, or more than four)"));
    }
    if sel.outputs.iter().any(|(slot, _)| !matches!(*slot, ir::IoSlot::FragColor(_) | ir::IoSlot::FragDepth)) {
        return Err(unsupported("a fragment output that is neither a colour nor the depth"));
    }
    let mut groups: AVec<'a, SelGroup> = AVec::with_capacity(a, sel.groups.len() + 15 * targets.len()).map_err(oom)?;
    for g in sel.groups {
        groups.push(a, *g).map_err(oom)?;
    }
    let mut vregs = sel.vregs;
    let mut emit = |op: super::sel::SelOp,
                    ty: super::sel::OpType,
                    srcs: [Option<super::sel::SelSrc>; 3]|
     -> Result<super::sel::SelSrc, ChainError> {
        let v = VReg(vregs);
        vregs += 1;
        groups.push(a, SelGroup { op, ty, dst: Some(SelDst::Virtual(v)), srcs }).map_err(oom)?;
        Ok(super::sel::SelSrc::Virtual { v, mods: super::sel::Mods::default() })
    };
    let lay = target_layout(targets).ok_or(ChainError::FragmentOutputsNotBuilt)?;
    /* A colour output at a location the list has no target for (no draw
     * buffer, or no attachment behind it) is discarded (ES 3.0 4.2.1): its
     * store is dropped here, and the groups that computed it are left to
     * the allocator as values nothing reads. */
    let outputs = a.alloc_copy(sel.outputs).map_err(oom)?;
    let mut kept = 0;
    for i in 0..outputs.len() {
        if !matches!(outputs[i].0, ir::IoSlot::FragColor(loc) if usize::from(loc) >= targets.len()) {
            outputs[kept] = outputs[i];
            kept += 1;
        }
    }
    let outputs = &mut outputs[..kept];
    for (slot, comps) in outputs.iter_mut() {
        let ir::IoSlot::FragColor(loc) = *slot else { continue };
        if targets[usize::from(loc)] == TargetPack::Class(SHC_RT_SRGB) {
            /* the unsigned normalised target's colour, clamped before the
             * halves are packed (the PBE's encode reads them as they are) */
            for c in comps.iter_mut() {
                if let Some(x) = *c {
                    let op = super::sel::SelOp::Machine(super::sel::MachineOp::Fsat);
                    *c = Some(emit(op, super::sel::OpType::F32, [Some(x), None, None])?);
                }
            }
            continue;
        }
        let TargetPack::Int(rt) = targets[usize::from(loc)] else { continue };
        let all = (1u32 << rt.channels) - 1;
        let mask = masks.get(usize::from(loc)).copied().unwrap_or(0) & all;
        /* every channel disabled: the target is not written (the builder
         * skips it), so there is nothing to pack */
        if mask == all {
            continue;
        }
        let mut packed = [None; 4];
        let n = rt.dwords() as usize;
        insert_int_channels(comps, rt, mask, &mut emit, &mut packed[..n])?;
        if mask != 0 {
            let TargetSlot::Register { first } = lay.place[usize::from(loc)].0 else {
                return Err(unsupported("a masked integer target spilled to a tile buffer"));
            };
            keep_masked_fields(rt, mask, u16::from(first), &mut emit, &mut packed[..n])?;
        }
        let first = packed[0].ok_or(ChainError::FragmentOutputsNotBuilt)?;
        *comps = core::array::from_fn(|k| if k < n { packed[k] } else { Some(first) });
    }
    Ok(Selected { groups: groups.into_slice(), vregs, outputs, alpha_to_one: sel.alpha_to_one, ..sel })
}

/// Does the integer render target variant `key` read the pixel: a colour
/// mask on some channel the target has, whose stored bits the program keeps
/// ([`pack_int_output`])? `false` for any other key.
fn int_rt_reads_pixel(key: u32) -> bool {
    crate::shaderc::ShcIntRt::of_key(key).is_some_and(|rt| (key >> 26) & 0xf & ((1u32 << rt.channels) - 1) != 0)
}

/// The colour outputs of a fragment shader drawn into several sRGB
/// attachments ([`crate::shaderc::SHC_BLEND_KEY_SRGB_ENCODED`]), encoded to
/// the sRGB curve: red, green and blue of every output each become
/// `c < 0.0031308 ? 12.92 * c : 1.055 * exp2(log2(c) * 0.41666) - 0.055`
/// (ES 3.0.6 section 4.1.8, equation 4.1, which prints that exponent; both
/// arms computed, a `movc` picks), alpha stays linear. The
/// RGBA8 pack after it clamps to [0, 1], which is the encode's clamp too: a
/// value below 0 takes the linear arm and packs as 0, one above 1 packs as
/// 255, as encode(1) is. The groups are added after the program's own
/// (as [`pack_int_output`] adds its), one immediate each.
///
/// Refused by name: alpha-to-one, which only a blend variant applies.
fn encode_srgb_outputs<'a>(sel: Selected<'a>, a: &'a Arena<'a>) -> Result<Selected<'a>, ChainError> {
    use super::sel::{OpType, SelDst, SelOp, SelSrc};
    use crate::shaderc::online::arena::AVec;
    use ir::AluOp::{Bcsel, Fadd, Fexp2, Flog2, Flt, Fmul};
    let oom = |_| ChainError::OutOfScratch;
    if sel.alpha_to_one.is_some() {
        return Err(ChainError::Build(BuildError::Unsupported("alpha-to-one with several sRGB attachments")));
    }
    let channels = sel.outputs.iter().map(|(_, c)| c[..3].iter().flatten().count()).sum::<usize>();
    let mut groups: AVec<'a, SelGroup> = AVec::with_capacity(a, sel.groups.len() + 8 * channels).map_err(oom)?;
    for g in sel.groups {
        groups.push(a, *g).map_err(oom)?;
    }
    let mut vregs = sel.vregs;
    let mut emit = |op: SelOp, ty: OpType, srcs: [Option<SelSrc>; 3]| -> Result<SelSrc, ChainError> {
        let v = VReg(vregs);
        vregs += 1;
        groups.push(a, SelGroup { op, ty, dst: Some(SelDst::Virtual(v)), srcs }).map_err(oom)?;
        Ok(SelSrc::Virtual { v, mods: super::sel::Mods::default() })
    };
    let imm = |f: f32| Some(SelSrc::Imm(f.to_bits()));
    let outputs = a.alloc_copy(sel.outputs).map_err(oom)?;
    for (_, comps) in outputs.iter_mut() {
        for c in comps[..3].iter_mut() {
            let Some(x) = *c else { continue };
            let lin = emit(SelOp::Alu(Fmul), OpType::F32, [Some(x), imm(12.92), None])?;
            let lg = emit(SelOp::Alu(Flog2), OpType::F32, [Some(x), None, None])?;
            let e = emit(SelOp::Alu(Fmul), OpType::F32, [Some(lg), imm(0.416_66), None])?;
            let p = emit(SelOp::Alu(Fexp2), OpType::F32, [Some(e), None, None])?;
            let s = emit(SelOp::Alu(Fmul), OpType::F32, [Some(p), imm(1.055), None])?;
            let pw = emit(SelOp::Alu(Fadd), OpType::F32, [Some(s), imm(-0.055), None])?;
            let low = emit(SelOp::Alu(Flt), OpType::F32, [Some(x), imm(0.003_130_8), None])?;
            *c = Some(emit(SelOp::Alu(Bcsel), OpType::U32, [Some(low), Some(lin), Some(pw)])?);
        }
    }
    Ok(Selected { groups: groups.into_slice(), vregs, outputs, ..sel })
}

/// Each texture descriptor's size in the shared file:
/// `pvr_combined_image_sampler_descriptor`, image 0..7 and sampler 8..19
/// (src/pvr/backend.rs TEX_DESC_DWORDS). Every `smp` in the corpus reads
/// its image at shared 20*i and its sampler at 20*i+8.
pub const TEX_DESC_DWORDS: u16 = 20;
/// A descriptor's sampler state (SAMPLER_WORD0 and 1), its dwords 8..11.
pub const SAMPLER_DWORD: u16 = 8;
/// A descriptor's gather sampler, dwords 16..19 (Mesa's
/// `pvr_sampler_descriptor.gather_words`): written by the back end for
/// every texture type, read by every PCF gather.
pub const GATHER_SAMPLER_DWORD: u16 = 16;

/// Expand selection's sample markers into what the builder emits, as pco
/// emits it (`pco_emit_nir_smp`, pco_nir_tex.c, and the programs of the
/// reference table):
///
/// * a move of each data word into a new run of virtual registers, the
///   sample's data block: only the words the `smp` flags say it reads
///   ([`SelOp::sample_data_words`]);
/// * the `smp`, reading descriptor slot `i` -- the sampler's rank among the
///   sampled bindings, which is the order the driver lays descriptors out in
///   (`build_desc_block` sorts them by binding) -- and the data block, and
///   writing its four results straight into the four virtual registers
///   selection gave them;
/// * `wdf`.
///
/// The allocator places both runs where it likes (`alloc::mark_runs`):
/// each is live only from its first write to the `wdf`, as pco's are, not
/// reserved for the whole program. Uniform reads move past the
/// descriptors, which the driver puts before the block (`sh0.. (sh20..
/// after a texture)`).
///
/// Returns the program and the sampled bindings in slot order.
fn expand_samples<'a>(
    sel: Selected<'a>,
    decls: &[ir::UniformDecl<'_>],
    a: &'a Arena<'a>,
) -> Result<(Selected<'a>, &'a [u8]), ChainError> {
    use super::sel::{Bank, Mods, OpType, SelDst, SelOp, SelSrc, SmpLod};
    use crate::shaderc::online::arena::AVec;
    let oom = |_| ChainError::OutOfScratch;
    let mut bindings: AVec<'a, u8> = AVec::new();
    let mut samples = 0usize;
    for g in sel.groups {
        let binding = match g.op {
            SelOp::Sample { binding, .. } => {
                samples += 1;
                binding
            }
            /* a sampler only textureSize reads has its descriptor too */
            SelOp::TexWord { binding, .. } => binding,
            /* so has one whose stacked layer count alone is read
             * (`textureSize(s, l).z` of a stacked sampler2DArray or
             * sampler3D reads only the hidden `pvr_layers_s` uniform):
             * without its row the draw cannot bind the unit and never
             * fills the count */
            _ => {
                let layers = g.srcs.iter().flatten().find_map(|s| match s {
                    SelSrc::Fixed { bank: Bank::Shared, reg, .. } => layers_binding(decls, *reg),
                    _ => None,
                });
                let Some(binding) = layers else { continue };
                binding
            }
        };
        if !bindings.as_slice().contains(&binding) {
            bindings.push(a, binding).map_err(oom)?;
        }
    }
    let bindings = bindings.into_slice();
    if bindings.is_empty() {
        return Ok((sel, bindings));
    }
    let sorted = a.alloc_copy(bindings).map_err(oom)?;
    sorted.sort_unstable();
    let sorted: &'a [u8] = sorted;
    /* The descriptor slots: every element of every sampler row the record
     * keeps (`uniform_rows_sampling`), which is what the driver lays out
     * (draw.rs gives each element k of a row the binding `binding + k`,
     * build_desc_block sorts them). Ranked among the SAMPLED bindings
     * alone, a program that samples `m3[1]` of `samplerCube m3[3]` read
     * slot 1 where the driver put binding 6 at slot 3 (dEQP
     * uniform_api.*.unused_uniforms.sampler2D_samplerCube_*, host). */
    let slots = descriptor_bindings(decls, sorted, a)?;
    let base = TEX_DESC_DWORDS * slots.len() as u16;

    let shift = |s: SelSrc| match s {
        SelSrc::Fixed { bank: Bank::Shared, reg, mods } => SelSrc::Fixed { bank: Bank::Shared, reg: reg + base, mods },
        other => other,
    };
    /* At most 17 groups per sample (thirteen data words, two for a sample
     * index, the sample, the wait), sized once. */
    let mut out: AVec<'a, SelGroup> = AVec::with_capacity(a, sel.groups.len() + 16 * samples).map_err(oom)?;
    let copy = |dst: SelDst, src: SelSrc| SelGroup {
        op: SelOp::Copy,
        ty: OpType::F32,
        dst: Some(dst),
        srcs: [Some(src), None, None],
    };
    let mut vregs = sel.vregs;
    /* a cube sample's third coordinate (SelOp::SampleZ, right before it) */
    let mut cube_z: Option<SelSrc> = None;
    /* a 2D array sample's layer address (SelOp::SampleAddr, before it):
     * the low and high dwords */
    let mut addr: Option<(SelSrc, SelSrc)> = None;
    /* a gradient sample's gradients (SelOp::SampleGrad, before it), d/dx
     * and d/dy per coordinate */
    let mut grads: [Option<SelSrc>; 6] = [None; 6];
    let mut n_grads = 0usize;
    for g in sel.groups {
        let mut g = *g;
        for s in g.srcs.iter_mut().flatten() {
            *s = shift(*s);
        }
        if matches!(g.op, SelOp::SampleZ { .. }) {
            cube_z = g.srcs[0];
            continue;
        }
        if matches!(g.op, SelOp::NativeSize(_)) {
            continue;
        }
        if g.op == SelOp::SampleAddr {
            let (Some(lo), Some(hi)) = (g.srcs[0], g.srcs[1]) else {
                return Err(ChainError::FragmentInputsNotBuilt);
            };
            addr = Some((lo, hi));
            continue;
        }
        if g.op == SelOp::SampleGrad {
            if n_grads + 2 > grads.len() {
                return Err(ChainError::FragmentInputsNotBuilt);
            }
            grads[n_grads] = g.srcs[0];
            grads[n_grads + 1] = g.srcs[1];
            n_grads += 2;
            continue;
        }
        /* An indexed uniform read (`LoadUniformIdx`) addresses the shared
         * file through idx0, whose value selection computed as the block
         * offset plus the index: the block moved past the descriptors, so
         * the address moves with it. Without this, a shader that samples and
         * indexes a uniform array read `base` dwords too low. */
        if g.dst == Some(SelDst::Fixed { bank: Bank::Idx0, reg: super::sel::IDX_SELF }) && base > 0 {
            let at_reg = VReg(vregs);
            vregs += 1;
            out.push(
                a,
                SelGroup {
                    op: SelOp::Alu(crate::shaderc::online::ir::AluOp::Iadd),
                    ty: OpType::S32,
                    dst: Some(SelDst::Virtual(at_reg)),
                    srcs: [g.srcs[0], Some(SelSrc::Imm(u32::from(base))), None],
                },
            )
            .map_err(oom)?;
            g.srcs[0] = Some(SelSrc::Virtual { v: at_reg, mods: Mods::default() });
        }
        /* A word of the image state: the descriptor's shared register,
         * now that the descriptors are placed. */
        if let SelOp::TexWord { binding, word } = g.op {
            let slot = slots.iter().position(|b| *b == binding).ok_or(ChainError::OutOfScratch)? as u16;
            let from = SelSrc::Fixed {
                bank: Bank::Shared,
                reg: TEX_DESC_DWORDS * slot + u16::from(word),
                mods: Mods::default(),
            };
            let dst = g.dst.ok_or(ChainError::FragmentInputsNotBuilt)?;
            out.push(a, SelGroup { op: SelOp::Copy, ty: OpType::U32, dst: Some(dst), srcs: [Some(from), None, None] })
                .map_err(oom)?;
            continue;
        }
        let SelOp::Sample { binding, proj, lod, fetch, offset, cube, layer, gather, ms } = g.op else {
            out.push(a, g).map_err(oom)?;
            continue;
        };
        /* a multisample load's `srcs[2]` is its sample index: no divisor or
         * level word beside it (`fragment::build_smp` refuses the rest) */
        if ms && (proj || lod != SmpLod::Implicit || cube || layer || gather) {
            return Err(ChainError::Build(BuildError::Unsupported(
                "a multisample load with a divisor, a level, a cube, a layer or a gather",
            )));
        }
        let (Some(u), Some(v), Some(SelDst::Virtual(r))) = (g.srcs[0], g.srcs[1], g.dst) else {
            return Err(ChainError::FragmentInputsNotBuilt);
        };
        let slot = slots.iter().position(|b| *b == binding).ok_or(ChainError::OutOfScratch)? as u16;
        /* The data block: a run of new virtual registers, word k at
         * `data + k`. */
        let data = vregs;
        vregs += g.op.sample_data_words();
        let word = |k: u16| SelDst::Virtual(VReg(data + u32::from(k)));
        out.push(a, copy(word(0), u)).map_err(oom)?;
        out.push(a, copy(word(1), v)).map_err(oom)?;
        /* A cube (`smp` 3d): the third coordinate, then the level (pco's
         * program for a samplerCube: x, y, z in the first three words). */
        let coords = if cube {
            let z = cube_z.take().ok_or(ChainError::FragmentInputsNotBuilt)?;
            out.push(a, copy(word(2), z)).map_err(oom)?;
            3
        } else {
            2
        };
        /* The projective form's divisor, or the level word (replacing or
         * biasing the level), follows the coordinate (pco_emit_nir_smp's
         * order). */
        let filled = if proj || lod.in_block() {
            let q = g.srcs[2].ok_or(ChainError::FragmentInputsNotBuilt)?;
            out.push(a, copy(word(coords), q)).map_err(oom)?;
            coords + 1
        } else {
            coords
        };
        /* The gradients (`lodm = gradients`): d/dx then d/dy of each
         * coordinate after the coordinates, pco_emit_nir_smp's order. */
        let filled = if lod == SmpLod::Gradients {
            if n_grads != 2 * usize::from(coords) {
                return Err(ChainError::FragmentInputsNotBuilt);
            }
            for (k, gs) in grads[..n_grads].iter().enumerate() {
                let gs = gs.ok_or(ChainError::FragmentInputsNotBuilt)?;
                out.push(a, copy(word(filled + k as u16), gs)).map_err(oom)?;
            }
            filled + n_grads as u16
        } else if n_grads != 0 {
            return Err(ChainError::FragmentInputsNotBuilt);
        } else {
            filled
        };
        n_grads = 0;
        /* A 2D array's layer address (`tao`): the low then the high dword
         * after the level word -- which is always there, a zero bias when
         * the shader has none (pco_nir_tex.c:285-300) -- or after the
         * gradient words, before the lookup word. */
        let filled = if layer {
            if !(lod.in_block() || lod == SmpLod::Gradients) {
                return Err(ChainError::FragmentInputsNotBuilt);
            }
            let (lo, hi) = addr.take().ok_or(ChainError::FragmentInputsNotBuilt)?;
            out.push(a, copy(word(filled), lo)).map_err(oom)?;
            out.push(a, copy(word(filled + 1), hi)).map_err(oom)?;
            filled + 2
        } else if addr.is_some() {
            return Err(ChainError::FragmentInputsNotBuilt);
        } else {
            filled
        };
        /* The lookup word ends the block (pco_emit_nir_smp's order:
         * coordinates, divisor, level, then the lookup): an offset's bits
         * and a multisample load's sample index in MS_NUM, one word for both
         * (pco_nir_tex.c:303-336). A constant index is folded into the
         * word; a register's is shifted into place (pco's bitfield_insert,
         * without its mask: the index is the caller's 0..7). */
        let filled = if offset.is_some() || ms {
            let bits = offset.map_or(0, super::sel::lookup_bits);
            let lookup = match (ms, g.srcs[2]) {
                (false, _) => SelSrc::Imm(bits),
                (true, Some(SelSrc::Imm(n))) if n >> super::sel::LOOKUP_MS_NUM_BITS == 0 => {
                    SelSrc::Imm(bits | super::sel::lookup_ms_bits(n))
                }
                (true, Some(index @ (SelSrc::Virtual { .. } | SelSrc::Fixed { .. }))) => {
                    let mut alu = |op, srcs: [Option<SelSrc>; 3]| {
                        let at = VReg(vregs);
                        vregs += 1;
                        out.push(
                            a,
                            SelGroup { op: SelOp::Alu(op), ty: OpType::U32, dst: Some(SelDst::Virtual(at)), srcs },
                        )
                        .map(|_| SelSrc::Virtual { v: at, mods: Mods::default() })
                    };
                    use crate::shaderc::online::ir::AluOp::{Ior, Ishl};
                    let start = SelSrc::Imm(super::sel::LOOKUP_MS_NUM_START);
                    let w = alu(Ishl, [Some(index), Some(start), None]).map_err(oom)?;
                    if bits == 0 {
                        w
                    } else {
                        alu(Ior, [Some(w), Some(SelSrc::Imm(bits)), None]).map_err(oom)?
                    }
                }
                (true, _) => {
                    return Err(ChainError::Build(BuildError::Unsupported(
                        "a multisample load whose sample index is not a register or a constant below 8",
                    )))
                }
            };
            out.push(a, copy(word(filled), lookup)).map_err(oom)?;
            filled + 1
        } else {
            filled
        };
        /* Nothing past the words the flags name: the TPU reads no other. */
        if u32::from(filled) != g.op.sample_data_words() {
            return Err(ChainError::FragmentInputsNotBuilt);
        }
        let shared = |r: u16| SelSrc::Fixed { bank: Bank::Shared, reg: r, mods: Mods::default() };
        /* The sampler state: the descriptor's words 8..11, but for a gather,
         * which reads the gather sampler of words 16..19 -- pco's
         * `nir_load_smp_state_pco(.flags = tg4)` (pco_nir_tex.c:515-521,
         * pco_trans_nir.c:1719-1723), Mesa's `gather_words`: LINEAR min and
         * mag, no mipmap filter, the bind's address modes and LOD clamp
         * (src/pvr/backend.rs tex_desc_gather). Through words 8..11 a
         * `*_MIPMAP_*` bind's PCF gather at a replaced level handed the TPU
         * its mipmap filter or a POINT filter: the native array's
         * linear_mipmap_* faulted on the AM62P (PM1), and the 2D and cube
         * texture.shadow *_mipmap_* cases failed there (G-POINT, G-MIP,
         * docs/notes/pvr-shadow-es3.md section 3.2). */
        let state = if gather { GATHER_SAMPLER_DWORD } else { SAMPLER_DWORD };
        out.push(
            a,
            SelGroup {
                op: SelOp::Sample { binding, proj, lod, fetch, offset, cube, layer, gather, ms },
                /* F32, or an integer look-up's S32 / U32 (`select::smp_type`) */
                ty: g.ty,
                dst: Some(SelDst::Virtual(r)),
                srcs: [
                    Some(shared(TEX_DESC_DWORDS * slot)),
                    Some(SelSrc::Virtual { v: VReg(data), mods: Mods::default() }),
                    Some(shared(TEX_DESC_DWORDS * slot + state)),
                ],
            },
        )
        .map_err(oom)?;
        out.push(a, SelGroup { op: SelOp::WaitData, ty: OpType::F32, dst: None, srcs: [None; 3] }).map_err(oom)?;
    }
    let outputs = a.alloc_copy(sel.outputs).map_err(oom)?;
    for (_, c) in outputs.iter_mut() {
        for s in c.iter_mut().flatten() {
            *s = shift(*s);
        }
    }
    Ok((
        Selected {
            groups: out.into_slice(),
            vregs,
            outputs,
            inputs: sel.inputs,
            discard: sel.discard,
            alpha_to_one: sel.alpha_to_one.map(|(x, f)| (shift(x), shift(f))),
        },
        sorted,
    ))
}

/// A fragment shader all the way to its record.
pub fn compile_fragment<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
) -> Result<crate::shaderc::ShcShader, ChainError> {
    compile_fragment_for(m, reflection, a, 0)
}

/// [`compile_fragment`] for the blend variant `blend_key`: the record says
/// the program reads the pixel (`uses_fbfetch`), carries the key, and when
/// a factor reads the blend colour, where (`blend_consts_off`) -- the four
/// dwords counted in `uniform_dwords`, as pco's variants count them.
pub fn compile_fragment_for<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
    blend_key: u32,
) -> Result<crate::shaderc::ShcShader, ChainError> {
    compile_fragment_for_named(m, reflection, a, blend_key).map(|(sh, _)| sh)
}

/// [`compile_fragment_for`], with the whole names of the rows it wrote.
pub fn compile_fragment_for_named<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
    blend_key: u32,
) -> Result<Named<'a>, ChainError> {
    /* A mixed key: each output packed for its own target, and the record
     * carries the key the back end checks before it draws the targets. No
     * target reads the pixel, so `uses_fbfetch` stays 0. */
    if let Some((t, n)) = mixed_key_targets(blend_key) {
        return compile_fragment_with(m, reflection, a, 0, Some(&t[..n]), None, None).map(|(mut sh, names)| {
            sh.blend_key = blend_key;
            (sh, names)
        });
    }
    compile_fragment_with(m, reflection, a, blend_key, None, None, None)
}

/// [`compile_fragment`] for colour attachments of different classes
/// ([`build_fragment_targets`]): the record's `num_outputs` is the pixel
/// output registers the targets span. Its `blend_key` stays 0: the caller
/// that keys the variant records its key.
pub fn compile_fragment_targets<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
    targets: &[TargetPack],
) -> Result<crate::shaderc::ShcShader, ChainError> {
    compile_fragment_with(m, reflection, a, 0, Some(targets), None, None).map(|(sh, _)| sh)
}

/// A change an internal program makes to the selected program before the
/// chain goes on ([`compile_fragment_rewritten`]): a form the front end has
/// no GLSL for (`powervr::ms_load`'s multisample fetch).
pub type SelectedRewrite = for<'b> fn(Selected<'b>, &'b Arena<'b>) -> Result<Selected<'b>, ChainError>;

/// [`compile_fragment`], with `rewrite` applied to what selection made.
/// Only internal programs use it; a user shader never does.
pub fn compile_fragment_rewritten<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
    rewrite: SelectedRewrite,
) -> Result<crate::shaderc::ShcShader, ChainError> {
    compile_fragment_with(m, reflection, a, 0, None, Some(rewrite), None).map(|(sh, _)| sh)
}

/// [`compile_fragment`] for the 64-bit multi key `key`
/// ([`build_fragment_multi`]): the record's `num_outputs` is the pixel
/// output registers the present draw buffers span, `uses_fbfetch` says
/// whether any draw buffer's tail reads its pixel, and, when a blended draw
/// buffer reads the blend colour, `blend_consts_off` says where. The record
/// can hold only the key's low half (`blend_key`, bits 0-31, as
/// docs/notes/pvr-blend-multi.md 3.4 keeps it); the high half waits for the
/// ABI's `blend_key_hi`.
pub fn compile_fragment_multi<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
    key: u64,
) -> Result<crate::shaderc::ShcShader, ChainError> {
    let mk = MultiKey::decode(key).ok_or(ChainError::Build(BuildError::Unsupported("not a multi key")))?;
    compile_fragment_with(m, reflection, a, 0, None, None, Some(&mk)).map(|(mut sh, _)| {
        sh.blend_key = key as u32;
        sh
    })
}

/// [`compile_fragment_for`]'s body, [`compile_fragment_targets`]'s and
/// [`compile_fragment_multi`]'s.
fn compile_fragment_with<'a>(
    m: &'a ir::Module<'a>,
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
    blend_key: u32,
    targets: Option<&[TargetPack]>,
    rewrite: Option<SelectedRewrite>,
    multi: Option<&MultiKey>,
) -> Result<Named<'a>, ChainError> {
    let m = super::abi::with_matrix_varyings_split(m, a).map_err(|_| ChainError::OutOfScratch)?;
    let image = a.alloc_filled(MAX_IMAGE_BYTES, 0u8).map_err(|_| ChainError::OutOfScratch)?;
    let BuiltFragment {
        len,
        temps,
        varyings,
        sampled,
        meta_off,
        ytf_off,
        ff_off,
        frag_z,
        frag_w,
        native_cube,
        depth_out,
        uses_pntc,
        blend,
        blend_consts,
        output_regs,
        int_dwords,
        tile_buffers,
        ubo,
        multi_reads_pixel,
        consts,
    } = build_fragment_with(
        m,
        LIMITS,
        a,
        image,
        blend_key,
        targets,
        {
            let consts = super::blend::Blend::from_key(blend_key).ok().flatten().is_some_and(|b| b.reads_constants())
                || multi.is_some_and(MultiKey::reads_constants);
            shared_layout(m, reflection, a, consts)?
        },
        rewrite,
        multi,
    )?;
    let words = a.alloc_filled(len / 4, 0u32).map_err(|_| ChainError::OutOfScratch)?;
    for (w, c) in words.iter_mut().zip(image[..len].as_chunks::<4>().0) {
        *w = u32::from_le_bytes(*c);
    }
    let uniforms = uniform_rows_sampling(reflection, sampled, a)?;
    super::abi::assemble_named(&super::abi::UscProgram {
        stage: crate::shaderc::SHC_STAGE_FRAGMENT,
        code: words,
        temps,
        io_out: m.outputs,
        /* The varyings the program READS, in coefficient order. A declared
         * varying nobody reads would make the driver iterate it; pco lists
         * none for fvgtest_inner.frag, which declares two and reads
         * neither. */
        io_in: varyings,
        attribs: &[],
        attribs_read: 0,
        uniforms,
        uniform_dwords: reflection.uniform_dwords,
        meta_off,
    })
    .map_err(ChainError::Record)
    .map(|(mut sh, names)| {
        /* The point coordinate's iterator: the driver's PDS coefficient
         * program iterates it when the record says so (ShcShader.uses_pntc,
         * passed to pvr_pds_render_coeff_program since e00ada6c). */
        sh.uses_pntc = u8::from(uses_pntc);
        /* gl_FragCoord.z's set first, and W's whenever .w is read (the
         * driver's coefficient program, pvr_pds_render_coeff_program) */
        sh.uses_z = u8::from(frag_z);
        /* the draw binds the twiddled cube copy, and the twiddled 2D-array
         * copy, for this program (`native_flags`) */
        sh.native_cube = native_cube;
        /* the tail ends with depthf: the draw runs the DEPTH_FEEDBACK pass
         * (`src/pvr/backend.rs`) */
        sh.writes_depth = u8::from(depth_out);
        if frag_w {
            sh.uses_w = 1;
        }
        /* The front-face op: the driver DMAs it to the register before this
         * one-based offset, per draw (src/pvr/backend.rs). */
        if let Some(f) = ff_off {
            sh.fs_front_face_off1 = f + 1;
        }
        /* gl_FragCoord.y's (scale, offset) pair: the driver writes it per
         * draw from the target's flip_y (src/pvr/backend.rs). */
        if let Some(y) = ytf_off {
            sh.fragcoord_ytf_off1 = y + 1;
        }
        if let Some(b) = blend {
            sh.blend_key = blend_key;
            sh.uses_fbfetch = u8::from(b.reads_pixel());
            if b.wide() {
                /* Two pixel output dwords, as pco's f16x4 records say (an
                 * sRGB target's linear halves too). */
                sh.num_outputs = 2;
            }
        }
        if multi.is_some() {
            sh.uses_fbfetch = u8::from(multi_reads_pixel);
        }
        if let Some(r) = output_regs {
            sh.num_outputs = r;
        }
        /* several outputs under a plain replace key of one float class,
         * compiled per target (no blend decoded): the record keeps its key,
         * as a mixed key's does */
        if blend.is_none() && replace_class(blend_key).is_some() {
            sh.blend_key = blend_key;
        }
        /* several outputs of one integer layout past the four registers,
         * compiled per target with the last ones spilled: the record keeps
         * the layout's key, as the packed variant's does */
        if int_dwords.is_none() && tile_buffers.is_some() && crate::shaderc::ShcIntRt::of_key(blend_key).is_some() {
            sh.blend_key = blend_key;
        }
        /* spilled targets: the stores read their buffers' addresses from
         * sh[tile_buffer_sh..], two dwords each, which the driver DMAs
         * (src/pvr/backend.rs) */
        if let Some((n, at)) = tile_buffers {
            sh.num_tile_buffers = n;
            sh.tile_buffer_sh = at;
        }
        /* an integer target's variant: its key, and the dwords it writes;
         * under a colour mask it reads the pixel (`pack_int_output`) */
        if let Some(n) = int_dwords {
            sh.blend_key = blend_key;
            sh.num_outputs = n;
            sh.uses_fbfetch = u8::from(int_rt_reads_pixel(blend_key));
        }
        /* several sRGB attachments' variant: its key, which the back end
         * checks before it draws the attachments as RGBA8 bytes; one
         * register an output, as RGBA8's */
        if blend_key == crate::shaderc::SHC_BLEND_KEY_SRGB_ENCODED {
            sh.blend_key = blend_key;
        }
        if let Some(c) = blend_consts {
            sh.blend_consts_off = c as u8;
            sh.uniform_dwords += 4;
        }
        (sh, names)
    })
    .and_then(|(mut sh, names)| {
        record_priv(&mut sh, ubo, consts)?;
        Ok((sh, names))
    })
}

/// Does sampler row (binding, array_len) cover a sampled binding? Element
/// k of an array of samplers is binding `binding + k`.
fn row_sampled(binding: u8, array_len: u16, sampled: &[u8]) -> bool {
    let end = u32::from(binding) + u32::from(array_len.max(1));
    sampled.iter().any(|&b| (u32::from(binding)..end).contains(&u32::from(b)))
}

/// The sampler whose stacked layer count block dword `dword` holds: the
/// hidden uniform `pvr_layers_<sampler>` at that offset (the contract
/// select.rs `layers_dword` reads by and draw.rs fill_stage_layer_uniforms
/// fills), and the sampler row of that name; none for any other dword.
fn layers_binding(decls: &[ir::UniformDecl<'_>], dword: u16) -> Option<u8> {
    let no_block = crate::shaderc::SHC_UNIFORM_NO_BLOCK;
    let name = decls
        .iter()
        .find(|d| d.dword_off != no_block && d.dword_off == dword)
        .and_then(|d| d.name.strip_prefix("pvr_layers_"))?;
    decls.iter().find(|d| d.dword_off == no_block && d.name == name).map(|d| d.binding)
}

/// The descriptor slots of a program that samples `sampled`, in order: every
/// element binding of each sampler declaration with an element sampled, and
/// any sampled binding no declaration covers. The driver's layout for the
/// rows [`uniform_rows_sampling`] keeps.
fn descriptor_bindings<'a>(
    decls: &[ir::UniformDecl<'_>],
    sampled: &[u8],
    a: &'a Arena<'a>,
) -> Result<&'a [u8], ChainError> {
    let mut all = [false; 256];
    for &b in sampled {
        all[usize::from(b)] = true;
    }
    for d in decls.iter().filter(|d| d.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK) {
        if row_sampled(d.binding, d.array_len, sampled) {
            for k in 0..d.array_len.max(1) {
                if let Some(e) = all.get_mut(usize::from(d.binding) + usize::from(k)) {
                    *e = true;
                }
            }
        }
    }
    let n = all.iter().filter(|x| **x).count();
    let out = a.alloc_filled(n, 0u8).map_err(|_| ChainError::OutOfScratch)?;
    for (o, b) in out.iter_mut().zip((0..=255u8).filter(|b| all[usize::from(*b)])) {
        *o = b;
    }
    Ok(out)
}

/// The uniform rows a fragment record carries: the block members and the
/// samplers the program samples (a whole array row when any element is). The driver gives each listed sampler a
/// descriptor, in binding order, before the block -- the layout
/// `expand_samples` reads.
pub fn uniform_rows_sampling<'a>(
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    sampled: &[u8],
    a: &'a Arena<'a>,
) -> Result<&'a [crate::shaderc::ShcUniform], ChainError> {
    let all = crate::shaderc::online::reflect::uniform_rows(reflection, a).map_err(|_| ChainError::OutOfScratch)?;
    let keep = |u: &crate::shaderc::ShcUniform| {
        u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK || row_sampled(u.binding, u.array_len, sampled)
    };
    let n = all.iter().filter(|u| keep(u)).count();
    let out = a.alloc_filled(n, crate::shaderc::ShcUniform::ZERO).map_err(|_| ChainError::OutOfScratch)?;
    for (d, u) in out.iter_mut().zip(all.iter().filter(|u| keep(u))) {
        *d = *u;
    }
    Ok(out)
}

/// The uniform rows a USC record carries: the block members, and no
/// sampler.
///
/// No USC program samples (selection refuses `smp`), so a sampler row would
/// describe a descriptor nothing reads -- and a listed sampler is not
/// harmless: the driver places descriptors at the front of the shared file
/// and the uniform block after them (abi.md), while selection reads uniform
/// dword `k` at shared register `k`. pco lists no sampler for
/// fill_color.nodiscard.frag, whose front end reports `tex` statically used
/// in a branch the program folds away; ours did, and the survey's record
/// comparison caught it. When the texture path arrives, the rows it keeps
/// and the base selection reads from change together.
pub fn block_uniform_rows<'a>(
    reflection: &crate::shaderc::online::reflect::Reflection<'a>,
    a: &'a Arena<'a>,
) -> Result<&'a [crate::shaderc::ShcUniform], ChainError> {
    let all = crate::shaderc::online::reflect::uniform_rows(reflection, a).map_err(|_| ChainError::OutOfScratch)?;
    let n = all.iter().filter(|u| u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK).count();
    let out = a.alloc_filled(n, crate::shaderc::ShcUniform::ZERO).map_err(|_| ChainError::OutOfScratch)?;
    for (d, u) in out.iter_mut().zip(all.iter().filter(|u| u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK)) {
        *d = *u;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaderc::online::powervr::sel::{Mods, OpType, SelDst, SelOp, SelSrc, SmpLod};

    /// An array of samplers: the descriptor slots are every element of each
    /// sampled row (what the driver lays out, draw.rs + build_desc_block),
    /// and a sample of `m3[1]` (binding 6 of `samplerCube m3[3]` at 5) reads
    /// slot 2 of {0, 5, 6, 7} -- not slot 1 of the sampled {0, 6}.
    #[test]
    fn an_array_element_sample_reads_its_slot_among_every_element() {
        let decl = |name, binding, array_len| ir::UniformDecl {
            name,
            dword_off: crate::shaderc::SHC_UNIFORM_NO_BLOCK,
            dwords: array_len,
            gl_type: 0x8B60,
            array_len,
            binding,
            inner: 1,
            statically_used: true,
            is_array: array_len > 1,
        };
        let decls = [decl("u_var.m0", 0, 1), decl("u_var.m1", 1, 1), decl("u_var.m3", 5, 3)];
        let v = |r: u32| Some(SelSrc::Virtual { v: VReg(r), mods: Mods::default() });
        let sample = |binding: u8, dst: u32| SelGroup {
            op: SelOp::Sample {
                binding,
                proj: false,
                lod: SmpLod::Implicit,
                fetch: false,
                offset: None,
                cube: false,
                layer: false,
                gather: false,
                ms: false,
            },
            ty: OpType::F32,
            dst: Some(SelDst::Virtual(VReg(dst))),
            srcs: [v(0), v(1), None],
        };
        let groups = [sample(0, 10), sample(6, 20)];
        let sel = Selected { groups: &groups, vregs: 40, outputs: &[], inputs: &[], discard: None, alpha_to_one: None };
        let mut buf = std::vec![0u8; 64 << 10];
        let a = Arena::new(&mut buf);
        assert_eq!(descriptor_bindings(&decls, &[0, 6], &a).unwrap(), &[0, 5, 6, 7], "m1 is not sampled");
        let (out, sampled) = expand_samples(sel, &decls, &a).expect("expands");
        assert_eq!(sampled, &[0, 6]);
        let desc_regs: std::vec::Vec<u16> = out
            .groups
            .iter()
            .filter(|g| matches!(g.op, SelOp::Sample { binding: 6, .. }))
            .flat_map(|g| g.srcs.iter().flatten().copied())
            .filter_map(|s| match s {
                SelSrc::Fixed { bank: super::super::sel::Bank::Shared, reg, .. } => Some(reg),
                _ => None,
            })
            .collect();
        assert_eq!(desc_regs.first(), Some(&(TEX_DESC_DWORDS * 2)), "m3[1] reads slot 2: {desc_regs:?}");
        assert!(row_sampled(5, 3, &[6]) && !row_sampled(5, 3, &[8]) && !row_sampled(1, 1, &[0, 6]));
    }

    /// Each sample's data block is a run of new virtual registers holding
    /// only the words its flags name (two coordinates; three with a
    /// projective divisor), moved there right before the `smp`; nothing
    /// pads it with zeros, and the four results land in the value's own
    /// registers, with no move out. pco's data and result registers are
    /// allocated like any value (hdrsample.frag: 8 temporaries); a block of
    /// fixed temporaries reserved for the whole program cost 20 more.
    #[test]
    fn a_sample_reads_a_run_of_its_own_words_and_writes_its_results_in_place() {
        let v = |r: u32| Some(SelSrc::Virtual { v: VReg(r), mods: Mods::default() });
        let sample = |proj: bool, dst: u32| SelGroup {
            op: SelOp::Sample {
                binding: 0,
                proj,
                lod: SmpLod::Implicit,
                fetch: false,
                offset: None,
                cube: false,
                layer: false,
                gather: false,
                ms: false,
            },
            ty: OpType::F32,
            dst: Some(SelDst::Virtual(VReg(dst))),
            srcs: [v(0), v(1), if proj { v(2) } else { None }],
        };
        let groups = [sample(false, 10), sample(true, 20), sample(false, 30)];
        let sel = Selected { groups: &groups, vregs: 40, outputs: &[], inputs: &[], discard: None, alpha_to_one: None };
        let mut buf = std::vec![0u8; 64 << 10];
        let a = Arena::new(&mut buf);
        let (out, _) = expand_samples(sel, &[], &a).expect("expands");
        let parts: std::vec::Vec<&[SelGroup]> = out.groups.split(|g| matches!(g.op, SelOp::Sample { .. })).collect();
        let smps: std::vec::Vec<&SelGroup> =
            out.groups.iter().filter(|g| matches!(g.op, SelOp::Sample { .. })).collect();
        assert_eq!(smps.len(), 3);
        let mut next = 40;
        for (k, (smp, want_dst)) in smps.iter().zip([10, 20, 30]).enumerate() {
            let words = smp.op.sample_data_words();
            assert_eq!(smp.dst, Some(SelDst::Virtual(VReg(want_dst))), "results in place");
            assert_eq!(smp.srcs[1], v(next), "a fresh run");
            /* the moves before it: exactly its words, in order, from the
             * coordinate (and divisor) */
            let moves: std::vec::Vec<_> = parts[k].iter().filter(|g| g.op == SelOp::Copy).collect();
            let want: std::vec::Vec<_> = (0..words).map(|w| (Some(SelDst::Virtual(VReg(next + w))), v(w))).collect();
            let got: std::vec::Vec<_> = moves.iter().map(|g| (g.dst, g.srcs[0])).collect();
            assert_eq!(got, want, "sample {k}");
            next += words;
        }
        assert_eq!(out.vregs, next);
        /* after each `smp` only its wait: no move out of a result block */
        for part in &parts[1..] {
            assert_eq!(part.first().map(|g| g.op), Some(SelOp::WaitData));
        }
        assert!(out.groups.iter().all(|g| !matches!(g.dst, Some(SelDst::Fixed { .. }))));
    }

    /// A multisample load's lookup word, after the two coordinates as pco
    /// orders the block (pco_nir_tex.c:303-336): a constant sample index
    /// folded into `MS_NUM` (bits 16..18) beside the offset's bits; a
    /// register's shifted there (`ishl` by 16) and ORed with the offset's
    /// bits when there is one. The resolved sample keeps `ms` and reads the
    /// sampler state from srcs[2], not the index. A level beside `ms` is
    /// refused.
    #[test]
    fn a_multisample_load_puts_its_sample_index_in_the_lookup_word() {
        use crate::shaderc::online::ir::AluOp;
        use crate::shaderc::online::powervr::sel::{lookup_bits, lookup_word, Bank};
        let v = |r: u32| Some(SelSrc::Virtual { v: VReg(r), mods: Mods::default() });
        let sample = |offset, lod, index: Option<SelSrc>| SelGroup {
            op: SelOp::Sample {
                binding: 0,
                proj: false,
                lod,
                fetch: true,
                offset,
                cube: false,
                layer: false,
                gather: false,
                ms: true,
            },
            ty: OpType::F32,
            dst: Some(SelDst::Virtual(VReg(10))),
            srcs: [v(0), v(1), index],
        };
        /* the lookup word: word 2 of the data block, the run from the
         * sample's `srcs[1]` */
        let word2 = |out: &Selected<'_>, dst: &SelDst| {
            let smp = out.groups.iter().find(|g| matches!(g.op, SelOp::Sample { .. })).unwrap();
            let Some(SelSrc::Virtual { v: data, .. }) = smp.srcs[1] else { panic!("a virtual data block") };
            *dst == SelDst::Virtual(VReg(data.0 + 2))
        };
        let off = lookup_word(1, -1);
        for (offset, index, want) in [
            (None, SelSrc::Imm(3), 3 << 16),
            (Some(off), SelSrc::Imm(2), lookup_bits(off) | 2 << 16),
            (Some(off), SelSrc::Imm(0), lookup_bits(off)),
        ] {
            let groups = [sample(offset, SmpLod::Implicit, Some(index))];
            let sel =
                Selected { groups: &groups, vregs: 40, outputs: &[], inputs: &[], discard: None, alpha_to_one: None };
            let mut buf = std::vec![0u8; 64 << 10];
            let a = Arena::new(&mut buf);
            let (out, _) = expand_samples(sel, &[], &a).expect("expands");
            let w: std::vec::Vec<_> =
                out.groups.iter().filter(|g| g.dst.as_ref().is_some_and(|d| word2(&out, d))).collect();
            assert_eq!(w.len(), 1, "{offset:?} {index:?}");
            assert_eq!((w[0].op, w[0].srcs[0]), (SelOp::Copy, Some(SelSrc::Imm(want))));
            let s = out.groups.iter().find(|g| matches!(g.op, SelOp::Sample { .. })).unwrap();
            assert!(matches!(s.op, SelOp::Sample { ms: true, .. }));
            assert_eq!(s.srcs[2], Some(SelSrc::Fixed { bank: Bank::Shared, reg: 8, mods: Mods::default() }));
            assert_eq!(out.groups.iter().filter(|g| matches!(g.op, SelOp::Alu(_))).count(), 0);
        }
        for offset in [None, Some(off)] {
            let groups = [sample(offset, SmpLod::Implicit, v(5))];
            let sel =
                Selected { groups: &groups, vregs: 40, outputs: &[], inputs: &[], discard: None, alpha_to_one: None };
            let mut buf = std::vec![0u8; 64 << 10];
            let a = Arena::new(&mut buf);
            let (out, _) = expand_samples(sel, &[], &a).expect("expands");
            let alu: std::vec::Vec<_> = out.groups.iter().filter(|g| matches!(g.op, SelOp::Alu(_))).collect();
            assert_eq!(alu[0].op, SelOp::Alu(AluOp::Ishl));
            assert_eq!(alu[0].srcs[..2], [v(5), Some(SelSrc::Imm(16))]);
            let last = alu.last().unwrap();
            if offset.is_some() {
                assert_eq!(alu.len(), 2);
                assert_eq!(last.op, SelOp::Alu(AluOp::Ior));
                assert_eq!(last.srcs[1], Some(SelSrc::Imm(lookup_bits(off))));
            } else {
                assert_eq!(alu.len(), 1);
            }
            let Some(SelDst::Virtual(at)) = last.dst else { panic!("a virtual word") };
            let w = out.groups.iter().find(|g| g.dst.as_ref().is_some_and(|d| word2(&out, d))).unwrap();
            assert_eq!(w.srcs[0], Some(SelSrc::Virtual { v: at, mods: Mods::default() }));
            assert!(out.vregs > 40);
        }
        for (lod, index) in
            [(SmpLod::Replace, v(5)), (SmpLod::Implicit, Some(SelSrc::Imm(8))), (SmpLod::Implicit, None)]
        {
            let groups = [sample(None, lod, index)];
            let sel =
                Selected { groups: &groups, vregs: 40, outputs: &[], inputs: &[], discard: None, alpha_to_one: None };
            let mut buf = std::vec![0u8; 64 << 10];
            let a = Arena::new(&mut buf);
            assert!(expand_samples(sel, &[], &a).is_err(), "{lod:?} {index:?}");
        }
    }

    /// dEQP-GLES2.functional.shaders.invariance's subexpression cases, as
    /// es2fShaderInvarianceTests.cpp builds them (VK-GL-CTS, Apache-2.0):
    /// `${HIGH}` and the rest replaced by the precision's literals. Each
    /// pair writes `invariant gl_Position` through the same expression; the
    /// first shader also computes an unrelated varying from values the
    /// position shares.
    const DEQP_INVARIANCE_HEAD: &str =
        "attribute PREC vec4 a_input;\nvarying mediump vec4 v_unrelated;\ninvariant gl_Position;\nvoid main ()\n{\n";
    const DEQP_INVARIANCE: [(&str, &str); 4] = [
        (
            "    v_unrelated = a_input.xzxz + (HIGH*a_input.x*a_input.xxxx + HIGH*a_input.y*a_input.yyyy) * (1.08 * a_input.zyzy * a_input.xzxz) * HIGH_INV * (a_input.z * a_input.zzxz - a_input.z * a_input.zzxz) + (HIGH*a_input.x*a_input.xxxx + HIGH*a_input.y*a_input.yyyy) / HIGH;\n    gl_Position = a_input + (HIGH*a_input.x*a_input.xxxx + HIGH*a_input.y*a_input.yyyy) * HIGH_INV;\n}\n",
            "    v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);\n    gl_Position = a_input + (HIGH*a_input.x*a_input.xxxx + HIGH*a_input.y*a_input.yyyy) * HIGH_INV;\n}\n",
        ),
        (
            "    PREC vec4 a = HIGH * a_input.zzxx + a_input.xzxy - HIGH * a_input.zzxx;\n    PREC vec4 b = HIGH * a_input.zzxx;\n    PREC vec4 c = b - HIGH * a_input.zzxx + a_input.xzxy;\n    PREC vec4 d = (LOW * a_input.yzxx) * (LOW * a_input.yzzw) * (1.1*LOW_INV * a_input.yzxx) * (LOW_INV * a_input.xzzy);\n    PREC vec4 e = ((LOW * a_input.yzxx) * (1.1*LOW_INV * a_input.yzxx)) * ((LOW_INV * a_input.xzzy) * (LOW * a_input.yzzw));\n    v_unrelated = a + b + c + d + e;\n    gl_Position = a_input + fract(c) + e;\n}\n",
            "    PREC vec4 b = HIGH * a_input.zzxx;\n    PREC vec4 c = b - HIGH * a_input.zzxx + a_input.xzxy;\n    PREC vec4 e = ((LOW * a_input.yzxx) * (1.1*LOW_INV * a_input.yzxx)) * ((LOW_INV * a_input.xzzy) * (LOW * a_input.yzzw));\n    v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);\n    gl_Position = a_input + fract(c) + e;\n}\n",
        ),
        (
            "    PREC vec4 a = MEDIUM * (a_input.xxxx + a_input.yyyy);\n    PREC vec4 b = (MEDIUM * (a_input.xxxx + a_input.yyyy)) * (MEDIUM * (a_input.xxxx + a_input.yyyy)) / MEDIUM / MEDIUM;\n    PREC vec4 c = a * a;\n    PREC vec4 d = c / MEDIUM / MEDIUM;\n    v_unrelated = a + b + c + d;\n    gl_Position = a_input + d;\n}\n",
            "    PREC vec4 a = MEDIUM * (a_input.xxxx + a_input.yyyy);\n    PREC vec4 c = a * a;\n    PREC vec4 d = c / MEDIUM / MEDIUM;\n    v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);\n    gl_Position = a_input + d;\n}\n",
        ),
        (
            "    PREC float x = a_input.x * 0.2;\n    PREC vec4 a = a_input.xxyx * 0.7;\n    PREC vec4 b = a_input.yxyz * 0.7;\n    PREC vec4 c = a_input.zxyx * 0.5;\n    PREC vec4 f = x*a + x*b + x*c;\n    v_unrelated = f;\n    PREC vec4 g = x * (a + b + c);\n    gl_Position = a_input + g;\n}\n",
            "    PREC float x = a_input.x * 0.2;\n    PREC vec4 a = a_input.xxyx * 0.7;\n    PREC vec4 b = a_input.yxyz * 0.7;\n    PREC vec4 c = a_input.zxyx * 0.5;\n    v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);\n    PREC vec4 g = x * (a + b + c);\n    gl_Position = a_input + g;\n}\n",
        ),
    ];

    /// The precisions dEQP runs each case at, with its literals:
    /// (name, HIGH, HIGH_INV, MEDIUM, LOW, LOW_INV).
    const DEQP_PRECISIONS: [[&str; 6]; 3] = [
        ["highp", "1.0e20", "1.0e-20", "1.0e14", "1.0e9", "1.0e-9"],
        ["mediump", "1.0e4", "1.0e-4", "1.0e2", "1.0e1", "1.0e-1"],
        ["lowp", "0.9", "1.1", "1.1", "1.15", "0.87"],
    ];

    fn deqp_invariance_source(body: &str, p: &[&str; 6]) -> std::string::String {
        (std::string::String::from(DEQP_INVARIANCE_HEAD) + body)
            .replace("PREC", p[0])
            .replace("HIGH_INV", p[2])
            .replace("HIGH", p[1])
            .replace("MEDIUM", p[3])
            .replace("LOW_INV", p[5])
            .replace("LOW", p[4])
    }

    /// The groups of `src`'s prepared program (before allocation) that
    /// compute `gl_Position`, as text, in the order a depth-first walk from
    /// the position's components meets them, every virtual register named
    /// by that order: two programs computing the position alike give the
    /// same lines whatever else they compute, and in whatever order.
    fn position_slice(src: &str) -> std::vec::Vec<std::string::String> {
        use crate::shaderc::online::{lower, sema::Stage, store};
        use std::collections::BTreeMap;
        use std::string::String;
        let _l = store::test_lock();
        let mut lines = std::vec::Vec::new();
        store::with_scratch(|a| {
            let text = a.alloc_str(src).unwrap();
            let l = lower::compile_to_ir(a, Stage::Vertex, text).map_err(|e| e.msg).unwrap();
            let mut image = std::vec![0u8; MAX_IMAGE_BYTES];
            let b = build_vertex(&l.module, LIMITS, a, &mut image).expect("builds");
            /* the outputs `prepared` is read from: the same steps, kept */
            let m = super::super::abi::with_matrix_varyings_split(&l.module, a).unwrap();
            let sel = super::super::select::select(m, a).unwrap();
            let (sel, _) = expand_samples(sel, m.uniforms, a).unwrap();
            let (sel, _) = prepare_fused(&sel, a, invariant_slots(m, a).unwrap()).unwrap();
            let sel = super::super::prepare::share_common(&sel, a).unwrap();
            let sel = index_high_shared(&sel, a).unwrap();
            let sel = super::super::select::choose_if_lowering(sel, a).unwrap();
            assert_eq!(sel.groups, b.prepared, "the slice is taken from the program build_vertex built");
            let mut def: BTreeMap<u32, &SelGroup> = BTreeMap::new();
            for g in sel.groups {
                if let Some(SelDst::Virtual(v)) = g.dst {
                    assert!(def.insert(v.0, g).is_none(), "straight-line code, each value defined once");
                }
            }
            fn walk(
                s: &SelSrc,
                def: &BTreeMap<u32, &SelGroup>,
                named: &mut BTreeMap<u32, usize>,
                lines: &mut std::vec::Vec<String>,
            ) -> String {
                let SelSrc::Virtual { v, mods } = *s else { return format!("{s:?}") };
                if let Some(n) = named.get(&v.0) {
                    return format!("v{n}{mods:?}");
                }
                let g = def[&v.0];
                let mut t = format!("{:?} {:?}", g.op, g.ty);
                for s in g.srcs.iter().flatten() {
                    t += " ";
                    t += &walk(s, def, named, lines);
                }
                let n = lines.len();
                named.insert(v.0, n);
                lines.push(format!("v{n} = {t}"));
                format!("v{n}{mods:?}")
            }
            let mut named = BTreeMap::new();
            for (slot, c) in sel.outputs {
                if *slot == ir::IoSlot::Position {
                    for s in c.iter().flatten() {
                        let r = walk(s, &def, &mut named, &mut lines);
                        lines.push(format!("out {r}"));
                    }
                }
            }
        })
        .unwrap();
        lines
    }

    /// An operation of a built program: its name, and its first
    /// destination's (bank, index).
    #[cfg(not(feature = "report-es2"))] // used only by the tests here that compile GLSL ES 3.00
    type Op = (&'static str, Option<(u32, u32)>);

    /// `src` compiled for the per-target list `targets`: the record's
    /// `num_outputs`, and the program's operations in order, each with its
    /// first destination's (bank, index).
    #[cfg(not(feature = "report-es2"))] // used only by the tests here that compile GLSL ES 3.00
    fn compile_targets(src: &str, targets: &[TargetPack]) -> Result<(u8, std::vec::Vec<Op>), std::string::String> {
        use crate::shaderc::online::powervr::{decode::decode_group, isa::ops_for, operands::dsts};
        use crate::shaderc::online::{lower, sema::Stage, store};
        let _l = store::test_lock();
        store::with_scratch(|a| {
            let _keep = store::begin_keep().expect("keep");
            let text = a.alloc_str(src).unwrap();
            let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| format!("front end: {}", e.msg))?;
            let rec = compile_fragment_targets(&l.module, &l.reflection, a, targets).map_err(|e| format!("{e:?}"))?;
            // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
            let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
            let image: std::vec::Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
            let (mut off, mut ops) = (0usize, std::vec::Vec::new());
            while off < image.len() {
                let g = decode_group(&image, off).expect("decodes");
                for (_, ph, r) in g.instrs() {
                    let Some(op) = ops_for(r, ph).next() else { continue };
                    let d0 = g.dst.as_ref().and_then(|d| dsts(d)[0]).map(|o| (o.bank, o.index));
                    ops.push((op.name, d0));
                }
                off += g.total;
            }
            Ok((rec.num_outputs, ops))
        })
        .unwrap()
    }

    /// The pixel output registers (from 32, `PIXOUT0`) a program writes, in
    /// order: the destinations in the bank its last operation writes.
    #[cfg(not(feature = "report-es2"))] // used only by the tests here that compile GLSL ES 3.00
    fn pixel_writes(ops: &[Op]) -> std::vec::Vec<u32> {
        let (_, Some((bank, _))) = *ops.last().expect("a program") else { panic!("ends without a destination") };
        ops.iter().filter_map(|(_, d)| d.filter(|(b, _)| *b == bank).map(|(_, i)| i)).collect()
    }

    /// The `pck` operations among `ops`.
    #[cfg(not(feature = "report-es2"))] // used only by the tests here that compile GLSL ES 3.00
    fn pcks(ops: &[Op]) -> usize {
        ops.iter().filter(|(n, _)| *n == "pck").count()
    }

    const R32UI: crate::shaderc::ShcIntRt = crate::shaderc::ShcIntRt { channels: 1, bits: 32, signed: false };
    const R32I: crate::shaderc::ShcIntRt = crate::shaderc::ShcIntRt { channels: 1, bits: 32, signed: true };
    const RG16UI: crate::shaderc::ShcIntRt = crate::shaderc::ShcIntRt { channels: 2, bits: 16, signed: false };
    const RG32UI: crate::shaderc::ShcIntRt = crate::shaderc::ShcIntRt { channels: 2, bits: 32, signed: false };
    const RGBA32UI: crate::shaderc::ShcIntRt = crate::shaderc::ShcIntRt { channels: 4, bits: 32, signed: false };

    /// The layout is the end-of-tile emit's (src/pvr/backend.rs): targets in
    /// order, a source of two dwords or more on an even register, nothing
    /// past the fourth register.
    #[test]
    fn target_out_regs_follow_the_end_of_tile_emit() {
        use crate::shaderc::{SHC_RT_F16, SHC_RT_F16X4, SHC_RT_F32, SHC_RT_RGBA8};
        use TargetPack::{Class, Int};
        assert_eq!(target_out_regs(&[Class(SHC_RT_RGBA8), Int(R32UI)]), Some([(0, 1), (1, 1), (0, 0), (0, 0)]));
        assert_eq!(target_out_regs(&[Class(SHC_RT_F32), Int(R32I)]), Some([(0, 1), (1, 1), (0, 0), (0, 0)]));
        assert_eq!(
            target_out_regs(&[Class(SHC_RT_RGBA8), Int(RG16UI), Class(SHC_RT_F32)]),
            Some([(0, 1), (1, 1), (2, 1), (0, 0)])
        );
        /* register 1 skipped: a two-dword source starts on an even one */
        assert_eq!(
            target_out_regs(&[Class(SHC_RT_RGBA8), Class(SHC_RT_F16X4)]),
            Some([(0, 1), (2, 2), (0, 0), (0, 0)])
        );
        assert_eq!(target_out_regs(&[Class(SHC_RT_F16), Int(RG32UI), Class(SHC_RT_RGBA8)]), None);
        assert_eq!(
            target_out_regs(&[Int(RG32UI), Class(SHC_RT_F16), Class(SHC_RT_RGBA8)]),
            Some([(0, 2), (2, 1), (3, 1), (0, 0)])
        );
        assert_eq!(target_out_regs(&[Class(SHC_RT_RGBA8), Int(RGBA32UI)]), None);
        assert_eq!(target_out_regs(&[Int(RGBA32UI)]), Some([(0, 4), (0, 0), (0, 0), (0, 0)]));
        assert_eq!(target_out_regs(&[]), None);
        /* RC14: four one-dword targets take registers 0..3; a fifth, or a
         * pair among four, does not fit */
        assert_eq!(target_out_regs(&[Class(SHC_RT_F16); 4]), Some([(0, 1), (1, 1), (2, 1), (3, 1)]));
        assert_eq!(
            target_out_regs(&[Class(SHC_RT_RGBA8), Int(R32UI), Class(SHC_RT_F32), Int(RG16UI)]),
            Some([(0, 1), (1, 1), (2, 1), (3, 1)])
        );
        assert_eq!(target_out_regs(&[Class(SHC_RT_F16); 5]), None);
        assert_eq!(
            target_out_regs(&[Class(SHC_RT_RGBA8), Class(SHC_RT_RGBA8), Class(SHC_RT_F16X4), Class(SHC_RT_RGBA8)]),
            None
        );
    }

    /// An integer target's output packed by [`pack_target_outputs`]: RG16UI
    /// is `(R & 0xffff) | (G & 0xffff) << 16` in one dword, R32UI the value
    /// copied, and a float target's output stays its colour.
    #[test]
    fn pack_target_outputs_bit_inserts_only_the_integer_targets() {
        use super::super::sel::{SelOp, SelSrc};
        use crate::shaderc::{SHC_RT_F32, SHC_RT_RGBA8};
        use ir::AluOp::{Iand, Ior, Ishl};
        use TargetPack::{Class, Int};
        let v = |r: u32| Some(SelSrc::Virtual { v: VReg(r), mods: super::super::sel::Mods::default() });
        let outs = [
            (ir::IoSlot::FragColor(0), [v(0), v(1), v(2), v(3)]),
            (ir::IoSlot::FragColor(1), [v(4), v(5), v(4), v(4)]),
            (ir::IoSlot::FragColor(2), [v(6), v(6), v(6), v(6)]),
        ];
        let mut buf = std::vec![0u8; 64 << 10];
        let a = Arena::new(&mut buf);
        let sel = Selected { groups: &[], vregs: 10, outputs: &outs, inputs: &[], discard: None, alpha_to_one: None };
        let t = [Class(SHC_RT_RGBA8), Int(RG16UI), Class(SHC_RT_F32)];
        let out = pack_target_outputs(sel, &t, &[], &a).expect("packs");
        assert_eq!(out.outputs[0], outs[0], "RGBA8 keeps its colour");
        assert_eq!(out.outputs[2], outs[2], "F32 keeps its colour");
        let ops: std::vec::Vec<(SelOp, std::option::Option<SelSrc>)> =
            out.groups.iter().map(|g| (g.op, g.srcs[1])).collect();
        assert_eq!(
            ops,
            [
                (SelOp::Alu(Iand), Some(SelSrc::Imm(0xffff))),
                /* the shift drops green's bits above 16: no mask */
                (SelOp::Alu(Ishl), Some(SelSrc::Imm(16))),
                (SelOp::Alu(Ior), v(11)),
            ]
        );
        assert_eq!(out.groups[0].srcs[0], v(4), "red");
        assert_eq!(out.groups[1].srcs[0], v(5), "green");
        assert_eq!(out.groups[2].srcs[0], v(10), "red's field");
        assert_eq!(out.outputs[1].1, [v(12); 4], "the one packed dword, repeated");
        /* R32UI beside RGBA8: the value copied as it is */
        let t = [Class(SHC_RT_RGBA8), Int(R32UI)];
        let sel =
            Selected { groups: &[], vregs: 10, outputs: &outs[..2], inputs: &[], discard: None, alpha_to_one: None };
        let out = pack_target_outputs(sel, &t, &[], &a).expect("packs");
        assert_eq!(out.groups.len(), 1);
        assert_eq!((out.groups[0].op, out.groups[0].srcs[0]), (SelOp::Copy, v(4)));
        /* an output with no attachment is dropped (ES 3.0 4.2.1), the two
         * bound ones packed as before */
        let sel = Selected { groups: &[], vregs: 10, outputs: &outs, inputs: &[], discard: None, alpha_to_one: None };
        let out = pack_target_outputs(sel, &t, &[], &a).expect("drops the unbound output");
        assert_eq!(out.outputs.len(), 2, "location 2 has no target");
        assert_eq!(out.outputs[0], outs[0]);
        assert_eq!(out.outputs[1].0, ir::IoSlot::FragColor(1));
        /* a class with no per-target pack */
        let sel =
            Selected { groups: &[], vregs: 10, outputs: &outs[..1], inputs: &[], discard: None, alpha_to_one: None };
        assert!(pack_target_outputs(sel, &[Class(crate::shaderc::SHC_RT_SRGB + 1)], &[], &a).is_err());
    }

    /// An sRGB target beside an integer one ([`TargetPack::Class`]
    /// `SHC_RT_SRGB`, the mixed key's slot code 0x04): its four channels each
    /// clamped by one `fsat`, the integer target's value copied; two
    /// dwords, on an even register.
    #[test]
    fn pack_target_outputs_clamps_an_srgb_target() {
        use super::super::sel::{MachineOp, SelOp, SelSrc};
        use crate::shaderc::SHC_RT_SRGB;
        use TargetPack::{Class, Int};
        let v = |r: u32| Some(SelSrc::Virtual { v: VReg(r), mods: super::super::sel::Mods::default() });
        let outs = [
            (ir::IoSlot::FragColor(0), [v(4), v(4), v(4), v(4)]),
            (ir::IoSlot::FragColor(1), [v(0), v(1), v(2), v(3)]),
        ];
        let mut buf = std::vec![0u8; 64 << 10];
        let a = Arena::new(&mut buf);
        let sel = Selected { groups: &[], vregs: 10, outputs: &outs, inputs: &[], discard: None, alpha_to_one: None };
        let t = [Int(R32UI), Class(SHC_RT_SRGB)];
        assert_eq!(Class(SHC_RT_SRGB).dwords(), 2);
        assert_eq!(target_out_regs(&t), Some([(0, 1), (2, 2), (0, 0), (0, 0)]));
        let out = pack_target_outputs(sel, &t, &[], &a).expect("packs");
        let ops: std::vec::Vec<(SelOp, std::option::Option<SelSrc>)> =
            out.groups.iter().map(|g| (g.op, g.srcs[0])).collect();
        let sat = SelOp::Machine(MachineOp::Fsat);
        assert_eq!(ops, [(SelOp::Copy, v(4)), (sat, v(0)), (sat, v(1)), (sat, v(2)), (sat, v(3))]);
        assert_eq!(out.outputs[1].1, [v(11), v(12), v(13), v(14)], "the clamped channels");
    }

    /// The mixed key's sRGB slot (code 0x04, `target_key::SHC_TARGET_KEY_SRGB`)
    /// decodes to the sRGB class through `shc_blend_key_class`, not to the
    /// F16 its class bits [30:31] hold.
    #[test]
    fn the_mixed_keys_srgb_slot_decodes_to_the_srgb_class() {
        use crate::shaderc::{shc_blend_key_int_rt, SHC_RT_SRGB};
        use crate::target_key::{shc_blend_key_mixed, SHC_TARGET_KEY_SRGB};
        let key = shc_blend_key_mixed(&[shc_blend_key_int_rt(R32UI), SHC_TARGET_KEY_SRGB]).expect("a mixed key");
        assert_eq!((key >> 15) & 0x1f, 0x04, "slot 1's code");
        let (t, n) = mixed_key_targets(key).expect("decodes");
        assert_eq!(&t[..n], &[TargetPack::Int(R32UI), TargetPack::Class(SHC_RT_SRGB)]);
    }

    /// An sRGB target beside an integer one compiles per target: the integer
    /// target at r0, the hole at r1, the sRGB target's halves at r2-r3.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn an_srgb_target_beside_an_integer_one_compiles() {
        use crate::shaderc::SHC_RT_SRGB;
        let src = "#version 300 es\nprecision highp float;\nlayout(location = 0) out highp uint o0;\n\
                   layout(location = 1) out vec4 o1;\nvoid main() { o0 = 7u; o1 = vec4(2.0, 0.5, -1.0, 1.0); }\n";
        let (outputs, _) =
            compile_targets(src, &[TargetPack::Int(R32UI), TargetPack::Class(SHC_RT_SRGB)]).expect("compiles");
        assert_eq!(outputs, 4, "r0, the hole at r1, the halves at r2-r3");
    }

    /// RGBA8 beside R32UI: the colour packed (one `pck`) into pixel output
    /// 0, the integer written as it is to 1; the record spans two.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn rgba8_beside_r32ui_writes_each_at_its_register() {
        let src = "#version 300 es\nflat in highp uint v;\nin mediump vec4 c;\n\
                   layout(location = 0) out mediump vec4 o0;\nlayout(location = 1) out highp uint o1;\n\
                   void main() { o0 = c; o1 = v * 3u; }\n";
        let t = [TargetPack::Class(crate::shaderc::SHC_RT_RGBA8), TargetPack::Int(R32UI)];
        let (num_outputs, ops) = compile_targets(src, &t).expect("compiles");
        assert_eq!(num_outputs, 2);
        assert_eq!(pixel_writes(&ops), [32, 33], "{ops:?}");
        assert_eq!(pcks(&ops), 1, "{ops:?}");
    }

    /// dEQP's shader executor for `common.modf`: a highp float and an int
    /// output, R32F beside R32I -- no pack in the tail for either (the
    /// shader's own `int()` is a `pck`), pixel outputs 0 and 1.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn f32_beside_r32i_the_modf_case() {
        let src = "#version 300 es\nin highp float x;\n\
                   layout(location = 0) out highp float out0;\nlayout(location = 1) out highp int out1;\n\
                   void main() { highp float i; out0 = modf(x, i); out1 = int(i); }\n";
        let t = [TargetPack::Class(crate::shaderc::SHC_RT_F32), TargetPack::Int(R32I)];
        let (num_outputs, ops) = compile_targets(src, &t).expect("compiles");
        assert_eq!(num_outputs, 2);
        assert_eq!(pixel_writes(&ops), [32, 33], "{ops:?}");
        /* the same shader for one R32I target: the tail adds no pack */
        let one = "#version 300 es\nin highp float x;\nlayout(location = 0) out highp int out1;\n\
                   void main() { highp float i; highp float f = modf(x, i); out1 = int(i); }\n";
        let (_, alone) = compile_targets(one, &[TargetPack::Int(R32I)]).expect("compiles");
        assert_eq!(pcks(&ops), pcks(&alone), "{ops:?}");
    }

    /// Three targets: RGBA8, RG16UI and R32F at pixel outputs 0, 1 and 2;
    /// and RGBA8 beside RGBA16F, whose two halves start on register 2.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn three_targets_and_an_aligned_wide_one() {
        use crate::shaderc::{SHC_RT_F16X4, SHC_RT_F32, SHC_RT_RGBA8};
        let src = "#version 300 es\nflat in highp uvec2 v;\nin mediump vec4 c;\n\
                   layout(location = 0) out mediump vec4 o0;\nlayout(location = 1) out highp uvec2 o1;\n\
                   layout(location = 2) out highp float o2;\n\
                   void main() { o0 = c; o1 = v + uvec2(1u); o2 = c.x * 2.0; }\n";
        let t = [TargetPack::Class(SHC_RT_RGBA8), TargetPack::Int(RG16UI), TargetPack::Class(SHC_RT_F32)];
        let (num_outputs, ops) = compile_targets(src, &t).expect("compiles");
        assert_eq!(num_outputs, 3);
        assert_eq!(pixel_writes(&ops), [32, 33, 34], "{ops:?}");
        assert_eq!(pcks(&ops), 1, "{ops:?}");
        let src = "#version 300 es\nin mediump vec4 c;\n\
                   layout(location = 0) out mediump vec4 o0;\nlayout(location = 1) out mediump vec4 o1;\n\
                   void main() { o0 = c; o1 = c * 2.0; }\n";
        let (num_outputs, ops) =
            compile_targets(src, &[TargetPack::Class(SHC_RT_RGBA8), TargetPack::Class(SHC_RT_F16X4)])
                .expect("compiles");
        assert_eq!(num_outputs, 4);
        assert_eq!(pixel_writes(&ops), [32, 34, 35], "{ops:?}");
        assert_eq!(pcks(&ops), 3, "{ops:?}");
    }

    /// RGBA8 + RGBA32UI: the second target does not fit beside the first and
    /// is stored to tile buffer 0 (`eot2_tb1`; refused by name until that
    /// program was captured), so the program writes register 0 alone. A
    /// written gl_FragDepth is not refused: it is fed back before the writes
    /// (tests/es3_pvr_mrt4.rs).
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn a_second_target_past_the_registers_spills() {
        use crate::shaderc::SHC_RT_RGBA8;
        let src = "#version 300 es\nin mediump vec4 c;\nflat in highp uvec4 v;\n\
                   layout(location = 0) out mediump vec4 o0;\nlayout(location = 1) out highp uvec4 o1;\n\
                   void main() { o0 = c; o1 = v; }\n";
        let t = [TargetPack::Class(SHC_RT_RGBA8), TargetPack::Int(RGBA32UI)];
        assert_eq!(target_layout(&t).map(|l| (l.output_regs, l.tile_buffers)), Some((1, 1)));
        /* (the program ends on the stores' nop, so `pixel_writes`, which
         * reads the bank of the last write, is not asked) */
        let (num_outputs, _) = compile_targets(src, &t).expect("compiles");
        assert_eq!(num_outputs, 1);
        let src = "#version 300 es\nin mediump vec4 c;\nflat in highp uint v;\n\
                   layout(location = 0) out mediump vec4 o0;\nlayout(location = 1) out highp uint o1;\n\
                   void main() { o0 = c; o1 = v; gl_FragDepth = c.x; }\n";
        let (num_outputs, ops) =
            compile_targets(src, &[TargetPack::Class(SHC_RT_RGBA8), TargetPack::Int(R32UI)]).expect("compiles");
        assert_eq!(num_outputs, 2);
        assert_eq!(pixel_writes(&ops), [32, 33], "{ops:?}");
    }

    /// What [`compile_fragment_multi`] made of a shader: the record and the
    /// program's operations.
    #[cfg(not(feature = "report-es2"))] // used only by the tests here that compile GLSL ES 3.00
    struct Multi {
        rec: crate::shaderc::ShcShader,
        /// Each group's first operation.
        names: std::vec::Vec<&'static str>,
        /// The pixel output registers (0..3) read, in program order.
        reads: std::vec::Vec<u32>,
        /// The pixel output registers (0..3) written, in program order.
        writes: std::vec::Vec<u32>,
    }

    #[cfg(not(feature = "report-es2"))] // used only by the tests here that compile GLSL ES 3.00
    impl Multi {
        fn count(&self, name: &str) -> usize {
            self.names.iter().filter(|n| **n == name).count()
        }
    }

    /// `src` compiled for the multi key of `word` and `slots`
    /// (`shc_blend_key_multi`).
    #[cfg(not(feature = "report-es2"))] // used only by the tests here that compile GLSL ES 3.00
    fn compile_multi(src: &str, word: u32, slots: [u32; 4]) -> Result<Multi, std::string::String> {
        use crate::shaderc::online::powervr::{decode::decode_group, isa::ops_for, operands};
        use crate::shaderc::online::{lower, sema::Stage, store};
        let key = crate::target_key::shc_blend_key_multi(word, slots).expect("a multi key");
        let _l = store::test_lock();
        store::with_scratch(|a| {
            let _keep = store::begin_keep().expect("keep");
            let text = a.alloc_str(src).unwrap();
            let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| format!("front end: {}", e.msg))?;
            let rec = compile_fragment_multi(&l.module, &l.reflection, a, key).map_err(|e| format!("{e:?}"))?;
            assert_eq!(rec.blend_key, key as u32, "the record keeps the key's low half");
            // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
            let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
            let image: std::vec::Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
            let special = super::super::sel::Bank::Special.hw();
            let pixout =
                |o: &operands::Operand| (o.bank == special && (32..36).contains(&o.index)).then(|| o.index - 32);
            let mut m = Multi { rec, names: std::vec![], reads: std::vec![], writes: std::vec![] };
            let mut off = 0usize;
            while off < image.len() {
                let g = decode_group(&image, off).expect("decodes");
                if let Some(n) = g.instrs().find_map(|(_, ph, r)| ops_for(r, ph).next()) {
                    m.names.push(n.name);
                }
                m.reads.extend(
                    g.lower.iter().chain(g.upper.iter()).flat_map(operands::srcs).flatten().filter_map(|o| pixout(&o)),
                );
                m.writes.extend(g.dst.iter().flat_map(operands::dsts).flatten().filter_map(|o| pixout(&o)));
                off += g.total;
            }
            Ok(m)
        })
        .unwrap()
    }

    /// The slot codes of `src/core/target_key.rs` (docs/notes/pvr-blend-multi.md
    /// 3.2) and a slot with its disabled channels.
    #[cfg(not(feature = "report-es2"))]
    const RGBA8: u32 = 0x10;
    #[cfg(not(feature = "report-es2"))]
    const F16X4: u32 = 0x14;
    #[cfg(not(feature = "report-es2"))]
    const F32: u32 = 0x1C;
    #[cfg(not(feature = "report-es2"))]
    const fn int_slot(rt: crate::shaderc::ShcIntRt) -> u32 {
        (crate::shaderc::shc_blend_key_int_rt(rt) >> 5) & 0x1f
    }
    #[cfg(not(feature = "report-es2"))]
    const fn masked(slot: u32, off: u32) -> u32 {
        slot | off << 5
    }
    #[cfg(not(feature = "report-es2"))]
    const RGBA8UI: crate::shaderc::ShcIntRt = crate::shaderc::ShcIntRt { channels: 4, bits: 8, signed: false };

    /// SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ADD on both groups.
    #[cfg(not(feature = "report-es2"))]
    const OVER: u32 = crate::shaderc::shc_blend_key(
        crate::shaderc::SHC_BF_SRC_ALPHA,
        crate::shaderc::SHC_BF_INV_SRC_ALPHA,
        crate::shaderc::SHC_BF_SRC_ALPHA,
        crate::shaderc::SHC_BF_INV_SRC_ALPHA,
        crate::shaderc::SHC_BLEND_ADD,
        crate::shaderc::SHC_BLEND_ADD,
    );

    #[cfg(not(feature = "report-es2"))]
    const FOUR_OUT: &str = "#version 300 es\nin mediump vec4 c;\n\
        layout(location = 0) out mediump vec4 o0;\nlayout(location = 1) out mediump vec4 o1;\n\
        layout(location = 2) out mediump vec4 o2;\nlayout(location = 3) out mediump vec4 o3;\n\
        void main() { o0 = c; o1 = c * 0.5; o2 = c.wzyx; o3 = vec4(c.xy, 0.25, 1.0); }\n";

    /// Four RGBA8 draw buffers under one blend (the RC14 draw): each read
    /// from its own register 0..3 and unpacked, blended, packed and written
    /// back there; the record reads the pixel and spans four registers, and
    /// the four colours and the one scratch fit the temporaries.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn a_multi_key_blends_four_rgba8_targets_each_at_its_register() {
        let m = compile_multi(FOUR_OUT, OVER, [RGBA8; 4]).expect("compiles");
        assert_eq!((m.rec.num_outputs, m.rec.uses_fbfetch), (4, 1));
        assert_eq!(m.reads, [0, 1, 2, 3], "{:?}", m.names);
        assert_eq!(m.writes, [0, 1, 2, 3], "{:?}", m.names);
        assert_eq!((m.count("unpck"), m.count("pck")), (4, 4), "{:?}", m.names);
        assert!(m.rec.temps <= LIMITS.temps);
        /* the blend colour, read by every slot from the same four words */
        let konst = crate::shaderc::shc_blend_key(
            crate::shaderc::SHC_BF_CONST_COLOR,
            crate::shaderc::SHC_BF_INV_CONST_COLOR,
            crate::shaderc::SHC_BF_ONE,
            crate::shaderc::SHC_BF_ZERO,
            crate::shaderc::SHC_BLEND_ADD,
            crate::shaderc::SHC_BLEND_ADD,
        );
        let m = compile_multi(FOUR_OUT, konst, [RGBA8; 4]).expect("compiles");
        assert_eq!(m.rec.uniform_dwords, 4, "the four constants counted in the block");
        assert_eq!(m.writes, [0, 1, 2, 3]);
        /* a shader that discards: draw buffer 0 takes alpha-to-one's flag
         * after its blend, as one target does */
        let src = FOUR_OUT.replace("void main() {", "void main() { if (c.x < 0.125) discard;");
        let m = compile_multi(&src, OVER, [RGBA8; 4]).expect("compiles");
        assert_eq!((m.reads, m.writes), (std::vec![0, 1, 2, 3], std::vec![0, 1, 2, 3]));
    }

    /// RGBA16F beside RGBA8: the halves read from registers 0 and 1 and
    /// unpacked twice, the bytes from register 2; written back there.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn a_multi_key_blends_f16x4_beside_rgba8() {
        let src = "#version 300 es\nin mediump vec4 c;\n\
                   layout(location = 0) out mediump vec4 o0;\nlayout(location = 1) out mediump vec4 o1;\n\
                   void main() { o0 = c * 4.0; o1 = c; }\n";
        let m = compile_multi(src, OVER, [F16X4, RGBA8, 0, 0]).expect("compiles");
        assert_eq!((m.rec.num_outputs, m.rec.uses_fbfetch), (3, 1));
        assert_eq!(m.reads, [0, 1, 2], "{:?}", m.names);
        assert_eq!(m.writes, [0, 1, 2], "{:?}", m.names);
        assert_eq!((m.count("unpck"), m.count("pck")), (3, 3), "{:?}", m.names);
        /* the other order: the pair on registers 2-3 */
        let m = compile_multi(src, OVER, [RGBA8, F16X4, 0, 0]).expect("compiles");
        assert_eq!((m.reads, m.writes), (std::vec![0, 2, 3], std::vec![0, 2, 3]));
    }

    /// An integer draw buffer is never blended, only masked: under a blend
    /// with green disabled it reads its own packed dword (register 1) to keep
    /// green's byte and unpacks nothing; with nothing disabled it reads
    /// nothing. The RGBA8 draw buffer beside it blends as before.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn a_multi_key_only_masks_an_integer_target() {
        let src = "#version 300 es\nin mediump vec4 c;\nflat in highp uvec4 v;\n\
                   layout(location = 0) out mediump vec4 o0;\nlayout(location = 1) out highp uvec4 o1;\n\
                   void main() { o0 = c; o1 = v + uvec4(1u); }\n";
        let ui = int_slot(RGBA8UI);
        let m = compile_multi(src, OVER, [RGBA8, masked(ui, 0b0010), 0, 0]).expect("compiles");
        assert_eq!((m.rec.num_outputs, m.rec.uses_fbfetch), (2, 1));
        let mut reads = m.reads.clone();
        reads.sort_unstable();
        assert_eq!(reads, [0, 1], "{:?}", m.names);
        assert_eq!(m.writes, [0, 1]);
        assert_eq!(m.count("unpck"), 1, "only the RGBA8 pixel is unpacked: {:?}", m.names);
        let m = compile_multi(src, OVER, [RGBA8, ui, 0, 0]).expect("compiles");
        assert_eq!((m.reads, m.writes), (std::vec![0], std::vec![0, 1]));
        /* no blend: the integer target's mask (its kept green byte) is the only reader */
        let m = compile_multi(src, 0, [RGBA8, masked(ui, 0b0010), 0, 0]).expect("compiles");
        assert_eq!((m.rec.uses_fbfetch, m.reads.clone(), m.count("unpck")), (1, std::vec![1], 0));
        /* every channel of the integer target disabled: it is not written */
        let m = compile_multi(src, OVER, [RGBA8, masked(ui, 0xf), 0, 0]).expect("compiles");
        assert_eq!((m.reads, m.writes), (std::vec![0], std::vec![0]));
    }

    /// A draw buffer with every channel disabled writes nothing and reads
    /// nothing, under a blend or not; one in the replace state with nothing
    /// disabled reads nothing. With every draw buffer disabled the program
    /// writes no colour at all and reads no pixel.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn a_slot_with_every_channel_disabled_writes_nothing() {
        let off = masked(RGBA8, 0xf);
        let m = compile_multi(FOUR_OUT, 0, [off, RGBA8, off, RGBA8]).expect("compiles");
        assert_eq!((m.rec.num_outputs, m.rec.uses_fbfetch), (4, 0));
        assert_eq!((m.reads.len(), m.writes.clone()), (0, std::vec![1, 3]), "{:?}", m.names);
        let m = compile_multi(FOUR_OUT, OVER, [off, RGBA8, off, RGBA8]).expect("compiles");
        assert_eq!((m.reads, m.writes), (std::vec![1, 3], std::vec![1, 3]));
        /* R32F's one channel disabled */
        let m = compile_multi(FOUR_OUT, OVER, [RGBA8, masked(F32, 1), RGBA8, RGBA8]).expect("compiles");
        assert_eq!((m.reads, m.writes), (std::vec![0, 2, 3], std::vec![0, 2, 3]));
        /* replace, nothing disabled: drawn as written */
        let m = compile_multi(FOUR_OUT, 0, [RGBA8, F32, RGBA8, RGBA8]).expect("compiles");
        assert_eq!((m.rec.uses_fbfetch, m.reads.len(), m.count("unpck")), (0, 0, 0));
        assert_eq!(m.writes, [0, 1, 2, 3]);
        /* everything disabled */
        let m = compile_multi(FOUR_OUT, OVER, [off; 4]).expect("compiles");
        assert_eq!((m.rec.uses_fbfetch, m.reads.len(), m.writes.len()), (0, 0, 0), "{:?}", m.names);
    }

    /// Refused by name: a target after a GL_NONE draw buffer (its registers
    /// are the gap attachment's to decide), and a key that is no multi key.
    #[test]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    fn multi_keys_refused_by_name() {
        let e = compile_multi(FOUR_OUT, OVER, [RGBA8, 0, RGBA8, 0]).err().expect("refused");
        assert!(e.contains("after a GL_NONE draw buffer"), "{e}");
        assert_eq!(MultiKey::decode(u64::from(OVER)), None);
        assert_eq!(
            MultiKey::decode(crate::target_key::shc_blend_key_multi(OVER, [RGBA8, masked(F16X4, 3), 0, 0]).unwrap()),
            Some(MultiKey {
                word: OVER,
                slots: [
                    Some(MultiSlot { target: TargetPack::Class(crate::shaderc::SHC_RT_RGBA8), masked: 0 }),
                    Some(MultiSlot { target: TargetPack::Class(crate::shaderc::SHC_RT_F16X4), masked: 3 }),
                    None,
                    None,
                ],
            })
        );
    }

    /// GLSL ES 1.00 section 4.6.1: an `invariant` output computed by the
    /// same expression from the same inputs gets the same value in every
    /// program, whatever else the program computes. dEQP's
    /// shaders.invariance.*.common_subexpression_{0..3}: each pair computes
    /// gl_Position with the same groups.
    #[test]
    fn an_invariant_position_is_computed_alike_whatever_else_the_shader_computes() {
        let mut differ = std::vec::Vec::new();
        for p in &DEQP_PRECISIONS {
            for (k, (first, second)) in DEQP_INVARIANCE.iter().enumerate() {
                let (a, b) = (
                    position_slice(&deqp_invariance_source(first, p)),
                    position_slice(&deqp_invariance_source(second, p)),
                );
                if a != b {
                    differ.push(format!(
                        "{}.common_subexpression_{k}:\n  {}\nvs\n  {}",
                        p[0],
                        a.join("\n  "),
                        b.join("\n  ")
                    ));
                }
            }
        }
        assert!(differ.is_empty(), "{} pairs compute the position differently:\n{}", differ.len(), differ.join("\n\n"));
    }
}
