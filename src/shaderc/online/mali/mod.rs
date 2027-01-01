// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali-G610's (Valhall, arch 10) shader back end, first slice
//! (driver/docs/nanopc-t6-mali.md, milestone L3): the shapes of the
//! triangle programs, compiled to the bytes Mesa 26.2.1 makes for them.
//!
//! The shared front end runs in full, so a shader that is not valid GLSL ES
//! is refused with the front end's own verdict, as on every GPU. A valid
//! shader then goes through Mesa's Valhall pipeline, transcribed pass by
//! pass for the ops this slice selects:
//!
//! 1. [`select`] (a vertex shader, from [`nir`], its ALU operations through
//!    [`emit`], `bi_emit_alu`) and [`nir_fs`] (a fragment shader, on the same
//!    graph, selected through [`emit`]): the IR to BIR as Mesa selects it
//!    (the viewport transform, the IDVS split, the per-word output stores;
//!    the fp16 colour's vectorised arithmetic, ATEST and BLEND; the general
//!    lowering, S1; an `if` flattened by `nir_opt_peephole_select` or kept
//!    as blocks of [`bir`], `emit_if`: `BRANCHZ` to the else side, the
//!    jump, the phis at the join, S5);
//! 2. [`opt`]: the BIR passes after selection (the fneg/fabs modifier
//!    propagation, DCE, `FADD_IMM`), and [`fau`]: the push constants (blend
//!    constants, sysvals, then promoted immediates) and every constant's
//!    form;
//! 3. [`sched`]: the pre-RA pressure scheduler;
//! 4. [`ra`]: LCRA in the split register file (32 work registers);
//! 5. [`flow`]: message slots, flow waits, `.end`, last-use marks;
//! 6. [`pack`]: the blend-shader call, the words, the 128-byte padding.
//!
//! A vertex shader yields two programs from one source, as Mesa's IDVS
//! split does: the position variant at offset 0 and the varying variant
//! after it (empty when the shader writes no varying). The bytes are the
//! reference's: the tests compare every word with the shim driver's
//! programs (Mesa 26.2.1 on drm-shim) and pin the named differences from
//! the board's Mesa 25.0.7. What this slice does not take is refused with
//! a message of the "... is not lowered yet" class, one per gap
//! ([`MaliError`]); it is `-ENOTSUP`, never `-EINVAL`: the shader is not at
//! fault.
//!
//! The record a compile produces carries the program's facts beside the
//! code ([`MaliShader`], the `ShcShader::priv_` of this back end): preload
//! masks, work register counts, the secondary offset, the FAU words and the
//! attribute and varying layout, what the frame builder (src/mali/) puts
//! in the shader program descriptor and the push constants.

/// The order the front end sums `m * v` in for this back end
/// ([`super::ir::MatOrder`]): Mesa's GLSL path, the shim reference's.
pub use super::mali_codegen::MAT_TIMES_VEC_ORDER;

mod andtree;
pub mod bir;
pub mod blend;
pub mod blend_nir;
mod blend_nir_rules;
mod cfdead;
pub mod emit;
mod entry;
pub mod fau;
pub mod flow;
/// Mesa's GLSL passes on the IR, the front end's (`online::glsl`).
pub use crate::shaderc::online::glsl;
/// A crate of its own (`yakogl-mali-isa`, isa/ here), under its old name:
/// it reads nothing of this crate.
pub use yakogl_mali_isa as isa;
pub mod link;
pub mod motion;
pub mod nir;
pub mod nir_fs;
pub mod opt;
pub mod pack;
pub mod preload;
pub mod ra;
pub mod sched;
pub mod select;
/// The shader NIR (docs/notes/mali-shader-nir.md): built for tests and
/// `host-test`, and in a product with `mali-shader-nir` (its section 7.4).
#[cfg(any(test, feature = "host-test", mali_snir))]
pub mod snir;
pub mod vec16;

use super::arena::{AVec, Arena};
use super::codegen::{Blocks, CompileError, Token, Which};
use crate::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use bir::{Ins, Prog, RegFmt};
pub use select::UboRow;

pub use super::mali_codegen::{Defect, MaliError};

impl From<bir::Full> for MaliError {
    fn from(f: bir::Full) -> MaliError {
        match f {
            bir::Full::Instrs => MaliError::InstrTableFull,
            bir::Full::Scratch => MaliError::OutOfScratch,
            bir::Full::Values => MaliError::ValueTableFull,
            bir::Full::Blocks => MaliError::BlockTableFull,
        }
    }
}

fn refused(e: MaliError) -> CompileError {
    match e {
        MaliError::OutOfScratch => CompileError::OutOfMemory { which: Which::Scratch, left: 0 },
        e => CompileError::BackEnd(super::codegen::BackEndError::Mali(e)),
    }
}

/// The second program of a vertex shader (Mesa's `secondary_*` fields of
/// `pan_shader_info::vs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Secondary {
    /// Byte offset of the varying program from the start of the code.
    pub offset: u32,
    pub preload: u64,
    pub work_reg_count: u8,
}

/// Where a varying slot lives (`enum pan_varying_section`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Position,
    Generic,
}

/// One slot of a vertex shader's varying layout (`pan_varying_slot`): the
/// output (None = gl_Position, else the varying location), its 32-bit
/// components, its section and byte offset in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VaryingSlot {
    pub varying: Option<u8>,
    pub comps: u8,
    pub section: Section,
    pub offset: u16,
    /// The components in the layout, from `offset` on: every one of a
    /// vertex output, the ones a fragment shader reads (Mesa's link keeps
    /// only those, `compact_varyings`, nir_fs.rs `layout`).
    pub mask: u8,
}

/// [`MaliShader::magic`]'s value ("MALI").
pub const MALI_RECORD_MAGIC: u32 = 0x494c_414d;

/// What a compiled stage needs from the frame beside its code. `'k` is the
/// life of the memory the slices live in: the shader record's keep extent
/// for a record [`MaliShader::of`] finds, which is as long as the
/// `ShcShader` it is read from is held (the keep memory of a freed record
/// is the next compile's).
#[derive(Clone, Copy, Debug)]
pub struct MaliShader<'k> {
    /// [`MALI_RECORD_MAGIC`]: what [`MaliShader::of`] checks before it reads
    /// the rest.
    pub magic: u32,
    pub stage: u32,
    /// The registers the hardware preloads, bit n = rn (`info.preload`).
    pub preload: u64,
    /// `info.work_reg_count` (32: the split file).
    pub work_reg_count: u8,
    /// The varying program, when the vertex shader has one.
    pub secondary: Option<Secondary>,
    /// Vertex, with a gl_PointSize write: the byte offset of the position
    /// program without the point size store (Mesa's `no_psiz_offset`, the
    /// one a draw that is not of points runs, pan_cmdstream.c), after the
    /// position program that has it.
    pub no_psiz_offset: Option<u32>,
    /// The push constants, one 32-bit word each, in FAU order (slot = word
    /// / 2). A trace pads the block to whole slots with a zero word.
    pub fau: &'k [fau::FauWord],
    /// Vertex: (GL location, attribute record) of each attribute read.
    pub attributes: &'k [(u8, u8)],
    /// Vertex: the varying layout; fragment: the varyings read, as the
    /// vertex layout's generic slots.
    pub varyings: &'k [VaryingSlot],
    /// Fragment: colour output 0 is written as fp16 (`blend[0].type` =
    /// `nir_type_float16`).
    pub colour_f16: bool,
    /// Fragment: the colour outputs the program writes, bit i = render
    /// target i (Mesa's `outputs_written >> FRAG_RESULT_DATA0`; gl_FragColor
    /// and `layout(location = 0)` are bit 0), each its own `BLEND` on
    /// `blend_descriptor_<i>` (nir_fs.rs `Fs::targets`). What the frame's
    /// `ShaderMeta::colour_outputs` takes (src/mali/frame.rs: DCD1's render
    /// target mask, the targets the draw needs); 0 for a vertex shader.
    pub colour_outputs: u32,
    /// Fragment: a varying is read in part ([`VaryingSlot::mask`]), so the
    /// program's vertex shader is built for these reads
    /// ([`compile_vs_for_reads`], at glLinkProgram).
    pub compacted: bool,
    /// Fragment: the expressions Mesa's link moves into the program's
    /// vertex shader (motion.rs), which is built for them too; vertex: the
    /// ones it was built for (none for a shader compiled alone).
    pub moved: &'k [motion::Moved],
    /// The sampler binding whose texture and sampler the stage's look-up
    /// reads at descriptor index [`nir_fs::TEX_INDEX`] of the stage's
    /// texture and sampler tables, if the shader makes one (a vertex
    /// shader's: both IDVS programs read the vertex tables). The first of
    /// [`MaliShader::samplers`].
    pub sampler: Option<u8>,
    /// The sampler bindings at descriptor indices 0, 1, .. of the stage's
    /// texture and sampler tables, one per sampler the program reads, in
    /// binding order (texmore_2: `u_tex0`, `u_tex1`; case149_vsunits:
    /// `u_s0` .. `u_s15` of a vertex shader; each look-up's handle names
    /// its index, [`nir_fs::tex_handle`]). A fragment shader's index
    /// nothing reads (the elements of a sampler array below the first one
    /// read) names the binding of the next index read.
    pub samplers: &'k [u8],
    /// Bit i: the look-up at descriptor index i ([`MaliShader::samplers`]
    /// `[i]`) is a cube map's (`TEX_SINGLE ... .cube`), whose texture
    /// descriptor must be a cube's: the draw refuses a unit with no
    /// complete cube map for it, in either stage (src/mali/backend.rs
    /// `stage_texture`).
    pub cube_samplers: u64,
    /// Bit i: the cube look-up at descriptor index i reads the cube as the
    /// 2D array of its six faces (`TEX_SINGLE ... .2d.array_enable` at the
    /// face's layer: a vertex stage's in a build that reports ES 2.0,
    /// [`vertex_cubes_as_layers`], docs/notes/mali-cube-noseam.md), so its
    /// texture descriptor must be that view of the cube (src/mali/backend.rs
    /// `stage_texture`). A subset of [`MaliShader::cube_samplers`].
    pub cube_layers: u64,
    /// Fragment: the uniform block the program loads from memory (an
    /// `LD_PKA` of a uniform array element at a run-time index), in Mesa's
    /// packed layout ([`select::UboLayout`]'s rows), which the frame uploads
    /// as UBO 0 of the stage's resource table; empty when every uniform
    /// read is a pushed FAU word (Mesa's `ubo_mask` bit 0 clear).
    pub ubo: &'k [UboRow],
    /// Fragment: the shader's quads need their helper invocations (an
    /// implicit-LOD look-up: NIR's `needs_coarse_quad_helper_invocations`,
    /// which Mesa folds into `contains_barrier`, pan_compiler.c:276).
    pub helper_threads: bool,
    /// Fragment: the program discards (`info.fs.can_discard`, NIR's
    /// `uses_discard`, pan_compiler.c:255): the draw runs it even with no
    /// colour written, keeps forward pixel kill off, marks the coverage
    /// modified and updates depth/stencil late (src/mali/frame.rs,
    /// docs/notes/mali-discard.md).
    pub can_discard: bool,
    /// Fragment: the program loads a varying flat (Mesa's
    /// `info.bifrost.uses_flat_shading`, set by `bi_emit_load_vary` for a
    /// `.src_flat32` load, bifrost_compile.c:745-747): the draw then allows
    /// no rotating primitives, so the provoking vertex is the one GL names
    /// (`allow_rotating_primitives`, pan_cmdstream.h:311-317;
    /// src/mali/frame.rs). Only the shader NIR path sets it.
    pub uses_flat_shading: bool,
    /// Fragment: the shader alone, refused for control flow, compiled with
    /// every varying lane it declares as an undef ([`compile_linked_blocks`]).
    /// The record only answers glCompileShader: its code is the program's
    /// only beside a vertex shader that never writes those varyings, and
    /// the link then compiles the program's fragment shader again (with the
    /// vertex shader's lanes or the zero list), so a link that would keep
    /// this record is refused ([`program_reads`],
    /// [`MaliError::ControlFlowAtLink`]).
    pub undef_inputs: bool,
    /// Fragment: the shader alone, refused at the operand-form gate
    /// ([`MaliError::FsOperandForm`]), compiled with that gate open
    /// ([`FsGate::Open`], [`compile_linked_blocks`]). The
    /// record only answers glCompileShader. Mesa compiles a fragment shader
    /// for its program alone, where the link has folded the vertex shader's
    /// constant lanes into it, and the gate reads that graph: the link
    /// compiles the program's fragment shader again with the lanes
    /// ([`compile_fs_for_vs`]), and a link that would keep this record is
    /// refused with the gate's own refusal ([`program_reads`]).
    pub forms_at_link: bool,
    /// The program both stages were compiled for by the shader NIR path
    /// (snir/product.rs, feature `mali-shader-nir`): the same non-zero key
    /// in the program's two records, whose varying layout is in their
    /// words, so the link pairs them as they are (link.rs `pair`). 0 for a
    /// record of the old path.
    pub program: u64,
    /// The stage alone, refused by the old path with this refusal, in the
    /// shader NIR path's class (`snir::product::owns_alone`): the record
    /// has no code and answers glCompileShader only. Mesa compiles at
    /// glLinkProgram, so the verdict waits for the link: the program
    /// through the shader NIR path, or refused there with this refusal
    /// (online/backend.rs `vs_for_fragment`). None for every other record.
    pub awaits_program: Option<MaliError>,
    /// The bytes of thread-local storage one thread of the program uses
    /// (Mesa's `info.tls_size`, `nir->scratch_size`, bifrost_nir.c:1289):
    /// a local array the shader NIR path keeps in scratch memory
    /// (`nir_lower_vars_to_explicit_types`). 0 for every record of the
    /// old path, which spills nothing.
    pub tls_size: u32,
    /// The program compiled for an arch-7 Mali at glLinkProgram (the
    /// Bifrost compile, snir/product_bifrost.rs), in the record of the
    /// program's fragment shader ([`compile_arch7_program`]); None in every
    /// other record. A record of an arch-7 build has no Valhall code: its
    /// tables are the front end's reflection (`arch7_record`).
    pub arch7: Option<&'k Arch7Program<'k>>,
}

/// The program of an arch-7 Mali a record holds ([`MaliShader::arch7`]).
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub use snir::product_bifrost::KeptProgram as Arch7Program;

/// A build without the arch-7 compile has no such program: no record
/// holds one.
#[cfg(not(any(feature = "host-test", feature = "mali-bifrost")))]
#[derive(Clone, Copy, Debug)]
pub enum Arch7Program<'k> {
    #[doc(hidden)]
    None(core::convert::Infallible, core::marker::PhantomData<&'k ()>),
}

#[cfg(not(any(feature = "host-test", feature = "mali-bifrost")))]
impl<'k> Arch7Program<'k> {
    /// As the arch-7 compile's (snir/product_bifrost.rs `KeptProgram`).
    pub fn samplers(&self, _vertex: bool) -> (&'k [u8], u64, u64) {
        match *self {
            Arch7Program::None(n, _) => match n {},
        }
    }

    /// As the arch-7 compile's.
    pub fn attribute_count(&self) -> usize {
        match *self {
            Arch7Program::None(n, _) => match n {},
        }
    }

    /// As the arch-7 compile's.
    pub fn attribute_location(&self, _r: usize) -> Option<u8> {
        match *self {
            Arch7Program::None(n, _) => match n {},
        }
    }
}

impl MaliShader<'_> {
    /// The preloaded r48-r63 as the frame builder's `ShaderMeta::preload`
    /// takes them (`info.preload >> 48`, src/mali/frame.rs).
    pub fn preload_r48_r63(&self) -> u32 {
        (self.preload >> 48) as u32
    }

    /// The FAU register's 64-bit slot count (`fau()` in src/mali/frame.rs:
    /// the words rounded up to whole slots).
    pub fn fau_slots(&self) -> usize {
        self.fau.len().div_ceil(2)
    }

    /// The record of a stage this back end compiled, or None for a record
    /// of another origin or a freed one. The online back end's cache takes
    /// `priv_` for its own record when it publishes a shader and keeps this
    /// back end's pointer beside it (`online::backend::backend_priv`), which
    /// is where the GL core's copies lead. The record and its slices are
    /// borrowed for as long as `sh` is: they live in the shader's keep
    /// extent, which is freed only after its last holder lets go.
    pub fn of(sh: &ShcShader) -> Option<&MaliShader<'_>> {
        let p = super::backend::backend_priv(sh) as *const MaliShader<'static>;
        if p.is_null() || p.align_offset(core::mem::align_of::<MaliShader>()) != 0 {
            return None;
        }
        // SAFETY: an aligned pointer into the keep region, from a live cache
        // record or a code generator's tagged `priv_` (backend_priv returns
        // nothing else); this back end is the only producer of such a
        // record, written by `record` in the extent of the shader that
        // points at it. The magic is a check of that, not the proof.
        let r = unsafe { &*p };
        (r.magic == MALI_RECORD_MAGIC).then_some(r)
    }
}

/// The back end's fixed tables, each with its capacity: what one compile
/// may hold. A shader that needs more is refused by its own gap, never
/// truncated; how much of each the compiles so far used is the high-water
/// mark ([`high_water`]), which the Mali back end logs each time it rises
/// (with its arenas' high-water lines), so the tables are sized from
/// measurement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Table {
    /// The front end's IR values (nir.rs and select.rs `MAX_VALUES`).
    IrValues,
    /// The front end's local variables (`MAX_LOCALS`).
    Locals,
    /// The vertex program's NIR instructions (nir.rs `MAX_NODES`).
    NirNodes,
    /// One program's BIR instructions (bir.rs `MAX_INSTRS`, the table a
    /// program starts with; it grows in the scratch arena past it).
    Instrs,
    /// One program's SSA values (bir.rs `MAX_NODES`).
    Values,
    /// A shader's push words (fau.rs `FAU_MAX_WORDS`).
    FauWords,
    /// One program's distinct immediates outside the table (fau.rs
    /// `MAX_CONSTANTS`).
    Constants,
    /// A stage's rows in the block layout, one per uniform or mediump
    /// array element (select.rs `MAX_LAYOUT_ROWS`).
    UboRows,
    /// A fragment colour's vectorised nodes (nir_fs.rs `MAX_PAIR_NODES`).
    FragPairNodes,
}

impl Table {
    pub const ALL: [Table; 9] = [
        Table::IrValues,
        Table::Locals,
        Table::NirNodes,
        Table::Instrs,
        Table::Values,
        Table::FauWords,
        Table::Constants,
        Table::UboRows,
        Table::FragPairNodes,
    ];

    /// The name the log line gives it.
    pub const fn label(self) -> &'static str {
        match self {
            Table::IrValues => "IR values",
            Table::Locals => "locals",
            Table::NirNodes => "NIR instructions",
            Table::Instrs => "BIR instructions",
            Table::Values => "BIR values",
            Table::FauWords => "FAU words",
            Table::Constants => "immediates",
            Table::UboRows => "uniform rows",
            Table::FragPairNodes => "fragment pair nodes",
        }
    }

    pub const fn capacity(self) -> usize {
        match self {
            Table::IrValues => nir::MAX_VALUES,
            Table::Locals => nir::MAX_LOCALS,
            Table::NirNodes => nir::MAX_NODES,
            /* the table a program starts with; it grows past it */
            Table::Instrs => bir::MAX_INSTRS,
            Table::Values => bir::MAX_NODES,
            Table::FauWords => fau::FAU_MAX_WORDS,
            Table::Constants => fau::MAX_CONSTANTS,
            Table::UboRows => select::MAX_LAYOUT_ROWS,
            Table::FragPairNodes => nir_fs::MAX_PAIR_NODES,
        }
    }
}

/// The most of each [`Table`] any compile has used, in [`Table::ALL`]'s
/// order.
static HIGH_WATER: [core::sync::atomic::AtomicUsize; Table::ALL.len()] =
    [const { core::sync::atomic::AtomicUsize::new(0) }; Table::ALL.len()];

/// The most of `t` any compile has used since boot. A compile only raises
/// it and logs nothing: the Mali back end reads it where it logs its
/// arenas' marks (yakogl-mali, `note_table_marks`), so a successful compile
/// is silent whatever compiled before it in the process.
pub fn high_water(t: Table) -> usize {
    HIGH_WATER[t as usize].load(core::sync::atomic::Ordering::Relaxed)
}

/// What one compile used of each table: noted as it goes, published once
/// when the compile ends, refused or not ([`Marks::publish`]).
#[derive(Clone, Copy, Default)]
struct Marks([usize; Table::ALL.len()]);

impl Marks {
    fn note(&mut self, t: Table, used: usize) {
        let m = &mut self.0[t as usize];
        *m = (*m).max(used);
    }

    /// One program's instructions and values.
    fn prog(&mut self, p: &Prog<'_>) {
        self.note(Table::Instrs, p.peak);
        self.note(Table::Values, p.ssa_alloc as usize);
    }

    /// Raise each table's high-water mark ([`high_water`]) to this
    /// compile's use.
    fn publish(&self) {
        for t in Table::ALL {
            HIGH_WATER[t as usize].fetch_max(self.0[t as usize], core::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// One program after every pass: its words (padding included), preload and
/// work registers.
struct Compiled {
    words: usize,
    preload: u64,
    work_reg_count: u8,
    /// The program loads from the uniform block in memory (an `LD_PKA`
    /// [`fau::push_ubo`] left, Mesa's `ubo_mask` bit 0): the frame uploads
    /// it.
    ubo_loaded: bool,
}

/// What the arena holds when the register allocator of a program of the
/// shader NIR path starts, for the host test that bounds it
/// (tests/mali_snir_arena_backend.rs). Per thread, so tests in parallel do
/// not mix.
#[cfg(all(feature = "host-test", not(target_os = "none")))]
pub mod allocator_start {
    use core::cell::{Cell, RefCell};

    /// One program's measure, in bytes and instructions.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Start {
        /// All the arena held ([`Arena::used`]).
        ///
        /// [`Arena::used`]: crate::shaderc::online::arena::Arena::used
        pub used: usize,
        /// Of it, what the back end held: from the program's instruction
        /// table up.
        pub back_end: usize,
        /// The program's instructions.
        pub instrs: usize,
    }

    std::thread_local! {
        /// Where the table of the program in the back end started.
        static TABLE: Cell<Option<usize>> = const { Cell::new(None) };
        static STARTS: RefCell<Vec<Start>> = const { RefCell::new(Vec::new()) };
    }

    /// A program enters the back end, its table at offset `table`.
    pub(super) fn enter(table: Option<usize>) {
        TABLE.set(table);
    }

    /// The register allocator starts on the program that entered last, or
    /// has nothing to do for it (an empty one). Nothing is noted for a
    /// program that did not enter (the old walks').
    pub(super) fn note(used: usize, instrs: usize) {
        if let Some(table) = TABLE.take() {
            STARTS.with_borrow_mut(|s| s.push(Start { used, back_end: used - table, instrs }));
        }
    }

    /// The programs noted on this thread since the last call, in the order
    /// they were compiled.
    pub fn take() -> Vec<Start> {
        STARTS.take()
    }
}

/// Run the passes after selection on `p`, appending the words to `out`
/// ([`pack_into`]).
fn finish<'a>(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    ubo: &select::UboLayout,
    scratch: &Arena<'a>,
    out: &mut AVec<'a, u64>,
    marks: &mut Marks,
) -> Result<Compiled, MaliError> {
    let r = finish_passes(p, fau_layout, fragment, ubo, scratch, out, marks);
    marks.prog(p);
    marks.note(Table::FauWords, fau_layout.count);
    r
}

fn finish_passes<'a>(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    ubo: &select::UboLayout,
    scratch: &Arena<'a>,
    out: &mut AVec<'a, u64>,
    marks: &mut Marks,
) -> Result<Compiled, MaliError> {
    let ubo_loaded = fau::push_ubo(p, fau_layout, fragment, ubo, false)?;
    /* bifrost_compile.c `bi_compile_variant_nir`, in its order */
    opt::mod_prop_forward(p)?;
    opt::mod_prop_backward(p);
    opt::dce(p);
    let c = finish_tail(p, fau_layout, fragment, scratch, out, marks)?;
    Ok(Compiled { ubo_loaded, ..c })
}

/// Give back everything at or above `mark` in `a` but the instruction table
/// of `p`, which moves down whole to the first place at or above `mark`
/// aligned for it ([`Arena::keep_only`] for a table that is written again).
/// A table that starts below `mark` stays where it is, whole also when it
/// ends above `mark` (one a pass inside of this one moved down over the
/// table it outgrew).
///
/// # Safety
/// Nothing allocated at or above `mark` but `p.ins` is read or written
/// again (as [`Arena::reset_to`]).
unsafe fn keep_table(a: &Arena<'_>, mark: usize, p: &mut Prog<'_>) {
    #[cfg(any(test, feature = "host-test"))]
    let used = a.used();
    match a.offset_above(mark, p.ins.as_ptr() as *const u8) {
        None => {
            let end = |at: usize| at + core::mem::size_of_val(&*p.ins);
            let end = a.offset_above(0, p.ins.as_ptr() as *const u8).map_or(mark, end);
            // SAFETY: the caller's contract; the table ends at or below
            // where the bump pointer goes.
            unsafe { a.reset_to(mark.max(end)) }
        }
        Some(start) => {
            let ins = core::mem::take(&mut p.ins);
            let (n, src) = (ins.len(), ins.as_mut_ptr());
            let bytes = core::mem::size_of_val(ins);
            let align = core::mem::align_of::<Ins>();
            let dst = mark + (align - (a.at(mark) as usize) % align) % align;
            debug_assert!(dst <= start && start + bytes <= a.used());
            /* a free block the arena remembers at or above `mark` may lie
             * under the moved table: none is handed out again */
            a.forget_free_from(mark);
            // SAFETY: `[dst, dst + bytes)` and `[start, start + bytes)` are
            // inside the arena below its bump pointer (`dst <= start`);
            // `copy` lets them overlap; `ins` is not used after this.
            unsafe { core::ptr::copy(src, a.at(dst) as *mut Ins, n) };
            // SAFETY: the caller's contract; `dst + bytes` is at or below
            // the bump pointer, and the bytes below it hold the moved table.
            unsafe { a.reset_to(dst + bytes) };
            // SAFETY: `n` instructions were copied to `dst`, aligned for
            // `Ins`, in the buffer the table was in, and only `p` refers to
            // them.
            p.ins = unsafe { core::slice::from_raw_parts_mut(a.at(dst) as *mut Ins, n) };
        }
    }
    /* a host test's reader of what went back reads garbage and fails */
    #[cfg(any(test, feature = "host-test"))]
    // SAFETY: `[a.used(), used)` was handed out until the reset above and,
    // by the caller's contract, nothing refers to it any more.
    unsafe {
        core::ptr::write_bytes(a.at(a.used()), 0xa5, used - a.used());
    }
}

/// Cut the instruction table of `p` in `a` to the program and room for
/// `more` instructions, and give the rest back.
#[cfg(any(test, feature = "host-test", mali_snir))]
fn cut_table(a: &Arena<'_>, p: &mut Prog<'_>, more: usize) {
    let slots = p.n.saturating_add(more);
    if slots >= p.ins.len() || a.offset_above(0, p.ins.as_ptr() as *const u8).is_none() {
        return;
    }
    let (kept, rest) = core::mem::take(&mut p.ins).split_at_mut(slots);
    p.ins = kept;
    // SAFETY: `rest` is `a`'s, past the program's instructions, and only
    // the program referred to it, which now ends before it.
    unsafe { a.give_back(rest) };
}

/// Run `pass` on `p` and give back what it allocated in `scratch`, refused
/// or not. A pass that inserts instructions may have outgrown the
/// program's table (`Prog::grow`): the program then lives in a table made
/// among the pass's own, which is kept and moved down, over the outgrown
/// table when that was the arena's latest allocation.
///
/// # Safety
/// Nothing `pass` allocates in `scratch` is read after it returns, `p.ins`
/// apart: it stores no reference to its tables outside of itself, and does
/// not grow a table of the caller's (the code, `out`).
unsafe fn giving_back<'p, T: 'static>(
    p: &mut Prog<'p>,
    scratch: &Arena<'_>,
    pass: impl FnOnce(&mut Prog<'p>) -> Result<T, MaliError>,
) -> Result<T, MaliError> {
    let mark = scratch.used();
    let old = p.ins.as_ptr();
    let end = p.ins.as_ptr_range().end as usize;
    let r = pass(p);
    let outgrown = scratch.offset_above(0, old as *const u8).filter(|_| p.ins.as_ptr() != old);
    let from = match outgrown {
        Some(at) if end == scratch.at(mark) as usize => at,
        _ => mark,
    };
    // SAFETY: what is above `mark` is the pass's own, dead by the caller's
    // contract but for `p.ins`; below `mark`, `[from, mark)` is the table
    // the program has left, which only `p` referred to.
    unsafe { keep_table(scratch, from, p) };
    r
}

#[cfg(test)]
mod giving_back_tests {
    use super::*;

    /// The program's instructions as the test numbers them.
    fn flows(p: &Prog<'_>) -> Vec<u8> {
        p.as_slice().iter().map(|i| i.flow).collect()
    }

    /// Passes that outgrow the program's table, one inside of another,
    /// leave the arena holding the program's table alone, at its first
    /// place, with every instruction in it, and what is allocated next
    /// does not lie in it.
    #[test]
    fn an_outgrown_table_takes_the_place_of_the_old_one() {
        let mut buf = vec![0u8; 8 << 20];
        let a = Arena::new(&mut buf);
        let mut p = Prog::new_in(&a).expect("a table");
        let at = a.offset_above(0, p.ins.as_ptr() as *const u8);
        let fill = |p: &mut Prog<'_>, to: usize| -> Result<(), MaliError> {
            a.alloc_filled(1000, 1u8).map_err(|_| MaliError::OutOfScratch)?;
            while p.n < to {
                p.push(Ins::nop(p.n as u8))?;
            }
            a.alloc_filled(1000, 2u8).map_err(|_| MaliError::OutOfScratch)?;
            Ok(())
        };
        let n = bir::MAX_INSTRS + 9;
        // SAFETY: `fill` keeps no reference to what it allocates.
        let inner = |p: &mut Prog<'_>| unsafe { giving_back(p, &a, |p| fill(p, n)) };
        // SAFETY: as above.
        unsafe { giving_back(&mut p, &a, inner) }.expect("room");
        let whole = |p: &Prog<'_>| {
            assert_eq!(a.offset_above(0, p.ins.as_ptr() as *const u8), at, "the table's place");
            assert_eq!(a.used() - at.expect("the arena's"), core::mem::size_of_val(&*p.ins), "the table alone");
            assert_eq!(flows(p), (0..p.n).map(|k| k as u8).collect::<Vec<_>>());
        };
        assert_eq!(p.ins.len(), 2 * bir::MAX_INSTRS);
        whole(&p);
        cut_table(&a, &mut p, 3);
        assert_eq!((p.n, p.ins.len()), (n, n + 3));
        whole(&p);
        a.alloc_filled(4096, 0xffu8).expect("room");
        assert_eq!(flows(&p), (0..n).map(|k| k as u8).collect::<Vec<_>>());
    }

    /// With a table of the caller's after the program's, a grown table
    /// moves down to that table's end and the caller's stays.
    #[test]
    fn a_table_of_the_caller_stays() {
        let mut buf = vec![0u8; 8 << 20];
        let a = Arena::new(&mut buf);
        let mut p = Prog::new_in(&a).expect("a table");
        let kept = a.alloc_filled(100, 7u8).expect("room");
        let n = bir::MAX_INSTRS + 1;
        let grow = |p: &mut Prog<'_>| -> Result<(), MaliError> {
            while p.n < n {
                p.push(Ins::nop(p.n as u8))?;
            }
            Ok(())
        };
        // SAFETY: `grow` takes no table of its own.
        unsafe { giving_back(&mut p, &a, grow) }.expect("room");
        assert_eq!(flows(&p), (0..n).map(|k| k as u8).collect::<Vec<_>>());
        assert!(kept.iter().all(|&b| b == 7));
    }
}

/// [`finish_passes`] for the shader NIR path (docs/notes/mali-shader-nir.md,
/// section 6.2 item 4): first [`early_passes_nir`], then the same tail
/// ([`finish_tail`]).
#[cfg(any(test, feature = "host-test", mali_snir))]
fn finish_passes_nir<'a>(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    ubo: &select::UboLayout,
    scratch: &Arena<'a>,
    out: &mut AVec<'a, u64>,
    marks: &mut Marks,
) -> Result<Compiled, MaliError> {
    #[cfg(all(feature = "host-test", not(target_os = "none")))]
    allocator_start::enter(scratch.offset_above(0, p.ins.as_ptr() as *const u8));
    /* a load past the FAU: the record keeps the block (snir/product.rs
     * `memory_loads`, `loaded_block`) */
    // SAFETY: the passes return a flag and keep their tables to
    // themselves; `fau_layout` holds values. A table one of them outgrew
    // (`fau::push_ubo`, `opt::constant_fold`) goes back here.
    let ubo_loaded = unsafe { giving_back(p, scratch, |p| early_passes_nir(p, fau_layout, fragment, ubo, scratch)) }?;
    /* the early passes take instructions away (random.3's varying program:
     * 2540 to 1401). The tail inserts up to half of what is left (the
     * constants' moves, the allocator's vectors); a program it inserts more
     * into, a short one, grows */
    cut_table(scratch, p, p.n / 2 + 64);
    let c = finish_tail(p, fau_layout, fragment, scratch, out, marks)?;
    Ok(Compiled { ubo_loaded, ..c })
}

/// The passes Mesa runs between selection and the modifier propagation,
/// which the walks' BIR does not need (bifrost_compile.c:4443-4471,
/// [`opt::lower_swizzle`], [`opt::copy_prop`] and [`opt::constant_fold`]),
/// the propagation, and its first `bi_opt_cse` with a DCE on each side.
/// Mesa's `optimize` is on, its `pushable_ubos` set, and the arch-7
/// preload block does not run (arch 10). Returns [`fau::push_ubo`]'s
/// answer: a load stayed in the uniform buffer.
#[cfg(any(test, feature = "host-test", mali_snir))]
fn early_passes_nir(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    ubo: &select::UboLayout,
    scratch: &Arena<'_>,
) -> Result<bool, MaliError> {
    // SAFETY: the pass returns nothing and keeps its bit set to itself.
    unsafe { giving_back(p, scratch, |p| opt::lower_swizzle(p, scratch)) }?;
    let ubo_loaded = fau::push_ubo(p, fau_layout, fragment, ubo, true)?;
    // SAFETY: the pass returns nothing; its tables hold copies of the
    // sources it writes into the program, never the reverse.
    unsafe { giving_back(p, scratch, |p| opt::copy_prop(p, scratch, true)) }?;
    while opt::constant_fold(p)? {
        // SAFETY: as above.
        unsafe { giving_back(p, scratch, |p| opt::copy_prop(p, scratch, false)) }?;
    }
    opt::mod_prop_forward(p)?;
    opt::mod_prop_backward(p);
    opt::dce(p);
    opt::cse(p);
    opt::dce(p);
    Ok(ubo_loaded)
}

/// Keep `ubo` in the record (`kept`) for a program [`fau::push_ubo`] left a
/// load in. A function of its own: [`select::UboLayout::kept`] passes the
/// layout by value, and a copy of it in `compile_stage`'s frame is under
/// every walk (tests/mali_locals.rs
/// `the_stack_of_a_compile_does_not_grow_with_the_cap`).
#[inline(never)]
fn keep_block(kept: &mut select::UboLayout, ubo: &select::UboLayout) -> Result<(), MaliError> {
    *kept = ubo.kept()?;
    Ok(())
}

/// The passes from `bi_opt_reorder_push` on (bifrost_compile.c:4472 to
/// the packing), the same for both paths, `bi_iterator_schedule` (:4561)
/// included. The walks' kept loops carry a pass counter Mesa has not
/// (nir_fs.rs `loop_cap_limit`, a deliberate deviation); its words are
/// no iterator and an iterator does not move past them
/// ([`sched::iterator_schedule`]), so tests.rs pins them (`CapEdit`) as
/// the walks place them.
///
/// Each pass that takes scratch, or may outgrow the program's table before
/// the allocator, gives it back ([`giving_back`]), so the next one runs
/// above the program alone. `out` is the caller's: it grows
/// after the last of them ([`pack_into`]).
fn finish_tail<'a>(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    scratch: &Arena<'a>,
    out: &mut AVec<'a, u64>,
    marks: &mut Marks,
) -> Result<Compiled, MaliError> {
    fau::reorder_push(p, fau_layout)?;
    opt::lower_opt_instructions(p);
    // SAFETY: the pass takes no scratch; a table it outgrew goes back.
    unsafe { giving_back(p, scratch, opt::lower_mkvec_swz) }?;
    opt::lower_isel(p)?;
    opt::fuse_add_imm(p);
    opt::fuse_cmp(p);
    // SAFETY: as above; it returns a count, and `fau_layout` holds values.
    let constants = unsafe { giving_back(p, scratch, |p| fau::lower_constants(p, fau_layout, true)) }?;
    marks.note(Table::Constants, constants);
    opt::lower_branch(p);
    if fragment {
        // SAFETY: the pass returns nothing; the program takes flags (`skip`)
        // from its table, no reference.
        unsafe { giving_back(p, scratch, |p| flow::analyze_helper_requirements(p, scratch)) }?;
    }
    sched::iterator_schedule(p)?;
    // SAFETY: the pass returns nothing; the order it makes in its `out` is
    // copied back into the program's own table.
    unsafe { giving_back(p, scratch, |p| sched::pressure_schedule(p, scratch)) }?;
    #[cfg(all(feature = "host-test", not(target_os = "none")))]
    allocator_start::note(scratch.used(), p.n);
    if p.n == 0 {
        return Ok(Compiled { words: 0, preload: 0, work_reg_count: 0, ubo_loaded: false });
    }
    // SAFETY: the pass returns a register count; the registers it chose are
    // written into the instructions.
    let work_reg_count = unsafe { giving_back(p, scratch, |p| ra::allocate(p, scratch)) }?;
    opt::control_flow(p);
    flow::assign_slots(p);
    flow::insert_flow_control_nops(p, fragment)?;
    flow::merge_flow(p, fragment);
    flow::mark_last(p);
    let preload = flow::preload_mask(p, fragment);
    if fragment {
        pack::lower_blend(p)?;
    }
    let words = pack_into(p, out, scratch)?;
    Ok(Compiled { words, preload, work_reg_count, ubo_loaded: false })
}

/// [`pack::pack`] after the words already in `out`, which grows in
/// `scratch` by the program's own padded length
/// ([`pack::padded_words`]): a stage's code is as long as its programs,
/// as Mesa's `util_dynarray` of a variant's binary is
/// (bifrost_compile.c `bi_compile_variant`), and a stage the arena cannot
/// hold is refused as [`MaliError::OutOfScratch`]. The words written,
/// padding included; on a refusal `out` keeps its earlier words.
fn pack_into<'a>(p: &Prog<'_>, out: &mut AVec<'a, u64>, scratch: &Arena<'a>) -> Result<usize, MaliError> {
    let at = out.len();
    let words = pack::padded_words(p);
    out.reserve(scratch, words).map_err(|_| MaliError::OutOfScratch)?;
    for _ in 0..words {
        out.push(scratch, 0).map_err(|_| MaliError::OutOfScratch)?;
    }
    let r = pack::pack(p, &mut out.as_mut_slice()[at..]);
    if r.is_err() {
        out.truncate(at);
    }
    r
}

/// The position program without its point size store, appended to `out`
/// (bifrost_compile.c:4724-4750): the store is removed, a NOP keeping its
/// flow control in its place when it had any (`bi_before_instr(write)`:
/// in the store's own block, also when it ended a block of a program with
/// control flow); nothing is scheduled again. The words written, 0 for a
/// program with no point size store.
fn no_psiz_copy<'a>(p: &mut Prog<'_>, out: &mut AVec<'a, u64>, scratch: &Arena<'a>) -> Result<usize, MaliError> {
    if !remove_psiz_write(p)? {
        return Ok(0);
    }
    pack_into(p, out, scratch)
}

/// [`no_psiz_copy`]'s edit: the first point size store removed, a NOP with
/// its flow control in its place; false when there is none.
fn remove_psiz_write(p: &mut Prog<'_>) -> Result<bool, MaliError> {
    let Some(at) = p.as_slice().iter().position(|i| matches!(i.op, bir::Op::StoreI16 { .. })) else {
        return Ok(false);
    };
    let (flow, block) = (p.as_slice()[at].flow, p.as_slice()[at].block);
    p.remove(at);
    if flow != bir::flow::NONE {
        p.insert_in(at, Ins::nop(flow), block)?;
    }
    Ok(true)
}

/// The attribute records a vertex shader may read (the frame builder's
/// `MAX_ATTRIBUTES`).
const MAX_ATTRIBUTES: usize = 16;

/// A stage's code and record, before they are copied to keep.
pub struct StageCode<'s> {
    pub code: &'s [u64],
    pub info: MaliShader<'static>,
    fau: fau::Layout,
    /// The uniform block the program loads ([`MaliShader::ubo`]; empty
    /// when it loads none).
    ubo: select::UboLayout,
    attributes: [(u8, u8); MAX_ATTRIBUTES],
    nattr: usize,
    /// What the vertex shader's program drew on ([`nir::Prod`], a bit
    /// each): the population tests.rs references.
    pub prods: u32,
    /// The rows of emit.rs the fragment graph selected ([`emit::bit`]).
    pub rows: u128,
    /// What this compile used of each [`Table`], in [`Table::ALL`]'s order.
    pub marks: [usize; Table::ALL.len()],
    /// The position slot, then the generic varyings.
    varyings: [VaryingSlot; 1 + select::MAX_VARYINGS],
    nvar: usize,
    /// The expressions moved into the vertex shader ([`MaliShader::moved`]).
    moved: [motion::Moved; motion::MAX_MOVED],
    nmoved: usize,
    /// The stage's sampler bindings ([`MaliShader::samplers`]).
    samplers: [u8; nir_fs::MAX_LOOK_UPS],
    nsamplers: usize,
}

fn prog<'s>(scratch: &'s Arena<'s>) -> Result<Prog<'s>, MaliError> {
    Ok(Prog::new_in(scratch)?)
}

/// The width of a fragment shader's float values. Mesa takes it from GLSL
/// precision in its GLSL front end: `lower_precision` lowers a mediump or
/// lowp operation to fp16 and leaves a highp one at fp32 (compiler/glsl/
/// lower_precision.cpp:295-312, `handle_precision`; run for an ES stage
/// with the fp16 cap, glsl_parser_extras.cpp:2487-2491), and it retypes a
/// mediump temporary but no shader input (:1023-1060), so a varying keeps
/// its declared precision. The rule here is per shader: the default float
/// precision in force at `main` picks the path (highp: fp32 lanes,
/// nir_fs.rs `select_highp`; otherwise the fp16 pairs), and a value of the
/// other width is refused ([`MaliError::MixedPrecision`]) where the path
/// would compute it at the wrong one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FsPrecision {
    /// The default float precision at `main` is highp.
    pub highp: bool,
    /// A local, a global, a parameter or a function's result is declared
    /// at the other width, or a precision statement in a block changes it.
    pub mixed: bool,
    /// The varying locations declared at the other width (bit n: location
    /// n).
    pub other: u32,
    /// The sampler bindings declared highp (bit n: binding n), set by the
    /// compile from the declarations: a cube look-up of one is 32-bit in a
    /// highp shader (nir_fs.rs `walk_nodes`).
    pub highp_samplers: u32,
    /// The float uniforms a mediump shader keeps fp32 (bit k: the module's
    /// uniform k), set by the compile from the declarations: one declared
    /// highp, a struct's member and `gl_DepthRange`'s (lower_precision
    /// retypes a plain float variable of a lower precision only,
    /// lower_precision.cpp:1022-1035). The walk reads each lane at 32 bits
    /// and narrows it (`f2fmp`, fshighp_color's `V2F32_TO_V2F16 r0, u2.w0,
    /// u2.w1`).
    pub fp32_uniforms: u128,
    /// The colour is an ES 3.00 output declared highp: Mesa stores it at
    /// fp32 (`blend[0].type` = `nir_type_float32`, `BLEND.v4.f32`), where
    /// gl_FragColor (mediump in ES 1.00) and a mediump output are fp16
    /// (case114_f.expect.json, alu_divloop.expect.json).
    pub colour_f32: bool,
    /// The colour is an ES 3.00 integer output, of this register format
    /// (`bi_reg_fmt_for_nir` of its type): `S32` or `U32` when it is highp,
    /// whose words Mesa stores as they are (`BLEND.v4.s32`/`.u32` of four
    /// registers), `S16` or `U16` when it is mediump or lowp, whose store
    /// `nir_lower_mediump_io` narrows (`i2imp`, `BLEND.v4.s16`/`.u16` of two
    /// registers). Arithmetic stays 32-bit (panfrost has no int16 cap,
    /// pan_screen.c:591). Mesa tests the constant alpha 1.0
    /// (pan_nir_lower_fs_outputs.c:138-150; fbload_fbload_int.expect.json's
    /// `ATEST ... 0x3F800000`) and makes the lanes the type has not 0
    /// (es3prec_*.expect.json).
    pub colour_int: Option<RegFmt>,
    /// gl_FragCoord is highp: the shader is ES 3.00 or later, where Mesa
    /// declares the built-in highp, and mediump in ES 1.00
    /// (builtin_variables.cpp:1333-1335, `frag_coord_precision`;
    /// docs/notes/mali-fragcoord-mediump.md 1).
    pub frag_coord_highp: bool,
    /// The locals a mediump ES 1.00 shader declares highp, by the FNV-1a
    /// hash of their names ([`name_hash`]; at most four): not [`mixed`]
    /// yet, for the walk keeps a highp local that only copies gl_FragCoord
    /// (glmark2's `highp vec2 FragCoord = gl_FragCoord.xy`, nir_fs.rs
    /// `highp_copy`) and marks any other mixed.
    ///
    /// [`mixed`]: FsPrecision::mixed
    pub highp_locals: [u64; 4],
    /// A mediump ES 1.00 shader declares a global `const` float highp:
    /// not [`mixed`] yet, for the walk keeps one whose every highp
    /// operation is a tree of highp constants GLSL folds at fp32
    /// (deqp_vsconst_fsdiv_highp_mat2's `const highp mat2 in0 / in1`,
    /// nir_fs.rs `highp_consts_fold`) and marks any other mixed.
    ///
    /// [`mixed`]: FsPrecision::mixed
    pub highp_consts: bool,
    /// The vertex shader's constant varying lanes Mesa's link propagates
    /// into this shader, at this shader's varying locations
    /// ([`link::FsConsts`]; none for a shader compiled alone).
    pub consts: link::FsConsts,
    /// `highp` comes from the declarations alone: no default float
    /// precision, every float declared highp ([`FsPrecision::of`]). The
    /// highp path does not take every such shader yet (a varying read bare
    /// by an operation before its load is placed: deqp_arith_matrix
    /// _storeout_fs_highp's `IrIndex`, which a `precision highp float` gives
    /// at the tip too), so one it refuses is compiled under the rule before
    /// it ([`FsPrecision::of_explicit`]) and keeps that refusal.
    pub implicit_highp: bool,
    /// How the operand-form gate reads this compile.
    pub gate: FsGate,
}

/// How the operand-form gate of the fragment selection (nir_fs/selection.rs
/// `select`, [`MaliError::FsOperandForm`]) reads a compile. The gate admits
/// the forms the references draw (`ADMITTED` and the rules beside it) and
/// the forms fsopform step FO1 found drawn with Mesa's words already
/// (nir_fs/admitted.rs `drawn_forms`, docs/notes/mali-fsopform-lowering.md
/// section 7).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FsGate {
    /// It refuses what it does not admit: every compile but the three
    /// below.
    #[default]
    Closed,
    /// It refuses nothing: the compile of a shader alone that the gate
    /// refused, whose record only answers glCompileShader
    /// ([`MaliShader::forms_at_link`]). Never a program's fragment shader.
    Open,
    /// The first compile of a program's fragment shader with its vertex
    /// shader's constant lanes ([`compile_fs_for_vs`]): as `Closed`, and a
    /// colour constant with a negative zero half is refused too.
    Linked,
    /// The shader alone without step FO1's forms: what
    /// [`compile_fs_for_vs`] asks when `Linked` refused. The code is not
    /// kept.
    Own,
}

impl FsPrecision {
    /// Colour output 0 is stored as fp16 (`MaliShader::colour_f16`, Mesa's
    /// `blend[0].type` = `nir_type_float16`): neither a highp float nor an
    /// integer output. The one rule the record, and through it the blend
    /// shader's key (src/mali/blend.rs `shader_key`), takes the type from.
    pub fn colour_f16(&self) -> bool {
        !self.colour_f32 && self.colour_int.is_none()
    }

    /// The precision of fragment shader `src`, whose IR is `m`.
    pub fn of<'s>(m: &ir_mod::Module<'_>, src: &'s str, scratch: &Arena<'s>) -> Result<FsPrecision, MaliError> {
        Self::of_with(m, src, scratch, true)
    }

    /// [`FsPrecision::of`] without the implicit highp of a shader with no
    /// default precision ([`FsPrecision::implicit_highp`]): the rule that
    /// was in force before it, which the compile falls back to.
    pub fn of_explicit<'s>(
        m: &ir_mod::Module<'_>,
        src: &'s str,
        scratch: &Arena<'s>,
    ) -> Result<FsPrecision, MaliError> {
        Self::of_with(m, src, scratch, false)
    }

    fn of_with<'s>(
        m: &ir_mod::Module<'_>,
        src: &'s str,
        scratch: &Arena<'s>,
        implicit: bool,
    ) -> Result<FsPrecision, MaliError> {
        use super::ast::{BaseType, Decl, DeclId, Precision, StorageQualifier};
        let defect = |_| MaliError::Defect(Defect::IrIndex);
        let pre = super::pp::preprocess(scratch, src).map_err(defect)?;
        let ast = super::parser::parse(scratch, pre.tokens).map_err(defect)?;
        let ast = super::parser::resolve_io(scratch, ast, super::sema::Stage::Fragment).map_err(defect)?;
        let float = |b: &BaseType<'_>| matches!(b, BaseType::Float | BaseType::Vec(_) | BaseType::Mat(..));
        let integer =
            |b: &BaseType<'_>| matches!(b, BaseType::Int | BaseType::IVec(_) | BaseType::Uint | BaseType::UVec(_));
        /* the default in force at each function's definition; main's picks */
        let mut dflt = Precision::Default;
        let mut at_main = None;
        let mut at_fns = [false; 4];
        for d in ast.top_level() {
            match *d {
                Decl::Precision { precision, base: BaseType::Float, .. } => dflt = precision,
                Decl::Function { name: "main", body: Some(_), .. } => at_main = Some(dflt),
                Decl::Function { body: Some(_), .. } => at_fns[dflt as usize] = true,
                _ => {}
            }
        }
        /* no default float precision, and every float the shader declares
         * (a varying, a local or a constant at least) declared highp: each
         * operation is highp, which lower_precision leaves at fp32, so the
         * shader is the highp path's (dEQP's `const highp mat2 in0`, `varying
         * highp float v_coords`, `highp mat2 res`:
         * deqp_misc_constmat_mat2_highp's `FMA.f32` and `FADD.f32 .h0`) */
        let no_default = implicit
            && at_main.unwrap_or(dflt) == Precision::Default
            && !ast.decls.iter().any(|d| matches!(d, Decl::Precision { base: BaseType::Float, .. }));
        let all_highp = no_default && {
            let mut named = 0usize;
            /* a matrix varying's too (deqp_fclane_mat_vec_lanes,
             * _mat_elem_pairs, _mat_cols_sum: its slots' loads stand first,
             * nir_fs.rs `matrix_slot`, and a matrix local is not grafted,
             * `grafted_locals`) */
            let all = ast.decls.iter().all(|d| match *d {
                Decl::Var { storage, ty, .. } if float(&ty.base) => {
                    named += usize::from(storage != StorageQualifier::Uniform);
                    ty.precision == Precision::High
                }
                Decl::Function { ret, .. } if float(&ret.base) => ret.precision == Precision::High,
                _ => true,
            });
            /* a shader of integer outputs may declare no float at all
             * (gl_test 241/242's `o_out = v_in0 * v_in1`): no operation is
             * lowered to fp16, so it is the highp path's, whose integer
             * arithmetic is 32-bit as Mesa's is */
            let int_out = ast
                .decls
                .iter()
                .any(|d| matches!(*d, Decl::Var { storage: StorageQualifier::FragOut, ty, .. } if integer(&ty.base)));
            all && (named > 0 || int_out)
                && ast.params.iter().all(|p| !float(&p.ty.base) || p.ty.precision == Precision::High)
        };
        let highp = at_main.unwrap_or(dflt) == Precision::High || all_highp;
        let other = |p: Precision| p != Precision::Default && (p == Precision::High) != highp;
        /* a function defined under the other default computes at its width */
        let mixed =
            [Precision::Low, Precision::Medium, Precision::High].into_iter().any(|p| at_fns[p as usize] && other(p));
        let mut f = FsPrecision {
            highp,
            mixed,
            frag_coord_highp: pre.version >= 300,
            implicit_highp: all_highp && at_main.unwrap_or(dflt) != Precision::High,
            ..FsPrecision::default()
        };
        let mut dflt = Precision::Default;
        /* the fragment language's default int precision is mediump (GLSL ES
         * 3.00 4.5.4) */
        let mut dflt_int = Precision::Medium;
        let mut nfloat_out = 0;
        for d in ast.top_level() {
            match *d {
                Decl::Precision { precision, base: BaseType::Float, .. } => dflt = precision,
                Decl::Precision { precision, base: BaseType::Int, .. } => dflt_int = precision,
                Decl::Var { storage: StorageQualifier::FragOut, ty, .. } if float(&ty.base) => {
                    let p = if ty.precision == Precision::Default { dflt } else { ty.precision };
                    f.colour_f32 |= p == Precision::High;
                    nfloat_out += 1;
                }
                /* an integer output, stored in its type's register format
                 * ([`FsPrecision::colour_int`]): a highp one's words as
                 * computed, `BLEND.v4.s32`/`.u32` (intuni_intrt.frag's
                 * `highp uvec4 o_v`, es3prec_int_highp_mul's `highp int
                 * o_out`), a mediump or lowp one's low halves,
                 * `BLEND.v4.s16`/`.u16` (es3prec_uint_mediump_mul). A 16-bit
                 * output of more than one lane (its second lane a value
                 * beside the first in one register: Mesa's `MKVEC.v2i16`,
                 * not drawn) and integer outputs of more than one type or
                 * beside a float one (each target's own register format)
                 * have no reference and are refused by name */
                Decl::Var { storage: StorageQualifier::FragOut, ty, .. } if integer(&ty.base) => {
                    let p = if ty.precision == Precision::Default { dflt_int } else { ty.precision };
                    let signed = matches!(ty.base, BaseType::Int | BaseType::IVec(_));
                    let fmt = match (signed, p == Precision::High) {
                        (true, true) => RegFmt::S32,
                        (true, false) => RegFmt::S16,
                        (false, true) => RegFmt::U32,
                        (false, false) => RegFmt::U16,
                    };
                    let scalar = matches!(ty.base, BaseType::Int | BaseType::Uint);
                    if (fmt.is_16() && !scalar) || f.colour_int.is_some_and(|g| g != fmt) {
                        return Err(MaliError::IntColour);
                    }
                    f.colour_int = Some(fmt);
                }
                Decl::Var { storage: StorageQualifier::Varying, ty, name, .. } if float(&ty.base) => {
                    let p = if ty.precision == Precision::Default { dflt } else { ty.precision };
                    let decl = m.inputs.iter().find(|i| i.kind == ir_mod::IoKind::Varying && i.name == name);
                    if let Some(i) = decl.filter(|_| other(p)) {
                        f.other |= 1u32.checked_shl(i.location as u32).ok_or(MaliError::VaryingLocation)?;
                    }
                }
                _ => {}
            }
        }
        if f.colour_int.is_some() && nfloat_out > 0 {
            return Err(MaliError::IntColour);
        }
        /* every other declaration, at any scope: the varyings are above, a
         * uniform is FsUniform's, an ES 3.00 output the colour's */
        let mut nhighp = 0;
        for (i, d) in ast.decls.iter().enumerate() {
            f.mixed |= match *d {
                /* a highp local of a mediump ES 1.00 shader: the walk's to
                 * judge ([`FsPrecision::highp_locals`]) */
                Decl::Var { storage: StorageQualifier::None, ty, name, .. }
                    if float(&ty.base)
                        && ty.precision == Precision::High
                        && !highp
                        && pre.version < 300
                        && nhighp < f.highp_locals.len()
                        && !ast.top.contains(&DeclId(i as u32)) =>
                {
                    f.highp_locals[nhighp] = name_hash(name);
                    nhighp += 1;
                    false
                }
                /* a global highp `const` of a mediump ES 1.00 shader: the
                 * walk's to judge ([`FsPrecision::highp_consts`]) */
                Decl::Var { storage: StorageQualifier::Const, ty, .. }
                    if float(&ty.base)
                        && ty.precision == Precision::High
                        && !highp
                        && pre.version < 300
                        && ast.top.contains(&DeclId(i as u32)) =>
                {
                    f.highp_consts = true;
                    false
                }
                Decl::Var { storage: StorageQualifier::None | StorageQualifier::Const, ty, .. } => {
                    float(&ty.base) && other(ty.precision)
                }
                Decl::Function { ret, .. } => float(&ret.base) && other(ret.precision),
                Decl::Precision { precision, base: BaseType::Float, .. } => {
                    !ast.top.contains(&DeclId(i as u32)) && other(precision)
                }
                _ => false,
            };
        }
        /* a named highp parameter of a mediump ES 1.00 shader is a highp
         * local to the walk, judged as one ([`FsPrecision::highp_locals`],
         * the same four slots): its value folds or is a highp copy
         * (deqp_mixprec2_hp_out_param). An unnamed one, or one past the
         * slots, has no reference: the shader is mixed */
        for p in ast.params.iter().filter(|p| float(&p.ty.base) && other(p.ty.precision)) {
            match p.name {
                Some(name)
                    if p.ty.precision == Precision::High
                        && !highp
                        && pre.version < 300
                        && nhighp < f.highp_locals.len() =>
                {
                    f.highp_locals[nhighp] = name_hash(name);
                    nhighp += 1;
                }
                _ => f.mixed = true,
            }
        }
        Ok(f)
    }
}

/// The FNV-1a hash of a local's name ([`FsPrecision::highp_locals`]); never
/// 0, the table's empty entry.
pub fn name_hash(name: &str) -> u64 {
    let h = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    h.max(1)
}

/// Compile one stage's IR (the code and the facts; the record is made by
/// [`compile_linked_blocks`]).
///
/// `precision` is each uniform's declared precision (the front end's
/// `reflect::uniform_decls`): Mesa keeps a mediump or lowp uniform as fp16
/// (`LowerPrecisionFloat16Uniforms`), so a vertex shader's must be highp
/// and a fragment shader's is the fp16 block. `fs` is a fragment shader's
/// float precision ([`FsPrecision::of`]).
pub fn compile_module<'s>(
    m: &ir_mod::Module<'_>,
    precision: &[super::reflect::UniformDecl<'_>],
    fs: FsPrecision,
    scratch: &Arena<'s>,
) -> Result<StageCode<'s>, MaliError> {
    compile_module_on(m, precision, fs, None, &[], None, scratch)
}

/// [`compile_module`] of a vertex shader for a program: `reads` are the
/// program's fragment shader's (its record's generic varyings: location
/// and component mask), and only those components are stored, as Mesa's
/// link compacts them; `moved` the fragment shader's expressions the link
/// moves here (motion.rs).
pub fn compile_module_for<'s>(
    m: &ir_mod::Module<'_>,
    precision: &[super::reflect::UniformDecl<'_>],
    reads: Option<&[(u8, u8)]>,
    moved: &[motion::Moved],
    scratch: &Arena<'s>,
) -> Result<StageCode<'s>, MaliError> {
    compile_module_on(m, precision, FsPrecision::default(), reads, moved, None, scratch)
}

/// [`compile_module`] and [`compile_module_for`] in one; `order` a
/// fragment shader's varyings in its program's vertex order (link.rs
/// [`link::VaryingOrder`]).
fn compile_module_on<'s>(
    m: &ir_mod::Module<'_>,
    precision: &[super::reflect::UniformDecl<'_>],
    fs: FsPrecision,
    reads: Option<&[(u8, u8)]>,
    moved: &[motion::Moved],
    order: Option<link::VaryingOrder>,
    scratch: &Arena<'s>,
) -> Result<StageCode<'s>, MaliError> {
    /* a refusal a test sets, so that a test of what follows a refusal does
     * not depend on which shapes are lowered */
    #[cfg(test)]
    if let Some(e) = tests::injected_refusal(m.stage) {
        return Err(e);
    }
    /* GLSL's do_rebalance_tree and do_algebraic, ahead of NIR (glsl.rs);
     * a mediump or lowp uniform is fp16 storage, as for the walks */
    let fp16 = |name: &str| {
        use super::ast::Precision;
        precision.iter().any(|u| u.name == name && matches!(u.precision, Precision::Medium | Precision::Low))
    };
    /* the `if`s Mesa leaves no trace of, ahead of everything (cfdead.rs);
     * a varying the program's fragment shader does not read is dead in a
     * vertex shader, unless the link moves an expression here that may */
    let varying = |loc: u8| !moved.is_empty() || reads.is_none_or(|r| r.iter().any(|&(l, mask)| l == loc && mask != 0));
    let folded = cfdead::pass(m, &varying, scratch)?.map(|f| f.module(m));
    let m = folded.as_ref().unwrap_or(m);
    let rw = glsl::passes(m, m.stage == SHC_STAGE_FRAGMENT && fs.highp, &fp16, scratch)?;
    let rewritten = rw.map(|(instrs, shape)| shape.module(instrs, m));
    let m = rewritten.as_ref().unwrap_or(m);
    let mut marks = Marks::default();
    if m.instrs.len() <= Table::IrValues.capacity() {
        marks.note(Table::IrValues, m.instrs.len());
    }
    if m.locals.len() <= Table::Locals.capacity() {
        marks.note(Table::Locals, m.locals.len());
    }
    let r = compile_stage(m, precision, fs, reads, moved, order, scratch, &mut marks);
    marks.publish();
    r.map(|sc| StageCode { marks: marks.0, ..sc })
}

/// The declared precision of uniform `name` (a row of the front end's
/// module), from the interface's declarations: a plain uniform's own, or a
/// member's of a struct uniform (`u_fill.matrix`), which the struct's
/// spelling carries (reflect.rs `UniformDecl::ty`: `struct Fill{highp mat4
/// matrix;...}`). A member of a nested struct or of an array of structs has
/// none here.
fn uniform_precision(decls: &[super::reflect::UniformDecl<'_>], name: &str) -> Option<super::ast::Precision> {
    use super::ast::Precision;
    if let Some(u) = decls.iter().find(|u| u.name == name) {
        return Some(u.precision);
    }
    let (base, member) = name.split_once('.')?;
    /* the built-in's members are highp (GLSL ES 1.00 section 7.5; the
     * front end appends them as rows of their own, depthrange_vs) */
    if base == "gl_DepthRange" {
        return Some(Precision::High);
    }
    if member.contains(['.', '[']) {
        return None;
    }
    /* an array of structs' element (`u_lights[0].position`,
     * deqp_unitype_vsmat3_light): the array's declaration */
    let base = base.split_once('[').map_or(base, |(b, _)| b);
    let ty = decls.iter().find(|u| u.name == base)?.ty;
    let ty = if ty.ends_with(']') { ty.rsplit_once('[').map_or(ty, |(t, _)| t) } else { ty };
    let body = ty.strip_prefix("struct ")?.split_once('{')?.1.strip_suffix('}')?;
    if body.contains('{') {
        return None;
    }
    /* an array member is declared `m2[3]` (deqp_uniarray_struct) */
    let named = |m: &str| m.split_whitespace().last().and_then(|t| t.split('[').next()) == Some(member);
    let m = body.split(';').find(|m| named(m))?;
    match m.split_whitespace().next()? {
        "highp" => Some(Precision::High),
        "mediump" => Some(Precision::Medium),
        "lowp" => Some(Precision::Low),
        _ => Some(Precision::Default),
    }
}

/// The declared precision of struct member `name` (`u_var.m1.ms2[0].mss0`)
/// at any depth: the struct uniform's spelling holds its nested structs'
/// bodies (reflect.rs `UniformDecl::ty`: `struct structType{mediump mat4
/// m0;struct subStructType{mediump mat2 ms0;..} m1;..}`), an array's index
/// left out of the path. For the vertex walk's mediump matrix members
/// (nir.rs `member16`; deqp_vsuniarr_nested_mat), beside
/// [`uniform_precision`], which looks up one level.
fn member_precision(decls: &[super::reflect::UniformDecl<'_>], name: &str) -> Option<super::ast::Precision> {
    use super::ast::Precision;
    fn strip(seg: &str) -> &str {
        seg.split_once('[').map_or(seg, |(b, _)| b).trim()
    }
    let mut path = name.split('.');
    let base = strip(path.next()?);
    let mut ty = decls.iter().find(|u| u.name == base)?.ty.trim();
    let mut prec = None;
    for seg in path {
        let seg = strip(seg);
        let body = ty.strip_prefix("struct ")?;
        let open = body.find('{')?;
        let close = body.rfind('}')?;
        let body = &body[open + 1..close];
        /* the members at depth 0, each `[prec] type name[n]` or `struct
         * T{..} name[n]` */
        let mut found = None;
        let (mut depth, mut start) = (0i32, 0usize);
        for (i, ch) in body.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                ';' if depth == 0 => {
                    let mem = body[start..i].trim();
                    start = i + 1;
                    let decl = mem.rsplit_once(|c: char| c == '}' || c.is_whitespace()).map_or(mem, |(_, d)| d);
                    if strip(decl) == seg {
                        found = Some(mem);
                        break;
                    }
                }
                _ => {}
            }
        }
        let mem = found?;
        if mem.starts_with("struct ") {
            let end = mem.rfind('}')?;
            ty = &mem[..=end];
            prec = None;
        } else {
            prec = Some(match mem.split_whitespace().next()? {
                "highp" => Precision::High,
                "mediump" => Precision::Medium,
                "lowp" => Precision::Low,
                _ => Precision::Default,
            });
            ty = "";
        }
    }
    prec
}

/// `gl_type` is not an int, uint or bool (scalar or vector) uniform: those
/// are one 32-bit word at any precision (Mesa's `LowerPrecisionFloat16Uniforms`
/// touches float uniforms only), so only a float one can make a highp shader
/// mixed. `GL_BOOL_VEC4` (0x8B59) is a bool vector too (the range once ended
/// at `bvec3`, so a `bvec4` uniform counted as float). An unknown type counts
/// as float.
fn is_float_uniform(gl_type: u16) -> bool {
    !matches!(gl_type, 0x1404 | 0x1405 | 0x8B53..=0x8B59 | 0x8DC6..=0x8DC8)
}

/// A mediump fragment shader's walk `f` reads two words of a struct's float
/// members that are not next to each other in the block. Mesa keeps the
/// members fp32 and loads each word the shader reads alone; two loads of
/// neighbouring words are joined (`nir_opt_load_store_vectorize`), and only
/// then are their narrowings one `V2F32_TO_V2F16` (linkage.uniform_struct:
/// `val.a`, `val.b`, `V2F32_TO_V2F16.discard r0, u2.w1, u2.w0`). Words apart
/// are narrowed alone (linkage.uniform_struct_vec4's `val.b.y + val.a.x`:
/// `FADD.f32 r0.h0, u2.w0, 0x0.neg` and `FADD.f32 r1.h0, u2.w1, 0x0.neg`).
/// The routes of a colour of booleans and of integers' floats pair them
/// anyway: a value Mesa's, words not. A built-in's members (`gl_DepthRange`)
/// are not a struct uniform's here, nor a bool or bvec member's words: Mesa
/// reads each one whole as an operand of the `LSHIFT_AND/OR.i32` chains,
/// with no narrowing to pair (deqp_fsunif5_struct_in_array_fs). With `bools`
/// a `bvec4` member's words count as before (`Fs::bool_words_apart`).
fn reads_member_words_apart(m: &ir_mod::Module<'_>, f: &nir_fs::Fs<'_>, bools: bool) -> bool {
    let member = |d: u16| {
        m.uniforms.iter().any(|u| {
            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                && u.name.contains('.')
                && !u.name.starts_with("gl_")
                && (is_float_uniform(u.gl_type) || (bools && u.gl_type == 0x8B59))
                && d >= u.dword_off
                && d < u.dword_off + u.dwords.max(1)
        })
    };
    let mut words = [0u16; 4];
    let mut n = 0;
    for &id in &f.nir.order[..f.nir.len] {
        if let nir::Kind::Uniform { dword, .. } = f.nir.nodes[id as usize].kind {
            if member(dword) && !words[..n].contains(&dword) {
                /* more words than any reference reads */
                if n == words.len() {
                    return true;
                }
                words[n] = dword;
                n += 1;
            }
        }
    }
    words[..n].sort_unstable();
    words[..n].windows(2).any(|w| w[1] != w[0] + 1)
}

fn compile_stage<'s>(
    m: &ir_mod::Module<'_>,
    precision: &[super::reflect::UniformDecl<'_>],
    fs: FsPrecision,
    reads: Option<&[(u8, u8)]>,
    moved: &[motion::Moved],
    order: Option<link::VaryingOrder>,
    scratch: &Arena<'s>,
    marks: &mut Marks,
) -> Result<StageCode<'s>, MaliError> {
    use super::ast::Precision;
    let prec = |name: &str| precision.iter().find(|u| u.name == name).map(|u| u.precision);
    /* the stage's programs one after another, as long as they are
     * ([`pack_into`]) */
    let mut out = AVec::new();
    let mut layout = fau::Layout::EMPTY;
    let empty = MaliShader {
        magic: MALI_RECORD_MAGIC,
        stage: m.stage,
        preload: 0,
        work_reg_count: 0,
        secondary: None,
        no_psiz_offset: None,
        fau: &[],
        attributes: &[],
        varyings: &[],
        colour_f16: false,
        colour_outputs: 0,
        compacted: false,
        moved: &[],
        sampler: None,
        samplers: &[],
        cube_samplers: 0,
        cube_layers: 0,
        helper_threads: false,
        can_discard: false,
        uses_flat_shading: false,
        ubo: &[],
        undef_inputs: false,
        forms_at_link: false,
        program: 0,
        awaits_program: None,
        tls_size: 0,
        arch7: None,
    };
    let none = VaryingSlot { varying: None, comps: 0, section: Section::Position, offset: 0, mask: 0 };
    let mut sc = StageCode {
        code: &[],
        info: empty,
        fau: fau::Layout::EMPTY,
        ubo: select::UboLayout::NONE,
        attributes: [(0, 0); MAX_ATTRIBUTES],
        nattr: 0,
        varyings: [none; 1 + select::MAX_VARYINGS],
        nvar: 0,
        prods: 0,
        rows: 0,
        marks: [0; Table::ALL.len()],
        moved: [motion::Moved::NONE; motion::MAX_MOVED],
        nmoved: 0,
        samplers: [0; nir_fs::MAX_LOOK_UPS],
        nsamplers: 0,
    };
    let total = if m.stage == SHC_STAGE_VERTEX {
        if moved.len() > motion::MAX_MOVED {
            return Err(MaliError::MovedTooLarge);
        }
        sc.moved[..moved.len()].copy_from_slice(moved);
        sc.nmoved = moved.len();
        /* a struct uniform's members too (es100/texfill.vert's `u_fill`);
         * only a plain uniform is fp16 (lower_precision.cpp:1026-1031 asks
         * for a float base type: a struct keeps its members fp32) */
        let prec = |name: &str| uniform_precision(precision, name);
        let fp16 = |name: &str| {
            precision.iter().any(|u| u.name == name && matches!(u.precision, Precision::Medium | Precision::Low))
        };
        /* and a struct's mediump or lowp member, which the walk narrows
         * where it is a matrix (nir.rs `member16`; its storage stays fp32,
         * `fp16_uniform`) */
        let fp16m = |name: &str| {
            fp16(name)
                || name.contains('.')
                    && matches!(
                        prec(name).or_else(|| member_precision(precision, name)),
                        Some(Precision::Medium | Precision::Low)
                    )
        };
        let mut vs = nir::build(m, scratch, reads, moved, &fp16m)?;
        marks.note(Table::NirNodes, vs.n);
        let ubo = select::UboLayout::vs(m, &vs)?;
        /* the narrowings of mediump struct-member words that read one
         * joined load become pairs (nir.rs `pair_narrowings`) */
        nir::pair_narrowings(&mut vs, &ubo)?;
        marks.note(Table::UboRows, ubo.rows());
        /* an `LD_PKA` reads the block from memory: the frame uploads it in
         * this layout (uniarray_vs) */
        if select::UboLayout::loaded(&vs) {
            sc.ubo = ubo.kept()?;
        }
        /* an fp16 uniform is lowered (nir.rs `fp16_uniform`), and a struct's
         * member is fp32 whatever its precision (lower_precision.cpp:1029-1031
         * asks for a float base type; vsstruct_partial's `val.a` is `u5.w1`,
         * its `f2f32(f2fmp(x))` folded), a nested struct's too, an array
         * on its path or not (deqp_vsunif_struct_int's `s.b.b`;
         * deqp_unif2_arr_struct_array's `s[0].b[1].b[0]`, its mediump reads
         * narrowed where read, nir.rs `vs_is_member32`): any other uniform
         * not highp has no reference */
        for u in m.uniforms.iter().filter(|u| ubo.word(u.dword_off).is_some()) {
            let member = u.name.contains('.');
            /* a bool has no precision (GLSL ES 1.00 section 4.5.2: the
             * qualifier applies to floats and ints) and is a 32-bit word
             * of 0 / ~0 in Mesa (`UniformBooleanTrue`), whatever the
             * stage: deqp_intval_uniapi_bool_vs's `u_var` (plan #377
             * lower-intval-2) */
            let bool = nir::bool_type(u.gl_type as u32);
            /* an int is a 32-bit word whatever its precision (`caps->int16`
             * is false, pan_screen.c:591: lower_precision narrows no
             * integer): a mediump int read only as an fp16 array's run-time
             * index (deqp_uniarray_dyn_vec{2,3,4}_vs's `ui_zero`, the
             * `LSHIFT_OR.i32 r1, u5.w1, ..` of its pushed word) */
            let index = nir::index16_only(&vs, u.dword_off);
            /* and as a value: a mediump int / ivec is the same raw word
             * (deqp_loops_vs_for_uni's `uniform mediump int ui_three`,
             * `u5.w1` read in place; plan #387 intval-vs16, vs16-2) */
            let int = nir::int_type(u.gl_type as u32);
            if !member
                && !bool
                && !index
                && !int
                && !matches!(prec(u.name), Some(Precision::High))
                && ubo.half(u.dword_off).is_none()
            {
                return Err(MaliError::UniformPrecision);
            }
        }
        sc.prods = vs.prods;
        let mut p = prog(scratch)?;
        let sel = select::vs_variant(&mut p, &mut vs, 0, &ubo, scratch);
        marks.prog(&p);
        sel?;
        let pos = finish(&mut p, &mut layout, false, &ubo, scratch, &mut out, marks)?;
        let no_psiz = no_psiz_copy(&mut p, &mut out, scratch)?;
        if no_psiz > 0 {
            sc.info.no_psiz_offset = Some((pos.words * 8) as u32);
        }
        let pos_words = pos.words + no_psiz;
        let mut p = prog(scratch)?;
        if vs.nvar > 0 {
            let sel = select::vs_variant(&mut p, &mut vs, 1, &ubo, scratch);
            marks.prog(&p);
            sel?;
        }
        let var = finish(&mut p, &mut layout, false, &ubo, scratch, &mut out, marks)?;
        /* a variant with a load past the FAU's 128 words reads the block
         * from memory too (deqp_newtext_ubo_light_16dir) */
        if pos.ubo_loaded || var.ubo_loaded {
            keep_block(&mut sc.ubo, &ubo)?;
        }
        sc.info.preload = pos.preload;
        sc.info.work_reg_count = pos.work_reg_count;
        /* the bindings by descriptor index (`nir::build` ranks them, as
         * the fragment's) */
        for (index, sampler) in vs.bound_samplers() {
            let i = usize::from(index);
            let slot = sc.samplers.get_mut(i).ok_or(MaliError::Defect(Defect::IrIndex))?;
            *slot = sampler;
            sc.nsamplers = sc.nsamplers.max(i + 1);
        }
        sc.info.sampler = sc.samplers[..sc.nsamplers].first().copied();
        for index in vs.cube_samplers() {
            sc.info.cube_samplers |= 1u64.checked_shl(u32::from(index)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
        for index in vs.cube_layers() {
            sc.info.cube_layers |= 1u64.checked_shl(u32::from(index)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
        if var.words > 0 {
            sc.info.secondary = Some(Secondary {
                offset: (pos_words * 8) as u32,
                preload: var.preload,
                work_reg_count: var.work_reg_count,
            });
        }
        /* the attribute records: one per location Mesa numbers, in
         * location order (`nir::Nir::counted`: the locations read, and one
         * whose load only the back end's late fold removes, vsattr_latefold's
         * `d`, which keeps its record and its descriptor with no load;
         * `nir::Nir::attribute_record`); a matrix takes one location per
         * column, each its own record (other_63_matattr: mat4 `a_xf` at 1
         * is records 1..4; vsattr_matcol: a mat2's unread column 0 takes
         * none). Two attributes the link bound to one location
         * (`compile_vs_mapped_blocks`) are two declarations of it and one
         * record: it is listed once. */
        let mut listed = 0u64;
        for d in m.inputs.iter() {
            let ir_mod::IoSlot::Attrib(base) = d.slot() else { continue };
            for loc in (0..glsl::columns(d.gl_type)).filter_map(|c| base.checked_add(c)) {
                let bit = 1u64.checked_shl(u32::from(loc)).unwrap_or(0);
                if vs.counted & bit & !listed != 0 {
                    listed |= bit;
                    let slot = sc.attributes.get_mut(sc.nattr).ok_or(MaliError::Defect(Defect::IrIndex))?;
                    *slot = (loc, vs.attribute_record(loc)?);
                    sc.nattr += 1;
                }
            }
        }
        sc.varyings[0] = VaryingSlot { varying: None, comps: 4, section: Section::Position, offset: 0, mask: 0xf };
        sc.nvar = 1;
        for (k, (v, &mask)) in vs.varyings[..vs.nvar].iter().zip(&vs.masks).enumerate() {
            /* an output the program's fragment shader does not read is not
             * in the layout: Mesa's link removes it (nir_opt_varyings.c
             * `remove_dead_varyings`), and the frame counts what is listed
             * as the varyings written */
            if mask == 0 {
                continue;
            }
            /* one record per run of its words ([`nir::runs`]) */
            let words: [Option<u8>; 4] =
                core::array::from_fn(|c| (mask & (1 << c) != 0).then_some(vs.lane_words[k][c]));
            let (runs, nruns) = nir::runs(words);
            for &(offset, mask) in &runs[..nruns] {
                *sc.varyings.get_mut(sc.nvar).ok_or(MaliError::VaryingLocation)? = VaryingSlot {
                    varying: Some(v.location),
                    comps: mask.count_ones() as u8,
                    section: Section::Generic,
                    offset,
                    mask,
                };
                sc.nvar += 1;
            }
        }
        pos_words + var.words
    } else {
        let mut fs = fs;
        for u in m.uniforms.iter().filter(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK) {
            if matches!(prec(u.name), Some(Precision::High)) {
                fs.highp_samplers |= 1u32.checked_shl(u32::from(u.binding)).unwrap_or(0);
            }
        }
        /* a highp output of a mediump shader: an fp32 store of fp16 values
         * (no reference) */
        if (fs.colour_f32 || fs.colour_int.is_some()) && !fs.highp {
            return Err(MaliError::MixedPrecision);
        }
        /* the float uniforms a mediump shader keeps fp32: declared highp, a
         * struct's member (lower_precision.cpp:1029-1031 asks for a float
         * base type) or a built-in's (`gl_DepthRange`, highp) */
        let fp32 =
            |name: &str| name.contains('.') || matches!(uniform_precision(precision, name), Some(Precision::High));
        if !fs.highp {
            for (k, u) in m.uniforms.iter().enumerate() {
                let float = matches!(u.gl_type, 0x1406 | 0x8B50..=0x8B52 | 0x8B5A..=0x8B5C);
                if u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK && float && fp32(u.name) {
                    fs.fp32_uniforms |= 1u128.checked_shl(k as u32).ok_or(MaliError::FsUniform)?;
                }
            }
        }
        /* a mediump colour of vector arithmetic under one flattened `if`
         * (case 142): Mesa's chunked program (vec16.rs), not the lane walk's */
        let highp = |name: &str| fp32(name);
        if !fs.highp && !fs.mixed {
            if let Some(g) = vec16::program(m, scratch, &highp)? {
                let mut p = prog(scratch)?;
                let mut rows = 0u128;
                let sel = vec16::select(&mut p, &g, &mut rows);
                marks.prog(&p);
                sel?;
                marks.note(Table::UboRows, g.ubo.rows());
                let c = finish(&mut p, &mut layout, true, &g.ubo, scratch, &mut out, marks)?;
                if c.ubo_loaded {
                    keep_block(&mut sc.ubo, &g.ubo)?;
                }
                sc.info.preload = c.preload;
                sc.info.work_reg_count = c.work_reg_count;
                sc.info.colour_f16 = fs.colour_f16();
                sc.info.colour_outputs = 1;
                sc.rows = rows;
                debug_assert_eq!(out.len(), c.words);
                sc.code = out.into_slice();
                sc.fau = layout;
                return Ok(sc);
            }
        }
        let mut f = nir_fs::walk(m, scratch, fs)?;
        /* the link's code motion (motion.rs): a highp shader's graph is
         * the linker's; a mediump shader converts its float inputs first
         * (lower_precision), which stops their chains, but not an integer
         * one's (case 89's flat `uint`, whose `float(v_idx) / 4.0` is
         * fp32, intbool_89_flatlast): motion.rs takes no fp16 node */
        motion::move_into_producer(&mut f, m)?;
        sc.moved = f.moved;
        sc.nmoved = f.nmoved;
        for t in f.look_ups() {
            let decl = m
                .uniforms
                .iter()
                .find(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK && u.binding == t.sampler);
            /* a highp shader's look-up takes it at 32 bits; a mediump
             * shader's whose texels no operation reads, only the mediump
             * colour's store, is Mesa's 16-bit look-up:
             * `nir_opt_16bit_tex_image` folds the store's `f2fmp` into it
             * (deqp_texhighp_uniform_value_sampler's `TEX_SINGLE ... .16`).
             * Texels an operation reads stay fp32 in Mesa, a `.32` look-up
             * and fp32 arithmetic: no reference */
            let read = |v: &nir::Val| matches!(*v, nir::Val::Lane(n, _) | nir::Val::Pair(n, _) if n == t.node);
            let taken = fs.highp || !f.nir.nodes[..f.nir.n].iter().any(|d| d.src.iter().any(read));
            if !taken && decl.is_some_and(|u| matches!(prec(u.name), Some(Precision::High))) {
                return Err(MaliError::TexHighp);
            }
        }
        nir_fs::layout(&mut f, m, order)?;
        /* a chain of struct members' checks: its words placed in Mesa's
         * packed block ([`nir_fs::member_words`]) */
        if nir_fs::member_chain(&f) {
            nir_fs::member_words(m, &mut f);
        }
        nir_fs::fselect_alone(&f)?;
        nir_fs::island_route(&mut f);
        let mut p = prog(scratch)?;
        let sel = if fs.highp {
            /* the fp32 uniform block; a uniform declared at the other
             * precision is Mesa's fp16 one (LowerPrecisionFloat16Uniforms) */
            let ubo = select::UboLayout::fs32(m, &f.nir)?;
            for u in m.uniforms.iter().filter(|u| ubo.word(u.dword_off).is_some()) {
                /* a struct member without a qualifier has the default in
                 * force, highp here (case 55's `u_clear.first`) */
                let member = || {
                    uniform_precision(precision, u.name)
                        .map(|p| if p == Precision::Default { Precision::High } else { p })
                };
                f.mixed |=
                    is_float_uniform(u.gl_type) && !matches!(prec(u.name).or_else(member), Some(Precision::High));
            }
            nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo)
        } else if nir_fs::select32(&f) {
            /* a mediump shader's colour joined at 32 bits by a flattened
             * `if` (walk_if.rs `sel32`): the varying lanes its fp16
             * operations read converted as `nir_lower_mediump_io` does,
             * then a highp shader's program, each lane narrowed at the
             * store (deqp_ctrlflow_fs_cond28_link at the link) */
            let highp = |name: &str| fp32(name);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::mask_colour(&f) || nir_fs::array_look_ups(&f) {
            /* a mediump shader's colour of masks: the fp16 uniform block
             * (case 72's `u_in`, its fp16 half read by `F16_TO_S32`; case
             * 112's bool, a word) */
            let highp = |name: &str| fp32(name);
            nir_fs::fuse16(&mut f);
            nir_fs::vectorise_int_sources(&mut f)
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::bool_colour(&f) {
            /* a mediump shader's colour of booleans with fp16 compares on
             * varying lanes (dEQP's `isOk` chains, deqp_intval_reslib_*): the
             * lanes converted as `nir_lower_mediump_io` does, then a highp
             * shader's program with the fp16 lanes paired. The block is
             * laid out as the walk reads it: a struct's float member fp32
             * (`FsPrecision::fp32_uniforms`), not fp16 halves the code would
             * read as fp32 words (linkage.uniform_struct) */
            let highp = |name: &str| fp32(name);
            /* a chain of struct members' checks reads its words as Mesa's
             * selection does ([`nir_fs::member_chain`]) */
            let apart = reads_member_words_apart(m, &f, false) && !nir_fs::member_chain(&f);
            let member = if apart { nir_fs::split_member_pairs(&mut f, m) } else { Ok(()) };
            f.bool_words_apart = reads_member_words_apart(m, &f, true);
            member
                .and_then(|()| nir_fs::convert_inputs16(&mut f, matrix_inputs(m)))
                /* a `?:` of booleans loads its compare's lane where it selects */
                .map(|()| nir_fs::fselect16_order(&mut f))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::int_colour16(&f) {
            /* a mediump shader's colour of integers' floats, narrowed where
             * they are stored and paired by the colour's arithmetic (dEQP's
             * operator suite, deqp_intval_opfs_add_int_mediump): a highp
             * shader's program; the block as the walk reads it, as above */
            let highp = |name: &str| fp32(name);
            let member = if reads_member_words_apart(m, &f, false) { Err(MaliError::FsUniform) } else { Ok(()) };
            /* beside fp16 arithmetic on varying lanes, those converted
             * first and the lanes paired ([`nir_fs::int_colour16_inputs`]) */
            let inputs = nir_fs::int_colour16_inputs(&f);
            member
                .and_then(|()| {
                    if inputs {
                        nir_fs::splat_words16(&mut f);
                        nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                    } else {
                        Ok(())
                    }
                })
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::int_sum_colour16(&f) {
            /* a mediump shader's fp32 sum of an integer's float and widened
             * fp16 uniforms, narrowed where a mediump variable takes it,
             * beside fp16 lanes on varying lanes (deqp_mixprec2_struct_nested):
             * the lanes converted as `nir_lower_mediump_io` does, then a
             * highp shader's program */
            let highp = |name: &str| fp32(name);
            nir_fs::fuse16_lanes(&mut f);
            nir_fs::int_sum_order(&mut f);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::loop16(&f) {
            /* a mediump shader's kept loop (docs/notes/mali-deqp-loops.md
             * section 10): a highp shader's blocks, its carried pairs two
             * 16-bit `vec2` phis, the varying lanes an fp16 operation reads
             * converted as `nir_lower_mediump_io` does (the dynamic bound's
             * `int(v_one + 0.5)`), without the pairing and the code motion
             * of a colour of booleans' route (`inputs16`: the body's `vec2`s
             * stay where their local is stored) */
            let highp = |name: &str| fp32(name);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .map(|()| f.inputs16 = false)
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::read16(&f) {
            /* a mediump shader's loop unrolled by the local array it reads
             * (docs/notes/mali-deqp-loops.md section 15): the passes'
             * guards flattened as a highp shader's regions, the varying
             * lanes converted as `nir_lower_mediump_io` does */
            let highp = |name: &str| fp32(name);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::guarded16(&f) || nir_fs::kept16(&f) || nir_fs::frag32(&f) {
            /* a mediump shader's unrolled loop with run-time guards: the
             * graph's regions flattened as a highp shader's, its fp16 nodes
             * paired afterwards (cflow_71_deadloop); or its `if`s with a
             * look-up under them, kept as blocks with a branch
             * (cflow_148_texbranch); or a mediump ES 3.00 shader's fp32
             * island of the highp gl_FragCoord (case 218 shadowcmp) */
            let highp = |name: &str| fp32(name);
            select::UboLayout::fs16(m, &f.nir, &highp)
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::multi16(&f) {
            /* a mediump shader's look-ups beside another at computed
             * coordinates (TEX_MULTI, gm2_texmulti_1..3: desktop blur's
             * passes): the varying lanes converted as `nir_lower_mediump_io`
             * does, then a highp shader's program with each coordinate a
             * pair and the colour's fp16 lanes paired */
            let highp = |name: &str| fp32(name);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::fselect_ints(&f) {
            /* a mediump shader's `?:` of two 32-bit arms on an fp16
             * compare's mask (nir_fs/fselect.rs): the mask widened once, a
             * `CSEL.u32.eq` per lane, a highp shader's program
             * (deqp_c1_fselect_ivec4_mp, deqp_c1_fselect_vec4_hp) */
            let highp = |name: &str| fp32(name);
            select::UboLayout::fs16(m, &f.nir, &highp)
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::fselect16(&f) {
            /* a mediump shader's `?:` of two fp16 arms on an fp16 compare's
             * mask (nir_fs/fselect.rs): the varying lanes converted as
             * `nir_lower_mediump_io` does, a `MUX.v2i16` per lane, then a
             * highp shader's program with the colour's lanes paired
             * (deqp_c1_fselect_vec4_mp) */
            let highp = |name: &str| fp32(name);
            nir_fs::splat_words16(&mut f);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .map(|()| nir_fs::fselect16_order(&mut f))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else {
            /* the fp16 uniform block (LowerPrecisionFloat16Uniforms); a
             * uniform declared highp is Mesa's fp32 one, refused */
            let highp = |name: &str| fp32(name);
            select::UboLayout::fs16(m, &f.nir, &highp)
                .and_then(|ubo| nir_fs::select(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        };
        marks.note(Table::NirNodes, f.nir.n);
        marks.note(Table::FragPairNodes, f.npairs);
        marks.prog(&p);
        let ubo = sel?;
        /* a value of the other width, when no other gap stood first */
        if f.mixed {
            return Err(MaliError::MixedPrecision);
        }
        marks.note(Table::UboRows, ubo.rows());
        /* the words of a wide fp16 constant read beside a uniform stay
         * moves, as `bi_opt_copy_prop` leaves them */
        nir_fs::move_wide_constants(&mut p, &f, m)?;
        let c = finish(&mut p, &mut layout, true, &ubo, scratch, &mut out, marks)?;
        sc.info.preload = c.preload;
        sc.info.work_reg_count = c.work_reg_count;
        sc.info.colour_f16 = fs.colour_f16();
        sc.info.colour_outputs = f.colour_outputs();
        sc.info.compacted = f.compacted;
        /* the bindings by descriptor index ([`nir_fs::layout`] numbers them:
         * a look-up's sampler, a `textureSize`'s) */
        let mut read = 0u64;
        for (index, sampler) in f.bound_samplers() {
            let i = usize::from(index);
            let slot = sc.samplers.get_mut(i).ok_or(MaliError::Defect(Defect::IrIndex))?;
            *slot = sampler;
            sc.nsamplers = sc.nsamplers.max(i + 1);
            read |= 1u64.checked_shl(u32::from(index)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
        /* an index nothing reads below one that is read (`sa[0]` of a
         * sampler array read at `sa[1]` only, which Mesa numbers 1:
         * [`nir_fs::sampler_desc_index`]): Mesa binds no texture there
         * (st_atom_texture.c:118-120); the draw binds one at every index of
         * the list, so the hole names the binding of the next index read,
         * a texture the draw samples anyway */
        for i in (0..sc.nsamplers.saturating_sub(1)).rev().filter(|&i| (read >> i) & 1 == 0) {
            sc.samplers[i] = sc.samplers[i + 1];
        }
        sc.info.sampler = sc.samplers[..sc.nsamplers].first().copied();
        for (_, t) in f.live_look_ups().filter(|(_, t)| t.cube.is_some()) {
            sc.info.cube_samplers |= 1u64.checked_shl(u32::from(t.index)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
        /* a program with an `LD_PKA` reads the block from memory: the frame
         * uploads it in this layout (Mesa's `ubo_mask` bit 0); so does one
         * with a load past the FAU's 128 words ([`fau::push_ubo`]) */
        if f.nubo > 0 || c.ubo_loaded {
            sc.ubo = ubo.kept()?;
        }
        /* a look-up takes its LOD from the derivatives, unless it is a
         * cube's at a given level (`txl` has no implicit
         * derivative: 0dce654a8:tools/mali/board-ref/2026-10-24-mesa-refs4/mesa/
         * mesa-es3cube.pandecode, `Requires helper threads: false`) or a
         * `texelFetch` (`TEX_FETCH` is none of `bi_instr_uses_helpers`';
         * fbload_fbload.trace, `Requires helper threads: false`). A
         * derivative reads the quad's other lanes (`CLPER`, a helper user
         * of `bi_instr_uses_helpers`, flow.rs): NIR's `ddx` / `ddy` set the
         * same `needs_quad_helper_invocations` as an implicit-LOD look-up
         * (nir_gather_info.c; docs/notes/mali-derivatives.md 6.5) */
        let deriv = [nir::Alu::Fddx, nir::Alu::Fddy]
            .iter()
            .any(|&op| f.rows & emit::bit(emit::Row { op, bits: 16, width: 1 }) != 0);
        sc.info.helper_threads = f.live_look_ups().any(|(_, t)| t.computed()) || deriv;
        sc.info.can_discard = f.discards > 0;
        sc.rows = f.rows;
        for r in &f.reads[..f.nreads] {
            sc.varyings[sc.nvar] = VaryingSlot {
                varying: Some(r.location),
                comps: r.mask.count_ones() as u8,
                section: Section::Generic,
                offset: r.offset,
                mask: r.mask,
            };
            sc.nvar += 1;
        }
        c.words
    };
    debug_assert_eq!(out.len(), total);
    sc.code = out.into_slice();
    sc.fau = layout;
    Ok(sc)
}

use super::ir as ir_mod;

/// Per instruction of `m`: it lies in the side of an `if` that Mesa's
/// compile removes, so nothing it loads is read. `do_common_optimization`
/// (glsl_parser_extras.cpp:2291, from `opt_shader` at :2496) runs
/// `do_if_simplification` (:2598), which puts the side an `if` of a constant
/// condition takes in its place and drops the other
/// (opt_if_simplification.cpp:87-98): `if (0 != 0) { c += a; }` reads no
/// `a`. The condition is constant when [`const_lane`] folds it; one it does
/// not fold keeps both sides, so a load is dropped only where Mesa drops it.
fn dead_sides<'s>(m: &ir_mod::Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], CompileError> {
    let dead = scratch
        .alloc_filled(m.instrs.len(), false)
        .map_err(|_| CompileError::OutOfMemory { which: Which::Scratch, left: scratch.left() })?;
    for node in m.nodes {
        if let ir_mod::Node::If { cond, then_, else_ } = *node {
            match const_lane(m, cond.val, cond.swizzle[0], 0) {
                Some(0) => mark_dead(m, then_, dead),
                Some(_) => mark_dead(m, else_, dead),
                None => {}
            }
        }
    }
    Ok(dead)
}

/// Marks every instruction of the nodes in `r`, and of the blocks nested in
/// them, in `dead`.
fn mark_dead(m: &ir_mod::Module<'_>, r: ir_mod::Range, dead: &mut [bool]) {
    for node in m.nodes_of(r) {
        match *node {
            ir_mod::Node::Instr(id) => {
                if let Some(d) = dead.get_mut(id.0 as usize) {
                    *d = true;
                }
            }
            ir_mod::Node::If { then_, else_, .. } => {
                mark_dead(m, then_, dead);
                mark_dead(m, else_, dead);
            }
            ir_mod::Node::Loop { body, .. } => mark_dead(m, body, dead),
            ir_mod::Node::Break | ir_mod::Node::Continue | ir_mod::Node::Return => {}
        }
    }
}

/// Lane `lane` of value `v` when the front end's constants alone make it,
/// the bits as the IR keeps them (a bool's true is all ones): GLSL's
/// `constant_expression_value` on the IR's form of the condition. A float
/// operation folds as `fold_float` (fold.rs) does (exactly, or not at all);
/// anything else that is not an integer or bool operation below, and any
/// load, is not constant (None). `depth` bounds the walk.
fn const_lane(m: &ir_mod::Module<'_>, v: ir_mod::ValueId, lane: u8, depth: u8) -> Option<u32> {
    use ir_mod::AluOp as A;
    let b = |c: bool| if c { u32::MAX } else { 0 };
    let lane = usize::from(lane & 3);
    match *m.instrs.get(v.0 as usize)? {
        ir_mod::Op::ConstF32(x) => Some(x[lane]),
        ir_mod::Op::ConstI32(x) => Some(x[lane] as u32),
        ir_mod::Op::ConstBool(x) => Some(b(x[lane])),
        ir_mod::Op::Alu(op, srcs) if depth < 32 => {
            let mut k = [0u32; 3];
            for (k, s) in k.iter_mut().zip(srcs).take(op.arity()) {
                *k = const_lane(m, s.val, s.swizzle[lane], depth + 1)?;
            }
            let (x, y, z) = (k[0], k[1], k[2]);
            let (i, j) = (x as i32, y as i32);
            Some(match op {
                A::Ieq => b(x == y),
                A::Ine => b(x != y),
                A::Ilt => b(i < j),
                A::Ile => b(i <= j),
                A::Iand => x & y,
                A::Ior => x | y,
                A::Ixor => x ^ y,
                A::Inot => !x,
                A::Bnot => b(x == 0),
                A::Iadd => i.wrapping_add(j) as u32,
                A::Imul => i.wrapping_mul(j) as u32,
                A::Ineg => i.wrapping_neg() as u32,
                A::Imin => i.min(j) as u32,
                A::Imax => i.max(j) as u32,
                A::B2i => u32::from(x != 0),
                A::I2b => b(x != 0),
                A::Bcsel => {
                    if x != 0 {
                        y
                    } else {
                        z
                    }
                }
                _ => super::fold::fold_float(op, x, y, z)?,
            })
        }
        _ => None,
    }
}

/// The record of a compiled stage: the front end's reflection, the code in
/// `usc` (as 32-bit words, little endian, the position program first) and
/// the [`MaliShader`] in `priv_`, all in keep. Out of line, so that its rows
/// are not in [`compile_lowered`]'s frame below the whole compile.
#[inline(never)]
fn record<'s>(
    stage: u32,
    l: &super::lower::Lowered<'s>,
    at_front_end: bool,
    sc: &StageCode<'_>,
    scratch: &Arena<'_>,
    keep: &'static Arena<'static>,
) -> Result<super::codegen::Named<'s>, CompileError> {
    let (mut sh, names) = record_rows(stage, l, at_front_end, sc, scratch, keep)?;
    record_code(&mut sh, sc, keep)?;
    Ok((sh, names))
}

/// [`record`]'s rows of the front end's reflection: the varyings, the
/// attributes (of `sc`, its attribute records alone) and the uniforms.
fn record_rows<'s>(
    stage: u32,
    l: &super::lower::Lowered<'s>,
    at_front_end: bool,
    sc: &StageCode<'_>,
    scratch: &Arena<'_>,
    keep: &'static Arena<'static>,
) -> Result<super::codegen::Named<'s>, CompileError> {
    use super::codegen::{RowKind, RowNames};
    let oom_keep = |_| CompileError::OutOfMemory { which: Which::Keep, left: keep.left() };
    let m = &l.module;
    let mut sh = ShcShader::ZERO;
    let mut names = RowNames::NONE;
    sh.meta_off = crate::shaderc::SHC_NO_META;
    sh.vs_psize_off = crate::shaderc::SHC_NO_PSIZE;
    sh.blend_consts_off = crate::shaderc::SHC_NO_BLEND_CONSTS;
    /* The varyings, by name, as the link pairs and checks them. A fragment
     * shader lists the ones it statically uses (a load anywhere in its IR,
     * taken or not: v3d_abi.rs has the rule and its source), not the ones
     * its code reads: the link checks the type of a varying read only under
     * `if (false)` (dEQP shaders.linkage.varying_type_mismatch_1). The
     * program's vertex shader is built for the reads of the code
     * (`fragment_reads`), never from this list. */
    let listed = |io: &&ir_mod::IoDecl<'_>| {
        io.kind == ir_mod::IoKind::Varying
            && (stage == SHC_STAGE_VERTEX
                || m.instrs.iter().any(
                    |op| matches!(op, ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Varying(l), .. } if *l == io.location),
                ))
    };
    let ios = if stage == SHC_STAGE_VERTEX { m.outputs } else { m.inputs };
    let mut n = 0usize;
    for io in ios.iter().filter(listed) {
        /* at most 16: a location of 16 or above is refused (VaryingLocation) */
        let dst = sh.varyings.get_mut(n).ok_or(refused(MaliError::Defect(Defect::IrIndex)))?;
        names.put(RowKind::Varying, n, &mut dst.name, io.name);
        dst.location = io.location;
        dst.components = io.components;
        dst.interp = io.interp;
        n += 1;
    }
    sh.num_varyings = n as u8;
    if stage == SHC_STAGE_VERTEX {
        /* The active attributes, as glGetActiveAttrib and glGetAttribLocation
         * report them: the ones the shader statically reads (a load anywhere
         * in its IR, taken or not: ES 2.0 2.10.4, the rule of the other back
         * ends, `ShcAttribBinding::active`), less the loads in the side of an
         * `if` whose condition is a constant expression and that side is not
         * the one taken (Mesa's compile drops it first, [`dead_sides`]), in
         * declaration order. Not the ones the code reads: the program's
         * vertex shader is built for its fragment shader's reads
         * (`vs_for_fragment`) and loads no attribute that feeds only a
         * varying the link removed (gl_test case 1: `v_color = a_color`
         * under a fragment shader that reads no varying). Such an attribute
         * has a row here and no record: the GL core stages it and the frame
         * builder, which goes by the records (`MaliShader::attributes`,
         * src/mali/backend.rs `vertex_attributes`), leaves it. A location
         * with a record always has its row (the back end's late fold keeps
         * a record whose load it removed).
         *
         * A matrix is one row at its base location, the GL core stages each
         * column at vi_reg + k (gl/draw.rs `vertex_inputs`): a column read
         * beyond column 0 finds its matrix by the column range
         * (docs/notes/mali-attribute-records.md).
         *
         * `vi_reg` is the front end's location, which the records name.
         * `location` is the GL location (the GL core's default index for
         * the attribute): in an ES 1.00 shader an attribute that is not
         * active takes none, so the active ones take the locations from 0
         * in declaration order, as the GL core's own layout does
         * (gl/program.rs `attrib_layout`). Mesa removes the attributes
         * nothing reads before it assigns any location
         * (gl_nir_linker.c:4103-4108, `remove_dead_varyings_pre_linking`,
         * :1183-1191, then `gl_assign_attribute_or_color_locations`). An ES
         * 3.00 shader keeps the front end's locations: there Mesa assigns
         * them to the attributes declared (the same lines, by the ES 3.2
         * aliasing rule), and a `layout(location)` is the front end's
         * location already (dEQP-GLES2 attribute_location.bind_aliasing.
         * max_inactive_*: 32 declared, 16 active, #11307). A shader
         * compiled with the link's locations ([`compile_vs_mapped_blocks`])
         * keeps them too: they are the GL locations.
         *
         * Two attributes the link bound to one location (ES 1.00 allows it
         * when no path reads both) have one row: the first, which covers
         * the location's columns; a row whose columns earlier rows cover
         * all is left out. The GL core stages each location once from it,
         * the frame builder finds the location's record there, and the GL
         * core answers glGetActiveAttrib from the link's map then
         * (gl/program.rs `active_entries`). */
        let dead = dead_sides(m, scratch)?;
        let mut n = 0usize;
        let mut next = 0u8;
        /* one bit a location: a front-end location counts every declared
         * column, so 32 mat4 reach 127 */
        let mut covered = 0u128;
        for a in l.reflection.attribs.iter() {
            let width = glsl::columns(a.gl_type);
            let columns = a.location..a.location.saturating_add(width);
            let recorded = sc.attributes[..sc.nattr].iter().any(|(loc, _)| columns.contains(loc));
            if !statically_read(m, dead, a) && !recorded {
                continue;
            }
            let span = columns.clone().fold(0u128, |s, c| s | 1u128.checked_shl(u32::from(c)).unwrap_or(0));
            if span != 0 && span & !covered == 0 {
                continue;
            }
            covered |= span;
            let dst = sh.attribs.get_mut(n).ok_or(refused(MaliError::Defect(Defect::IrIndex)))?;
            names.put(RowKind::Attrib, n, &mut dst.name, a.name);
            dst.location = if at_front_end { a.location } else { next };
            dst.components = a.components;
            dst.vi_reg = a.location;
            dst.format = 0;
            dst.gl_type = a.gl_type;
            next = next.saturating_add(width);
            n += 1;
        }
        sh.num_attribs = n as u8;
    } else {
        sh.num_outputs = 1;
    }
    let rows = super::reflect::uniform_rows(&l.reflection, scratch)
        .map_err(|_| CompileError::OutOfMemory { which: Which::Scratch, left: 0 })?;
    if !rows.is_empty() {
        let kept = keep.alloc_copy(rows).map_err(oom_keep)?;
        sh.uniforms = kept.as_ptr();
        sh.num_uniforms = u16::try_from(kept.len()).map_err(|_| refused(MaliError::TooManyUniforms))?;
    }
    sh.uniform_dwords = l.reflection.uniform_dwords;
    Ok((sh, names))
}

/// [`record`]'s code and [`MaliShader`].
fn record_code(sh: &mut ShcShader, sc: &StageCode<'_>, keep: &'static Arena<'static>) -> Result<(), CompileError> {
    let oom_keep = |_| CompileError::OutOfMemory { which: Which::Keep, left: keep.left() };
    let dwords = keep.alloc_filled(sc.code.len() * 2, 0u32).map_err(oom_keep)?;
    for (k, w) in sc.code.iter().enumerate() {
        dwords[2 * k] = *w as u32;
        dwords[2 * k + 1] = (*w >> 32) as u32;
    }
    sh.usc = dwords.as_ptr();
    sh.usc_dw = dwords.len() as u32;
    let fau = keep.alloc_copy(sc.fau.as_slice()).map_err(oom_keep)?;
    let attributes = keep.alloc_copy(&sc.attributes[..sc.nattr]).map_err(oom_keep)?;
    let varyings = keep.alloc_copy(&sc.varyings[..sc.nvar]).map_err(oom_keep)?;
    let moved = keep.alloc_copy(&sc.moved[..sc.nmoved]).map_err(oom_keep)?;
    let ubo = keep.alloc_copy(sc.ubo.as_slice()).map_err(oom_keep)?;
    let samplers = keep.alloc_copy(&sc.samplers[..sc.nsamplers]).map_err(oom_keep)?;
    let info = MaliShader { fau, attributes, varyings, moved, ubo, samplers, ..sc.info };
    let rec = keep.alloc_copy(core::slice::from_ref(&info)).map_err(oom_keep)?;
    /* tagged: a record that has not been through the cache (the cache keeps
     * this pointer beside its own record when it publishes the shader) */
    sh.priv_ = super::backend::codegen_priv(rec.as_ptr() as *const core::ffi::c_void);
    Ok(())
}

/// Does a vertex stage read a cube map as the 2D array of its six faces
/// (`cube_noseam`, docs/notes/mali-cube-noseam.md)? In a build that reports
/// ES 2.0 only, the board's dEQP-GLES2 library: there a LINEAR tap wraps
/// inside the face the direction selects (ES 2.0 3.7.5), which the Mali's
/// cube look-up does not do and its 2D-array look-up does. It is the build's
/// choice and no sampler-state variant: the draw's filters choose the view's
/// wrap modes instead (src/mali/backend.rs `cube_as_layers`). An ES 3
/// context's cubes are seamless, which the cube look-up is.
pub(super) fn vertex_cubes_as_layers() -> bool {
    #[cfg(test)]
    match tests::CUBE_LAYERS.load(core::sync::atomic::Ordering::Relaxed) {
        0 => {}
        v => return v == 1,
    }
    crate::REPORT_ES2
}

/// Whether vertex module `m` reads attribute `a` (any of its columns) in a
/// load outside the sides of an `if` that `dead` marks ([`dead_sides`]):
/// an active attribute of the program ([`record`]).
fn statically_read(m: &ir_mod::Module<'_>, dead: &[bool], a: &super::reflect::AttribRow<'_>) -> bool {
    let columns = a.location..a.location.saturating_add(glsl::columns(a.gl_type));
    m.instrs.iter().zip(dead.iter()).any(|(op, dead)| {
        !dead && matches!(op, ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Attrib(l), .. } if columns.contains(l))
    })
}

/// The front end (`codegen::lower_source`), then the c = 0.5 remap of a
/// sampler-state variant (`lodkey::remap_mag_switch`, `lod <= 0.5 ? -1.0 :
/// lod` on the explicit levels of the key's bindings): the ES 2.0
/// magnification switch the hardware, switching at 0, does not make
/// (docs/notes/mali-cube-textures.md, section (k)). The key is set by the
/// online back end around a variant's compile only (`online_sampler_variant`)
/// and asked for only in a build that reports ES 2.0 (`sensitivity_of`), so
/// every other compile is the front end's module unchanged.
fn lower_source<'a>(
    stage: u32,
    glsl: &[u8],
    zero: &[&str],
    scratch: &Arena<'a>,
) -> Result<super::lower::Lowered<'a>, CompileError> {
    let l = super::codegen::lower_source(stage, glsl, zero, scratch)?;
    super::lodkey::remap_mag_switch(scratch, l, crate::shaderc::compile_lod_key().mag_switch)
        .map_err(|e| CompileError::Rejected { line: e.line, tok: Token::new(e.tok), msg: e.msg })
}

/// One stage: the front end's verdict, then the Valhall pipeline.
///
/// A fragment shader (no varying-order key) refused for control flow is
/// compiled again with varying lanes read as undefs, what Mesa's link makes
/// of a varying the vertex shader declares and never writes
/// (nir_opt_varyings.c `remove_dead_varyings`, then `nir_opt_undef` folds
/// the select: deqp_varylink_unwritten's `if (u_false) gl_FragColor =
/// vec4(var); else gl_FragColor = vec4(1.0);` is the constant):
///
/// - with a zero list (the link's compile of the program's fragment
///   shader, `zero` the varyings its vertex shader never writes), those
///   varyings are the undefs. Only when the compile with them read as 0 is
///   refused, so every shader that compiled before keeps its code.
/// - alone (no zero list), every varying it declares is one. When that
///   compiles, the record answers glCompileShader and is marked
///   [`MaliShader::undef_inputs`]: Mesa compiles a fragment shader only for
///   its program, so the refusal waits for the link, which compiles the
///   program's fragment shader again or refuses ([`program_reads`]).
///
/// Every other refusal stands, as does this one when the undefs do not
/// lift it.
///
/// A fragment shader alone refused at the operand-form gate
/// ([`MaliError::FsOperandForm`], nir_fs/selection.rs) waits for the link
/// in the same way: the gate reads the colour's graph, and the program's
/// graph is the one the link has folded the vertex shader's constant lanes
/// into (dEQP's shaders.random `combined` cases share their fragment source
/// with a `fragment` twin whose vertex shader stores no constant: the
/// twin's graph holds a form the gate refuses, the `combined` program's is
/// drawn with Mesa's words, docs/notes/mali-fsopform-lowering.md section
/// 7). Compiled again with the gate open, the record answers
/// glCompileShader and is marked [`MaliShader::forms_at_link`]; the link
/// compiles the program's fragment shader again under the gate
/// ([`compile_fs_for_vs`], or this function with a zero list or a varying
/// order), or refuses with the gate's refusal when the record would be the
/// program's ([`program_reads`]). When the open gate does not lift the
/// refusal, it stands.
///
/// On the route to the shader NIR path (`mali-shader-nir`, or a
/// `host-test` thread that turned it on: `shader_nir_held_off`), a shader
/// object's compile (no zero list, no variant key) the old path refuses is
/// kept for the link when the shader NIR path may own the stage
/// ([`awaiting_record`]).
pub fn compile_linked_blocks<'s>(
    stage: u32,
    glsl: &[u8],
    blend_key: u32,
    zero: &[&str],
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    /* an arch-7 Mali: the stage's record is its reflection, the program
     * is compiled at the link (`arch7_record`) */
    #[cfg(any(feature = "host-test", mali_snir))]
    if crate::shaderc::online::mali_codegen::arch7_gpu().is_some() {
        if blend_key != 0 || !zero.is_empty() {
            return Err(refused(MaliError::Arch7Variant));
        }
        return arch7_record(stage, glsl, scratch, keep);
    }
    #[cfg(any(feature = "host-test", mali_snir))]
    let mark = scratch.used();
    let r = compile_linked_blocks_old(stage, glsl, blend_key, zero, scratch, keep);
    #[cfg(any(feature = "host-test", mali_snir))]
    if let Err(CompileError::BackEnd(super::codegen::BackEndError::Mali(e))) = r {
        if blend_key == 0 && zero.is_empty() && !shader_nir_held_off() {
            // SAFETY: nothing the refused compile made is referred to any
            // more: the refusal is a value.
            unsafe { scratch.reset_to(mark) };
            if snir::product::owns_alone(stage, glsl, scratch) {
                // SAFETY: as above; the classifier's verdict is a value too,
                // and the record is made from a fresh lowering in the
                // scratch it used (a long stage would not fit beside it).
                unsafe { scratch.reset_to(mark) };
                if let Ok(rec) = awaiting_record(stage, glsl, e, scratch, keep) {
                    return Ok(rec);
                }
                /* a stage the record cannot hold (more varyings than its
                 * 16 rows, which the old path refused as VaryingLocation):
                 * that refusal stands, not the record's Defect */
                // SAFETY: as above, the failed record is a value.
                unsafe { scratch.reset_to(mark) };
            }
        }
    }
    r
}

/// Whether the route to the shader NIR path is closed: a test holds the
/// old path alone (tests.rs `OldPathAlone`), or the route is off
/// (`mali_codegen::shader_nir_route`, always on with `mali-shader-nir`;
/// a `host-test` build's per-thread switch otherwise).
#[cfg(any(feature = "host-test", mali_snir))]
fn shader_nir_held_off() -> bool {
    let route = crate::shaderc::online::mali_codegen::shader_nir_route();
    #[cfg(test)]
    return tests::old_path_alone() || !route;
    #[cfg(not(test))]
    !route
}

/// The record of a stage alone that the old path refused with `e` and the
/// shader NIR path may own ([`MaliShader::awaits_program`]): no code, the
/// front end's reflection, so glCompileShader succeeds and the GL core
/// asks for the program at glLinkProgram, as Mesa compiles there.
#[cfg(any(feature = "host-test", mali_snir))]
#[inline(never)]
fn awaiting_record<'s>(
    stage: u32,
    glsl: &[u8],
    e: MaliError,
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(stage, glsl, &[], scratch)?;
    let mut sc = snir::product::stage_code(stage, &[], fau::Layout::EMPTY);
    sc.info.awaits_program = Some(e);
    let (sh, names) = record(stage, &l, l.reflection.es3, &sc, scratch, keep)?;
    let blocks = Blocks::of(&l.reflection).named(names);
    Ok((sh, blocks))
}

/// The record of a stage on an arch-7 Mali (`mali_codegen::arch7_gpu`):
/// no code, the front end's reflection (the varyings, the active
/// attributes, the uniforms and blocks). glCompileShader answers from it
/// and the GL core links with its tables; Mesa compiles a stage for its
/// program only, at glLinkProgram, and so does the arch-7 compile
/// ([`compile_arch7_program`]). No Valhall code is generated.
///
/// A vertex shader's record leaves its attribute layout to the link,
/// always (`layout_at_link` with every declared attribute and whether it
/// is active, [`record`]'s rule: `codegen::deferred_record`): the GL core
/// then decides every location (the bindings, the rest in declaration
/// order, an attribute that is not active none) and makes the program's
/// vertex record at them ([`arch7_mapped_record`]), whose map the program's
/// compile takes. That is Mesa's order: the attributes nothing reads are
/// removed and the others take their locations before the state tracker
/// compiles the vertex program (`M:compiler/glsl/gl_nir_linker.c:4103-4108`,
/// `gl_assign_attribute_or_color_locations`), so the program's inputs are
/// at GL locations, never at the source's declaration slots. A source's
/// declaration slots count every declared column, the inactive ones too,
/// so they pass the 16 generic slots (`VERT_ATTRIB_GENERIC0..15`) where
/// the GL locations do not: dEQP-GLES2 attribute_location.bind_aliasing.
/// max_inactive_* (32 declared, 16 read) and max_cond_* (32 read, two a
/// location by glBindAttribLocation, more than the record's 16 rows).
#[cfg(any(feature = "host-test", mali_snir))]
#[inline(never)]
fn arch7_record<'s>(
    stage: u32,
    glsl: &[u8],
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(stage, glsl, &[], scratch)?;
    if stage == SHC_STAGE_VERTEX {
        let dead = dead_sides(&l.module, scratch)?;
        let active = |a: &super::reflect::AttribRow<'_>| statically_read(&l.module, dead, a);
        let attrib = |e| CompileError::BackEnd(super::codegen::BackEndError::Attrib(e));
        let (sh, names) = super::codegen::deferred_record(l.reflection.attribs, active, keep, attrib)?;
        return Ok((sh, Blocks::of(&l.reflection).named(names)));
    }
    let sc = snir::product::stage_code(stage, &[], fau::Layout::EMPTY);
    let (sh, names) = record(stage, &l, l.reflection.es3, &sc, scratch, keep)?;
    Ok((sh, Blocks::of(&l.reflection).named(names)))
}

/// [`arch7_record`] of a vertex shader with the attribute rows at the
/// locations of `map`, which the link decided (as
/// [`compile_vs_mapped_blocks`]'s rows).
#[cfg(any(feature = "host-test", mali_snir))]
#[inline(never)]
fn arch7_mapped_record<'s>(
    glsl: &[u8],
    map: &crate::shaderc::ShcAttribMap,
    scratch: &'s Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(SHC_STAGE_VERTEX, glsl, &[], scratch)?;
    /* the source's declarations, before the map moves and drops rows */
    let declared = l.reflection.attribs;
    /* an inactive attribute the map does not name is dropped, its loads in
     * dead code with it, as [`compile_program_stage`] has them */
    let map =
        snir::product::with_inactive(map, l.reflection.attribs).ok_or(refused(MaliError::Defect(Defect::IrIndex)))?;
    let module = without_dead_loads_of(&l, &map, scratch)?;
    let (m, rows) = super::powervr::abi::with_attrib_map(scratch, &module[0], l.reflection.attribs, &map)
        .map_err(|e| CompileError::BackEnd(super::codegen::BackEndError::Attrib(e)))?;
    let l =
        super::lower::Lowered { module: *m, reflection: super::reflect::Reflection { attribs: rows, ..l.reflection } };
    let sc = snir::product::stage_code(SHC_STAGE_VERTEX, &[], fau::Layout::EMPTY);
    let (sh, names) = record(SHC_STAGE_VERTEX, &l, true, &sc, scratch, keep)?;
    Ok((sh, Blocks::of(&l.reflection).named(names).declared_as(declared)))
}

/// Program `src` for the arch-7 GPU `gpu_id` (`mali_codegen::arch7_gpu`),
/// at glLinkProgram: the Bifrost compile of both stages
/// (snir/product_bifrost.rs `compile_pair`), kept in `keep`, as the record
/// of the program's fragment shader: the fragment source's reflection
/// ([`arch7_record`]) and the program beside it ([`MaliShader::arch7`]),
/// with the fragment stage's sampler bindings. Err: the refusal's name,
/// which fails the link.
#[cfg(any(feature = "host-test", mali_snir))]
pub fn compile_arch7_program(
    src: snir::product::Sources<'_>,
    gpu_id: u32,
    link: &mut dyn super::mali_codegen::Arch7Link,
    scratch: &Arena<'_>,
    keep: &'static Arena<'static>,
) -> Result<ShcShader, &'static str> {
    #[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
    {
        let name = |e: snir::PassError| match e {
            snir::PassError::Refused { shape, .. } => shape,
            snir::PassError::Mali(e) => e.message(),
        };
        let front = |e: CompileError| match e {
            CompileError::BackEnd(super::codegen::BackEndError::Mali(e)) => e.message(),
            _ => "the front end refuses the fragment shader of the arch-7 program",
        };
        let mut sc = snir::product::stage_code(SHC_STAGE_FRAGMENT, &[], fau::Layout::EMPTY);
        /* the record's rows, of what the compile reads of the fragment
         * source, which goes before the program is there */
        let mut rows = None;
        let stop = |shape| snir::PassError::Refused { pass: "the arch-7 program's link", shape };
        let p = snir::product_bifrost::compile_pair_read(src, gpu_id, scratch, &mut |a, vl, fl| {
            if !link.rules(a, vl, fl) {
                return Err(stop("the link's rules"));
            }
            let (sh, names) = record_rows(SHC_STAGE_FRAGMENT, fl, false, &sc, a, keep).map_err(|e| stop(front(e)))?;
            rows = Some(sh);
            if link.keep(&sh, Blocks::of(&fl.reflection).named(names)) {
                Ok(())
            } else {
                Err(stop("the record's tables"))
            }
        })
        .map_err(name)?;
        let mut sh = rows.ok_or("the arch-7 link read no source")?;
        let kept = p.keep(keep).map_err(|_| "the arch-7 program does not fit the compiler's keep region")?;
        sc.info.arch7 = Some(kept);
        let (samplers, cubes, _) = kept.samplers(false);
        if samplers.len() > sc.samplers.len() {
            return Err("a descriptor index past the record's sampler bindings");
        }
        sc.samplers[..samplers.len()].copy_from_slice(samplers);
        sc.nsamplers = samplers.len();
        sc.info.sampler = samplers.first().copied();
        sc.info.cube_samplers = cubes;
        record_code(&mut sh, &sc, keep).map_err(front)?;
        Ok(sh)
    }
    #[cfg(not(any(feature = "host-test", feature = "mali-bifrost")))]
    {
        let _ = (src, gpu_id, link, scratch, keep);
        Err("this build has no arch-7 compile (feature mali-bifrost)")
    }
}

/// One stage of program `src` compiled by the shader NIR path
/// (snir/product.rs), its record marked with `program`
/// ([`MaliShader::program`]): the vertex shader at the attribute
/// locations of `src.map` when the link decided them (as
/// [`compile_vs_mapped_blocks`]), or the fragment shader. `Err`: the path's
/// refusal, after which the old path compiles the program as before.
#[cfg(any(feature = "host-test", mali_snir))]
pub fn compile_program_stage<'s>(
    stage: u32,
    src: snir::product::Sources<'_>,
    program: u64,
    scratch: &'s Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), snir::PassError> {
    if shader_nir_held_off() {
        return Err(snir::PassError::Refused { pass: "the tests", shape: "the old path alone (OldPathAlone)" });
    }
    let mut p = snir::product::compile_program(src, scratch)?;
    let sc = if stage == SHC_STAGE_VERTEX { &mut p.vs } else { &mut p.fs };
    sc.info.program = program;
    program_stage_record(stage, src, sc, &p.vs_moved, scratch, keep)
}

/// [`compile_program_stage`]'s record of `sc`, the code of `stage`. A frame
/// of its own: what the record is made in is large, and in the caller's
/// frame it would lie under the whole compile of the program.
#[cfg(any(feature = "host-test", mali_snir))]
#[inline(never)]
fn program_stage_record<'s>(
    stage: u32,
    src: snir::product::Sources<'_>,
    sc: &StageCode<'_>,
    vs_moved: &snir::select::Moved,
    scratch: &'s Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), snir::PassError> {
    let glsl = if stage == SHC_STAGE_VERTEX { src.vs } else { src.fs };
    let front = |_| snir::PassError::Refused { pass: "the product's record", shape: "the front end refuses the stage" };
    let l = lower_source(stage, glsl, &[], scratch).map_err(front)?;
    /* the source's declarations, before a map moves and drops rows */
    let declared = l.reflection.attribs;
    let (l, at_front_end) = match src.map.filter(|_| stage == SHC_STAGE_VERTEX) {
        None => {
            let es3 = l.reflection.es3;
            (l, es3)
        }
        Some(map) => {
            /* an inactive attribute the map does not name is dropped
             * (snir/product.rs `with_inactive`), and its loads in dead
             * code with it ([`without_dead_loads_of`]) */
            let map = snir::product::with_inactive(map, l.reflection.attribs)
                .ok_or(snir::PassError::Refused { pass: "the product's record", shape: "the attribute map" })?;
            let module =
                without_dead_loads_of(&l, &map, scratch).map_err(|_| snir::PassError::Mali(MaliError::OutOfScratch))?;
            let (m, rows) = super::powervr::abi::with_attrib_map(scratch, &module[0], l.reflection.attribs, &map)
                .map_err(|_| snir::PassError::Refused { pass: "the product's record", shape: "the attribute map" })?;
            let reflection = super::reflect::Reflection { attribs: rows, ..l.reflection };
            (super::lower::Lowered { module: *m, reflection }, true)
        }
    };
    /* the uniforms the link moved into the vertex shader: rows of its
     * record, at the dwords its layout gave them (snir/product.rs
     * `with_moved_rows`) */
    let l = if stage == SHC_STAGE_VERTEX && vs_moved.any() {
        let fl = lower_source(SHC_STAGE_FRAGMENT, src.fs, &[], scratch).map_err(front)?;
        snir::product::with_moved_rows(l, &fl, vs_moved, scratch)?
    } else {
        l
    };
    let rec = |_| snir::PassError::Refused { pass: "the product's record", shape: "the record does not fit" };
    let (sh, names) = record(stage, &l, at_front_end, sc, scratch, keep).map_err(rec)?;
    let blocks = Blocks::of(&l.reflection).named(names).declared_as(declared);
    Ok((sh, blocks))
}

/// The module of `l` for its record at the locations of `map`, a copy
/// whose loads, in a branch the front end's constant condition never takes
/// ([`dead_sides`]), of an attribute `map` leaves at no location are
/// constants: `with_attrib_map` refuses any load of an attribute it drops,
/// and the record reads the module for the attributes statically read
/// alone ([`statically_read`], which skips the dead branches). dEQP's
/// `bind_inactive_aliasing` reads its dead alias `a_{i+16}` only in an
/// `if (0 != 0)` (tests/mali_snir_snat.rs). A live load stays, and the map
/// does not apply.
#[cfg(any(feature = "host-test", mali_snir))]
fn without_dead_loads_of<'s>(
    l: &super::lower::Lowered<'s>,
    map: &crate::shaderc::ShcAttribMap,
    scratch: &'s Arena<'s>,
) -> Result<&'s [ir_mod::Module<'s>], CompileError> {
    let oom = |_| CompileError::OutOfMemory { which: Which::Scratch, left: 0 };
    let m = &l.module;
    let entries = &map.b[..usize::from(map.count).min(map.b.len())];
    let dropped = |at: u8| {
        l.reflection.attribs.iter().enumerate().any(|(i, r)| {
            (r.location..r.location.saturating_add(glsl::columns(r.gl_type))).contains(&at)
                && super::powervr::abi::map_entry(entries, i, r.name)
                    .is_some_and(|e| e.location == crate::shaderc::SHC_ATTRIB_NO_LOCATION)
        })
    };
    let dead = dead_sides(m, scratch)?;
    let instrs = scratch.alloc_copy(m.instrs).map_err(oom)?;
    for (op, dead) in instrs.iter_mut().zip(dead) {
        if let ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Attrib(at), .. } = *op {
            if *dead && dropped(at) {
                *op = ir_mod::Op::ConstF32([0; 4]);
            }
        }
    }
    let module = ir_mod::Module { instrs: &*instrs, ..*m };
    Ok(&*scratch.alloc_copy(core::slice::from_ref(&module)).map_err(oom)?)
}

/// [`compile_linked_blocks`] as the old path alone makes it.
pub fn compile_linked_blocks_old<'s>(
    stage: u32,
    glsl: &[u8],
    blend_key: u32,
    zero: &[&str],
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(stage, glsl, zero, scratch)?;
    /* the only variant key the Mali takes: a fragment shader for its
     * vertex shader's varying order (link.rs `VaryingOrder`) */
    let order = match (blend_key, link::VaryingOrder::of_key(blend_key)) {
        (0, _) => None,
        (_, Some(o)) if stage == SHC_STAGE_FRAGMENT => Some(o),
        _ => return Err(refused(MaliError::BlendVariantNotLowered)),
    };
    let mark = scratch.used();
    let compiled = compile_lowered(stage, glsl, l, order, link::FsConsts::NONE, false, FsGate::Closed, scratch, keep);
    match compiled {
        /* the gate's refusal of a fragment shader alone waits for the link
         * ([`compile_linked_blocks`]); another refusal with the gate open
         * leaves the gate's standing */
        Err(e)
            if stage == SHC_STAGE_FRAGMENT
                && order.is_none()
                && zero.is_empty()
                && e == refused(MaliError::FsOperandForm) =>
        {
            // SAFETY: nothing the refused compile made is referred to any
            // more: the refusal is a value.
            unsafe { scratch.reset_to(mark) };
            let l = lower_source(stage, glsl, zero, scratch)?;
            compile_lowered(stage, glsl, l, None, link::FsConsts::NONE, false, FsGate::Open, scratch, keep)
                .map_err(|_| e)
        }
        Err(e) if stage == SHC_STAGE_FRAGMENT && order.is_none() && e == refused(MaliError::ControlFlow) => {
            /* which refusal stands when the compile with undefs is refused
             * too ([`compile_linked_blocks`]):
             * - with a zero list, the undefs are the varyings the program's
             *   vertex shader never writes, so that compile is the program
             *   Mesa's link builds (remove_dead_varyings, nir_opt_undef) and
             *   its refusal is the program's own; reading them as 0 was the
             *   nearer guess that already failed.
             * - alone, every varying is an undef, a program no link need
             *   build (the vertex shader may write them all): its refusal
             *   may be one only the undefs make, so the shader's own
             *   `ControlFlow` stands */
            match fs_undef_inputs(glsl, zero, scratch) {
                Ok(Some((l, consts))) => {
                    let r =
                        compile_lowered(stage, glsl, l, None, consts, zero.is_empty(), FsGate::Closed, scratch, keep);
                    r.map_err(|retry| if zero.is_empty() { e } else { retry })
                }
                _ => Err(e),
            }
        }
        r => r,
    }
}

/// Fragment shader `glsl` lowered with no zero list, and its varying lanes
/// as undefs ([`link::VaryingConsts::push_undef`], at its own locations):
/// those of the varyings named in `zero`, or every varying it declares when
/// `zero` is empty ([`compile_linked_blocks`]). None when that is no lane,
/// or more than [`link::MAX_CONSTS`].
fn fs_undef_inputs<'s>(
    glsl: &[u8],
    zero: &[&str],
    scratch: &Arena<'s>,
) -> Result<Option<(super::lower::Lowered<'s>, link::FsConsts)>, CompileError> {
    let l = lower_source(SHC_STAGE_FRAGMENT, glsl, &[], scratch)?;
    let mut c = link::VaryingConsts::NONE;
    let undef =
        |io: &&ir_mod::IoDecl<'_>| io.kind == ir_mod::IoKind::Varying && (zero.is_empty() || zero.contains(&io.name));
    for io in l.module.inputs.iter().filter(undef) {
        for comp in 0..io.components {
            c.push_undef(io.location, comp);
        }
    }
    if c.full() || c.as_slice().is_empty() {
        return Ok(None);
    }
    Ok(Some((l, c.at_fragment(Some))))
}

/// [`compile_linked_blocks`] past the front end: `consts` are the vertex
/// shader's constant lanes a fragment shader takes ([`compile_fs_for_vs`]);
/// `undef_inputs` marks the record ([`MaliShader::undef_inputs`]), as does
/// an open `gate` ([`MaliShader::forms_at_link`]).
#[allow(clippy::too_many_arguments)]
fn compile_lowered<'s>(
    stage: u32,
    glsl: &[u8],
    l: super::lower::Lowered<'s>,
    order: Option<link::VaryingOrder>,
    consts: link::FsConsts,
    undef_inputs: bool,
    gate: FsGate,
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    if stage == SHC_STAGE_VERTEX {
        if let Some((deferred, names)) = deferred_vertex(&l, keep, scratch)? {
            let blocks = Blocks::of(&l.reflection).named(names);
            return Ok((deferred, blocks));
        }
    }
    let st = if stage == SHC_STAGE_VERTEX { super::sema::Stage::Vertex } else { super::sema::Stage::Fragment };
    let src = core::str::from_utf8(glsl).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let src = scratch.alloc_str(src).map_err(|_| refused(MaliError::OutOfScratch))?;
    let decls = super::reflect::interface(scratch, st, src).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let sc = stage_code(stage, src, &l.module, decls.uniforms, order, consts, gate, scratch).map_err(refused)?;
    let info = MaliShader { undef_inputs, forms_at_link: gate == FsGate::Open, ..sc.info };
    let sc = StageCode { info, ..sc };
    let (sh, names) = record(stage, &l, decls.es3(), &sc, scratch, keep)?;
    let blocks = Blocks::of(&l.reflection).named(names);
    Ok((sh, blocks))
}

/// The code of module `m` of source `src` ([`compile_lowered`]), with no
/// record made.
#[allow(clippy::too_many_arguments)]
fn stage_code<'s>(
    stage: u32,
    src: &str,
    m: &ir_mod::Module<'_>,
    uniforms: &[super::reflect::UniformDecl<'_>],
    order: Option<link::VaryingOrder>,
    consts: link::FsConsts,
    gate: FsGate,
    scratch: &Arena<'s>,
) -> Result<StageCode<'s>, MaliError> {
    let fs = if stage == SHC_STAGE_FRAGMENT {
        FsPrecision { consts, gate, ..FsPrecision::of(m, src, scratch)? }
    } else {
        FsPrecision::default()
    };
    match compile_module_on(m, uniforms, fs, None, &[], order, scratch) {
        Err(_) if fs.implicit_highp => {
            let fs = FsPrecision { consts, gate, ..FsPrecision::of_explicit(m, src, scratch)? };
            compile_module_on(m, uniforms, fs, None, &[], order, scratch)
        }
        /* a vertex shader refused for an `if` that only a varying's store
         * keeps (cfdead.rs): Mesa compiles a vertex shader for its program
         * alone, where the link has removed the varyings the fragment
         * shader does not read, so the refusal waits for the link. The
         * record answers glCompileShader as the program of a fragment
         * shader that reads none (deqp_cfdead_vs_unread_nested); the link
         * builds the program's vertex shader for its fragment shader's
         * reads, and refuses there when a read keeps the `if`.
         *
         * When that compile is refused too, its own refusal is the one
         * returned: the shader with no varying read is the shader's code
         * with the dead stores and what only they read removed (cfdead.rs,
         * the same passes after it), so what refuses it refuses every
         * program the shader links into, whatever its fragment shader
         * reads. `ControlFlow` names only the `if` a read keeps, and the
         * first compile stops there before it reaches the rest
         * (tests.rs `a_refused_vertex_retry_reports_its_own_refusal`) */
        Err(MaliError::ControlFlow) if stage == SHC_STAGE_VERTEX => {
            compile_module_on(m, uniforms, fs, Some(&[]), &[], order, scratch)
        }
        r => r,
    }
}

/// Whether the operand-form gate refuses fragment shader `glsl` alone when
/// step FO1's forms are left out ([`FsGate::Own`]): the shader is one that
/// step lets through, at glCompileShader or by the wait for the link. No
/// for a source the front end does not take here.
fn own_forms_refused(glsl: &[u8], scratch: &Arena<'_>) -> bool {
    let Ok(l) = lower_source(SHC_STAGE_FRAGMENT, glsl, &[], scratch) else { return false };
    let Some(src) = core::str::from_utf8(glsl).ok().and_then(|src| scratch.alloc_str(src).ok()) else { return false };
    let Ok(decls) = super::reflect::interface(scratch, super::sema::Stage::Fragment, src) else { return false };
    let none = link::FsConsts::NONE;
    let sc = stage_code(SHC_STAGE_FRAGMENT, src, &l.module, decls.uniforms, None, none, FsGate::Own, scratch);
    matches!(sc, Err(MaliError::FsOperandForm))
}

/// A vertex shader whose active attributes take more locations than there
/// are attribute records ([`MAX_ATTRIBUTES`]; a matrix takes one a column):
/// its record with no code, and every declared attribute
/// (`layout_at_link`, `codegen::deferred_record`). None for any other.
///
/// Such a shader links only when glBindAttribLocation puts two of them on
/// one location (ES 1.00 allows it when no path reads both, ES 2.0 section
/// 2.10.4), so its code waits for the link's locations, and glLinkProgram
/// compiles it again with them ([`compile_vs_mapped_blocks`]). Mesa
/// compiles it there too: the state tracker builds the vertex program at
/// link, after the locations are assigned
/// (`M:compiler/glsl/gl_nir_linker.c:4108`), so two names on one location
/// are one input (`M:mesa/state_tracker/st_program.c:397, 423-424`). Built
/// with the attributes' own locations instead, the 17th read location's
/// record does not fit LD_ATTR_IMM's 4-bit index, and the packer failed as
/// `Defect(Encode)` (dEQP-GLES2 attribute_location.bind_aliasing.
/// max_cond_*: 32 declared and read, 16 locations, #11388).
///
/// Active is [`record`]'s rule ([`statically_read`]): an attribute read
/// only in a side of an `if` its constant condition does not take is not,
/// so max_inactive_* (32 declared, 16 active) keeps its code here.
///
/// Out of line as [`record`] is.
#[inline(never)]
fn deferred_vertex<'s>(
    l: &super::lower::Lowered<'s>,
    keep: &'static Arena<'static>,
    scratch: &Arena<'_>,
) -> Result<Option<super::codegen::Named<'s>>, CompileError> {
    if !waits_for_link(l, scratch)? {
        return Ok(None);
    }
    let dead = dead_sides(&l.module, scratch)?;
    let active = |a: &super::reflect::AttribRow<'_>| statically_read(&l.module, dead, a);
    let attrib = |e| CompileError::BackEnd(super::codegen::BackEndError::Attrib(e));
    super::codegen::deferred_record(l.reflection.attribs, active, keep, attrib).map(Some)
}

/// Whether vertex shader `l`'s active attributes ([`statically_read`])
/// take more locations than there are attribute records
/// ([`deferred_vertex`]).
fn waits_for_link(l: &super::lower::Lowered<'_>, scratch: &Arena<'_>) -> Result<bool, CompileError> {
    let dead = dead_sides(&l.module, scratch)?;
    let locations: usize = l
        .reflection
        .attribs
        .iter()
        .filter(|a| statically_read(&l.module, dead, a))
        .map(|a| usize::from(glsl::columns(a.gl_type)))
        .sum();
    Ok(locations > MAX_ATTRIBUTES)
}

/// The varying lanes vertex shader `glsl` stores as constants, which Mesa's
/// link propagates into the program's fragment shader (nir_opt_varyings,
/// [`link::VaryingConsts`]), at the vertex shader's own varying locations:
/// what the shader object's own record leaves out
/// (codegen.rs `compile_vs_without_consts`). The program's fragment shader
/// takes them at its locations ([`fs_constants`]). The lanes of uniforms
/// alone ride along, marked flat (`VaryingConsts::flat`): the fragment
/// shader loads them `.src_flat32` (varyconst_117_uniidxf).
pub fn vs_constants(glsl: &[u8], scratch: &Arena<'_>) -> Result<link::VaryingConsts, CompileError> {
    let l = lower_source(SHC_STAGE_VERTEX, glsl, &[], scratch)?;
    lowered_vs_constants(&l, glsl, scratch)
}

/// [`vs_constants`] past the front end.
fn lowered_vs_constants<'s>(
    l: &super::lower::Lowered<'s>,
    glsl: &[u8],
    scratch: &Arena<'s>,
) -> Result<link::VaryingConsts, CompileError> {
    /* the fp16 uniforms as the program's build takes them
     * ([`compile_vs_for_reads`]); a source the interface does not read
     * has none */
    let decls = core::str::from_utf8(glsl)
        .ok()
        .and_then(|src| scratch.alloc_str(src).ok())
        .and_then(|src| super::reflect::interface(scratch, super::sema::Stage::Vertex, src).ok());
    let fp16 = |name: &str| {
        decls.as_ref().is_some_and(|d| {
            d.uniforms.iter().any(|u| {
                u.name == name && matches!(u.precision, super::ast::Precision::Medium | super::ast::Precision::Low)
            })
        })
    };
    /* built as for a fragment shader that reads nothing: no lane is stored,
     * so none is refused for what it holds */
    /* without the `if`s Mesa removes (cfdead.rs); every varying is kept,
     * the fragment shader's reads are not known here */
    let folded = cfdead::pass(&l.module, &|_| true, scratch).map_err(refused)?.map(|f| f.module(&l.module));
    let lm = folded.as_ref().unwrap_or(&l.module);
    let rw = glsl::passes(lm, false, &fp16, scratch).map_err(refused)?;
    let m = rw.map_or(*lm, |(instrs, shape)| shape.module(instrs, lm));
    /* and a struct's mediump matrix members, as `compile_stage` gives them
     * (nir.rs `member16`) */
    let fp16m = |name: &str| {
        fp16(name)
            || name.contains('.')
                && decls.as_ref().is_some_and(|d| {
                    matches!(
                        uniform_precision(d.uniforms, name).or_else(|| member_precision(d.uniforms, name)),
                        Some(super::ast::Precision::Medium | super::ast::Precision::Low)
                    )
                })
    };
    let vs = nir::build(&m, scratch, Some(&[]), &[], &fp16m).map_err(refused)?;
    if vs.consts.full() {
        return Err(refused(MaliError::VaryingNotFromAttribute));
    }
    Ok(vs.consts)
}

/// The varying `hit` picks among a stage's `ios`: its name and location.
/// The stages of a program are paired by name (each numbers its varyings in
/// its own declaration order).
fn varying_decl<'a>(ios: &[ir_mod::IoDecl<'a>], hit: impl Fn(&ir_mod::IoDecl<'a>) -> bool) -> Option<(&'a str, u8)> {
    ios.iter().find(|io| io.kind == ir_mod::IoKind::Varying && hit(io)).map(|io| (io.name, io.location))
}

/// The lanes of vertex shader `vs_glsl` that Mesa's link folds into
/// fragment shader `fs_glsl` ([`vs_constants`]), at the fragment shader's
/// varying locations, each varying paired by name
/// ([`link::VaryingConsts::at_fragment`]): the first step of the link that
/// builds both stages for the program. Then [`compile_fs_for_vs`] with them,
/// then [`compile_vs_for_reads`] with that fragment shader's reads, which no
/// longer hold the constant lanes (case114_f.expect.json).
///
/// None when the vertex shader stores no such lane: the link has nothing to
/// fold. `Some` of no lane when it stores some and the fragment shader
/// declares none of their varyings: the link removes those varyings, so
/// the program's vertex shader is built for the fragment shader's reads as
/// well (varyconst_names_undeclared).
pub fn fs_constants(
    vs_glsl: &[u8],
    fs_glsl: &[u8],
    scratch: &Arena<'_>,
) -> Result<Option<link::FsConsts>, CompileError> {
    let v = lower_source(SHC_STAGE_VERTEX, vs_glsl, &[], scratch)?;
    let consts = lowered_vs_constants(&v, vs_glsl, scratch)?;
    if consts.as_slice().is_empty() {
        return Ok(None);
    }
    let f = lower_source(SHC_STAGE_FRAGMENT, fs_glsl, &[], scratch)?;
    Ok(Some(consts.at_fragment(|loc| {
        let (name, _) = varying_decl(v.module.outputs, |io| io.location == loc)?;
        varying_decl(f.module.inputs, |io| io.name == name).map(|(_, l)| l)
    })))
}

/// A fragment shader for a program whose vertex shader stores `consts`
/// ([`fs_constants`]): each read of one of those lanes is the constant, as
/// after Mesa's link, and the varyings it reads are laid out without them
/// (the record's reads, compacted, are what [`compile_vs_for_reads`]
/// builds the program's vertex shader for).
///
/// The operand-form gate reads the folded graph here, so this is where a
/// shader whose own graph it refused ([`MaliShader::forms_at_link`]) is
/// compiled or refused for good. One thing more is refused for a shader
/// fsopform step FO1 lets through (at glCompileShader or by that wait): a
/// colour constant with a negative zero half. The sign of a zero the fold
/// makes of the link's lanes is not Mesa's in every case, in both
/// directions (dEQP shaders.random conditionals.combined.4: the vertex
/// shader's `float(false) * -0.25` is our -0.0 and Mesa's 0.0;
/// scalar_conversion.combined.70: `0.0 * -1.0` is our 0.0 and Mesa's -0.0;
/// docs/notes/mali-fsopform-lowering.md section 7), and before step FO1
/// those programs never reached the link. A shader the gate admitted
/// before FO1 keeps the program it had.
pub fn compile_fs_for_vs<'s>(
    glsl: &[u8],
    consts: link::FsConsts,
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    /* never asked for on an arch-7 Mali (online/backend.rs builds its
     * program at the link alone) */
    #[cfg(any(feature = "host-test", mali_snir))]
    if crate::shaderc::online::mali_codegen::arch7_gpu().is_some() {
        return Err(refused(MaliError::Arch7Variant));
    }
    let mark = scratch.used();
    let l = lower_source(SHC_STAGE_FRAGMENT, glsl, &[], scratch)?;
    let linked = compile_lowered(SHC_STAGE_FRAGMENT, glsl, l, None, consts, false, FsGate::Linked, scratch, keep);
    if !matches!(&linked, Err(e) if *e == refused(MaliError::FsOperandForm)) {
        return linked;
    }
    /* the gate refused the folded graph, or a negative zero in it
     * ([`FsGate::Linked`]). The second stands only for a shader step FO1
     * lets through: one the gate admitted before it keeps the program it
     * had, negative zeros and all */
    // SAFETY: nothing a refused compile made is referred to any more: the
    // refusal is a value (here and below).
    unsafe { scratch.reset_to(mark) };
    if own_forms_refused(glsl, scratch) {
        return linked;
    }
    unsafe { scratch.reset_to(mark) };
    let l = lower_source(SHC_STAGE_FRAGMENT, glsl, &[], scratch)?;
    compile_lowered(SHC_STAGE_FRAGMENT, glsl, l, None, consts, false, FsGate::Closed, scratch, keep)
}

/// A vertex shader for a program whose fragment shader reads `reads` (its
/// record's generic varyings: location and component mask): only those
/// components are stored, compacted as Mesa's link does
/// ([`compile_module_for`]); `moved` are the fragment shader's moved
/// expressions as [`ProgramReads::moved`] carries them (motion.rs
/// `encode`), computed here and stored in their lanes.
pub fn compile_vs_for_reads<'s>(
    glsl: &[u8],
    reads: &[(u8, u8)],
    moved: &[u8],
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    /* never asked for on an arch-7 Mali (online/backend.rs builds its
     * program at the link alone) */
    #[cfg(any(feature = "host-test", mali_snir))]
    if crate::shaderc::online::mali_codegen::arch7_gpu().is_some() {
        return Err(refused(MaliError::Arch7Variant));
    }
    let l = lower_source(SHC_STAGE_VERTEX, glsl, &[], scratch)?;
    /* its glCompileShader record waits for the link's locations, and the
     * GL core compiles it again with them (`compile_vs_mapped_blocks`):
     * without them there is no program to build */
    if waits_for_link(&l, scratch)? {
        return Err(refused(MaliError::AttribLocationsAtLink));
    }
    let src = core::str::from_utf8(glsl).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let src = scratch.alloc_str(src).map_err(|_| refused(MaliError::OutOfScratch))?;
    let decls = super::reflect::interface(scratch, super::sema::Stage::Vertex, src)
        .map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let mut mv = [motion::Moved::NONE; motion::MAX_MOVED];
    let n = motion::decode(moved, &mut mv).map_err(refused)?;
    let sc = compile_module_for(&l.module, decls.uniforms, Some(reads), &mv[..n], scratch).map_err(refused)?;
    let (sh, names) = record(SHC_STAGE_VERTEX, &l, decls.es3(), &sc, scratch, keep)?;
    let blocks = Blocks::of(&l.reflection).named(names);
    Ok((sh, blocks))
}

pub use super::mali_codegen::ProgramReads;

/// The generic varyings a fragment shader's record reads and its moved
/// expressions, as [`compile_vs_for_reads`] takes them.
pub fn fragment_reads(r: &MaliShader<'_>) -> Result<ProgramReads, MaliError> {
    let mut out =
        ProgramReads { reads: [(0, 0); select::MAX_VARYINGS], n: 0, moved: [0; motion::MAX_BYTES], nmoved: 0 };
    for v in r.varyings.iter().filter(|v| v.section == Section::Generic) {
        let Some(loc) = v.varying else { continue };
        /* a varying in more than one run ([`nir::runs`]): one read of
         * every lane */
        if let Some(o) = out.reads[..out.n].iter_mut().find(|o| o.0 == loc) {
            o.1 |= v.mask;
        } else if let Some(o) = out.reads.get_mut(out.n) {
            *o = (loc, v.mask);
            out.n += 1;
        }
    }
    out.nmoved = motion::encode(r.moved, &mut out.moved)?;
    Ok(out)
}

/// The reads a program's vertex shader is built for when its fragment
/// shader `r` (of source `fs_glsl`) reads no vertex constant: the record's
/// reads ([`fragment_reads`]), and every other varying the fragment shader
/// still loads at link, whole.
///
/// Mesa's link removes an output the fragment shader does not load at that
/// point (nir_opt_varyings.c `remove_dead_varyings`), after the pre-link
/// optimisations (`gl_nir_opts`): dead code is gone (`nir_opt_dce`) and a
/// product with a constant zero is folded (nir_opt_algebraic.py:277-278),
/// but only where the constant operand is one zero in every lane. The
/// record's reads are those of the finished program, where the back end may
/// have folded a live load away (dEQP scalar_conversion.fragment_69:
/// `vec4(e, a, c, 0) * vec4(d, c, b, a)` is no product with a constant at
/// link, so the lane `e * 0.0` reads `e` there and Mesa's vertex shader
/// stores it; the back end folds the lane later). So a varying a live value
/// of the front end's IR loads ([`live_varying_loads`]) keeps its store; one
/// only dead code loads, or none, is removed.
///
/// A record compiled with its varyings as undefs ([`MaliShader::undef_inputs`])
/// is refused ([`MaliError::ControlFlowAtLink`]): it is asked for only when
/// the vertex shader stores no lane the link folds into it, so it writes a
/// varying the record took for an undef, and the fragment shader's own
/// refusal stands.
///
/// A record compiled with the operand-form gate open
/// ([`MaliShader::forms_at_link`]) is refused with the gate's refusal
/// ([`MaliError::FsOperandForm`]) for the same reason: no lane of the
/// vertex shader changes the graph the gate refused.
pub fn program_reads(r: &MaliShader<'_>, fs_glsl: &[u8], scratch: &Arena<'_>) -> Result<ProgramReads, CompileError> {
    if r.undef_inputs {
        return Err(refused(MaliError::ControlFlowAtLink));
    }
    if r.forms_at_link {
        return Err(refused(MaliError::FsOperandForm));
    }
    let mut out = fragment_reads(r).map_err(refused)?;
    let f = lower_source(SHC_STAGE_FRAGMENT, fs_glsl, &[], scratch)?;
    let live = live_varying_loads(&f.module, scratch)?;
    for (loc, &mask) in live.iter().enumerate().filter(|(_, m)| **m != 0) {
        let loc = loc as u8;
        /* a varying the record reads keeps the record's lanes (Mesa
         * compacts what the fragment shader reads of it) */
        if out.reads().iter().any(|&(l, _)| l == loc) {
            continue;
        }
        /* a varying only an expression the link moved into the vertex
         * shader reads, which the record no longer loads: Mesa's
         * `try_move_postdominator` removes its store with the dead load
         * (nir_opt_varyings.c:4440-4494; deqp_mixprec3_hp2_sum's `v_in1`,
         * whose `.x` the moved `in0 + in1` took: the vertex shader stores
         * the sum alone). A load with another live use keeps its store
         * there, the dead use an undef: one the back end folds later
         * (route_folded_read's product with a constant of a zero lane)
         * keeps it here too, so a lane the front end's live IR reads more
         * often than the moved expressions do keeps the varying */
        let moved_lane = |c: u8| {
            let lane =
                |n: &motion::Node| matches!(*n, motion::Node::Lane { location, comp } if location == loc && comp == c);
            r.moved.iter().map(|m| m.nodes().iter().filter(|n| lane(n)).count()).sum::<usize>()
        };
        if (0..4u8).any(|c| moved_lane(c) != 0) {
            let reads = live_lane_reads(&f.module, loc, scratch)?;
            if (0..4u8).all(|c| usize::from(reads[c as usize]) <= moved_lane(c)) {
                continue;
            }
        }
        let slot = out.reads.get_mut(out.n).ok_or(refused(MaliError::VaryingLocation))?;
        *slot = (loc, mask);
        out.n += 1;
    }
    Ok(out)
}

/// The lanes of each varying location that a live value of module `m`
/// loads: a value is live when an output store, an `if` condition (a
/// discard's among them) or another live value reads it, or a local that a
/// live value loads stores it. A product Mesa folds to zero before its link
/// reads neither operand ([`zero_product`], and not an exact one,
/// [`exact_values`]). The liveness is flow-insensitive but for a colour
/// store of `main`'s own statements that a later one replaces
/// ([`nir_fs::live_values`]), and a store of the colour's own local that a
/// later one replaces on every path, across `if`s
/// ([`replaced_across_ifs`]): any other local's store overwritten later, or an
/// `if` of a constant condition, keeps what it reads. So it keeps at least
/// what Mesa's pre-link DCE keeps; a local nothing live loads, and what
/// only it reads, is dead (femtovg's `scissor` in the stencil program).
fn live_varying_loads(m: &ir_mod::Module<'_>, scratch: &Arena<'_>) -> Result<[u8; select::MAX_VARYINGS], CompileError> {
    with_live_values(m, scratch, |m, live, _| {
        let mut out = [0u8; select::MAX_VARYINGS];
        for (op, _) in m.instrs.iter().zip(live.iter()).filter(|(_, l)| **l) {
            if let ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Varying(loc), comps } = *op {
                let d = out.get_mut(loc as usize).ok_or(refused(MaliError::VaryingLocation))?;
                *d |= ((1u16 << comps.min(4)) - 1) as u8;
            }
        }
        Ok(out)
    })
}

/// `body` on module `m` as [`live_varying_loads`] sees it (Mesa's dead
/// `if`s removed, cfdead.rs) with its live values ([`nir_fs::live_values`],
/// a zero product Mesa folds before its link reading nothing: `body`'s
/// third argument, by instruction index).
fn with_live_values<R>(
    m: &ir_mod::Module<'_>,
    scratch: &Arena<'_>,
    body: impl FnOnce(&ir_mod::Module<'_>, &[bool], &dyn Fn(usize) -> bool) -> Result<R, CompileError>,
) -> Result<R, CompileError> {
    let oom = |_| CompileError::OutOfMemory { which: Which::Scratch, left: 0 };
    /* an `if` Mesa removes reads nothing (cfdead.rs) */
    let cf = cfdead::pass(m, &|_| true, scratch).map_err(refused)?.map(|f| f.module(m));
    let m = cf.as_ref().unwrap_or(m);
    let exact = exact_values(m, scratch)?;
    let zero = |i: usize| exact.get(i) == Some(&false) && zero_product(m, ir_mod::ValueId(i as u32));
    /* a store of an output's own local that a later one replaces on every
     * path before a live load reads nothing ([`replaced_across_ifs`]), to a
     * fixed point: each round's liveness frees the loads only such a store
     * read */
    let none = || CompileError::OutOfMemory { which: Which::Scratch, left: 0 };
    let dead = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    for _ in 0..=m.instrs.len() {
        let live = nir_fs::live_values(m, scratch, false, |i| zero(i) || dead[i]).ok_or_else(none)?;
        let across = replaced_across_ifs(m, live, dead);
        let after = stored_after_live_loads(m, live, dead, scratch).ok_or_else(none)?;
        if !across && !after {
            break;
        }
    }
    let folded = |i: usize| zero(i) || dead[i];
    let live = nir_fs::live_values(m, scratch, false, folded).ok_or_else(none)?;
    body(m, live, &folded)
}

/// What follows a node list nested in `if`s: the rest of each enclosing
/// list, innermost first ([`replaced_across_ifs`]).
struct After<'a> {
    rest: &'a [ir_mod::Node],
    up: Option<&'a After<'a>>,
}

/// Marks in `dead` each store of an output's own local (the local an output
/// store loads whole: a `gl_FragColor` the shader reads back) in module
/// `m`'s `main`, in no loop, that on every path a later store of every lane
/// of that local replaces before a load of it that is `live`, and says
/// whether it marked one. Mesa's `nir_lower_vars_to_ssa` leaves such a
/// store's value no use but a phi nothing reads, and `nir_opt_dce` drops it
/// and what only it reads before the link, whatever the `if`s around it
/// (dEQP random.conditionals.fragment.2: `gl_FragColor = (..).tsqp; if (..)
/// { .. gl_FragColor = gl_FragColor.wzxy * j; } .. gl_FragColor = vec4(f,
/// e, d, c) * b + (a);`, Mesa's vertex shader stores `b` and `k` alone).
/// [`overwritten_stores`] and `nir_fs::replaced_stores` take a store and
/// its replacement in one list only. A replacing store in a nested `if` or
/// loop may not run and replaces nothing; a jump keeps every store.
fn replaced_across_ifs(m: &ir_mod::Module<'_>, live: &[bool], dead: &mut [bool]) -> bool {
    use ir_mod::{Node, Op};
    let own = |l: ir_mod::LocalId| {
        m.instrs.iter().any(|o| match *o {
            Op::StoreOutput { src, .. } => {
                matches!(m.def(src.val), Some(&Op::LoadLocal { local, index: None, .. }) if local == l)
            }
            _ => false,
        })
    };
    let whole = |l: ir_mod::LocalId, write_mask: u8| {
        m.locals.get(l.0 as usize).is_some_and(|d| {
            let all = (1u8 << d.ty.comps.min(4)) - 1;
            d.array_len == 1 && write_mask & all == all
        })
    };
    /* a live load of `l` or a jump anywhere in `nodes` */
    fn reads(m: &ir_mod::Module<'_>, nodes: &[Node], l: ir_mod::LocalId, live: &[bool]) -> bool {
        nodes.iter().any(|n| match *n {
            Node::Instr(id) => {
                matches!(m.instr(id), Some(&Op::LoadLocal { local, .. }) if local == l)
                    && live.get(id.0 as usize) == Some(&true)
            }
            Node::If { then_, else_, .. } => {
                reads(m, m.nodes_of(then_), l, live) || reads(m, m.nodes_of(else_), l, live)
            }
            Node::Loop { body, .. } => reads(m, m.nodes_of(body), l, live),
            Node::Break | Node::Continue | Node::Return => true,
        })
    }
    /* Some(true) when `rest` replaces `l` whole before a live load of it,
     * Some(false) when a live load or a jump comes first, None at its end.
     * An `if` both of whose sides replace it so replaces it
     * (random.conditionals.fragment.12: the colour stored, then an `if`
     * whose two sides store it again; Mesa's phi of the two leaves the
     * first store no use) */
    fn replaced_list(
        m: &ir_mod::Module<'_>,
        rest: &[Node],
        l: ir_mod::LocalId,
        live: &[bool],
        whole: &dyn Fn(ir_mod::LocalId, u8) -> bool,
    ) -> Option<bool> {
        for n in rest {
            match *n {
                Node::Instr(id) => match m.instr(id) {
                    Some(&Op::LoadLocal { local, .. }) if local == l && live.get(id.0 as usize) == Some(&true) => {
                        return Some(false)
                    }
                    Some(&Op::StoreLocal { local, index: None, write_mask, .. })
                        if local == l && whole(l, write_mask) =>
                    {
                        return Some(true)
                    }
                    _ => {}
                },
                Node::If { cond, then_, else_ } => {
                    /* the condition is read before either side */
                    if matches!(m.def(cond.val), Some(&Op::LoadLocal { local, .. }) if local == l) {
                        return Some(false);
                    }
                    let t = replaced_list(m, m.nodes_of(then_), l, live, whole);
                    let e = replaced_list(m, m.nodes_of(else_), l, live, whole);
                    match (t, e) {
                        (Some(true), Some(true)) => return Some(true),
                        (Some(false), _) | (_, Some(false)) => return Some(false),
                        _ => {}
                    }
                }
                Node::Loop { .. } if reads(m, core::slice::from_ref(n), l, live) => return Some(false),
                Node::Loop { .. } => {}
                Node::Break | Node::Continue | Node::Return => return Some(false),
            }
        }
        None
    }
    let replaced_in = |rest: &[Node], l: ir_mod::LocalId| replaced_list(m, rest, l, live, &whole);
    fn visit(
        m: &ir_mod::Module<'_>,
        nodes: &[Node],
        up: Option<&After<'_>>,
        own: &dyn Fn(ir_mod::LocalId) -> bool,
        replaced_in: &dyn Fn(&[Node], ir_mod::LocalId) -> Option<bool>,
        dead: &mut [bool],
        grew: &mut bool,
    ) {
        for (k, n) in nodes.iter().enumerate() {
            match *n {
                Node::Instr(id) => {
                    let Some(&Op::StoreLocal { local, index: None, .. }) = m.instr(id) else { continue };
                    if dead.get(id.0 as usize) != Some(&false) || !own(local) {
                        continue;
                    }
                    let mut verdict = replaced_in(&nodes[k + 1..], local);
                    let mut at = up;
                    while let (None, Some(a)) = (verdict, at) {
                        verdict = replaced_in(a.rest, local);
                        at = a.up;
                    }
                    if verdict == Some(true) {
                        dead[id.0 as usize] = true;
                        *grew = true;
                    }
                }
                Node::If { then_, else_, .. } => {
                    let after = After { rest: &nodes[k + 1..], up };
                    for r in [then_, else_] {
                        visit(m, m.nodes_of(r), Some(&after), own, replaced_in, dead, grew);
                    }
                }
                /* a store in a loop may be read in the next iteration */
                Node::Loop { .. } | Node::Break | Node::Continue | Node::Return => {}
            }
        }
    }
    let mut grew = false;
    visit(m, m.nodes_of(m.body), None, &own, &replaced_in, dead, &mut grew);
    grew
}

/// Marks in `dead` each whole or partial store of a local (no indexed one)
/// in module `m` that stands, in program order and in no loop, after every
/// load of that local that is `live`, and says whether it marked one.
/// `nir_lower_vars_to_ssa` gives such a store's value no use and
/// `nir_opt_dce` drops it and what only it reads before the link. The
/// fragment walk's own rule (nir_fs `late_stores`) counts every load,
/// live or not; the link's reads count the live ones only
/// (random.basic_expression.fragment.75: `a = float(0.75) + d - .. * a`
/// after the colour's read of `a`, the one later load of `a` in an
/// expression statement nothing reads: Mesa's vertex shader stores `h`
/// alone, not `d`). A load in a loop is at the loop's end, a store in one
/// at its start. `None` when `scratch` is full.
fn stored_after_live_loads(
    m: &ir_mod::Module<'_>,
    live: &[bool],
    dead: &mut [bool],
    scratch: &Arena<'_>,
) -> Option<bool> {
    use ir_mod::{Node, Op};
    /* each instruction's place in program order, (as a store, as a load) */
    let place = scratch.alloc_filled(m.instrs.len(), (0u32, 0u32)).ok()?;
    fn count(m: &ir_mod::Module<'_>, nodes: &[Node]) -> u32 {
        nodes
            .iter()
            .map(|n| match *n {
                Node::Instr(_) => 1,
                Node::If { then_, else_, .. } => count(m, m.nodes_of(then_)) + count(m, m.nodes_of(else_)),
                Node::Loop { body, .. } => count(m, m.nodes_of(body)),
                _ => 0,
            })
            .sum()
    }
    fn walk(m: &ir_mod::Module<'_>, nodes: &[Node], at: &mut u32, lp: Option<(u32, u32)>, place: &mut [(u32, u32)]) {
        for n in nodes {
            match *n {
                Node::Instr(id) => {
                    *at += 1;
                    if let Some(p) = place.get_mut(id.0 as usize) {
                        *p = lp.unwrap_or((*at, *at));
                    }
                }
                Node::If { then_, else_, .. } => {
                    walk(m, m.nodes_of(then_), at, lp, place);
                    walk(m, m.nodes_of(else_), at, lp, place);
                }
                Node::Loop { body, .. } => {
                    let span = (*at + 1, *at + count(m, m.nodes_of(body)));
                    walk(m, m.nodes_of(body), at, lp.or(Some(span)), place);
                }
                _ => {}
            }
        }
    }
    let mut at = 0;
    walk(m, m.nodes_of(m.body), &mut at, None, place);
    /* the last live load of each local; a local with no live load is left
     * as it is (its stores are no part of the liveness already) */
    let last = scratch.alloc_filled(m.locals.len(), None::<u32>).ok()?;
    for (i, op) in m.instrs.iter().enumerate() {
        if let Op::LoadLocal { local, .. } = *op {
            if live.get(i) != Some(&true) {
                continue;
            }
            if let Some(l) = last.get_mut(local.0 as usize) {
                *l = Some(l.unwrap_or(0).max(place[i].1));
            }
        }
    }
    let mut grew = false;
    for (i, op) in m.instrs.iter().enumerate() {
        if let Op::StoreLocal { local, index: None, .. } = *op {
            if let Some(Some(l)) = last.get(local.0 as usize) {
                /* a store no walk placed (a removed side's) is at 0 */
                if place[i].0 > *l && dead.get(i) == Some(&false) {
                    dead[i] = true;
                    grew = true;
                }
            }
        }
    }
    Some(grew)
}

/// How often the live values of module `m` ([`with_live_values`]) read
/// each lane of varying `loc`, one count per lane (saturating): each live
/// source whose swizzle takes the lane from a load of `loc` once, and a
/// local such a store fills through the sources that read that local's
/// lanes instead of the store (`in1 = v_in1.x; ... in0 + in1` reads `.x`
/// once); a zero product Mesa folds before its link reads nothing. A source whose swizzle names the lane in a lane its value does
/// not have counts too: the count is never below the reads Mesa's load
/// keeps, so a varying is kept rather than dropped ([`program_reads`]).
fn live_lane_reads(m: &ir_mod::Module<'_>, loc: u8, scratch: &Arena<'_>) -> Result<[u8; 4], CompileError> {
    with_live_values(m, scratch, |m, live, folded| {
        let is_load = |v: ir_mod::ValueId| matches!(m.def(v), Some(ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Varying(l), .. }) if *l == loc);
        /* a folded zero product reads neither operand */
        let live_ops = || {
            m.instrs.iter().zip(live.iter()).enumerate().filter(|&(i, (_, l))| *l && !folded(i)).map(|(_, (op, _))| op)
        };
        /* each local's lanes that hold a lane of `loc`: lane `k` of the
         * local holds lane `local_lane[l][k]` */
        let mut local_lane = [[None::<u8>; 4]; 64];
        let mut other_locals = false;
        for op in live_ops() {
            if let ir_mod::Op::StoreLocal { local, index: None, src, write_mask } = *op {
                if is_load(src.val) {
                    match local_lane.get_mut(local.0 as usize) {
                        Some(lanes) => {
                            for (k, d) in lanes.iter_mut().enumerate().filter(|(k, _)| write_mask & 1 << k != 0) {
                                *d = Some(src.swizzle[k] & 3);
                            }
                        }
                        None => other_locals = true,
                    }
                }
            }
        }
        let mut out = [0u8; 4];
        let mut count = |c: u8| {
            if let Some(o) = out.get_mut(c as usize) {
                *o = o.saturating_add(1);
            }
        };
        for op in live_ops() {
            let filled = |local: ir_mod::LocalId| {
                local_lane.get(local.0 as usize).is_some_and(|l| l.iter().any(Option::is_some))
            };
            let store_to_lanes = matches!(*op, ir_mod::Op::StoreLocal { local, index: None, src, .. }
                if is_load(src.val) && filled(local));
            op.for_each_src(|s| {
                if is_load(s.val) {
                    if store_to_lanes {
                        return;
                    }
                    for c in 0..4u8 {
                        if s.swizzle.contains(&c) {
                            count(c);
                        }
                    }
                } else if let Some(ir_mod::Op::LoadLocal { local, index: None, .. }) = m.def(s.val) {
                    if let Some(lanes) = local_lane.get(local.0 as usize) {
                        for c in 0..4u8 {
                            if s.swizzle.iter().any(|&k| lanes[(k & 3) as usize] == Some(c)) {
                                count(c);
                            }
                        }
                    }
                }
            });
        }
        if other_locals {
            /* a local past the table: every lane kept */
            out = [u8::MAX; 4];
        }
        Ok(out)
    })
}

/// The stores of fragment module `m` that a later store overwrites whole
/// before anything reads them, one flag per instruction: Mesa's
/// `nir_lower_vars_to_ssa` and `nir_opt_dead_write_vars` leave them no use
/// before the link, so nothing they read is live and a varying only they
/// read is no varying. Two kinds: a store of an output that a later store
/// of it in `main`'s own node list replaces, no `if`, loop or jump between
/// them (deqp_varyload_tex110: four `gl_FragColor`
/// stores, the last a look-up of `f` alone, the vertex shader storing `f`
/// only; deqp_varyload_cond19's first `gl_FragColor` after an `if`, its
/// `l` and `k` no varyings), and a store of an output's own local (the local an output store
/// loads whole: a `gl_FragColor` the shader reads back) that a later one
/// replaces before any read (nir.rs `overwritten_stores`;
/// deqp_varyload_basic33: `gl_FragColor = ... * vec4(i, h, g, f) * ...;
/// gl_FragColor = vec4(-3.25 * a, ...)`, `a` and `b` its only varyings).
/// Other locals keep every store (the walk reads a local's stores in
/// order: deqp_mixprec3_hp_dot, _hp_vec3_fn).
pub(super) fn overwritten_stores<'s>(m: &ir_mod::Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], MaliError> {
    let out = scratch.alloc_filled(m.instrs.len(), false).map_err(|_| MaliError::OutOfScratch)?;
    /* a store of the body's own list replaced later in that list, no `if`,
     * loop or jump between them */
    let top = m.nodes_of(m.body);
    for (j, n) in top.iter().enumerate() {
        let ir_mod::Node::Instr(id) = *n else { continue };
        let Some(&ir_mod::Op::StoreOutput { slot, .. }) = m.instr(id) else { continue };
        let later = top[j + 1..].iter().map_while(|n| match *n {
            ir_mod::Node::Instr(x) => Some(x),
            _ => None,
        });
        if let Some(o) = out.get_mut(id.0 as usize) {
            *o = later
                .into_iter()
                .any(|x| matches!(m.instr(x), Some(&ir_mod::Op::StoreOutput { slot: s, .. }) if s == slot));
        }
    }
    /* the outputs' own locals */
    let own = |l: ir_mod::LocalId| {
        m.instrs.iter().any(|o| match *o {
            ir_mod::Op::StoreOutput { src, .. } => {
                matches!(m.instrs.get(src.val.0 as usize), Some(&ir_mod::Op::LoadLocal { local, index: None, .. }) if local == l)
            }
            _ => false,
        })
    };
    let locals = scratch.alloc_filled(m.instrs.len(), false).map_err(|_| MaliError::OutOfScratch)?;
    nir::overwritten_stores(m, m.nodes_of(m.body), scratch, locals)?;
    for (i, op) in m.instrs.iter().enumerate() {
        if let ir_mod::Op::StoreLocal { local, .. } = *op {
            out[i] |= locals[i] && own(local);
        }
    }
    Ok(out)
}

/// Whether Mesa 26.2.1 holds the output `d` invariant (glsl.rs, where
/// Mesa's GLSL passes read it too).
pub(crate) use super::glsl::mesa_invariant;

/// The values of module `m` Mesa computes exactly: those an invariant
/// output's store is computed from, through values and locals. An
/// assignment to an invariant variable is exact and keeps NaN
/// (glsl_to_nir.cpp:1899-1902), and every variable such an assignment
/// reads becomes invariant itself (propagate_invariance.cpp), so the
/// assignments to it are exact too. An `if` condition is no part of an
/// assignment and makes nothing exact.
fn exact_values<'s>(m: &ir_mod::Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], CompileError> {
    let oom = |_| CompileError::OutOfMemory { which: Which::Scratch, left: 0 };
    let exact = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    let exact_local = scratch.alloc_filled(m.locals.len(), false).map_err(oom)?;
    for (e, op) in exact.iter_mut().zip(m.instrs) {
        *e = matches!(*op, ir_mod::Op::StoreOutput { slot, .. }
            if m.outputs.iter().any(|d| d.slot() == slot && mesa_invariant(d)));
    }
    mark_reads(m, exact, exact_local, |_| false);
    Ok(exact)
}

/// Marks, to a fixed point, what the marked values of module `m` are
/// computed from: the sources of a marked value, and the stores to a local
/// (`local`) that a marked value loads. A marked value that `folded` is
/// true of reads none of its sources.
pub(super) fn mark_reads(
    m: &ir_mod::Module<'_>,
    marked: &mut [bool],
    local: &mut [bool],
    folded: impl Fn(usize) -> bool,
) {
    /* each round walks every instruction once */
    loop {
        let mut grew = false;
        for (i, op) in m.instrs.iter().enumerate() {
            if let ir_mod::Op::StoreLocal { local: l, .. } = *op {
                if marked.get(i) == Some(&false) && local.get(l.0 as usize) == Some(&true) {
                    marked[i] = true;
                    grew = true;
                }
            }
            if marked.get(i) != Some(&true) {
                continue;
            }
            if let ir_mod::Op::LoadLocal { local: l, .. } = *op {
                if let Some(l) = local.get_mut(l.0 as usize).filter(|l| !**l) {
                    *l = true;
                    grew = true;
                }
            }
            if folded(i) {
                continue;
            }
            op.for_each_src(|s| {
                if let Some(d) = marked.get_mut(s.val.0 as usize).filter(|d| !**d) {
                    *d = true;
                    grew = true;
                }
            });
        }
        if !grew {
            break;
        }
    }
}

/// Value `v` of fragment module `m` is a product Mesa folds to zero before
/// its link when it is not exact, so it reads neither operand there: a
/// float product with a constant operand that is `+0.0` in every lane or
/// `-0.0` in every lane (nir_opt_algebraic.py:277-278, `fmul(nsz,nnan)`
/// with `0.0` and with `-0.0`; uniarray_c's `c.y * 0.0`,
/// negmul_mediump_zero's `a2 * -0.0`). A constant of both signs matches
/// neither rule: the product reads its other operand at link, and the back
/// end folds its lanes later (route_zero_mixed_pairs). An exact product
/// keeps NaN, which `nnan` excludes (route_zero_invariant).
fn zero_product(m: &ir_mod::Module<'_>, v: ir_mod::ValueId) -> bool {
    let Some(&ir_mod::Op::Alu(ir_mod::AluOp::Fmul, [a, b, ..])) = m.instrs.get(v.0 as usize) else {
        return false;
    };
    let comps = m.comps_of(v).min(4) as usize;
    zero_sign(m, a, comps).is_some() || zero_sign(m, b, comps).is_some()
}

/// The sign bit of the constant zero that every one of the first `comps`
/// lanes `s` reads in module `m`, `None` when a lane is no constant zero or
/// two lanes differ in sign: a constant, or its negation (`-0.0` is the
/// front end's `fneg(0.0)`).
fn zero_sign(m: &ir_mod::Module<'_>, s: ir_mod::Src, comps: usize) -> Option<bool> {
    match m.instrs.get(s.val.0 as usize) {
        Some(ir_mod::Op::ConstF32(c)) => {
            let lane = |k: &u8| c.get(usize::from(*k)).copied();
            let first = s.swizzle.first().and_then(lane).filter(|b| b & 0x7fff_ffff == 0)?;
            s.swizzle.get(..comps)?.iter().all(|k| lane(k) == Some(first)).then_some(first != 0)
        }
        Some(&ir_mod::Op::Alu(ir_mod::AluOp::Fneg, [n, ..])) => {
            let swizzle = s.swizzle.map(|k| n.swizzle.get(usize::from(k)).copied().unwrap_or(k));
            zero_sign(m, ir_mod::Src { val: n.val, swizzle }, comps).map(|neg| !neg)
        }
        _ => None,
    }
}

/// `pr`, a fragment record's reads and moved expressions at fragment shader
/// `fs_glsl`'s varying locations, at vertex shader `vs_glsl`'s, each
/// varying paired by name as Mesa's link pairs them: the locations are each
/// stage's declaration order, so a pair that declares its varyings in
/// another order numbers them otherwise (case 19's tex pair: `Tint` is
/// fragment location 0 and vertex location 1, docs/notes/
/// mali-partial-varyings.md). The fragment shader's own inputs name the
/// locations (a moved expression may read one its record does not list).
/// None when a varying read is no vertex output of its name: the link
/// refuses the pair (not written by the vertex shader), there is no vertex
/// shader to build for it.
pub fn reads_at_vertex_locations(
    pr: &ProgramReads,
    fs_glsl: &[u8],
    vs_glsl: &[u8],
    scratch: &Arena<'_>,
) -> Result<Option<ProgramReads>, CompileError> {
    let f = lower_source(SHC_STAGE_FRAGMENT, fs_glsl, &[], scratch)?;
    let v = lower_source(SHC_STAGE_VERTEX, vs_glsl, &[], scratch)?;
    let at_vertex = |loc: u8| {
        let (name, _) = varying_decl(f.module.inputs, |io| io.location == loc)?;
        varying_decl(v.module.outputs, |io| io.name == name).map(|(_, l)| l)
    };
    let mut out = *pr;
    for r in &mut out.reads[..out.n] {
        let Some(loc) = at_vertex(r.0) else { return Ok(None) };
        r.0 = loc;
    }
    let mut mv = [motion::Moved::NONE; motion::MAX_MOVED];
    let n = motion::decode(pr.moved(), &mut mv).map_err(refused)?;
    for m in &mut mv[..n] {
        let Some(loc) = at_vertex(m.location) else { return Ok(None) };
        m.location = loc;
        for node in &mut m.nodes[..m.n as usize] {
            if let motion::Node::Lane { location, .. } = node {
                let Some(loc) = at_vertex(*location) else { return Ok(None) };
                *location = loc;
            }
        }
    }
    out.nmoved = motion::encode(&mv[..n], &mut out.moved).map_err(refused)?;
    Ok(Some(out))
}

/// The varying locations of the fragment shader `m` that are a matrix's
/// columns, one bit each ([`nir_fs::convert_inputs16`]).
fn matrix_inputs(m: &ir_mod::Module<'_>) -> u32 {
    m.inputs
        .iter()
        .filter(|d| d.kind == ir_mod::IoKind::Varying && glsl::columns(d.gl_type) > 1)
        .flat_map(|d| (0..glsl::columns(d.gl_type)).map(move |c| u32::from(d.location) + u32::from(c)))
        .fold(0, |b, l| b | 1u32.checked_shl(l).unwrap_or(0))
}

/// A vertex shader at the attribute locations the link chose (`map`,
/// gl/program.rs `attrib_layout`), for a program whose fragment shader
/// reads `reads` (location and component mask) with the moved expressions
/// `moved` ([`compile_vs_for_reads`]), or storing every output it writes
/// when `reads` is None (and `moved` empty).
///
/// Each attribute's loads, declaration and reflection row move to the map's
/// location (`powervr::abi::with_attrib_map`, the GC7000's and the V3D's
/// step): two names bound to one location (Mesa allows the alias for a
/// vertex input, `M:compiler/glsl/gl_nir_link_varyings.c:1224-1275`) load
/// one location, so they read one attribute record, numbered among the
/// read locations as any other ([`nir::Nir::attribute_record`]). That is Mesa's input: the state
/// tracker compiles the vertex program at link with the assigned
/// locations, a variable's location is its attribute's
/// (`M:compiler/glsl/gl_nir_linker.c:4108`), the inputs are numbered over
/// `inputs_read` (`M:mesa/state_tracker/st_program.c:397, 423-424`), and
/// one LD_ATTR_IMM a location serves both names (dEQP-GLES2
/// attribute_location.bind_aliasing.cond_*: `a_0` and `a_1` at location 1
/// are one `index:0x0` load, tools/mali/testdata/deqp_misc3_bind_*). The
/// record's rows are at the map's locations, one a location ([`record`]).
pub fn compile_vs_mapped_blocks<'s>(
    glsl: &[u8],
    map: &crate::shaderc::ShcAttribMap,
    reads: Option<&[(u8, u8)]>,
    moved: &[u8],
    scratch: &'s Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    /* an arch-7 Mali: the reflection at the map's locations; the program
     * is compiled at the link (`arch7_mapped_record`) */
    #[cfg(any(feature = "host-test", mali_snir))]
    if crate::shaderc::online::mali_codegen::arch7_gpu().is_some() {
        if reads.is_some() || !moved.is_empty() {
            return Err(refused(MaliError::Arch7Variant));
        }
        return arch7_mapped_record(glsl, map, scratch, keep);
    }
    let l = lower_source(SHC_STAGE_VERTEX, glsl, &[], scratch)?;
    /* the source's declarations, before the map moves and drops rows */
    let declared = l.reflection.attribs;
    let module = scratch.alloc_copy(core::slice::from_ref(&l.module)).map_err(|_| refused(MaliError::OutOfScratch))?;
    let (m, rows) = super::powervr::abi::with_attrib_map(scratch, &module[0], l.reflection.attribs, map)
        .map_err(|e| CompileError::BackEnd(super::codegen::BackEndError::Attrib(e)))?;
    let l =
        super::lower::Lowered { module: *m, reflection: super::reflect::Reflection { attribs: rows, ..l.reflection } };
    let src = core::str::from_utf8(glsl).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let src = scratch.alloc_str(src).map_err(|_| refused(MaliError::OutOfScratch))?;
    let decls = super::reflect::interface(scratch, super::sema::Stage::Vertex, src)
        .map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let mut mv = [motion::Moved::NONE; motion::MAX_MOVED];
    let n = motion::decode(moved, &mut mv).map_err(refused)?;
    let sc = compile_module_for(&l.module, decls.uniforms, reads, &mv[..n], scratch).map_err(refused)?;
    let (sh, names) = record(SHC_STAGE_VERTEX, &l, true, &sc, scratch, keep)?;
    let blocks = Blocks::of(&l.reflection).named(names).declared_as(declared);
    Ok((sh, blocks))
}

/* the test modules last: clippy's items_after_test_module (a newer clippy
 * than the gate host's flagged them at the top of the file) */
#[cfg(test)]
mod cflow2_tests;
#[cfg(test)]
mod fs_transc_tests;
#[cfg(test)]
mod mixprec_tests;
#[cfg(test)]
mod tests;
/// The expect.json reader the tests share (the triangle sample's test too),
/// and the tests' linked route.
#[cfg(test)]
pub(crate) mod tests_ref {
    pub fn region_words(json: &str, name: &str) -> Vec<u64> {
        super::tests::region(json, name).expect("the region").words
    }
    /// The one linked route of the tests (the back end's entry points in
    /// the GL core's order), for the back end's own tests.
    pub(crate) use super::tests::link_records;
}
