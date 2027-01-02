// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2016 Broadcom
// Derived from Mesa 26.2.1 src/broadcom/ (qpu/, compiler/) (MIT).
// The upstream part stays under its licence (LICENSES/MIT.txt); our
// changes are Apache-2.0. See NOTICE.
//! The whole V3D path for one GL program: two IR modules in, three QPU
//! programs out (the fragment shader, the vertex shader and the coordinate
//! shader the binner runs), each with exactly the prog_data the driver's
//! shader record takes (`struct v3d_fs_prog` / `v3d_vs_prog`,
//! `driver/src/v3d/v3d_frame.h`) and its uniform stream.
//!
//! A program, not a stage (`docs/online-shaderc/v3d-backend.md`): the
//! fragment shader is prepared first, its inputs decide which varyings the
//! vertex shader writes and in what order, and the coordinate shader is the
//! vertex shader with none of them.
//!
//! prepare -> select -> allocate -> schedule -> encode -> verify, for each of
//! the three. Every program that comes back has been encoded (the encoder
//! decodes each word again and refuses one that reads back as anything else)
//! and has passed [`super::verify`]. Anything the chain does not build yet is
//! refused by name ([`V3dError::NotYet`]), never emitted wrong.

use super::alloc::{allocate_from, rf_end, AllocError, Allocation, Rule, ACCS, RF_FIRST, RF_FIRST_NO_PAYLOAD};
use super::encode::{encode_program, ProgramEncodeError};
use super::isa::{AddOp, Instr, MulOp};
use super::prepare::{fragment_inputs, prepare_fragment_keyed, prepare_vertex_with, PrepError, SOp};
use super::sched::{schedule, SchedError};
use super::select::{
    is_sfu, select_fragment_ordered, select_vertex_keyed, Dst, FlagOp, Operand, Pressure, SelectError, Selected,
    Uniform, VOp,
};
use super::verify::{branches_are_structured, registers_fit_threads, verify, VerifyError};
use crate::shaderc::online::arena::{AVec, Arena, ArenaError};
use crate::shaderc::online::ir::{self, IoKind};
use crate::shaderc::online::powervr::unroll::Trip;

/// The primitive the fragment shader is compiled for (Mesa keys the FS by it:
/// points and lines read their coordinate as implicit varyings).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Prim {
    Triangles,
    Lines,
    Points,
}

/// What the program is compiled for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Target {
    /// The VPM in bytes (`IDENT1.VPM_SIZE * 8192`); it sizes
    /// `vcm_cache_size`. The Raspberry Pi 4 reports 65536 (CTL_IDENT1
    /// 0x81001422 under Linux, 2026-09-24); v3d_shc assumes 16384 unless told.
    pub vpm_size: u32,
}

/// Why a program was not compiled. One variant per stage of the chain.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum V3dError {
    /// An IR construct, GL feature or variant this cut does not compile, by
    /// name.
    NotYet(&'static str),
    Prepare(PrepError),
    /// A varying the fragment shader reads that the vertex shader does not
    /// declare. The GL link step reports this first; the chain refuses
    /// rather than inventing a value.
    VaryingWithoutVertexOutput,
    Select(SelectError),
    Alloc(AllocError),
    Sched(SchedError),
    Encode(ProgramEncodeError),
    Verify(VerifyError),
    /// The VPM cannot hold two batches of the vertex outputs
    /// (v3d_vs_set_prog_data asserts `vpm_output_batches >= 2`, vir.c:936).
    VpmTooSmall,
    /// The fragment shader reads more than [`MAX_FS_INPUTS`] scalar inputs,
    /// the most the hardware interpolates.
    TooManyFragmentInputs,
    OutOfScratch,
}

impl From<ArenaError> for V3dError {
    fn from(_: ArenaError) -> Self {
        V3dError::OutOfScratch
    }
}
impl From<PrepError> for V3dError {
    fn from(e: PrepError) -> Self {
        match e {
            PrepError::NotYet(what) => V3dError::NotYet(what),
            e => V3dError::Prepare(e),
        }
    }
}
impl From<SelectError> for V3dError {
    fn from(e: SelectError) -> Self {
        V3dError::Select(e)
    }
}
impl From<AllocError> for V3dError {
    fn from(e: AllocError) -> Self {
        match e {
            /* A named gap, not a defect: [`build`] has already retried at
             * 2 threads, as Mesa does; Mesa's later strategies spill
             * (vir.c strategies[]), which this back end does not yet. */
            AllocError::DoesNotFit => V3dError::NotYet(DOES_NOT_FIT),
            e => V3dError::Alloc(e),
        }
    }
}
impl From<SchedError> for V3dError {
    fn from(e: SchedError) -> Self {
        V3dError::Sched(e)
    }
}

/// One compiled QPU program.
#[derive(Clone, Copy, Debug)]
pub struct Code<'a> {
    pub words: &'a [u64],
    /// The instructions the words encode.
    pub instrs: &'a [Instr],
    /// The uniform stream, `(contents, data)` with Mesa's quniform_contents.
    pub uniforms: &'a [Uniform],
    /// Every counted loop's back edge (branch, target instruction).
    pub back_edges: &'a [(u32, u32)],
    /// Every uniform branch's forward branch (branch, target instruction).
    pub fwd_branches: &'a [(u32, u32)],
    /// Operations sched.rs hoist moved into an earlier word, and those its
    /// 32-word window stopped short of an earlier legal word (Scheduled).
    pub hoists: u32,
    pub window_cuts: u32,
}

/// The fragment shader and the fields of `struct v3d_fs_prog`.
#[derive(Clone, Copy, Debug)]
pub struct FsProg<'a> {
    pub code: Code<'a>,
    pub threads: u32,
    pub single_seg: bool,
    pub num_inputs: u32,
    /// Per input, in `ldvary` order: (VARYING_SLOT_VAR0 + the FS location,
    /// component), as Mesa's `input_slots` prints.
    pub input_slots: &'a [(u8, u8)],
    pub flat_shade_flags: u32,
    pub noperspective_flags: u32,
    pub centroid_flags: u32,
    /// Inputs 32..63 of the three: bit i is input 32 + i.
    pub flat_shade_flags_hi: u32,
    pub noperspective_flags_hi: u32,
    pub centroid_flags_hi: u32,
    /// The shader writes Z to the TLB (prog_data `writes_z`): the pass-
    /// through Z (a discard, no colour write, a read of gl_FragCoord.z) or
    /// its own `gl_FragDepth` (select.rs `TLB_Z_PER_PIXEL`).
    pub writes_z: bool,
    /// Early Z/stencil tests are off (prog_data `disable_ez`): a discard,
    /// no colour write, or a `gl_FragDepth` write.
    pub disable_ez: bool,
    pub uses_center_w: bool,
    pub lock_scoreboard_on_first_thrsw: bool,
    pub uses_implicit_point_line_varyings: bool,
    pub uses_pid: bool,
    /// Bit n: the program writes colour to render target n (prepare's
    /// rt_mask; the backend checks it against the draw's attachments).
    pub rt_mask: u8,
    /// The compile's render-target key ([`compile_program_rt`]): bit n,
    /// render target n's float output is written as 32-bit words. The
    /// backend draws the program only to targets of the classes it was
    /// keyed for.
    pub rt_f32: u8,
    pub force_per_sample_msaa: bool,
    pub tmu_dirty_rcl: bool,
    /// The shader can discard (prog_data `uses_discard`). Such a shader always
    /// runs with late tests and writes the pass-through Z (`writes_z` and
    /// `disable_ez`; select.rs select_fragment): Mesa's output for a draw
    /// that writes depth or stencil (`can_earlyz_with_discard` false).
    pub uses_discard: bool,
    /// The shader ANDs a coverage mask into the multisample flags at its
    /// end (the alpha-to-coverage key, [`compile_program_rts`]'s `a2c`):
    /// it runs with late tests and writes the pass-through Z, as Mesa's
    /// does (nir_to_vir.c:2067-2078: no early-tests promotion).
    pub writes_sample_mask: bool,
}

/// A vertex or coordinate shader and the fields of `struct v3d_vs_prog`.
#[derive(Clone, Copy, Debug)]
pub struct VsProg<'a> {
    pub code: Code<'a>,
    pub threads: u32,
    pub single_seg: bool,
    /// In sectors of 8 rows (vir.c:905-920).
    pub vpm_input_size: u32,
    pub vpm_output_size: u32,
    pub separate_segments: bool,
    pub vcm_cache_size: u32,
    pub uses_vid: bool,
    pub uses_iid: bool,
    pub uses_biid: bool,
    pub writes_psiz: bool,
    pub vattr_sizes: [u8; 16],
    pub tmu_dirty_rcl: bool,
}

/// A compiled GL program.
#[derive(Clone, Copy, Debug)]
pub struct V3dProgram<'a> {
    pub fs: FsProg<'a>,
    pub vs: VsProg<'a>,
    pub cs: VsProg<'a>,
    /// One entry per vertex attribute LOCATION, ascending: (location, the
    /// attribute record it is fetched through), `None` when the vertex
    /// shader does not read it. A `matN` attribute declared at location `L`
    /// takes the N locations `L..L+N`, one column each (ES 2.0 section
    /// 2.10.4), and each column has its own entry and its own record, as
    /// Mesa's `vattr_sizes` has one per column.
    pub attributes: &'a [(u8, Option<u8>)],
}

/// How many attribute locations a declaration of `gl_type` takes: one per
/// column of a matrix, square or ES 3.00's non-square `matCxR` (C, as
/// GLSL's front end lowers a matrix input to a vec per column, Mesa's
/// `nir_lower_io` slots one per column), one otherwise.
pub fn attribute_locations(gl_type: u16) -> u8 {
    crate::shaderc::online::powervr::abi::matrix_columns(gl_type).unwrap_or(1)
}

/// `VARYING_SLOT_VAR0` (compiler/shader_enums.h): Mesa's slot number of the
/// first generic varying.
pub const VARYING_SLOT_VAR0: u8 = 32;
/// The scalar fragment shader inputs the hardware takes (Mesa
/// `V3D_MAX_FS_INPUTS`, v3d_limits.h): 16 vec4 varyings.
pub const MAX_FS_INPUTS: usize = 64;

/// `m` with its loops expanded where the unroller can (`None` from it: no
/// loop, `m` as it is). Its refusals are named gaps, not verdicts on the
/// shader.
fn unrolled<'a>(m: &'a ir::Module<'a>, a: &'a Arena<'a>) -> Result<(&'a ir::Module<'a>, &'a [Trip]), V3dError> {
    use crate::shaderc::online::powervr::unroll::{unroll, UnrollError};
    match unroll(m, a) {
        Ok(Some(u)) => Ok((u.module, u.trips)),
        Ok(None) => Ok((m, &[])),
        Err(UnrollError::OutOfScratch) => Err(V3dError::OutOfScratch),
        Err(e) => Err(V3dError::NotYet(e.message())),
    }
}

/// The refusal of a program whose values do not fit 2 threads' registers.
const DOES_NOT_FIT: &str = "more live values than 2 threads have registers (no spilling yet)";

/// The selection levels the chain tries, in order, while a program does not
/// fit 2 threads' registers (select.rs [`Pressure`]): Mesa's layout; then
/// each attribute read where it is first needed, which sixteen vec4
/// attributes summed into one need (dEQP attribute_location
/// bind_max_attributes: 64 values live at once otherwise); then every
/// constant loaded again at each read, which a 40-element array of
/// constants read at a run-time index needs (dEQP indexing.tmp_array
/// *_const_write_*: some 50 constants live at once otherwise); then each
/// look-up with its own thread switch, as queued results are live longer
/// (Mesa's "disable TMU pipelining" strategy, vir.c:2197).
const PRESSURES: [Pressure; 4] = [Pressure::None, Pressure::LazyAttributes, Pressure::Remat, Pressure::Serial];

/// A vertex or coordinate shader starts in its last thread section unless
/// it switches threads (Mesa's `c->prog_data->single_seg = !c->last_thrsw`;
/// its non-fragment stages have a THRSW only with a TMU access).
fn starts_in_last_section(sel: &Selected<'_>) -> bool {
    !sel.ops.contains(&VOp::Thrsw)
}

/// Select and build at each of [`PRESSURES`] until the program fits.
fn under_pressure<'a>(
    stages: &[Pressure],
    select: impl Fn(Pressure) -> Result<Selected<'a>, SelectError>,
    single_seg: bool,
    a: &Arena<'a>,
) -> Result<(Selected<'a>, (Code<'a>, u32)), V3dError> {
    let mark = a.used();
    for &pr in stages {
        let mut sel = select(pr)?;
        /* the selection's own tables go back: only its list is read */
        // SAFETY: `sel.ops` is all the selection made that is read again.
        sel.ops = unsafe { a.keep_only(mark, sel.ops) };
        match build(&sel, single_seg && starts_in_last_section(&sel), a) {
            Err(V3dError::NotYet(w)) if w == DOES_NOT_FIT => {
                /* this level's selection and its walks are dropped: the
                 * next level selects again from the prepared program,
                 * which is below `mark` */
                // SAFETY: nothing made at this level is read again.
                unsafe { a.reset_to(mark) };
                continue;
            }
            r => return Ok((sel, r?)),
        }
    }
    Err(V3dError::NotYet(DOES_NOT_FIT))
}

/// A vertex or coordinate shader all the way to its words; `key` is the
/// vertex key (its `ret32` and `fixed_depth`, [`select_vertex_keyed`]).
fn vertex<'a>(
    p: &super::prepare::Prepared<'_>,
    records: &[u8],
    coord: bool,
    key: crate::shaderc::LodKey,
    a: &Arena<'a>,
) -> Result<(Selected<'a>, (Code<'a>, u32)), V3dError> {
    under_pressure(&PRESSURES, |pr| select_vertex_keyed(p, records, coord, key, pr, a), true, a)
}

/// The words a program runs after its last thread switch (the second word of
/// the last pair of THRSWs), the thread end's included; all of them without
/// a pair.
fn tail_words(instrs: &[Instr]) -> usize {
    let switches = |i: &Instr| matches!(i, Instr::Alu(w) if w.sig.thrsw);
    let pair = instrs.windows(2).rposition(|w| switches(&w[0]) && switches(&w[1]));
    instrs.len() - pair.map_or(0, |k| k + 2)
}

/// A fragment shader all the way to its words; `select` takes the pressure
/// and whether the work after the last thread switch that needs none of its
/// results goes before it (select.rs [`select_fragment_ordered`]).
///
/// That order is asked for with the feature `v3d-tail-order` alone. It is
/// kept only when the program built on it has at least as many threads, no
/// more words and fewer words after the last switch than the plain order's;
/// an error of it is not the program's. One build is in the scratch at a
/// time: the plain one is dropped before the other is made, and made again
/// when that one is not kept, so the vertex stages find the scratch they
/// would without the feature.
fn fragment<'a>(
    select: impl Fn(Pressure, bool) -> Result<Selected<'a>, SelectError>,
    a: &Arena<'a>,
) -> Result<(Selected<'a>, (Code<'a>, u32)), V3dError> {
    /* LazyAttributes changes nothing in a fragment shader. */
    const STAGES: [Pressure; 3] = [Pressure::None, Pressure::Remat, Pressure::Serial];
    let mark = a.used();
    let fits = core::cell::Cell::new(Pressure::None);
    let plain = || {
        under_pressure(
            &STAGES,
            |pr| {
                fits.set(pr);
                select(pr, false)
            },
            false,
            a,
        )
    };
    let built = plain()?;
    if !cfg!(feature = "v3d-tail-order") {
        return Ok(built);
    }
    let (sel, (code, threads)) = &built;
    let (words, threads, tail) = (code.words.len(), *threads, tail_words(code.instrs));
    let above = a.used();
    let moved = select(fits.get(), true).is_ok_and(|early| early.ops != sel.ops);
    if !moved {
        // SAFETY: the second selection was only compared; `built` is below.
        unsafe { a.reset_to(above) };
        return Ok(built);
    }
    // SAFETY: of the plain build only the three numbers above are read again.
    unsafe { a.reset_to(mark) };
    if let Ok(early) = under_pressure(&[fits.get()], |pr| select(pr, true), false, a) {
        let (code, t) = &early.1;
        if *t >= threads && code.words.len() <= words && tail_words(code.instrs) < tail {
            return Ok(early);
        }
    }
    // SAFETY: the build that was not kept is read by no one.
    unsafe { a.reset_to(mark) };
    plain()
}

/// A program all the way to its words, and the thread count it runs at: 4
/// when its values fit 4 threads' registers, else 2, whose threads have
/// twice the register file (v3d_nir_to_vir_finish, nir_to_vir.c:5160-5200:
/// 4, then 2, and never 1 without spilling). A look-up of more than 4 TMU
/// writes (a shadow look-up of a cube or a 2D array with a bias or a level:
/// T, R or I, B, DREF, S) runs at 2 as well, as the 16-slot TMU input FIFO
/// is shared by the threads (`select::tmu_input_writes`, Mesa's
/// v3d_vir_emit_tex). Nothing else in the program depends on the count; the
/// shader record's 4-way flag carries it.
///
/// The count, and whether the program fits at all, is [`Rule::PLAIN`]'s
/// answer and nothing else's. The words are the shortest of the packings
/// [`walk`] makes by `Rule::PLAIN` and by [`PAIRING`]: the first of them
/// when several are as short, so a program [`PAIRING`] does not shorten
/// keeps the words it had.
///
/// A vertex or coordinate shader that fits 2 threads but not 4 from rf3 is
/// allocated again at 4 threads from rf0 ([`RF_FIRST_NO_PAYLOAD`]: it has
/// no payload, and Mesa hands it every register-file register). When that
/// fits, its packings by `Rule::PLAIN`, [`PAIRING`] and [`PAIRING_4`] are
/// measured too, and the shortest of them is kept when it is no longer than
/// the 2 threads' code: the 2 threads' code otherwise. So no stage is
/// longer, and a stage that fits 4 threads from rf3 keeps its registers and
/// words. Then, at the thread count and the first register so chosen, the
/// orders made before allocation are measured ([`shortest_before`]) and a
/// shorter one of them kept; they change neither. Every one of these after
/// the plain packing is kept only when it is shorter than the best before
/// it, so none is made once that has [`least_words`]. The 4 threads' plain
/// packing is the exception: as long as the 2 threads' code it is kept, so
/// it is always made. glmark2 terrain's vertex
/// shader (30 values live across its
/// look-up's thread switch, 29 registers from rf3 to rf31): 156 words at 2
/// threads -> 154 at 4, Mesa 26.2.1's count and threads.
fn build<'a>(sel: &Selected<'_>, single_seg: bool, a: &Arena<'a>) -> Result<(Code<'a>, u32), V3dError> {
    let four = super::select::tmu_input_writes(sel.ops) <= 16 / 4;
    let mark = a.used();
    let fits = |threads: u32, rf_first: u8| {
        let r = allocate_from(sel, threads, Rule::PLAIN, rf_first, a).map(|_| ());
        // SAFETY: the allocation is dropped; only whether it fits is kept.
        unsafe { a.reset_to(mark) };
        r
    };
    let (threads, low) = match if four { fits(4, RF_FIRST) } else { Err(AllocError::DoesNotFit) } {
        Ok(()) => (4, false),
        Err(AllocError::DoesNotFit) => {
            fits(2, RF_FIRST)?;
            (2, four && !sel.fragment && fits(4, RF_FIRST_NO_PAYLOAD).is_ok())
        }
        Err(e) => return Err(e.into()),
    };
    let way = Way { single_seg, threads, rf_first: RF_FIRST, rule: Rule::PLAIN, rounds: 0, before: 0, stores: 1 };
    let plain = way;
    /* 0, which leaves nothing out, when the scratch is too small for it, and
     * for a fragment shader: the bound would hold there too, but it counts
     * no thread switch, no TLB write and nothing of the varyings' sequence,
     * and no fragment shader of the corpora came down to it with a packing
     * left to try */
    let least = if sel.fragment { 0 } else { least_words(sel, a).unwrap_or(0) };
    // SAFETY: the bound is a number.
    unsafe { a.reset_to(mark) };
    let (mut way, mut step, mut n) = shortest(sel, plain, &[PAIRING], least, a)?;
    let (mut plain, mut pairings): (Way, &[(Rule, u32)]) = (plain, &[PAIRING]);
    if low {
        let p4 = Way {
            single_seg,
            threads: 4,
            rf_first: RF_FIRST_NO_PAYLOAD,
            rule: Rule::PLAIN,
            rounds: 0,
            before: 0,
            stores: 1,
        };
        /* an error of the 4 threads' walks is not the program's: the 2
         * threads' code stands */
        if let Ok((w4, s4, Some(n4))) = shortest(sel, p4, &[PAIRING, PAIRING_4], least, a) {
            if n.is_none_or(|n| n4 <= n) {
                (way, step, n) = (w4, s4, Some(n4));
                (plain, pairings) = (p4, &[PAIRING, PAIRING_4]);
            }
        }
    }
    /* the thread count and the registers are settled: only now the orders
     * made before allocation, which change neither */
    if let Some(n) = n {
        (way, step) = shortest_before(sel, plain, pairings, (way, step, n), least, a);
    }
    match walk(sel, way, Some(step), a)? {
        Walked::Code(code) => Ok((code, way.threads)),
        Walked::Best(_) => Err(V3dError::OutOfScratch),
    }
}

/// The shortest of the packings [`walk`] makes for `way` (by
/// [`Rule::PLAIN`]) and for the same way by each of `pairings`: the way,
/// its step and its words, the first of them when several are as short
/// (the plain packing before any pairing). No pairing is tried once the best
/// has `least` words ([`least_words`]). The scratch is left as it was.
fn shortest(
    sel: &Selected<'_>,
    way: Way,
    pairings: &[(Rule, u32)],
    least: usize,
    a: &Arena<'_>,
) -> Result<(Way, u32, Option<usize>), V3dError> {
    let mark = a.used();
    let Walked::Best(plain) = walk(sel, way, None, a)? else { return Err(V3dError::OutOfScratch) };
    // SAFETY: a walk that measures returns numbers only.
    unsafe { a.reset_to(mark) };
    let mut best = (way, plain.map_or(0, |(step, _)| step), plain.map(|(_, n)| n));
    for &(rule, rounds) in pairings {
        if !super::order::on() || best.2.is_some_and(|n| !can_win(n, least)) {
            break;
        }
        let paired = Way { rule, rounds, ..way };
        /* an error of this walk (the scratch too small for its rounds, say)
         * is not the program's: the packings before it stand */
        if let Ok(Walked::Best(Some((step, n)))) = walk(sel, paired, None, a) {
            if best.2.is_none_or(|m| n < m) {
                best = (paired, step, Some(n));
            }
        }
        // SAFETY: as above.
        unsafe { a.reset_to(mark) };
    }
    Ok(best)
}

/// `best` (a way, its step and its words), or the first shorter packing
/// that [`walk`] makes for `plain`'s threads and registers by one of
/// `pairings` on an order made before allocation (order.rs
/// `reorder_before`), at each of the thread count's limits ([`BEFORE_4`],
/// [`BEFORE_2`]) and with each of the stage's weights of the outside
/// effects ([`STORES_VERTEX_4`]), while `best` is longer than `least`
/// ([`least_words`]). An error of such a walk (its order does not fit the
/// registers, the scratch is too small) is not the program's: `best`
/// stands. The scratch is left as it was.
fn shortest_before(
    sel: &Selected<'_>,
    plain: Way,
    pairings: &[(Rule, u32)],
    best: (Way, u32, usize),
    least: usize,
    a: &Arena<'_>,
) -> (Way, u32) {
    let mut best = best;
    let registers = rf_end(plain.threads).map_or(0, |end| u32::from(end - plain.rf_first) + u32::from(ACCS));
    let (slack, most_rounds) = if plain.threads == 4 { BEFORE_4 } else { BEFORE_2 };
    let weights = if sel.fragment || plain.threads != 4 { STORES_PLAIN } else { STORES_VERTEX_4 };
    if super::order::on() {
        let mark = a.used();
        for &(rule, rounds) in pairings {
            for limit in slack.iter().filter_map(|&s| registers.checked_sub(s)).filter(|&l| l > 0) {
                for &stores in weights {
                    if !can_win(best.2, least) {
                        return (best.0, best.1);
                    }
                    let way = Way { rule, rounds: rounds.min(most_rounds), before: limit, stores, ..plain };
                    if let Ok(Walked::Best(Some((step, n)))) = walk(sel, way, None, a) {
                        if n < best.2 {
                            best = (way, step, n);
                        }
                    }
                    // SAFETY: a walk that measures returns numbers only.
                    unsafe { a.reset_to(mark) };
                }
            }
        }
    }
    (best.0, best.1)
}

/// Which further packings [`can_win`] lets [`build`] make.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Attempts {
    /// As in every other build.
    Bounded,
    All,
    /// As with a bound one word too long.
    TooFew,
}

#[cfg(test)]
std::thread_local! {
    /// A test's switch (per thread).
    static ATTEMPTS: core::cell::Cell<Attempts> = const { core::cell::Cell::new(Attempts::Bounded) };
    /// The times this thread stopped at the bound.
    static STOPS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

/// Whether a further packing can be shorter than the best so far, of `best`
/// words, `least` being [`least_words`]. One as long is not kept, so at the
/// bound none is worth a walk.
fn can_win(best: usize, least: usize) -> bool {
    #[cfg(test)]
    {
        let can = match ATTEMPTS.with(|c| c.get()) {
            Attempts::Bounded => best > least,
            Attempts::All => true,
            Attempts::TooFew => best > least + 1,
        };
        STOPS.with(|c| c.set(c.get() + usize::from(!can)));
        can
    }
    #[cfg(not(test))]
    {
        best > least
    }
}

/// A number of words no packing of the vertex or coordinate shader `sel` is
/// shorter than, whatever its order and its registers. A packing that has
/// this length is the shortest there is, so no other order of the same
/// operations is worth a walk.
///
/// It holds because it counts only what every packing keeps (sched.rs):
/// - an operation goes in a later word than the values it reads (two later
///   for an SFU result), a conditional move in a later one than the flag
///   push it reads;
/// - the VPM accesses keep their order (order.rs, the outside effects) and
///   each takes the add unit, so each has a later word than the one before;
/// - a word has one add, one mul and one uniform;
/// - three words follow the VPMWT, which no thread-end slot takes.
///
/// A plain move the allocator may make a move to itself, which is dropped,
/// takes no unit and no word. What depends on the registers (read ports, a
/// register's reuse) and what a thread switch or a branch costs is left
/// out: that can only make a packing longer than the bound.
///
/// From the first two and the last, each operation has a least number of
/// words before it (`before`) and after it (`after`). Then, for each unit
/// by itself: word by word, of the operations that may go there the one
/// with the most words after it takes the unit. For operations of one word
/// that order ends the earliest there is (Jackson's rule), so the most of
/// `word + 1 + after` over them is a length no packing is below.
fn least_words(sel: &Selected<'_>, a: &Arena<'_>) -> Result<usize, ArenaError> {
    let ops = sel.ops;
    let moves = |op: &VOp| {
        matches!(op, VOp::Mul { op: MulOp::Mov, dst: Dst::V(_), a: Operand::V(_), b: Operand::None } | VOp::Copy { .. })
    };
    let vpm = |op: &VOp| matches!(op, VOp::Add { op: AddOp::LdvpmvIn | AddOp::Stvpmv | AddOp::Vpmwt, .. });
    let latency = |op: &VOp| match *op {
        VOp::Add { op, .. } if is_sfu(op) => 2,
        _ => u32::from(!moves(op)),
    };
    let written = |op: &VOp| match *op {
        VOp::CondMov { dst, .. } | VOp::Copy { dst, .. } => Some(dst.0 as usize),
        _ => op.def().map(|v| v.0 as usize),
    };
    let reads = |op: &VOp| op.uses().into_iter().filter_map(|o| o.vreg()).map(|v| v.0 as usize);

    /* per value, the first word it can be read in */
    let ready = a.alloc_filled(sel.vregs as usize, 0u32)?;
    let before = a.alloc_filled(ops.len(), 0u32)?;
    let (mut access, mut push) = (0, 0);
    for (b, op) in before.iter_mut().zip(ops) {
        *b = reads(op).map(|v| ready[v]).max().unwrap_or(0);
        if vpm(op) {
            *b = access.max(*b);
            access = *b + 1;
        }
        match op {
            VOp::CondMov { .. } => *b = push.max(*b),
            VOp::Flags { .. } => push = *b + 1,
            _ => {}
        }
        if let Some(v) = written(op) {
            ready[v] = *b + latency(op);
        }
    }
    /* per value, the words from its next reader's on (0: no reader); the
     * same for the next access and the conditional moves of a push */
    let wanted = a.alloc_filled(sel.vregs as usize, 0u32)?;
    let after = a.alloc_filled(ops.len(), 0u32)?;
    let (mut access, mut moved) = (0, 0);
    for (t, op) in after.iter_mut().zip(ops).rev() {
        if let Some(v) = written(op) {
            let from = core::mem::take(&mut wanted[v]);
            if from > 0 {
                *t = from - 1 + latency(op);
            }
        }
        if vpm(op) {
            let end = if matches!(op, VOp::Add { op: AddOp::Vpmwt, .. }) { 3 } else { 0 };
            *t = access.max(end).max(*t);
            access = *t + 1;
        }
        match op {
            VOp::CondMov { .. } => moved = moved.max(*t + 1),
            VOp::Flags { .. } => *t = core::mem::take(&mut moved).max(*t),
            _ => {}
        }
        for v in reads(op) {
            wanted[v] = wanted[v].max(*t + 1);
        }
    }

    let placed = || (0..ops.len()).filter(|&i| !moves(&ops[i]));
    let mut least = placed().map(|i| (before[i] + 1 + after[i]) as usize).max().unwrap_or(0);
    /* per word, the operations that may go there and no earlier (a list
     * through `next`); per `after`, how many wait for the unit */
    let first = a.alloc_filled(least + 1, usize::MAX)?;
    let next = a.alloc_filled(ops.len(), usize::MAX)?;
    let waiting = a.alloc_filled(least + 1, 0u32)?;
    let add = |op: &VOp| matches!(op, VOp::Add { .. } | VOp::Setmsf { .. } | VOp::Flags { unit: FlagOp::Add(_), .. });
    let mul = |op: &VOp| matches!(op, VOp::Mul { .. } | VOp::CondMov { .. } | VOp::Flags { unit: FlagOp::Mul(_), .. });
    let uniform = |op: &VOp| matches!(op, VOp::Ldunif { .. } | VOp::Wrtmuc { .. });
    let units: [&dyn Fn(&VOp) -> bool; 3] = [&add, &mul, &uniform];
    for unit in units {
        first.fill(usize::MAX);
        let mut left = 0;
        for i in placed().filter(|&i| unit(&ops[i])) {
            next[i] = core::mem::replace(&mut first[before[i] as usize], i);
            left += 1;
        }
        let (mut word, mut ready, mut most) = (0, 0, 0);
        while left > 0 {
            let mut i = first.get(word).copied().unwrap_or(usize::MAX);
            while i != usize::MAX {
                waiting[after[i] as usize] += 1;
                most = most.max(after[i] as usize);
                ready += 1;
                i = next[i];
            }
            if ready > 0 {
                while waiting[most] == 0 {
                    most -= 1;
                }
                waiting[most] -= 1;
                least = least.max(word + 1 + most);
                ready -= 1;
                left -= 1;
            }
            word += 1;
        }
    }
    Ok(least)
}

/// The orders made before allocation that [`shortest_before`] tries for a
/// program at 2 threads: their limits, as the registers a thread has (its
/// register file from the first one handed out, and r0..r4) less each of
/// these (53, 51 and 40 values live at once for a fragment shader), and the
/// most rounds of a pairing walked on each (all of them).
///
/// The list order follows the longest path, so on virtual registers, with
/// no edge from a shared physical one, it starts every chain it can; the
/// limit is what keeps a long program within its registers, and the
/// accumulators free for the short values [`PAIRING`] wants there. No one
/// limit is the best: the words do not fall steadily with it, and past
/// some point the order no longer fits. glmark2 terrain's noise fragment
/// shader (2 threads, 66 registers, 1028 words without), by limit, after
/// 3, 2 and 1 rounds (2026-11-30): 55: 1025, 1025, 1025; 53: 982, 982,
/// 1002; 51: 980, 985, 988; 49: 999, 1007, 1007; 47: 989, 994, 1003; 46:
/// 987, 999, 1004; 44: 989, 997, 1007; 42: 997, 999, 1009; 40: 988, 994,
/// 1007; 36: 1007 and 30: 1033 after 3; 60 and more: does not fit. So
/// several limits are tried and the shortest kept, which makes no stage
/// longer by construction; each of the three here brings that shader
/// below 1000 words by itself. Each is one more walk of the program, which
/// is what the compile costs for it, and why only a program at 2 threads
/// (a long one: the corpus has two such stages) is given three.
const BEFORE_2: (&[u32], u32) = (&[13, 15, 26], u32::MAX);

/// The same for a program at 4 threads: one limit (19 values live at once
/// for a fragment shader, 22 for a vertex shader allocated from rf0) and
/// one round, 4 packings beside the 10 of the plain order and [`PAIRING`].
/// Half the registers, and short programs: most of what the order gains is
/// there at once. glmark2 terrain at this limit, 1 round and 3 (2026-11-30):
/// its fragment shader 147 -> 141 and 141 (138 at limit 14 after 3), its
/// coordinate shader 87 -> 79 and 79, its vertex shader 154 -> 150 and 150.
const BEFORE_4: (&[u32], u32) = (&[15], 1);

/// The weight of an edge between two outside effects in the orders made
/// before allocation: a word each, as every other dependency.
const STORES_PLAIN: &[i32] = &[1];

/// The same for a vertex or coordinate shader at 4 threads: a second order
/// beside the plain one, in which such an edge weighs 2. A vertex shader
/// ends in a chain of VPM stores, each on the add unit; by path length
/// alone the chain takes that unit word after word, and the adds the later
/// stores still wait for (a normal's FMAX) come between them and stretch
/// the end. At 2 the values stored last start earlier. Neither order is
/// the better one for every shader, so both are measured. glmark2's corpus
/// (2026-12-30): the second order in place of the first makes 18 stages
/// shorter and 52 longer; beside it, 18 shorter (shading's gouraud vertex
/// shader 61 -> 60, blinn-phong 60 -> 54) and none longer. In the orders
/// made after allocation the weight was worth four words in all, in a
/// fragment shader at most two, and at 2 threads nothing: not a walk more
/// there.
const STORES_VERTEX_4: &[i32] = &[1, 2];

/// The second way to the words ([`build`]), for the pairing of the add and
/// the mul halves. A word has two register-file read ports, and an
/// operation that reads two register-file registers, or one and a small
/// immediate, fills both: no other operation that reads the register file
/// shares its word. [`Rule::PLAIN`] gives the accumulators to the values
/// defined first, which in a long program are the long-lived ones, so most
/// operands come from the register file (glmark2 terrain's noise fragment
/// shader: 925 of 1702 operations read two register-file registers, and
/// 623 of its 1495 words had an empty add half). This rule keeps the
/// accumulators for values read for the last time within 16 operations
/// (Mesa's v3d_ra_favor_accum, vir_register_allocate.c:876-917, whose
/// threshold is 20; 8, 12, 16, 20, 24 and 32 measured on that shader and
/// the 198-program corpus, 16 the least), lets a vertex shader's short
/// uniform load take r5, and allocates again on the list order three times
/// (each round gives the allocator the order the packer will see, so its
/// "last read" is exact again, and the list scheduler the registers of that
/// order; 1, 2, 3 and 5 rounds measured: the noise shader 1110, 1096, 1090,
/// 1076 words). Measured 2026-11-27: noise FS 1495 -> 1090 words (Mesa
/// 1161), terrain VS 172 -> 156 (154), CS 97 -> 87 (92), FS 160 -> 146
/// (153); the corpus 21_329 -> 20_340 words, no stage longer, which the
/// choice in [`build`] makes so by construction.
const PAIRING: (Rule, u32) = (Rule { acc_span: 16, vertex_r5: true }, 3);

/// A second pairing, measured beside [`PAIRING`] only for a vertex or
/// coordinate shader allocated at 4 threads from rf0 ([`build`]): half the
/// register file of 2 threads, where a shorter accumulator span packs
/// tighter. glmark2 terrain's vertex shader at 4 threads from rf0, 3
/// rounds, r5 for its short uniform loads, by span (2026-11-28): 4: 166,
/// 8: 159, 12: 154, 16: 158, 20: 158, 24: 160, 32: 158, 48 and plain
/// accumulators-first: 159 words; without r5 at span 12: 157 or more.
const PAIRING_4: (Rule, u32) = (Rule { acc_span: 12, vertex_r5: true }, 3);

/// One way to the words: the allocator's rule and how many times the
/// program is allocated again on its list order.
#[derive(Clone, Copy)]
struct Way {
    single_seg: bool,
    threads: u32,
    /// The first register-file register handed out (alloc.rs
    /// [`allocate_from`]).
    rf_first: u8,
    rule: Rule,
    rounds: u32,
    /// Not 0: the program is first put in the list order made before
    /// allocation with at most this many values live (order.rs
    /// [`reorder_before`]), and allocated on that.
    before: u32,
    /// What an edge between two outside effects weighs in the list orders
    /// (order.rs `reorder_by`): 1, or [`STORES_VERTEX_4`]'s 2.
    stores: i32,
}

/// What [`walk`] found.
enum Walked<'a> {
    /// The shortest packing as (step, words), the first when several are as
    /// short; `None` when no step gave one.
    Best(Option<(u32, usize)>),
    /// The asked step's code, verified.
    Code(Code<'a>),
}

/// The packings of one [`Way`], as numbered steps: step 0 the selected
/// order (with `way.before`, the order made of it before allocation, in
/// its place from here on) under the first allocation; step 1 its list order (order.rs) under
/// the same allocation; then per round, the last list order under a new
/// allocation made on it, and that allocation's list order. With `only`,
/// that step's code and nothing else packed. Without, each step is packed,
/// measured and forgotten, so the scratch holds one packing at a time, and
/// the shortest is named: under [`Rule::PLAIN`] as the chain always chose
/// it (by length alone, an error an error), under another rule among the
/// packings that verify, an error ending the walk with what it has.
/// `f`'s list, and nothing else `f` left in the scratch: its working
/// tables are given back (Arena::keep_only). Each step of a [`walk`] keeps
/// its order or allocation and no more, so a long program's walk takes a
/// list per step rather than every table of every step (dEQP-GLES3
/// uniform_api.random.83's vertex shader, 8,025 operations, about 4 MB of
/// tables otherwise).
fn kept<'a, T: Copy, E>(a: &Arena<'a>, f: impl FnOnce(&Arena<'a>) -> Result<&'a [T], E>) -> Result<&'a [T], E> {
    let mark = a.used();
    match f(a) {
        // SAFETY: `f`'s other allocations are its own tables, read by no
        // one after it returns.
        Ok(s) => Ok(unsafe { a.keep_only(mark, s) }),
        Err(e) => {
            // SAFETY: a refused pass leaves nothing anyone reads.
            unsafe { a.reset_to(mark) };
            Err(e)
        }
    }
}

/// [`allocate_from`] for `way`, keeping only its registers ([`kept`]).
fn allocated<'a>(sel: &Selected<'_>, way: Way, a: &Arena<'a>) -> Result<Allocation<'a>, AllocError> {
    let mut end = 0;
    let reg = kept(a, |a| {
        allocate_from(sel, way.threads, way.rule, way.rf_first, a).map(|al| {
            end = al.rf_end;
            al.reg
        })
    })?;
    Ok(Allocation { reg, rf_end: end })
}

fn walk<'a>(sel: &Selected<'_>, way: Way, only: Option<u32>, a: &Arena<'a>) -> Result<Walked<'a>, V3dError> {
    let strict = way.rule == Rule::PLAIN;
    let mut best: Option<(u32, usize)> = None;
    let mut cur = *sel;
    if way.before != 0 {
        cur = Selected { ops: kept(a, |a| super::order::reorder_before(sel, way.before, way.stores, a))?, ..*sel };
    }
    let mut al = allocated(&cur, way, a)?;
    let steps = if super::order::on() { 2 + 2 * way.rounds } else { 1 };
    for step in 0..steps {
        let r: Result<(), V3dError> = (|| {
            if step % 2 == 1 {
                cur = Selected { ops: kept(a, |a| super::order::reorder(&cur, &al, way.stores, a))?, ..*sel };
            } else if step > 0 {
                al = allocated(&cur, way, a)?;
            }
            Ok(())
        })();
        match r {
            Ok(()) => {}
            Err(e) if strict || only.is_some() => return Err(e),
            Err(_) => break,
        }
        if only.is_some_and(|k| k != step) {
            continue;
        }
        let mark = a.used();
        let packed = schedule(&cur, &al, a).map_err(V3dError::from).and_then(|s| {
            if only.is_none() && (strict || best.is_some_and(|(_, n)| s.instrs.len() >= n)) {
                return Ok((s.instrs.len(), None));
            }
            let words = a.alloc_filled(s.instrs.len(), 0u64)?;
            encode_program(s.instrs, words).map_err(V3dError::Encode)?;
            verify(s.instrs, way.single_seg).map_err(V3dError::Verify)?;
            registers_fit_threads(s.instrs, way.threads).map_err(V3dError::Verify)?;
            branches_are_structured(s.instrs, s.back_edges, s.fwd_branches).map_err(V3dError::Verify)?;
            let code = Code {
                words,
                instrs: s.instrs,
                uniforms: s.uniforms,
                back_edges: s.back_edges,
                fwd_branches: s.fwd_branches,
                hoists: s.hoists,
                window_cuts: s.window_cuts,
            };
            Ok((s.instrs.len(), Some(code)))
        });
        match packed {
            Ok((_, Some(code))) if only.is_some() => return Ok(Walked::Code(code)),
            Ok((n, _)) => {
                if best.is_none_or(|(_, m)| n < m) {
                    best = Some((step, n));
                }
            }
            Err(e) if strict || only.is_some() => return Err(e),
            Err(_) => {}
        }
        // SAFETY: the packing is dropped; only its length is kept. `cur`
        // and `al` were made before `mark`.
        unsafe { a.reset_to(mark) };
    }
    Ok(Walked::Best(best))
}

/// v3d_vs_set_prog_data's VPM arithmetic (vir.c:896-937): the sizes in
/// sectors with shared input/output segments, and the VCM cache size.
fn vpm_fields(sel: &Selected<'_>, target: Target) -> Result<(u32, u32, u32), V3dError> {
    /* the attribute rows and one per builtin read (vir.c:893-898), and the
     * row the driver loads for attribute 0 when the stage reads an ID and
     * none of attribute 0 (GFXH-1602 in a coordinate shader, or the
     * GFXH-930 dummy record when there is no attribute at all; v3d_job.c).
     * Mesa leaves that row out of the count; counting it can only make the
     * shared segment larger, never smaller than the rows the fetch writes. */
    let driver_row = (sel.uses_vid || sel.uses_iid) && sel.vattr_sizes[0] == 0;
    let input_rows: u32 = sel.vattr_sizes.iter().map(|&x| x as u32).sum::<u32>()
        + u32::from(sel.uses_iid)
        + u32::from(sel.uses_vid)
        + u32::from(driver_row);
    let input = input_rows.div_ceil(8);
    let output = sel.vpm_output_rows.max(1).div_ceil(8).max(input);
    /* 16 channels of 32 bits, 8 rows to a sector */
    let sectors = target.vpm_size / (16 * 4 * 8);
    let batches = (sectors / 2) / output;
    if batches < 2 {
        return Err(V3dError::VpmTooSmall);
    }
    Ok((0, output, (batches - 1).clamp(2, 4)))
}

fn vs_prog<'a>(
    sel: &Selected<'_>,
    (code, threads): (Code<'a>, u32),
    target: Target,
    writes_psiz: bool,
) -> Result<VsProg<'a>, V3dError> {
    let (vpm_input_size, vpm_output_size, vcm_cache_size) = vpm_fields(sel, target)?;
    Ok(VsProg {
        code,
        threads,
        /* 4.x spawns the non-fragment stages in the last thread section
         * (vir_emit_last_thrsw, nir_to_vir.c:5010-5017; vir.c:1041), one
         * with no thread switch of its own. */
        single_seg: starts_in_last_section(sel),
        vpm_input_size,
        vpm_output_size,
        separate_segments: false,
        vcm_cache_size,
        uses_vid: sel.uses_vid,
        uses_iid: sel.uses_iid,
        uses_biid: false,
        writes_psiz,
        vattr_sizes: sel.vattr_sizes,
        tmu_dirty_rcl: false,
    })
}

/// Compile the GL program `vs` + `fs` for `prim` on `target`, with the
/// fragment stage's sampler-state key the compile in progress carries
/// ([`crate::shaderc::compile_lod_key`]) and no vertex key.
pub fn compile_program<'a>(
    vs: &'a ir::Module<'a>,
    fs: &'a ir::Module<'a>,
    prim: Prim,
    target: Target,
    a: &'a Arena<'a>,
) -> Result<V3dProgram<'a>, V3dError> {
    compile_program_keyed(vs, fs, prim, target, crate::shaderc::LodKey::NONE, crate::shaderc::compile_lod_key(), a)
}

/// [`compile_program`] with each stage's [`crate::shaderc::LodKey`]: what a
/// draw's bound samplers ask of the stage's code. The V3D's keys are
/// `cube_noseam` (both stages: the cube look-ups of those bindings are
/// emulated per face, docs/v3d-noseamless-cube.md), `ret32` and
/// `fixed_depth` (both stages: the fragment key's passed to the fragment
/// shader, the vertex key's to the vertex and coordinate shaders). The two
/// keys are these arguments and nothing else: no stage reads the ambient
/// compile key below this entry. The `mag_switch` remap is IR to IR and
/// applied to the vertex module by the caller (`codegen::link_sources`).
pub fn compile_program_keyed<'a>(
    vs: &'a ir::Module<'a>,
    fs: &'a ir::Module<'a>,
    prim: Prim,
    target: Target,
    vs_key: crate::shaderc::LodKey,
    fs_key: crate::shaderc::LodKey,
    a: &'a Arena<'a>,
) -> Result<V3dProgram<'a>, V3dError> {
    compile_program_rt(vs, fs, prim, target, vs_key, fs_key, 0, a)
}

/// [`compile_program_keyed`] with the render-target key `rt_f32`: bit n,
/// render target n is a 32-bit float target (R32F, RG32F, RGBA32F), and
/// the fragment shader writes its float output as 32-bit words
/// (`Prepared::rt_f32`, Mesa's `f32_color_rb`). With 0 the program is
/// [`compile_program_keyed`]'s, word for word.
#[allow(clippy::too_many_arguments)]
pub fn compile_program_rt<'a>(
    vs: &'a ir::Module<'a>,
    fs: &'a ir::Module<'a>,
    prim: Prim,
    target: Target,
    vs_key: crate::shaderc::LodKey,
    fs_key: crate::shaderc::LodKey,
    rt_f32: u8,
    a: &'a Arena<'a>,
) -> Result<V3dProgram<'a>, V3dError> {
    compile_program_rts(vs, fs, prim, target, vs_key, fs_key, rt_f32, 0, false, a)
}

/// [`compile_program_rt`] with the dropped render-target key `rt_drop`:
/// bit n, the draw has no attachment slot for render target n, and the
/// fragment shader leaves that output out, its TLB write and the code only
/// it needed (`prepare_fragment_keyed`, Mesa's `fs_key->cbufs`). With 0 the
/// program is [`compile_program_rt`]'s, word for word.
///
/// `a2c`: the draw is into a 4x target with alpha to coverage on, and the
/// fragment shader ANDs a coverage mask made from render target 0's alpha
/// into the multisample flags (`Prepared::a2c`, Mesa's
/// `fs_key->sample_alpha_to_coverage`). With false the program is the one
/// without the key, word for word.
#[allow(clippy::too_many_arguments)]
pub fn compile_program_rts<'a>(
    vs: &'a ir::Module<'a>,
    fs: &'a ir::Module<'a>,
    prim: Prim,
    target: Target,
    vs_key: crate::shaderc::LodKey,
    fs_key: crate::shaderc::LodKey,
    rt_f32: u8,
    rt_drop: u8,
    a2c: bool,
    a: &'a Arena<'a>,
) -> Result<V3dProgram<'a>, V3dError> {
    match prim {
        Prim::Triangles => {}
        Prim::Lines => return Err(V3dError::NotYet("the lines variant of the fragment shader")),
        Prim::Points => return Err(V3dError::NotYet("the points variant of the fragment shader")),
    }
    /* Loops first, IR to IR (powervr/unroll.rs, used as it is; its doc
     * says what it does): every loop that leaves only by its GLSL ES 1.00
     * Appendix A test is expanded into its iterations. A loop it keeps (one
     * that can leave on data) stays a Node::Loop, which prepare refuses by
     * name until the counted loop exists (docs/online-shaderc/v3d-backend.md,
     * "Control flow, step 2"). */
    let (vs, vs_trips) = unrolled(vs, a)?;
    let (fs, fs_trips) = unrolled(fs, a)?;

    /* The fragment shader, and the order of its inputs. */
    let mut fsp = prepare_fragment_keyed(fs, fs_trips, fs_key.cube_noseam, rt_drop, a)?;
    fsp.rt_f32 = rt_f32 & !rt_drop;
    fsp.a2c = a2c;
    let inputs = fragment_inputs(&fsp, a)?;
    /* Bit i: input i is flat (Mesa emit_fragment_varying: BITSET_SET of
     * flat_shade_flags at the input's index). Inputs 0..31 are in
     * `flat_shade_flags`, 32..63 in `flat_shade_flags_hi`; the job builder
     * writes them in the groups of 24 the packet carries. */
    let mut flat = 0u64;
    /* Bit i: input i is sampled at the centroid (emit_fragment_varying:
     * BITSET_SET of centroid_flags, the W it multiplies by the centroid
     * W). */
    let mut centroid = 0u64;
    /* V3D_MAX_FS_INPUTS: the shader record's count and the flag words stop
     * here; a program past them does not link on this GPU. */
    if inputs.len() > MAX_FS_INPUTS {
        return Err(V3dError::TooManyFragmentInputs);
    }
    for (i, &(loc, _)) in inputs.iter().enumerate() {
        let d = fs
            .inputs
            .iter()
            .find(|d| d.kind == IoKind::Varying && d.location == loc)
            .ok_or(V3dError::VaryingWithoutVertexOutput)?;
        if d.interp == crate::shaderc::online::ir::INTERP_FLAT {
            flat |= 1 << i;
        }
        if d.interp == crate::shaderc::online::ir::INTERP_CENTROID {
            centroid |= 1 << i;
        }
    }

    /* Each input to the vertex shader's varying of the same name. */
    let wanted = a.alloc_filled(inputs.len(), (0u8, 0u8))?;
    for (w, &(loc, comp)) in wanted.iter_mut().zip(inputs) {
        let name = fs
            .inputs
            .iter()
            .find(|d| d.kind == IoKind::Varying && d.location == loc)
            .map(|d| d.name)
            .ok_or(V3dError::VaryingWithoutVertexOutput)?;
        let vs_loc = vs
            .outputs
            .iter()
            .find(|d| d.kind == IoKind::Varying && d.name == name)
            .map(|d| d.location)
            .ok_or(V3dError::VaryingWithoutVertexOutput)?;
        *w = (vs_loc, comp);
    }

    let vsp = prepare_vertex_with(vs, wanted, vs_trips, vs_key.cube_noseam, a)?;

    /* The attribute records: every attribute the vertex shader reads, in
     * ascending location (the coordinate shader reads a subset). */
    let mut records: AVec<'a, u8> = AVec::new();
    for op in vsp.ops {
        if let SOp::Attr { loc, .. } = *op {
            if !records.as_slice().contains(&loc) {
                records.push(a, loc)?;
            }
        }
    }
    records.as_mut_slice().sort_unstable();
    let records = records.into_slice();
    if records.len() > 16 {
        return Err(V3dError::NotYet("more than 16 vertex attributes"));
    }
    let mut attrs: AVec<'a, (u8, Option<u8>)> = AVec::new();
    for d in vs.inputs.iter().filter(|d| d.kind == IoKind::Attribute) {
        for k in 0..attribute_locations(d.gl_type) {
            let loc = d.location + k;
            if attrs.as_slice().iter().any(|e| e.0 == loc) {
                continue;
            }
            let r = records.iter().position(|&l| l == loc).map(|r| r as u8);
            attrs.push(a, (loc, r))?;
        }
    }
    attrs.as_mut_slice().sort_unstable_by_key(|e| e.0);
    /* Every location read has an entry: a record with no location would be
     * fetched from a vertex array the driver cannot name. */
    if records.iter().any(|l| !attrs.as_slice().iter().any(|e| e.0 == *l)) {
        return Err(V3dError::NotYet("an attribute location with no declaration"));
    }

    let (fsel, (fs_code, fs_threads)) =
        fragment(|pr, early| select_fragment_ordered(&fsp, inputs, flat, centroid, fs_key, pr, early, a), a)?;
    /* both with the vertex key (ret32, fixed_depth): the driver loads one set of
     * texture records for the vertex and the coordinate shader */
    let (vsel, vs_code) = vertex(&vsp, records, false, vs_key, a)?;
    /* The coordinate shader is prepared once the vertex shader is built:
     * the vertex shader's walks then run with one prepared program below
     * them, not two (dEQP-GLES3 uniform_api.random.83: 600 KB). Nothing
     * else changes: each is prepared from `vs` alone. */
    let csp = prepare_vertex_with(vs, &[], vs_trips, vs_key.cube_noseam, a)?;
    let (csel, cs_code) = vertex(&csp, records, true, vs_key, a)?;

    let slots = a.alloc_filled(inputs.len(), (0u8, 0u8))?;
    for (s, &(loc, comp)) in slots.iter_mut().zip(inputs) {
        *s = (VARYING_SLOT_VAR0 + loc, comp);
    }
    Ok(V3dProgram {
        fs: FsProg {
            code: fs_code,
            threads: fs_threads,
            /* The fragment shader always has its last-thread-switch pair. */
            single_seg: false,
            num_inputs: inputs.len() as u32,
            input_slots: slots,
            flat_shade_flags: flat as u32,
            noperspective_flags: 0,
            centroid_flags: centroid as u32,
            flat_shade_flags_hi: (flat >> 32) as u32,
            noperspective_flags_hi: 0,
            centroid_flags_hi: (centroid >> 32) as u32,
            /* select.rs select_fragment: a discard, a read of Z, or a
             * gl_FragDepth write */
            writes_z: fsel.writes_z,
            disable_ez: fsel.disable_ez,
            uses_center_w: fsel.uses_center_w,
            lock_scoreboard_on_first_thrsw: false,
            /* select.rs select_fragment: the shader reads gl_PointCoord */
            uses_implicit_point_line_varyings: fsel.implicit_point_varyings,
            uses_pid: false,
            rt_mask: fsp.rt_mask,
            rt_f32,
            /* Mesa flags a shader with no colour write as discarding
             * (nir_to_vir.c:2124-2126): its Z write is its TLB write. */
            uses_discard: fsp.discard.is_some() || fsp.rt_mask == 0,
            /* select.rs select_fragment: the alpha-to-coverage epilogue */
            writes_sample_mask: super::select::a2c_applies(&fsp),
            force_per_sample_msaa: false,
            tmu_dirty_rcl: false,
        },
        vs: vs_prog(&vsel, vs_code, target, vsp.psiz.is_some())?,
        cs: vs_prog(&csel, cs_code, target, csp.psiz.is_some())?,
        attributes: attrs.into_slice(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaderc::online::sema::Stage;
    use crate::shaderc::online::v3d::decode::{decode, same_instr};
    use crate::shaderc::online::v3d::isa::{AddOp, Alu, BranchCond, MulOp, Mux};
    use crate::shaderc::online::v3d::listing::write_instr;
    use crate::shaderc::online::v3d::prepare::prepare_fragment_with;
    use crate::shaderc::online::v3d::select::{
        QUNIFORM_FB_WPOS_Y_OFFSET, QUNIFORM_FB_WPOS_Y_SCALE, TLB_Z_FROM_FEP, TLB_Z_PER_PIXEL,
    };
    use crate::shaderc::online::{lower, store};
    use std::string::String;
    use std::vec::Vec;

    static PASSTHROUGH_VS: &str = include_str!("../../../../tools/shaders/gl_test_es100/passthrough.vert");
    static INTERP_FS: &str = include_str!("../../../../tools/shaders/gl_test_es100/interp_color.frag");
    static COLOR_UV_VS: &str = include_str!("../../../../tools/shaders/gl_test_es100/color_uv.vert");
    static COLOR_UV_FS: &str = include_str!("../../../../tools/shaders/gl_test_es100/color_uv.frag");
    /// A constant colour: `vec4(1.0, 1.0, 0.66, 1.0)`.
    static HELLO_FS: &str = include_str!("../../../../tools/shaders/es100/hello.frag");

    const TARGET: Target = Target { vpm_size: 65536 };

    /* Mesa's code for the same three programs, for reading side by side
     * (never compared word for word: the two compilers differ). Made with
     * tools/v3d/v3d_shc (Mesa 26.2.1's v3d compiler) from the SPIR-V
     * tools/v3d/glsl2v3d.py makes of these ES 1.00 sources:
     *   v3d_shc vs.spv fs.spv --vpm-size 65536
     * (the same words as with the default 16384 for all nine). */
    const MESA_INTERP_FS: &[u64] = &[
        0x3d103186bb800000,
        0x5510b046bbc00000,
        0x551120c305ca9000,
        0x5530600405d2b000,
        0x5420208505c68000,
        0x3c0021860582a000,
        0x3c2031873583e0c4,
        0x3c0031873583e146,
        0x3c003186bb800000,
    ];
    const MESA_INTERP_VS: &[u64] = &[
        0x3c403186bb800000,
        0x3d903186bb800000,
        0x3d906183bc800000,
        0x559082c4bcb810c0,
        0x3d90e185bc802000,
        0x3d912186bc803000,
        0x3d902187bc804000,
        0x3d906188bc800000,
        0x3d90a189bc801000,
        0x3d90e18abc802000,
        0x3c40218cba82e180,
        0x54002100f87bc107,
        0x540030c6bbf802cc,
        0x54002100f8f3020c,
        0x3c003180f6803000,
        0x54402040f8bb9149,
        0x3c003183f6804000,
        0x54003004f5c78300,
        0x3d90a180f8832280,
        0x3c003181f583b000,
        0x3c40318305828000,
        0x3c002180f8822000,
        0x3c402180f880d000,
        0x3c402180f881d000,
        0x3c002180f8835300,
        0x3c003186bb816000,
        0x3c203186bb800000,
        0x3c003186bb800000,
        0x3c003186bb800000,
    ];
    const MESA_INTERP_CS: &[u64] = &[
        0x3c403186bb800000,
        0x3d903186bb800000,
        0x3d906183bc800000,
        0x559081c4bcb810c0,
        0x3d90e185bc802000,
        0x3d912186bc803000,
        0x3c402188ba82e180,
        0x54002000f89f00c4,
        0x54003106bbf801c8,
        0x54002000f8e31108,
        0x3c003181f6804000,
        0x3c002180f8832140,
        0x3c003184f5839000,
        0x3c002180f8833180,
        0x3c003182f6800000,
        0x3c402180f8825000,
        0x3c003180f583a000,
        0x3c002180f8805000,
        0x3c003186bb816000,
        0x3c203186bb800000,
        0x3c003186bb800000,
        0x3c003186bb800000,
    ];
    const MESA_COLOR_UV_FS: &[u64] = &[
        0x3d103186bb800000,
        0x5510f046bbc00000,
        0x5510710205ce9000,
        0x551130c005c6c000,
        0x5510e04305d2b000,
        0x5510e10405ce9000,
        0x5420310105cec000,
        0x54201143052ac000,
        0x54001186bb600000,
        0x3c2031873583e146,
        0x3c0031873583e0c4,
        0x3c003186bb800000,
    ];
    const MESA_COLOR_UV_VS: &[u64] = &[
        0x3c403186bb800000,
        0x3c402183bc805000,
        0x3c402184bc805000,
        0x3c402185bc805000,
        0x3c402186bc805000,
        0x3d902187bc805000,
        0x3d906188bc800000,
        0x3d90a189bc801000,
        0x3d90e18abc802000,
        0x3d91218bbc803000,
        0x3c00218cbc804000,
        0x3c402180f88351c0,
        0x3c00218dba82e180,
        0x54402000f8bb80c8,
        0x54002040f8e3124d,
        0x54402000f8bba10a,
        0x54002080f8e332cd,
        0x544030c1f6b81140,
        0x3d912180f8834300,
        0x3c003180f5839000,
        0x54003081f6cc2340,
        0x3c002180f8804000,
        0x3c4031800582a000,
        0x3c003183f5839000,
        0x3c402180f881d000,
        0x3c402180f8805000,
        0x3c002180f8835340,
        0x3c003186bb816000,
        0x3c203186bb800000,
        0x3c003186bb800000,
        0x3c003186bb800000,
    ];
    const MESA_COLOR_UV_CS: &[u64] = &[
        0x3c403186bb800000,
        0x3d903186bb800000,
        0x3d906183bc800000,
        0x559081c4bcb810c0,
        0x3d90e185bc802000,
        0x3d912186bc803000,
        0x3c402188ba82e180,
        0x54002000f89f00c4,
        0x54003106bbf801c8,
        0x54002000f8e31108,
        0x3c003181f6804000,
        0x3c002180f8832140,
        0x3c003184f5839000,
        0x3c002180f8833180,
        0x3c003182f6800000,
        0x3c402180f8825000,
        0x3c003180f583a000,
        0x3c002180f8805000,
        0x3c003186bb816000,
        0x3c203186bb800000,
        0x3c003186bb800000,
        0x3c003186bb800000,
    ];
    const MESA_HELLO_FS: &[u64] = &[
        0x3c203186bb800000,
        0x3c203186bb800000,
        0x3c003186bb800000,
        0x3d903186bb800000,
        0x3db071c6bbe00000,
        0x3c0031c6bbe40000,
        0x3c003186bb800000,
    ];
    const MESA_HELLO_VS: &[u64] = &[
        0x3c403186bb800000,
        0x3d903186bb800000,
        0x3d906183bc800000,
        0x558160c4bcb810c0,
        0x3d90a187ba82e100,
        0x3c402186bc806140,
        0x55906108bc585180,
        0x54003006bbcc01c0,
        0x54003083f6d001c0,
        0x54003101f53bb200,
        0x5590b0c0f6d021c0,
        0x3d903184f5838000,
        0x3c002180f8808000,
        0x3c0031810581a000,
        0x3c002180f8826140,
        0x3c402180f880d000,
        0x3c002180f88351c0,
        0x3c003186bb816000,
        0x3c203186bb800000,
        0x3c003186bb800000,
        0x3c003186bb800000,
    ];
    const MESA_HELLO_CS: &[u64] = &[
        0x3c403186bb800000,
        0x3d903186bb800000,
        0x3d906183bc800000,
        0x559081c4bcb810c0,
        0x3d90e185bc802000,
        0x3d912186bc803000,
        0x3c402188ba82e180,
        0x54002000f89f00c4,
        0x54003106bbf801c8,
        0x54002000f8e31108,
        0x3c003181f6804000,
        0x3c002180f8832140,
        0x3c003184f5839000,
        0x3c002180f8833180,
        0x3c003182f6800000,
        0x3c402180f8825000,
        0x3c003180f583a000,
        0x3c002180f8805000,
        0x3c003186bb816000,
        0x3c203186bb800000,
        0x3c003186bb800000,
        0x3c003186bb800000,
    ];

    /// Compile `vs` + `fs` and hand the program to `f`.
    fn with_program(vs: &str, fs: &str, prim: Prim, f: impl FnOnce(Result<&V3dProgram<'_>, V3dError>)) {
        store::with_scratch(|a| {
            let vs = a.alloc_str(vs).unwrap();
            let fs = a.alloc_str(fs).unwrap();
            let v = lower::compile_to_ir(a, Stage::Vertex, vs).map_err(|e| e.msg).unwrap();
            let fr = lower::compile_to_ir(a, Stage::Fragment, fs).map_err(|e| e.msg).unwrap();
            match compile_program(&v.module, &fr.module, prim, TARGET, a) {
                Ok(p) => f(Ok(&p)),
                Err(e) => f(Err(e)),
            }
        })
        .expect("scratch");
    }

    fn text(i: &Instr) -> String {
        let mut s = String::new();
        write_instr(&mut s, i).unwrap();
        s
    }

    /// The words decode, and to the instructions the chain meant.
    fn decodes_back(what: &str, c: &Code<'_>) {
        assert_eq!(c.words.len(), c.instrs.len(), "{what}");
        for (n, (w, i)) in c.words.iter().zip(c.instrs).enumerate() {
            let back = decode(*w).unwrap_or_else(|e| panic!("{what} word {n} 0x{w:016x} does not decode: {e:?}"));
            assert!(same_instr(i, &back), "{what} word {n} reads back as something else: {back:?}, meant {i:?}");
        }
    }

    fn side_by_side(what: &str, ours: &Code<'_>, mesa: &[u64]) {
        let theirs: Vec<Instr> = mesa.iter().map(|w| decode(*w).expect("Mesa's word decodes")).collect();
        std::println!("--- {what}: ours {} instructions, Mesa {}", ours.instrs.len(), theirs.len());
        for n in 0..ours.instrs.len().max(theirs.len()) {
            let o = ours.instrs.get(n).map(text).unwrap_or_default();
            let m = theirs.get(n).map(text).unwrap_or_default();
            std::println!("{n:3} {o:<74}| {m}");
        }
        std::print!("    our uniforms:");
        for u in ours.uniforms {
            std::print!(" ({}, 0x{:08x})", u.contents, u.data);
        }
        std::println!();
    }

    /// What every program that comes back must satisfy, whatever it is.
    /// The first TMU access that is not a look-up of a bound texture, as
    /// text; `None` when every one is. A look-up writes only TMUS, TMUT,
    /// TMUB and TMUDREF (its coordinates, bias and a shadow reference) and a
    /// `wrtmuc` per P0/P1 uniform (contents 40/41, which the driver resolves
    /// to that texture's state), so it reads nothing but the texture. A TMUA
    /// write is a read of one word of a uniform array the driver copied
    /// (select.rs SOp::MemLoad, its address clamped inside the copy), and
    /// is allowed only in a stream that asks for such a copy
    /// (QUNIFORM_STORAGE_ADDR). Every other TMU register (TMUD, TMUAU,
    /// TMUC, TMUOFF, TMUHS*) is a general memory access or a form this back
    /// end does not select, and is reported. `uniforms` are the stream's
    /// contents codes.
    fn first_tmu_memory_access(instrs: &[Instr], uniforms: &[(u32, u32)]) -> Option<String> {
        let copied = uniforms.iter().any(|&(c, _)| c == super::super::select::QUNIFORM_STORAGE_ADDR);
        let storage_read = |w: u8| copied && w == super::super::select::WADDR_TMUA;
        let tmu = |magic: bool, w: u8| magic && ((11..=13).contains(&w) || (32..=46).contains(&w)) && !storage_read(w);
        /* a look-up's writes: TMUS, TMUSLOD (a 2D explicit level, every
         * vertex-stage 2D look-up), TMUSCM (a cube) or TMUSF (a texelFetch)
         * retires it; TMUT, TMUR (a cube's r), TMUI (an array look-up's
         * layer), TMUB (bias or level) and TMUDREF (a shadow look-up's
         * reference) */
        let lookup = |w: u8| matches!(w, 33 | 34 | 35 | 36 | 37 | 38 | 40 | 41 | 42);
        for (n, i) in instrs.iter().enumerate() {
            if let Instr::Alu(a) = i {
                for (magic, w) in [(a.add.magic, a.add.waddr), (a.mul.magic, a.mul.waddr)] {
                    if tmu(magic, w) && !lookup(w) {
                        return Some(std::format!("word {n}: {}", text(i)));
                    }
                }
            }
        }
        let wrtmuc = instrs.iter().filter(|i| matches!(i, Instr::Alu(a) if a.sig.wrtmuc)).count();
        /* P0, P1 (their own contents) and a P2 (a constant uniform: a cube's
         * level, a texel offset; select.rs tmu_p2) */
        let is_p2 = super::super::select::is_tmu_p2;
        let configs = uniforms.iter().filter(|&&(c, d)| c == 40 || c == 41 || (c == 0 && is_p2(d))).count();
        (wrtmuc != configs).then(|| std::format!("{wrtmuc} wrtmuc words but {configs} P0/P1/P2 uniforms"))
    }

    /// Per word of `c` that consumes a uniform, in order, the word and its
    /// uniform: ldunif, ldunifrf, wrtmuc, a TLBU write on either unit, and a
    /// branch that moves the stream (`ub`). Asserts that the stream holds
    /// exactly one entry per such word.
    fn uniform_consumers<'c>(what: &str, c: &'c Code<'_>) -> Vec<(&'c Instr, Uniform)> {
        let mut out = Vec::new();
        for i in c.instrs {
            let takes = match i {
                Instr::Alu(a) => {
                    a.sig.ldunif
                        || a.sig.ldunifrf
                        || a.sig.wrtmuc
                        || (a.add.magic && a.add.waddr == 8)
                        || (a.mul.magic && a.mul.waddr == 8)
                }
                Instr::Branch(b) => b.ub,
            };
            if takes {
                let u = *c.uniforms.get(out.len()).unwrap_or_else(|| panic!("{what}: a word with no uniform left"));
                out.push((i, u));
            }
        }
        assert_eq!(out.len(), c.uniforms.len(), "{what}: uniforms nothing consumes");
        out
    }

    /// The TLBU writes of `c` whose specifier is `spec`.
    fn tlbu_writes(what: &str, c: &Code<'_>, spec: u32) -> usize {
        uniform_consumers(what, c)
            .iter()
            .filter(|(i, u)| {
                let tlbu = matches!(i, Instr::Alu(a) if (a.add.magic && a.add.waddr == 8) || (a.mul.magic && a.mul.waddr == 8));
                tlbu && *u == Uniform::constant(spec)
            })
            .count()
    }

    /// The TLBU writes of `c` whose specifier is the pass-through Z.
    fn z_from_fep_writes(what: &str, c: &Code<'_>) -> usize {
        tlbu_writes(what, c, TLB_Z_FROM_FEP)
    }

    /// The TLBU writes of `c` whose specifier is the shader's own depth
    /// (gl_FragDepth).
    fn z_per_pixel_writes(what: &str, c: &Code<'_>) -> usize {
        tlbu_writes(what, c, TLB_Z_PER_PIXEL)
    }

    /// The most TMU writes any one look-up of the scheduled code makes
    /// (`select::tmu_input_writes` on the words: TMUT, TMUR, TMUI, TMUB,
    /// TMUDREF, then the S write that retires it).
    fn tmu_writes_of(instrs: &[Instr]) -> u32 {
        let (mut most, mut run) = (0u32, 0u32);
        for i in instrs {
            let Instr::Alu(a) = i else { continue };
            for (magic, w) in [(a.add.magic, a.add.waddr), (a.mul.magic, a.mul.waddr)] {
                match w {
                    34..=38 if magic => run += 1,
                    33 | 40 | 41 | 42 if magic => {
                        most = most.max(run + 1);
                        run = 0;
                    }
                    _ => {}
                }
            }
        }
        most
    }

    fn check_all(p: &V3dProgram<'_>) {
        for (what, c, seg) in [
            ("fs", &p.fs.code, p.fs.single_seg),
            ("vs", &p.vs.code, p.vs.single_seg),
            ("cs", &p.cs.code, p.cs.single_seg),
        ] {
            decodes_back(what, c);
            assert_eq!(verify(c.instrs, seg), Ok(()), "{what}");
            assert_eq!(branches_are_structured(c.instrs, c.back_edges, c.fwd_branches), Ok(()), "{what}");
            let words: Vec<(u32, u32)> = c.uniforms.iter().map(|u| (u.contents, u.data)).collect();
            assert_eq!(first_tmu_memory_access(c.instrs, &words), None, "{what} reaches memory through the TMU");
        }
        /* 4 threads unless the registers do not fit them, or a look-up
         * writes more than the input FIFO's 16 / 4 slots (`build`), then 2:
         * the fallback is taken exactly when it is needed. */
        for (what, c, threads) in
            [("fs", &p.fs.code, p.fs.threads), ("vs", &p.vs.code, p.vs.threads), ("cs", &p.cs.code, p.cs.threads)]
        {
            assert!(threads == 4 || threads == 2, "{what}: {threads} threads");
            assert_eq!(registers_fit_threads(c.instrs, threads), Ok(()), "{what}");
            let needed = registers_fit_threads(c.instrs, 4).is_err() || tmu_writes_of(c.instrs) > 16 / 4;
            assert_eq!(threads == 2, needed, "{what}: {threads} threads");
        }
        /* The fragment shader always has its last-thread-switch pair; a
         * vertex or coordinate shader starts in its last section exactly when
         * its code has no thread switch (a texture look-up gives it one). */
        assert!(!p.fs.single_seg);
        for (what, c, seg) in [("vs", &p.vs.code, p.vs.single_seg), ("cs", &p.cs.code, p.cs.single_seg)] {
            /* one THRSW signal is the program end (THREND) */
            let thrsw = c.instrs.iter().filter(|i| matches!(i, Instr::Alu(a) if a.sig.thrsw)).count();
            assert_eq!(seg, thrsw == 1, "{what}: single_seg and the code's {thrsw} THRSW signals disagree");
        }
        /* A discarding shader runs with late tests and writes the pass-
         * through Z, once; one that reads Z writes it too; one that writes
         * gl_FragDepth writes its own depth instead, once, with late tests
         * (select.rs select_fragment); no vertex or coordinate shader
         * writes Z. */
        let own_z = z_per_pixel_writes("fs", &p.fs.code);
        assert!(own_z <= 1, "fs depth writes");
        assert_eq!(p.fs.disable_ez, p.fs.uses_discard || own_z == 1, "disable_ez is the discard or the depth write");
        assert!(p.fs.writes_z || !p.fs.uses_discard, "a discard writes Z");
        assert_eq!(z_from_fep_writes("fs", &p.fs.code) + own_z, usize::from(p.fs.writes_z), "fs Z writes");
        for (what, c) in [("vs", &p.vs.code), ("cs", &p.cs.code)] {
            assert_eq!(z_from_fep_writes(what, c) + z_per_pixel_writes(what, c), 0, "{what} Z writes");
        }
    }

    #[test]
    fn passthrough_and_interp_color() {
        with_program(PASSTHROUGH_VS, INTERP_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            /* The fields Mesa reports for the same pair (v3d_shc). */
            assert_eq!(p.fs.num_inputs, 4);
            assert_eq!(p.fs.input_slots, [(32, 0), (32, 1), (32, 2), (32, 3)]);
            assert!(p.fs.uses_center_w);
            assert_eq!(p.fs.code.uniforms, []);
            assert_eq!(p.vs.vattr_sizes[..3], [4, 4, 0]);
            assert_eq!(p.cs.vattr_sizes[..3], [4, 0, 0]);
            assert_eq!((p.vs.vpm_input_size, p.vs.vpm_output_size, p.vs.vcm_cache_size), (0, 1, 4));
            assert_eq!((p.cs.vpm_input_size, p.cs.vpm_output_size, p.cs.vcm_cache_size), (0, 1, 4));
            assert_eq!(p.attributes, [(0, Some(0)), (1, Some(1))]);
            side_by_side("interp_color FS", &p.fs.code, MESA_INTERP_FS);
            side_by_side("passthrough VS", &p.vs.code, MESA_INTERP_VS);
            side_by_side("passthrough CS", &p.cs.code, MESA_INTERP_CS);
        });
    }

    #[test]
    fn color_uv() {
        with_program(COLOR_UV_VS, COLOR_UV_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert_eq!(p.fs.num_inputs, 6);
            assert_eq!(p.fs.input_slots, [(32, 0), (32, 1), (32, 2), (32, 3), (33, 0), (33, 1)]);
            assert!(p.fs.uses_center_w);
            assert_eq!(p.vs.vattr_sizes[..4], [4, 4, 2, 0]);
            assert_eq!(p.cs.vattr_sizes[..4], [4, 0, 0, 0]);
            assert_eq!((p.vs.vpm_output_size, p.vs.vcm_cache_size), (2, 4));
            assert_eq!((p.cs.vpm_output_size, p.cs.vcm_cache_size), (1, 4));
            assert_eq!(p.attributes, [(0, Some(0)), (1, Some(1)), (2, Some(2))]);
            side_by_side("color_uv FS", &p.fs.code, MESA_COLOR_UV_FS);
            side_by_side("color_uv VS", &p.vs.code, MESA_COLOR_UV_VS);
            side_by_side("color_uv CS", &p.cs.code, MESA_COLOR_UV_CS);
        });
    }

    #[test]
    fn constant_colour() {
        with_program(PASSTHROUGH_VS, HELLO_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert_eq!(p.fs.num_inputs, 0);
            assert!(!p.fs.uses_center_w);
            /* a_color feeds only v_color, which this FS does not read. */
            assert_eq!(p.vs.vattr_sizes[..2], [4, 0]);
            assert_eq!(p.attributes, [(0, Some(0)), (1, None)]);
            /* 1.0 is a small immediate; 0.66 is not, and is the one uniform. */
            assert_eq!(p.fs.code.uniforms, [Uniform::constant(0.66f32.to_bits())]);
            side_by_side("hello FS", &p.fs.code, MESA_HELLO_FS);
            side_by_side("passthrough VS (for hello)", &p.vs.code, MESA_HELLO_VS);
            side_by_side("passthrough CS (for hello)", &p.cs.code, MESA_HELLO_CS);
        });
    }

    #[test]
    fn the_uniform_stream_is_the_order_the_words_consume_it() {
        /* One entry per ldunifrf or tlbu, word by word: the driver writes
         * exactly this list, so a word that consumes a uniform without an
         * entry (or an entry nothing consumes) shifts every later one. */
        with_program(COLOR_UV_VS, COLOR_UV_FS, Prim::Triangles, |p| {
            let p = p.unwrap();
            for (what, c) in [("fs", &p.fs.code), ("vs", &p.vs.code), ("cs", &p.cs.code)] {
                let consumers = c
                    .instrs
                    .iter()
                    .filter(|i| match i {
                        Instr::Alu(a) => {
                            a.sig.ldunifrf
                                || a.sig.ldunif
                                || (a.add.magic && a.add.waddr == 8)
                                || (a.mul.magic && a.mul.waddr == 8)
                        }
                        _ => false,
                    })
                    .count();
                assert_eq!(consumers, c.uniforms.len(), "{what}");
                assert!(consumers > 0 || what == "fs", "{what}: a vertex program always reads uniforms");
            }
        });
    }

    #[test]
    fn mesa_programs_pass_the_verifier() {
        /* The verifier's positive control: nine programs of the reference
         * compiler, including our own accumulator rule. */
        for (what, words, seg) in [
            ("interp FS", MESA_INTERP_FS, false),
            ("interp VS", MESA_INTERP_VS, true),
            ("interp CS", MESA_INTERP_CS, true),
            ("color_uv FS", MESA_COLOR_UV_FS, false),
            ("color_uv VS", MESA_COLOR_UV_VS, true),
            ("color_uv CS", MESA_COLOR_UV_CS, true),
            ("hello FS", MESA_HELLO_FS, false),
            ("hello VS", MESA_HELLO_VS, true),
            ("hello CS", MESA_HELLO_CS, true),
        ] {
            let prog: Vec<Instr> = words.iter().map(|w| decode(*w).unwrap()).collect();
            assert_eq!(verify(&prog, seg), Ok(()), "{what}");
        }
    }

    fn alu_mut(p: &mut [Instr], n: usize) -> &mut Alu {
        match &mut p[n] {
            Instr::Alu(a) => a,
            _ => panic!("not an ALU word"),
        }
    }

    #[test]
    fn the_verifier_refuses_each_broken_rule() {
        /* Negative controls: one rule broken per copy of a program that
         * passes, and the rule named must be the one broken. */
        with_program(PASSTHROUGH_VS, INTERP_FS, Prim::Triangles, |p| {
            let p = p.unwrap();
            let good: Vec<Instr> = p.fs.code.instrs.to_vec();
            assert_eq!(verify(&good, false), Ok(()));
            let first_thrsw = good.iter().position(|i| matches!(i, Instr::Alu(a) if a.sig.thrsw)).unwrap();
            let end = good.len() - 3;
            let broke = |f: &dyn Fn(&mut Vec<Instr>)| {
                let mut b = good.clone();
                f(&mut b);
                verify(&b, false).unwrap_err().rule
            };
            assert_eq!(
                broke(&|b| {
                    for i in b.iter_mut() {
                        if let Instr::Alu(a) = i {
                            if a.sig.thrsw && !matches!(a.add.op, AddOp::Nop) {
                                a.sig.thrsw = false;
                            }
                        }
                    }
                    let last = b.len() - 3;
                    alu_mut(b, last).sig.thrsw = false;
                }),
                "No program-end THRSW found"
            );
            assert_eq!(broke(&|b| alu_mut(b, first_thrsw + 2).sig.ldvary = true), "LDVARY during THRSW delay slots");
            assert_eq!(
                broke(&|b| {
                    let a = alu_mut(b, end + 2);
                    a.mul =
                        crate::shaderc::online::v3d::isa::MulAlu { op: MulOp::Fmul, magic: false, waddr: 9, ..a.mul };
                }),
                "RF write after THREND"
            );
            assert_eq!(
                broke(&|b| {
                    let a = alu_mut(b, end);
                    a.mul = crate::shaderc::online::v3d::isa::MulAlu { op: MulOp::Mov, magic: true, waddr: 7, ..a.mul };
                }),
                "Only one of [TMU, SFU, TSY, TLB read, VPM] allowed"
            );
            assert_eq!(
                broke(&|b| {
                    /* The first colour write after the switch reads r0. */
                    let n = b.iter().position(|i| matches!(i, Instr::Alu(a) if a.add.op == AddOp::Vfpack)).unwrap();
                    alu_mut(b, n).add.a.mux = Mux::R0;
                }),
                "accumulator read with no value written in this thread section (ours)"
            );
            assert_eq!(
                broke(&|b| {
                    /* The first word whose mul writes a register gets an
                     * FADD of r0 and rf0 writing that same register: the add
                     * and the mul then both write it in one instruction. */
                    let n = b
                        .iter()
                        .position(|i| matches!(i, Instr::Alu(a) if a.mul.op == MulOp::Fmul && a.add.op == AddOp::Nop))
                        .unwrap();
                    let w = alu_mut(b, n);
                    w.add = crate::shaderc::online::v3d::isa::AddAlu {
                        op: AddOp::Fadd,
                        a: w.mul.a,
                        b: w.mul.b,
                        waddr: w.mul.waddr,
                        magic: w.mul.magic,
                        ..w.add
                    };
                }),
                "two writes to one register in one instruction (ours)"
            );
            assert_eq!(
                broke(&|b| {
                    let t = first_thrsw;
                    alu_mut(b, t + 1).sig.thrsw = false;
                    alu_mut(b, t + 2).sig.thrsw = true;
                }),
                "THRSW too close to another THRSW."
            );
        });
    }

    #[test]
    fn what_this_cut_does_not_compile_is_refused_by_name() {
        let refused = |vs: &str, fs: &str, prim: Prim| -> V3dError {
            let mut out = None;
            with_program(vs, fs, prim, |p| out = Some(p.map(|_| ()).unwrap_err()));
            out.unwrap()
        };
        let fs = |body: &str| std::format!("precision mediump float; varying vec4 v_color; void main() {{ {body} }}");
        /* A counted loop's body may not write an output yet (prepare.rs
         * counted_loop), named. */
        assert_eq!(
            refused(
                PASSTHROUGH_VS,
                &fs("vec4 c = v_color; for (float f = 0.0; f < 2.0; f += 1.0) { if (c.x > 0.5) break; \
                     gl_FragColor = c; c = c * v_color; }"),
                Prim::Triangles
            ),
            V3dError::NotYet("an output written inside a loop that can leave on data")
        );
        /* A loop that can leave on data is a counted loop: one back edge. */
        with_program(
            PASSTHROUGH_VS,
            &fs("vec4 c = v_color; for (float f = 0.0; f < 2.0; f += 1.0) { if (c.x > 0.5) break; c = c * v_color; } \
                 gl_FragColor = c;"),
            Prim::Triangles,
            |p| {
                let p = p.expect("a counted loop");
                check_all(p);
                assert_eq!(p.fs.code.back_edges.len(), 1);
            },
        );
        /* A loop that leaves only by its Appendix A test is expanded
         * (powervr/unroll.rs) and compiles. */
        with_program(
            PASSTHROUGH_VS,
            &fs("vec4 c = v_color; for (int i = 0; i < 3; i++) { c = c * v_color; } gl_FragColor = c;"),
            Prim::Triangles,
            |p| check_all(p.expect("a constant loop is expanded")),
        );
        with_program(
            PASSTHROUGH_VS,
            "precision mediump float; uniform vec4 u; void main() { gl_FragColor = u; }",
            Prim::Triangles,
            |p| {
                let p = p.expect("a plain uniform compiles");
                check_all(p);
                /* QUNIFORM_UNIFORM, data = the dword in the stage's block, in
                 * the order the words consume them. */
                let u: Vec<(u32, u32)> = p.fs.code.uniforms.iter().map(|u| (u.contents, u.data)).collect();
                assert_eq!(u, [(1, 0), (1, 1), (1, 2), (1, 3)]);
            },
        );
        assert_eq!(
            refused(PASSTHROUGH_VS, INTERP_FS, Prim::Points),
            V3dError::NotYet("the points variant of the fragment shader")
        );
        assert_eq!(
            refused(PASSTHROUGH_VS, INTERP_FS, Prim::Lines),
            V3dError::NotYet("the lines variant of the fragment shader")
        );
    }

    /// `p` in v3d_shc's JSON schema, key for key and in its layout (one
    /// line per array: tools/v3d/frame_check.c reads it with a small reader
    /// that expects that), plus `gpu.compiler`, so the driver's tools
    /// (tools/v3d/v3d_prog_header.py, frame_check --triangle) take our code as
    /// they take Mesa's.
    /// `fs_ir` gives the fragment half of `uniform_names`; the vertex half
    /// comes from `vs` with the attributes.
    fn v3d_shc_json(p: &V3dProgram<'_>, vs: &ir::Module<'_>, fs_ir: &ir::Module<'_>) -> String {
        use std::fmt::Write;
        let b = |v: bool| if v { "true" } else { "false" };
        let mut o = String::new();
        let common = |o: &mut String, threads: u32, single_seg: bool, tmu_dirty: bool| {
            write!(
                o,
                "\"threads\": {threads}, \"single_seg\": {}, \"spill_size\": 0, \"tmu_dirty_rcl\": {}, ",
                b(single_seg),
                b(tmu_dirty)
            )
            .unwrap();
        };
        let tail = |o: &mut String, c: &Code<'_>| {
            o.push_str("\n    \"uniforms\": [");
            for (i, u) in c.uniforms.iter().enumerate() {
                write!(
                    o,
                    "{}{{ \"contents\": {}, \"data\": \"0x{:08x}\" }}",
                    if i > 0 { ", " } else { "" },
                    u.contents,
                    u.data
                )
                .unwrap();
            }
            o.push_str("],\n    \"code\": [");
            for (i, w) in c.words.iter().enumerate() {
                write!(o, "{}\"0x{w:016x}\"", if i > 0 { ", " } else { "" }).unwrap();
            }
            o.push_str("] }");
        };
        write!(
            o,
            "{{\n  \"gpu\": {{ \"ver\": 42, \"vpm_size\": {}, \"vpm_size_source\": \"given\", \"prim\": \"triangles\", \
             \"per_vertex_point_size\": false, \"compiler\": \"yakogl-online\" }},\n",
            TARGET.vpm_size
        )
        .unwrap();
        /* v3d_shc prints Mesa's vec4 slot ("slot", "vec4s"); ours is the
         * word our QUNIFORM_UNIFORM names (select.rs), the IR's dword_off,
         * so the record carries "word" and "words" instead, and a reader
         * cannot mistake one for the other. Block members only: a sampler
         * has no word, and this back end selects no texture yet. */
        o.push_str("  \"uniform_names\": [");
        let mut n = 0;
        for (stage, m) in [("vert", vs), ("frag", fs_ir)] {
            for u in m.uniforms {
                assert!(u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK, "{stage} {}: a sampler", u.name);
                write!(
                    o,
                    "{}{{ \"stage\": \"{stage}\", \"name\": \"{}\", \"word\": {}, \"words\": {} }}",
                    if n > 0 { ", " } else { "" },
                    u.name,
                    u.dword_off,
                    u.dwords
                )
                .unwrap();
                n += 1;
            }
        }
        o.push_str("],\n  \"attributes\": [");
        /* v3d_shc: one entry per declaration, one record per column. */
        for (i, d) in vs.inputs.iter().filter(|d| d.kind == IoKind::Attribute).enumerate() {
            let recs: Vec<String> = (0..attribute_locations(d.gl_type))
                .map(|k| {
                    let r = p.attributes.iter().find(|e| e.0 == d.location + k).and_then(|e| e.1);
                    r.map_or(String::from("null"), |r| std::format!("{r}"))
                })
                .collect();
            let sep = if i > 0 { ", " } else { "" };
            write!(
                o,
                "{sep}{{ \"name\": \"{}\", \"location\": {}, \"records\": [{}] }}",
                d.name,
                d.location,
                recs.join(", ")
            )
            .unwrap();
        }
        o.push_str("],\n  \"fs\": { ");
        let f = &p.fs;
        common(&mut o, f.threads, f.single_seg, f.tmu_dirty_rcl);
        write!(o, "\"num_inputs\": {}, \"input_slots\": [", f.num_inputs).unwrap();
        for (i, (slot, comp)) in f.input_slots.iter().enumerate() {
            write!(o, "{}{{ \"slot\": {slot}, \"component\": {comp} }}", if i > 0 { ", " } else { "" }).unwrap();
        }
        write!(
            o,
            "], \"flat_shade_flags\": \"0x{:08x}\", \"noperspective_flags\": \"0x{:08x}\", \"centroid_flags\": \"0x{:08x}\", \
             \"writes_z\": {}, \"disable_ez\": {}, \"uses_center_w\": {}, \"lock_scoreboard_on_first_thrsw\": {}, \
             \"uses_discard\": {}, \"uses_implicit_point_line_varyings\": {}, \"uses_pid\": {}, \"force_per_sample_msaa\": {},",
            f.flat_shade_flags,
            f.noperspective_flags,
            f.centroid_flags,
            b(f.writes_z),
            b(f.disable_ez),
            b(f.uses_center_w),
            b(f.lock_scoreboard_on_first_thrsw),
            b(f.uses_discard),
            b(f.uses_implicit_point_line_varyings),
            b(f.uses_pid),
            b(f.force_per_sample_msaa)
        )
        .unwrap();
        tail(&mut o, &f.code);
        o.push_str(",\n");
        for (name, v, last) in [("vs", &p.vs, false), ("cs", &p.cs, true)] {
            write!(o, "  \"{name}\": {{ ").unwrap();
            common(&mut o, v.threads, v.single_seg, v.tmu_dirty_rcl);
            write!(
                o,
                "\"vpm_input_size\": {}, \"vpm_output_size\": {}, \"separate_segments\": {}, \"vcm_cache_size\": {}, \
                 \"uses_vid\": {}, \"uses_iid\": {}, \"uses_biid\": {}, \"writes_psiz\": {}, \"vattr_sizes\": [",
                v.vpm_input_size,
                v.vpm_output_size,
                b(v.separate_segments),
                v.vcm_cache_size,
                b(v.uses_vid),
                b(v.uses_iid),
                b(v.uses_biid),
                b(v.writes_psiz)
            )
            .unwrap();
            for (i, s) in v.vattr_sizes.iter().enumerate() {
                write!(o, "{}{s}", if i > 0 { ", " } else { "" }).unwrap();
            }
            o.push_str("],");
            tail(&mut o, &v.code);
            o.push_str(if last { "\n" } else { ",\n" });
        }
        o.push_str("}\n");
        o
    }

    /// Where the discard variant of the sample reads our program from.
    const OURS_TRI_DISCARD_JSON: &str = concat!(repo_root!(), "/tools/v3d/tri-shaders/ours_tri_discard.json");
    static TRI_DISCARD_VS: &str = include_str!("../../../../tools/shaders/es100/tri_discard.vert");
    static TRI_DISCARD_FS: &str = include_str!("../../../../tools/shaders/es100/tri_discard.frag");

    /// Where the gl_FragCoord variant of the sample reads our program from.
    const OURS_TRI_FRAGCOORD_JSON: &str = concat!(repo_root!(), "/tools/v3d/tri-shaders/ours_tri_fragcoord.json");
    static TRI_FRAGCOORD_VS: &str = include_str!("../../../../tools/shaders/es100/tri_fragcoord.vert");
    static TRI_FRAGCOORD_FS: &str = include_str!("../../../../tools/shaders/es100/tri_fragcoord.frag");

    /// Where the int variant of the sample reads our program from.
    const OURS_TRI_INT_JSON: &str = concat!(repo_root!(), "/tools/v3d/tri-shaders/ours_tri_int.json");
    static TRI_INT_VS: &str = include_str!("../../../../tools/shaders/es100/tri_int.vert");
    static TRI_INT_FS: &str = include_str!("../../../../tools/shaders/es100/tri_int.frag");

    /// Where the if variant of the sample reads our program from.
    const OURS_TRI_IF_JSON: &str = concat!(repo_root!(), "/tools/v3d/tri-shaders/ours_tri_if.json");
    static TRI_IF_VS: &str = include_str!("../../../../tools/shaders/es100/tri_if.vert");
    static TRI_IF_FS: &str = include_str!("../../../../tools/shaders/es100/tri_if.frag");

    /// Where the uniform variant of the sample reads our program from.
    const OURS_UTRI_JSON: &str = concat!(repo_root!(), "/tools/v3d/tri-shaders/ours_utri.json");

    /// Where the triangle sample reads our program from.
    const OURS_JSON: &str = concat!(repo_root!(), "/tools/v3d/tri-shaders/ours_passthrough_interp_color.json");

    /// `path` holds what this chain compiles `vs` + `fs` to now; with
    /// V3D_WRITE_OURS_JSON set it is rewritten first.
    fn sample_json_is_current(vs: &str, fs: &str, path: &str) {
        let mut json = None;
        store::with_scratch(|a| {
            let vs = a.alloc_str(vs).unwrap();
            let fs = a.alloc_str(fs).unwrap();
            let v = lower::compile_to_ir(a, Stage::Vertex, vs).map_err(|e| e.msg).unwrap();
            let f = lower::compile_to_ir(a, Stage::Fragment, fs).map_err(|e| e.msg).unwrap();
            let p = compile_program(&v.module, &f.module, Prim::Triangles, TARGET, a).unwrap();
            check_all(&p);
            json = Some(v3d_shc_json(&p, &v.module, &f.module));
        })
        .unwrap();
        let json = json.unwrap();
        if std::env::var_os("V3D_WRITE_OURS_JSON").is_some() {
            std::fs::write(path, &json).unwrap();
            std::println!("wrote {path} ({} bytes)", json.len());
        }
        let on_disk = std::fs::read_to_string(path).unwrap_or_default();
        assert!(on_disk == json, "{path} is not this compiler's output; regenerate it (see this test)");
    }

    #[test]
    fn the_triangle_samples_json_is_this_compilers_output() {
        /* The JSON the removed v3d_triangle sample embedded with
         * -DTRI_JSON=<this file>: passthrough + interp_color (the ES 1.00
         * twins in tools/shaders/gl_test_es100, which Mesa's JSON was made
         * from as 450 sources) compiled by this chain for the board's VPM.
         * It must be what the chain produces now, or a board run would test
         * a compiler that no longer exists. Regenerate with
         *   V3D_WRITE_OURS_JSON=1 cargo test --no-default-features \
         *     --features host-test,gpu-v3d,shaderc-online,no-shader-table --lib samples_json
         * (the V3D lib tests' feature set; with gpu-powervr in its place
         * the filter matches no test and nothing is written) */
        sample_json_is_current(PASSTHROUGH_VS, INTERP_FS, OURS_JSON);
    }

    #[test]
    fn the_if_samples_json_is_this_compilers_output() {
        /* v3d_triangle's if variant (-DTRI_IF=ON): es100/tri_if, an if on
         * v_color.r whose arms each write a lane the other does not. The same
         * rule and regeneration as the triangle's. The FS must hold the
         * converted if: one flag push and a conditional move per arm's lane. */
        sample_json_is_current(TRI_IF_VS, TRI_IF_FS, OURS_TRI_IF_JSON);
        with_program(TRI_IF_VS, TRI_IF_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert!(n("fcmp") >= 1 && n("mov.if") >= 2, "{ops:#?}");
        });
    }

    #[test]
    fn the_discard_samples_json_is_this_compilers_output() {
        /* v3d_triangle's discard variant (-DTRI_DISCARD=ON): es100/tri_discard.
         * The same rule and regeneration as the triangle's; the FS must hold
         * one conditional setmsf and report uses_discard. */
        sample_json_is_current(TRI_DISCARD_VS, TRI_DISCARD_FS, OURS_TRI_DISCARD_JSON);
        with_program(TRI_DISCARD_VS, TRI_DISCARD_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            assert_eq!(ops.iter().filter(|o| o.contains("setmsf.if")).count(), 1, "{ops:#?}");
            assert!(p.fs.uses_discard);
        });
    }

    #[test]
    fn the_fragcoord_samples_json_is_this_compilers_output() {
        /* v3d_triangle's gl_FragCoord variant (-DTRI_FRAGCOORD=ON):
         * es100/tri_fragcoord, the window transform visible in the picture.
         * The same rule and regeneration as the triangle's. The FS must read
         * FXCD and FYCD once each and ask for the two transform words. */
        sample_json_is_current(TRI_FRAGCOORD_VS, TRI_FRAGCOORD_FS, OURS_TRI_FRAGCOORD_JSON);
        with_program(TRI_FRAGCOORD_VS, TRI_FRAGCOORD_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!((n("fxcd"), n("fycd")), (1, 1), "{ops:#?}");
            let codes: Vec<u32> = p.fs.code.uniforms.iter().map(|u| u.contents).collect();
            assert!(
                codes.contains(&QUNIFORM_FB_WPOS_Y_SCALE) && codes.contains(&QUNIFORM_FB_WPOS_Y_OFFSET),
                "{codes:?}"
            );
        });
    }

    #[test]
    fn the_int_samples_json_is_this_compilers_output() {
        /* v3d_triangle's int variant (-DTRI_INT=ON): es100/tri_int, the int
         * and bool operations in a picture. The same rule and regeneration as
         * the triangle's. The FS must hold each operation it is there for. */
        sample_json_is_current(TRI_INT_VS, TRI_INT_FS, OURS_TRI_INT_JSON);
        with_program(TRI_INT_VS, TRI_INT_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let n = |s: &str| ops.iter().map(|o| o.matches(s).count()).sum::<usize>();
            for want in ["ftoiz", "multop", "umul24", "neg", "itof", "xor.pushz", "fmov.pushz", "fmov.pushn", "mov.if"]
            {
                assert!(n(want) >= 1, "{want} is missing from the int variant's FS: {ops:#?}");
            }
        });
    }

    #[test]
    fn the_uniform_samples_json_is_this_compilers_output() {
        /* v3d_triangle's uniform variant (-DTRI_UNIFORMS=ON): es100/utri,
         * a uniform in the VS (and so the CS) and two in the FS. The same
         * rule and regeneration as the triangle's. */
        sample_json_is_current(UTRI_VS, UTRI_FS, OURS_UTRI_JSON);
        let json = std::fs::read_to_string(OURS_UTRI_JSON).unwrap();
        /* the words main.c fills, by name: pinned so a layout change is seen */
        for rec in [
            r#"{ "stage": "vert", "name": "u_offset", "word": 0, "words": 4 }"#,
            r#"{ "stage": "frag", "name": "u_scale", "word": 0, "words": 4 }"#,
            r#"{ "stage": "frag", "name": "u_bias", "word": 4, "words": 4 }"#,
        ] {
            assert!(json.contains(rec), "{rec} not in {json}");
        }
    }

    static MATATTR2_VS: &str = include_str!("../../../../tools/shaders/es100/matattr2.vert");

    #[test]
    fn a_matrix_attribute_has_one_entry_and_one_record_per_column() {
        /* v3d-isa's three-way check found `attributes` one entry short for
         * a mat2 at locations 1 and 2 (the driver needs a record for each
         * location). a_pos reads .xy, each a_xf column two lanes. */
        with_program(MATATTR2_VS, INTERP_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert_eq!(p.attributes, [(0, Some(0)), (1, Some(1)), (2, Some(2))]);
            assert_eq!(p.vs.vattr_sizes[..4], [2, 2, 2, 0]);
        });
        store::with_scratch(|a| {
            let vs = a.alloc_str(MATATTR2_VS).unwrap();
            let fs = a.alloc_str(INTERP_FS).unwrap();
            let v = lower::compile_to_ir(a, Stage::Vertex, vs).map_err(|e| e.msg).unwrap();
            let f = lower::compile_to_ir(a, Stage::Fragment, fs).map_err(|e| e.msg).unwrap();
            let p = compile_program(&v.module, &f.module, Prim::Triangles, TARGET, a).unwrap();
            let json = v3d_shc_json(&p, &v.module, &f.module);
            assert!(json.contains(r#"{ "name": "a_xf", "location": 1, "records": [1, 2] }"#), "{json}");
        })
        .unwrap();
    }

    #[test]
    fn a_local_lane_no_store_reached_is_refused_only_when_it_is_used() {
        let fs = |body: &str| std::format!("precision mediump float; varying vec4 v_color; void main() {{ {body} }}");
        /* c.w is never written and never used: nothing to refuse. */
        with_program(
            PASSTHROUGH_VS,
            &fs("vec4 c; c.xyz = v_color.xyz; gl_FragColor = vec4(c.xyz, 1.0);"),
            Prim::Triangles,
            |p| {
                check_all(p.expect("a dead undefined lane compiles"));
            },
        );
        /* c.w reaches gl_FragColor as it is: an output lane the shader never
         * gave a value, which GLSL leaves undefined and which is written as
         * 0 (prepare.rs, the output stores; Mesa stores 0 to a varying
         * nothing wrote). The same shape is how the front end stores a
         * partial output write (`gl_FragColor.xy = ...`, `tt.x = t`). */
        with_program(PASSTHROUGH_VS, &fs("vec4 c; c.xyz = v_color.xyz; gl_FragColor = c;"), Prim::Triangles, |p| {
            check_all(p.expect("an output lane never given a value compiles"));
        });
        /* c.w used in arithmetic: the undefined value feeds a computation,
         * and it is refused by name rather than given a value (a front-end
         * defect that made such a value would otherwise draw silently). */
        with_program(
            PASSTHROUGH_VS,
            &fs("vec4 c; c.xyz = v_color.xyz; gl_FragColor = c * 2.0;"),
            Prim::Triangles,
            |p| {
                assert_eq!(p.map(|_| ()).unwrap_err(), V3dError::NotYet(super::super::prepare::UNDEFINED_READ));
            },
        );
    }

    /// The corpus this chain is measured on: every `real` program pair of
    /// tests/fixtures/v3d_mesa_programs.txt (tools/v3d/sim_fixture.py), the
    /// pairs Mesa's v3d_shc was run on. Paths are under tools/shaders.
    static MESA_PAIRS: &str = include_str!("../../../../tests/fixtures/v3d_mesa_programs.txt");

    /// Pinned: the pairs the chain compiles. Raise it when a step compiles
    /// more; a drop is a regression. A build that reports ES 2.0 refuses the
    /// corpus's GLSL ES 3.00 sources in the front end (pp.rs out_of_scope), so
    /// it compiles fewer pairs, by design; each build has its own pin.
    /* 2026-10-25: the fixture's 242 real pairs, once sim_fixture.py paired
     * the gl_test sources again (128 after the Qt shaders left the tree,
     * #1509; 287 pairs and 163 / 217 compiled before). 2026-11-03: the ES
     * 3.00 build compiles gltest/isamp.frag (texelFetch, TMUSF) too, 193;
     * its NotYet was textureSize of an array sampler (es300/array.frag,
     * es300/vol.frag). 2026-11-07: 198 of 244, with es300/array.frag,
     * texsize.frag and vol.frag (2D-array and 3D look-ups, their
     * textureSize) and the two pairs sim_fixture.py's EXTRA_REAL added for
     * the Mesa pins (es300/cube.vert + texfetch.frag, texoffset.frag); no
     * NotYet is left in the corpus. */
    const COMPILED: usize = if cfg!(feature = "report-es2") { 170 } else { 198 };

    /// The words and uniforms of a program's three stages.
    fn stage_codes(p: &V3dProgram<'_>) -> [(Vec<u64>, Vec<Uniform>); 3] {
        [&p.fs.code, &p.vs.code, &p.cs.code].map(|c| (c.words.to_vec(), c.uniforms.to_vec()))
    }

    /// `f` with the packings made that `attempts` says, and how many times it
    /// stopped at the bound.
    fn with_attempts<R>(attempts: Attempts, f: impl FnOnce() -> R) -> (R, usize) {
        ATTEMPTS.with(|c| c.set(attempts));
        STOPS.with(|c| c.set(0));
        let r = f();
        ATTEMPTS.with(|c| c.set(Attempts::Bounded));
        (r, STOPS.with(|c| c.get()))
    }

    /// Making no further packing once the best has [`least_words`] changes no
    /// word: every pair of the corpus gives the words and the uniforms it
    /// gives with all of them made. A bound one word too long does change
    /// some, so the corpus would show it.
    #[test]
    fn a_packing_left_out_changes_no_word_of_the_corpus() {
        let (mut programs, mut stops, mut changed) = (0, 0, 0);
        for l in MESA_PAIRS.lines().filter_map(|l| l.strip_prefix("real ")) {
            let read = |p: &str| std::fs::read_to_string(std::format!("{}/tools/shaders/{p}", repo_root!())).unwrap();
            let mut names = l.split_whitespace();
            let (vs, fs) = (read(names.next().unwrap()), read(names.next().unwrap()));
            let code = |attempts| {
                with_attempts(attempts, || {
                    store::with_scratch(|a| {
                        let v = lower::compile_to_ir(a, Stage::Vertex, a.alloc_str(&vs).unwrap()).ok()?;
                        let f = lower::compile_to_ir(a, Stage::Fragment, a.alloc_str(&fs).unwrap()).ok()?;
                        compile_program(&v.module, &f.module, Prim::Triangles, TARGET, a).ok().map(|p| stage_codes(&p))
                    })
                    .expect("scratch")
                })
            };
            let ((all, none), (bounded, some)) = (code(Attempts::All), code(Attempts::Bounded));
            assert_eq!(none, 0, "{l}: every packing made");
            assert!(all == bounded, "{l}: leaving packings out changed the code");
            programs += usize::from(bounded.is_some());
            stops += some;
            changed += usize::from(code(Attempts::TooFew).0 != all);
        }
        std::println!("{programs} programs, {stops} stops at the bound, {changed} changed by a bound one too long");
        assert!(programs > 0 && stops > 0, "{programs} programs, {stops} stops at the bound");
        assert!(changed > 0, "a bound one word too long changes no program");
    }

    /// Where the second order is the shorter one it is made and kept, here
    /// with one word between the packings before it and [`least_words`]: a
    /// bound one word too long leaves it out, and the code is longer.
    #[test]
    fn a_second_order_that_wins_is_kept() {
        static VS: &str = "
attribute highp vec4 a_position;
attribute highp vec4 a_level;
varying mediump vec4 v_color;
void main() {
    gl_Position = a_position;
    mediump float level = a_level.x;
    for (int i = 0; i < 4; i++) {
        v_color[i] = level;
        level = level * 0.5;
    }
}
";
        static FS: &str = "precision mediump float;
varying vec4 v_color;
void main() { gl_FragColor = v_color; }
";
        let code = |attempts| {
            let mut out = None;
            with_attempts(attempts, || {
                with_program(VS, FS, Prim::Triangles, |p| out = Some(stage_codes(p.expect("compiles"))))
            });
            out.unwrap()
        };
        let (all, bounded, fewer) = (code(Attempts::All), code(Attempts::Bounded), code(Attempts::TooFew));
        assert!(all == bounded, "the second order's code");
        let words = |c: &[(Vec<u64>, Vec<Uniform>); 3]| c[1].0.len() + c[2].0.len();
        assert!(words(&bounded) < words(&fewer), "{} words, {} without it", words(&bounded), words(&fewer));
    }

    #[test]
    fn corpus_coverage_is_pinned() {
        use std::collections::BTreeMap;
        let pairs: Vec<(&str, &str)> = MESA_PAIRS
            .lines()
            .filter_map(|l| l.strip_prefix("real "))
            .map(|l| {
                let mut it = l.split_whitespace();
                (it.next().unwrap(), it.next().unwrap())
            })
            .collect();
        let (mut compiled, mut front_end, mut other) = (0usize, 0usize, Vec::new());
        let mut not_a_program: Vec<String> = Vec::new();
        let mut not_yet: BTreeMap<&str, usize> = BTreeMap::new();
        /* The stages that fall back to 2 threads, by pair and stage. */
        let mut two_threads: Vec<String> = Vec::new();
        /* Fragment shaders with late tests and the pass-through Z write (a
         * discard), and those that write it because they read Z. */
        let (mut late_z, mut reads_z_only, mut no_colour) = (0usize, 0usize, 0usize);
        for &(vp, fp) in &pairs {
            let read = |p: &str| std::fs::read_to_string(std::format!("{}/tools/shaders/{p}", repo_root!()));
            let (Ok(vt), Ok(ft)) = (read(vp), read(fp)) else {
                other.push(std::format!("{vp} + {fp}: source missing"));
                continue;
            };
            store::with_scratch(|a| {
                let vs = a.alloc_str(&vt).unwrap();
                let fs = a.alloc_str(&ft).unwrap();
                let (Ok(v), Ok(f)) =
                    (lower::compile_to_ir(a, Stage::Vertex, vs), lower::compile_to_ir(a, Stage::Fragment, fs))
                else {
                    front_end += 1;
                    return;
                };
                match compile_program(&v.module, &f.module, Prim::Triangles, TARGET, a) {
                    Ok(p) => {
                        check_all(&p);
                        compiled += 1;
                        /* a colour write is a VFPACK to the TLB */
                        let colour = p.fs.code.instrs.iter().any(|i| text(i).contains("vfpack tlb"));
                        no_colour += usize::from(!colour);
                        late_z += usize::from(colour && p.fs.uses_discard && p.fs.writes_z && p.fs.disable_ez);
                        reads_z_only += usize::from(!p.fs.uses_discard && p.fs.writes_z);
                        for (stage, t) in [("fs", p.fs.threads), ("vs", p.vs.threads), ("cs", p.cs.threads)] {
                            if t == 2 {
                                two_threads.push(std::format!("{vp} + {fp} {stage}"));
                            }
                        }
                    }
                    Err(V3dError::NotYet(what)) => *not_yet.entry(what).or_default() += 1,
                    /* The fragment shader reads a varying the vertex shader does
                     * not write, and Mesa's v3d_shc does not compile the pair
                     * either (the fixture has no `pair` line for it): the
                     * naming convention paired two sources that are not a
                     * program. */
                    Err(V3dError::VaryingWithoutVertexOutput)
                        if !MESA_PAIRS.lines().any(|l| l == std::format!("pair {vp} {fp}")) =>
                    {
                        not_a_program.push(std::format!("{vp} + {fp}"))
                    }
                    Err(e) => other.push(std::format!("{vp} + {fp}: {e:?}")),
                }
            })
            .unwrap();
        }
        let refused: usize = not_yet.values().sum();
        std::println!(
            "v3d chain on {} corpus pairs: {compiled} compiled, {front_end} refused by the front end, {refused} NotYet, {} other",
            pairs.len(),
            other.len()
        );
        for (what, n) in &not_yet {
            std::println!("  NotYet {n:3} x {what}");
        }
        std::println!("  {} stage(s) at 2 threads: {two_threads:#?}", two_threads.len());
        std::println!(
            "  {late_z} discarding FS with late tests and the Z write, {reads_z_only} writing Z because they read it, \
             {no_colour} writing no colour (the Z write alone)"
        );
        /* The population, the zero and the pin, together. */
        assert_eq!(pairs.len(), 244, "the fixture's pair count changed: re-derive the pin");
        assert_eq!(compiled + front_end + refused + other.len() + not_a_program.len(), pairs.len());
        assert_eq!(
            not_a_program,
            ["es100/loop_nested.vert + es100/loop_nested.frag", "es100/ret_nested.vert + es100/ret_nested.frag"],
            "pairs that are not programs"
        );
        assert!(other.is_empty(), "refusals that are not NotYet: {other:#?}");
        assert_eq!(compiled, COMPILED, "compiled pairs changed: raise the pin if this is progress");
        /* Measured 2026-10-25, both builds: every discarding FS of the
         * corpus (femtovg's 14 non-`nodiscard` shaders among them) has late
         * tests and the Z write; none reads Z. Every one writes a colour; the
         * ES 3.00 build has one more FS, which writes none (a GLSL ES 3.00
         * source, so a report-es2 build does not compile it)
         * (the known positive for reading Z is a_shader_that_reads_z_writes_it;
         * the Qt Quick 3D depth pre-pass and particle shaders, in the corpus
         * until #1509, were the corpus's ones). */
        assert_eq!(
            (late_z, reads_z_only, no_colour),
            (20, 0, usize::from(!cfg!(feature = "report-es2"))),
            "the fragment shaders with the Z write changed"
        );
        /* es100/varyings15's fragment shader (60 varying components) is the
         * one stage at 2 threads (49 while the Qt shaders were in the corpus,
         * until #1509). */
        assert_eq!(two_threads.len(), 2, "the stages at 2 threads changed: {two_threads:#?}");
    }

    #[test]
    fn fneg_fabs_fmin_fmax() {
        /* Each of the four once, and abs() of a constant (a small immediate
         * cannot take the ABS unpack, so it is moved to a register first). */
        let fs = "precision mediump float; varying vec4 v_color; void main() { \
                  gl_FragColor = vec4(-v_color.x, abs(v_color.y), min(v_color.z, 0.5), max(v_color.w, abs(-0.25))); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let has = |s: &str| ops.iter().any(|o| o.contains(s));
            assert!(has("xor") && has("fmin") && has("fmax") && has(".abs"), "{ops:#?}");
            /* fneg's sign bit is a CONSTANT uniform */
            assert!(p.fs.code.uniforms.contains(&Uniform::constant(0x8000_0000)));
            for o in &ops {
                std::println!("{o}");
            }
        });
    }

    #[test]
    fn step_is_one_comparison_and_a_select() {
        /* step() is B2f(Bnot(Flt)) (builtin_call.rs) and float(bool) a B2f
         * of the comparison: each is the comparison's flag push and a
         * select of 1.0 or 0.0 (select.rs `step_compare`), with no NOT and
         * no MOV.pushz of a bool made a value. Before plan #419
         * noise-fix1 a step() was 7 operations: fcmp, mov 0, mov.ifa -1,
         * not, mov.pushz, mov 0, mov.ifna 1.0. */
        let fs = "precision mediump float; varying vec4 v_color; void main() { vec4 v = v_color; \
                  gl_FragColor = vec4(step(v.x, v.y), float(v.z < v.w), step(0.5, v.z), 1.0); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!(n("fcmp"), 3, "one flag push per comparison");
            assert_eq!(n("not"), 0, "no Bnot is made a value");
            assert_eq!(n(".pushz"), 0, "no bool is tested against zero");
            assert_eq!(n("mov.ifa") + n("mov.ifna"), 3, "one conditional write per select");
        });
    }

    #[test]
    fn comparisons_and_bcsel() {
        let fs = "precision mediump float; varying vec4 v_color; void main() { vec4 v = v_color; \
                  gl_FragColor = vec4(v.x < v.y ? v.z : v.w, v.x <= 0.5 ? 1.0 : 0.25, \
                  v.y == v.z ? 0.5 : 0.75, v.z != 0.0 ? v.x : v.y); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!(n("fcmp"), 4, "one flag push per comparison");
            assert!(n(".pushn") + n(".pushc") + n(".pushz") >= 4);
            assert_eq!(n("mov.ifa") + n("mov.ifna"), 4, "one conditional write per select");
        });
    }

    static UTRI_VS: &str = include_str!("../../../../tools/shaders/es100/utri.vert");
    static UTRI_FS: &str = include_str!("../../../../tools/shaders/es100/utri.frag");

    #[test]
    fn the_uniform_sample_reads_its_storage_by_word() {
        with_program(UTRI_VS, UTRI_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            for (name, c) in [("vs", &p.vs.code), ("cs", &p.cs.code), ("fs", &p.fs.code)] {
                std::println!("{name} uniforms {:?}", c.uniforms);
                for o in c.instrs.iter().map(text) {
                    std::println!("  {o}");
                }
            }
        });
    }

    /// QUNIFORM_UNIFORM's `data` is the dword index into the stage's uniform
    /// block: `LoadUniform::dword_off` plus the lane, below `uniform_dwords`.
    /// The driver's write_uniforms (storage word `data`) and the GL core's
    /// storage layout (reflect.rs) both depend on it; a change of meaning
    /// must fail here.
    #[test]
    fn quniform_uniform_data_is_the_dword_index_into_the_block() {
        /* u_a takes dwords 0..3, u_b 4..7 (std430 vec4s, reflect.rs); the
         * shader reads u_b.z and u_b.x, in that order. */
        let fs = "precision mediump float; uniform vec4 u_a; uniform vec4 u_b; \
                  void main() { gl_FragColor = vec4(u_b.z, u_b.x, 0.0, 1.0); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let reads: Vec<u32> =
                p.fs.code
                    .uniforms
                    .iter()
                    .filter(|u| u.contents == super::super::select::QUNIFORM_UNIFORM)
                    .map(|u| u.data)
                    .collect();
            /* the words, not their order (which is the loads' order) */
            let mut reads = reads;
            reads.sort_unstable();
            assert_eq!(reads, [4, 6], "u_b.x is dword 4 + 0, u_b.z dword 4 + 2");
        });
        /* The same load with the block declared one vec4 long: u_b is past
         * it, and the compile is refused, never emitted. */
        store::with_scratch(|a| {
            let vs = lower::compile_to_ir(a, Stage::Vertex, a.alloc_str(PASSTHROUGH_VS).unwrap()).unwrap();
            let f = lower::compile_to_ir(a, Stage::Fragment, a.alloc_str(fs).unwrap()).map_err(|e| e.msg).unwrap();
            assert_eq!(f.module.uniform_dwords, 8, "the block as reflect.rs lays it out");
            let short = ir::Module { uniform_dwords: 4, ..f.module };
            let r = compile_program(&vs.module, &short, Prim::Triangles, TARGET, a).map(|_| ());
            assert_eq!(r, Err(V3dError::Prepare(PrepError::UniformOutOfBlock)));
            /* The bound is on the whole load, used lanes or not: u_b is one
             * vec4 load of dwords 4..7, so a block of 7 refuses it and the
             * real 8 (dword 7 the last, the bound < and not <=) takes it. */
            let edge = ir::Module { uniform_dwords: 7, ..f.module };
            let r = compile_program(&vs.module, &edge, Prim::Triangles, TARGET, a).map(|_| ());
            assert_eq!(r, Err(V3dError::Prepare(PrepError::UniformOutOfBlock)));
            assert!(compile_program(&vs.module, &f.module, Prim::Triangles, TARGET, a).is_ok());
        })
        .unwrap();
    }

    /// The zero-varying list of glLinkProgram (a varying the FS reads that
    /// the VS declares and never writes) goes through
    /// `lower::zero_varyings` on the FS before `compile_program`, as for the
    /// other GPUs (codegen.rs): the input is gone and every read is 0.
    #[test]
    fn a_declared_unwritten_varying_is_zeroed_before_the_chain() {
        let vs = "attribute vec4 a_pos; varying vec4 v_color; varying vec4 v_unused; \
                  void main() { gl_Position = a_pos; v_color = vec4(1.0); }";
        let fs = "precision mediump float; varying vec4 v_color; varying vec4 v_unused; \
                  void main() { gl_FragColor = v_color + v_unused; }";
        store::with_scratch(|a| {
            let v = lower::compile_to_ir(a, Stage::Vertex, a.alloc_str(vs).unwrap()).map_err(|e| e.msg).unwrap();
            let f = lower::compile_to_ir(a, Stage::Fragment, a.alloc_str(fs).unwrap()).map_err(|e| e.msg).unwrap();
            let before = f.module.inputs.len();
            let z = lower::zero_varyings(a, f, &["v_unused"]).map_err(|e| e.msg).unwrap();
            assert_eq!(z.module.inputs.len(), before - 1);
            let p = compile_program(&v.module, &z.module, Prim::Triangles, TARGET, a).expect("compiles");
            check_all(&p);
            assert_eq!(p.fs.num_inputs, 4, "v_color only");
        })
        .unwrap();
        /* A varying the VS does not declare at all is the link error, and
         * the chain refuses it by name rather than inventing a value. */
        let vs2 =
            "attribute vec4 a_pos; varying vec4 v_color; void main() { gl_Position = a_pos; v_color = vec4(1.0); }";
        with_program(vs2, fs, Prim::Triangles, |p| {
            assert_eq!(p.map(|_| ()), Err(V3dError::VaryingWithoutVertexOutput));
        });
    }

    /// Front-end report (the width table, ir.rs `Module::comps`): a
    /// built-in emitted through builtin_call.rs (`abs`, `max` of a vec2)
    /// leaves its width UNRECORDED (0), so `comps_of` answers the documented
    /// over-estimate 4, while `u + u` records 2. Why it cannot draw wrong on
    /// the V3D: every store bounds its lanes by the destination (a varying
    /// by its declaration's `components`, a local by `write_mask`), and a
    /// lane whose source lanes do not exist is left uncomputed (prepare.rs),
    /// so the two extra lanes are never read. It costs work, not pixels.
    fn builtin_widths(src: &str) -> Vec<(ir::AluOp, Option<u8>, u8)> {
        let mut out = Vec::new();
        store::with_scratch(|a| {
            let f = lower::compile_to_ir(a, Stage::Fragment, a.alloc_str(src).unwrap()).map_err(|e| e.msg).unwrap();
            let m = &f.module;
            for (i, op) in m.instrs.iter().enumerate() {
                if let ir::Op::Alu(k, _) = op {
                    out.push((*k, m.comps.get(i).copied(), m.comps_of(ir::ValueId(i as u32))));
                }
            }
        })
        .unwrap();
        out
    }

    #[test]
    #[ignore = "front-end gap: built-in widths unrecorded (comps 0 -> fallback 4); costs lanes, not pixels; see v3d-backend.md"]
    fn a_builtin_on_a_vec2_records_two_lanes() {
        let w = builtin_widths(
            "precision mediump float; uniform vec2 u; \
             void main() { vec2 s = abs(u); vec2 t = max(u, vec2(0.5)); vec2 r = u + u; \
             gl_FragColor = vec4(s + t + r, 0.0, 1.0); }",
        );
        std::println!("{w:?}");
        for (k, _, c) in &w {
            if matches!(k, ir::AluOp::Fabs | ir::AluOp::Fmax) {
                assert_eq!(
                    *c, 2,
                    "front-end gap: {k:?} of a vec2 leaves its width unrecorded (comps 0 -> fallback 4); \
                     costs lanes, not pixels; see v3d-backend.md, Open reports to the front end: {w:?}"
                );
            }
        }
    }

    #[test]
    fn ffma_dots_and_the_rounding_family() {
        /* dot2/3/4, fract, floor, ceil, and a*b+c where the front end fuses
         * it (mix() lowers through Ffma, builtin_call.rs). */
        let fs = "precision mediump float; varying vec4 v_color; void main() { vec4 v = v_color; \
                  gl_FragColor = vec4(dot(v.xy, v.zw) + dot(v.xyz, v.yzw), dot(v, v.wzyx), \
                  fract(v.x) + floor(v.y) + ceil(v.z), mix(v.x, v.y, v.w)); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            let n = |s: &str| ops.iter().map(|o| o.matches(s).count()).sum::<usize>();
            /* 2 + 3 + 4 products, and at least mix's multiply */
            assert!(n("fmul") > 2 + 3 + 4, "{ops:#?}");
            assert_eq!(n("ffloor"), 2, "fract's and floor's: {ops:#?}");
            assert_eq!(n("fceil"), 1, "{ops:#?}");
            assert!(n("fsub") >= 1, "fract is x - floor(x): {ops:#?}");
        });
    }

    #[test]
    fn a_select_result_read_by_the_next_add_waits_for_the_conditional_move() {
        /* The select's conditional move is on the mul unit; the fadd reading
         * its result is on the add unit, so the scheduler could put both in
         * one word, where the fadd reads the value from before the move
         * (sched.rs: a CondMov's destination is ready one word later). */
        let fs = "precision mediump float; varying vec4 v_color; void main() { vec4 v = v_color; \
                  float f = v.x < 0.5 ? v.y : v.z; gl_FragColor = vec4(f + v.w, f + 0.25, v.x, 1.0); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            /* No word holds both a conditional move and an add reading the
             * register it writes. */
            for i in p.fs.code.instrs.iter() {
                if let Instr::Alu(a) = i {
                    if a.flags.mc != crate::shaderc::online::v3d::isa::Cond::None && a.add.op != AddOp::Nop {
                        let m = crate::shaderc::online::v3d::isa::Mux::from_bits(a.mul.waddr as u32);
                        assert!(
                            !(a.mul.magic && a.mul.waddr < 6 && (a.add.a.mux == m || a.add.b.mux == m)),
                            "an add reads the conditional move's register in its own word: {ops:#?}"
                        );
                    }
                }
            }
        });
    }

    #[test]
    fn sign_ints_and_bool_conversions() {
        /* sign; int constants, add, negate, multiply, the float/int
         * conversions; the int equalities; bool to float/int. */
        let fs = "precision mediump float; varying vec4 v_color; void main() { vec4 v = v_color; \
                  int i = int(v.x * 8.0); int j = -i * 3 + 2; bool e = (j == i); bool n = (j != 5); \
                  gl_FragColor = vec4(sign(v.y - 0.5), float(j), float(e), float(n) + float(int(n))); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            let n = |s: &str| ops.iter().map(|o| o.matches(s).count()).sum::<usize>();
            assert!(n("multop") >= 1 && n("umul24") >= 1, "imul is the MULTOP/UMUL24 pair: {ops:#?}");
            assert!(n("ftoiz") >= 1 && n("itof") >= 1 && n("neg") >= 1, "{ops:#?}");
            assert!(n("fmov.pushz") >= 1 && n("fmov.pushn") >= 1, "sign's two pushes: {ops:#?}");
            assert!(n("xor.pushz") >= 2, "ieq and ine on XOR: {ops:#?}");
        });
    }

    /// No program this back end emits reaches memory through the TMU: its
    /// only TMU accesses are look-ups of bound textures, and reads of a
    /// uniform array the driver copied for the draw, inside the copy (see
    /// first_tmu_memory_access, run by check_all on every test and every
    /// compiled corpus pair). An indirectly indexed local reaches the back
    /// end as a select chain (the front end's) or is refused ("local array",
    /// "indexed local"), and nothing spills (`spill_size` 0; the allocator
    /// refuses instead), so an out-of-range index (undefined in GLSL ES 1.00
    /// sections 4.1.9 and 5.5) can give a wrong value but never an access
    /// outside the program. es100/matdyn indexes `arr[i]` and `p[i]` with a
    /// uniform, out of range for every u_i but 1.
    #[test]
    fn no_emitted_program_touches_memory_through_the_tmu() {
        static MATDYN_FS: &str = include_str!("../../../../tools/shaders/es100/matdyn.frag");
        with_program(PASSTHROUGH_VS, MATDYN_FS, Prim::Triangles, |p| {
            let p = p.expect("matdyn compiles (its indexed arrays are select chains)");
            check_all(p);
        });
        /* The instrument, both ways, on Mesa's code from the fixture: its
         * es100/textured FS (a texture2D) is a look-up and passes; its
         * es100/matdyn FS spills its dynamically indexed arrays to scratch
         * through the TMU's memory registers and must be found. */
        let mesa_fs = |key: &str| -> (Vec<Instr>, Vec<(u32, u32)>) {
            let block = MESA_PAIRS.split(&std::format!("\npair {key}\n")).nth(1).expect("the pair is in the fixture");
            let code = block.lines().find_map(|l| l.strip_prefix("fs code ")).expect("fs code");
            let unis = block.lines().find_map(|l| l.strip_prefix("fs uniforms ")).unwrap_or("");
            let instrs =
                code.split_whitespace().map(|h| decode(u64::from_str_radix(&h[2..], 16).unwrap()).unwrap()).collect();
            let contents = unis
                .split_whitespace()
                .map(|u| {
                    let mut it = u.split(':');
                    let c = it.next().unwrap().parse().unwrap();
                    let d = it.next().map_or(0, |d| u32::from_str_radix(d.trim_start_matches("0x"), 16).unwrap_or(0));
                    (c, d)
                })
                .collect();
            (instrs, contents)
        };
        let (i, u) = mesa_fs("es100/textured.vert es100/textured.frag");
        assert_eq!(first_tmu_memory_access(&i, &u), None, "a 2D look-up must pass");
        let (i, u) = mesa_fs("gl_test_es100/passthrough.vert es100/matdyn.frag");
        let found = first_tmu_memory_access(&i, &u);
        std::println!("known positive (Mesa's matdyn): {found:?}");
        assert!(found.is_some(), "the check misses a TMU memory access");
    }

    /// Slint's GL renderer is femtovg: its shaders (tools/shaders/femtovg,
    /// every fragment variant linked with main.vert) are the target list of
    /// this back end. Each one's outcome is pinned by name, so a step that
    /// unblocks one shows here and a regression cannot hide in a count.
    #[test]
    fn femtovg_outcomes_are_pinned() {
        use std::collections::BTreeMap;
        let dir = std::format!("{}/tools/shaders/femtovg", repo_root!());
        let vs_text = std::fs::read_to_string(std::format!("{dir}/main.vert")).unwrap();
        let mut frags: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".frag"))
            .collect();
        frags.sort();
        let mut got: BTreeMap<String, String> = BTreeMap::new();
        for f in &frags {
            let fs_text = std::fs::read_to_string(std::format!("{dir}/{f}")).unwrap();
            store::with_scratch(|a| {
                let vs = a.alloc_str(&vs_text).unwrap();
                let fs = a.alloc_str(&fs_text).unwrap();
                let (v, fr) =
                    match (lower::compile_to_ir(a, Stage::Vertex, vs), lower::compile_to_ir(a, Stage::Fragment, fs)) {
                        (Ok(v), Ok(fr)) => (v, fr),
                        (Err(e), _) | (_, Err(e)) => {
                            got.insert(f.clone(), std::format!("front end: {}", e.msg));
                            return;
                        }
                    };
                let outcome = match compile_program(&v.module, &fr.module, Prim::Triangles, TARGET, a) {
                    Ok(p) => {
                        check_all(&p);
                        "compiles".to_string()
                    }
                    Err(V3dError::NotYet(w)) => std::format!("NotYet {w}"),
                    Err(e) => std::format!("{e:?}"),
                };
                got.insert(f.clone(), outcome);
            })
            .unwrap();
        }
        for (f, o) in &got {
            std::println!("  {f:45} {o}");
        }
        assert_eq!(frags.len(), 35, "the femtovg fragment set changed: re-derive the pins");
        /* The first refusal per shader, measured 2026-09-24 (discard and 2D look-ups selected); a
         * discard variant's later needs show in its .nodiscard twin. When a
         * step changes a row, the row is re-derived by running. */
        let want: &[(&str, &str)] = &[
            ("fill_color.frag", "compiles"),
            ("fill_color.glyph.frag", "compiles"),
            ("fill_color.glyph.nodiscard.frag", "compiles"),
            ("fill_color.nodiscard.frag", "compiles"),
            ("fill_color.nodiscard.noscissor.frag", "compiles"),
            ("fill_gradient.frag", "compiles"),
            ("fill_gradient.glyph.frag", "compiles"),
            ("fill_gradient.glyph.nodiscard.frag", "compiles"),
            ("fill_gradient.nodiscard.frag", "compiles"),
            ("fill_gradient.nodiscard.noscissor.frag", "compiles"),
            ("fill_gradient_conic.frag", "compiles"),
            ("fill_gradient_conic.glyph.frag", "compiles"),
            ("fill_gradient_conic.glyph.nodiscard.frag", "compiles"),
            ("fill_gradient_conic.nodiscard.frag", "compiles"),
            ("fill_gradient_conic.nodiscard.noscissor.frag", "compiles"),
            ("fill_image.frag", "compiles"),
            ("fill_image.glyph.frag", "compiles"),
            ("fill_image.glyph.nodiscard.frag", "compiles"),
            ("fill_image.nodiscard.frag", "compiles"),
            ("fill_image.nodiscard.noscissor.frag", "compiles"),
            ("fill_image_gradient.frag", "compiles"),
            ("fill_image_gradient.glyph.frag", "compiles"),
            ("fill_image_gradient.glyph.nodiscard.frag", "compiles"),
            ("fill_image_gradient.nodiscard.frag", "compiles"),
            ("fill_image_gradient.nodiscard.noscissor.frag", "compiles"),
            ("fill_image_gradient_conic.frag", "compiles"),
            ("fill_image_gradient_conic.glyph.frag", "compiles"),
            ("fill_image_gradient_conic.glyph.nodiscard.frag", "compiles"),
            ("fill_image_gradient_conic.nodiscard.frag", "compiles"),
            ("fill_image_gradient_conic.nodiscard.noscissor.frag", "compiles"),
            ("filter_image.frag", "compiles"),
            ("filter_image.nodiscard.frag", "compiles"),
            ("stencil.frag", "compiles"),
            ("stencil.nodiscard.frag", "compiles"),
            ("texture_copy_unclipped.frag", "compiles"),
        ];
        let got: Vec<(&str, &str)> = got.iter().map(|(f, o)| (f.as_str(), o.as_str())).collect();
        assert_eq!(got, want, "a femtovg shader's outcome moved: re-derive its row by running");
    }

    #[test]
    fn a_discard_clears_the_multisample_flags_under_its_condition() {
        /* Mesa's form (nir_to_vir.c:3771-3792): the comparison's flag push,
         * then `setmsf.ifa -, 0`; and late tests with the pass-through Z
         * write (nir_to_vir.c:2071-2129, can_earlyz_with_discard false):
         * uses_discard, writes_z and disable_ez all true. */
        let fs = "precision mediump float; varying vec4 v_color; \
                  void main() { if (v_color.r > 0.5) discard; gl_FragColor = v_color; }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            let setmsf: Vec<&String> = ops.iter().filter(|o| o.contains("setmsf")).collect();
            assert_eq!(setmsf.len(), 1, "{ops:#?}");
            assert!(setmsf[0].contains("setmsf.if"), "conditional: {ops:#?}");
            assert!(ops.iter().any(|o| o.contains("fcmp.push")), "the comparison's own flags: {ops:#?}");
            assert!((p.fs.uses_discard, p.fs.writes_z, p.fs.disable_ez) == (true, true, true));
            /* one Z write, after the last thread-switch pair and before the
             * first colour write */
            assert_eq!(z_from_fep_writes("fs", &p.fs.code), 1);
            let z = ops.iter().position(|o| o.contains("tlbu") && o.contains("mov")).expect("the Z write");
            let colour = ops.iter().position(|o| o.contains("vfpack")).expect("a colour write");
            assert!(z < colour, "{ops:#?}");
        });
        /* An unconditional discard: every lane, no condition. */
        let fs = "precision mediump float; varying vec4 v_color; void main() { gl_FragColor = v_color; discard; }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            assert!(ops.iter().any(|o| o.starts_with("setmsf -, ")), "{ops:#?}");
        });
        /* No discard: no setmsf, and uses_discard false; early tests, no Z
         * write. */
        with_program(PASSTHROUGH_VS, INTERP_FS, Prim::Triangles, |p| {
            let p = p.unwrap();
            check_all(p);
            assert!(!p.fs.uses_discard);
            assert!(!p.fs.writes_z && !p.fs.disable_ez);
            assert!(!p.fs.code.instrs.iter().map(text).any(|o| o.contains("setmsf")));
        });
    }

    #[test]
    fn a_shader_that_writes_no_colour_writes_z_alone() {
        /* Legal GLSL (a depth pre-pass): Mesa writes the pass-through Z as
         * the program's one TLB write and flags the shader as discarding, so
         * it runs with late tests (nir_to_vir.c:2067-2078, 2113-2129). */
        let fs = "precision mediump float; varying vec4 v_color; void main() { float x = v_color.x; }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!((p.fs.uses_discard, p.fs.writes_z, p.fs.disable_ez) == (true, true, true));
            assert_eq!(z_from_fep_writes("fs", &p.fs.code), 1);
            assert!(!p.fs.code.instrs.iter().any(|i| text(i).contains("vfpack")), "no colour write");
        });
        /* A colour with some lanes never written: those lanes are 0, and the
         * colour is written (early tests, no Z write). */
        let fs = "precision mediump float; varying vec4 v_color; void main() { gl_FragColor.xy = v_color.xy; }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!((p.fs.uses_discard, p.fs.writes_z, p.fs.disable_ez) == (false, false, false));
            assert_eq!(p.fs.code.instrs.iter().filter(|i| text(i).contains("vfpack tlb")).count(), 2);
        });
    }

    #[test]
    fn gl_point_coord_reads_the_implicit_point_varyings_first() {
        /* Mesa nir_to_vir.c:4869-4873 before ntq_setup_fs_inputs: two ldvary
         * for the implicit point x and y before the declared varyings, y
         * through QUNIFORM_FB_PNTC_Y_SCALE/_OFFSET, and the program flagged
         * (the job builder refuses a non-points draw with it). */
        let fs = "precision mediump float; varying vec4 v_color; \
                  void main() { gl_FragColor = vec4(gl_PointCoord, v_color.x, 1.0); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!(p.fs.uses_implicit_point_line_varyings);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            /* the declared inputs (v_color's x) plus the two implicit ones */
            assert_eq!(ops.iter().filter(|o| o.contains("ldvary")).count(), p.fs.num_inputs as usize + 2, "{ops:#?}");
            use super::super::select::{QUNIFORM_FB_PNTC_Y_OFFSET, QUNIFORM_FB_PNTC_Y_SCALE};
            for c in [QUNIFORM_FB_PNTC_Y_SCALE, QUNIFORM_FB_PNTC_Y_OFFSET] {
                assert!(p.fs.code.uniforms.contains(&Uniform { contents: c, data: 0 }), "{c:#x}");
            }
        });
        /* no gl_PointCoord: no implicit varyings */
        with_program(PASSTHROUGH_VS, INTERP_FS, Prim::Triangles, |p| {
            let p = p.unwrap();
            assert!(!p.fs.uses_implicit_point_line_varyings);
            let ldvary = p.fs.code.instrs.iter().filter(|i| text(i).contains("ldvary")).count();
            assert_eq!(ldvary, p.fs.num_inputs as usize);
        });
    }

    #[test]
    fn a_shader_that_reads_z_writes_it() {
        /* The 4.2 spec, as nir_to_vir.c:2089-2095 quotes it: a shader that
         * reads Z (gl_FragCoord.z, the payload rf2) must have "Fragment
         * shader does Z writes" set, so it writes the pass-through Z; with
         * no discard its tests stay early (disable_ez false). */
        let fs = "precision mediump float; void main() { gl_FragColor = vec4(gl_FragCoord.z); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!((p.fs.uses_discard, p.fs.writes_z, p.fs.disable_ez) == (false, true, false));
            assert_eq!(z_from_fep_writes("fs", &p.fs.code), 1);
        });
        /* x and y only: no Z read, no Z write. */
        let fs = "precision mediump float; void main() { gl_FragColor = vec4(gl_FragCoord.xy, 0.0, 1.0); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!(!p.fs.writes_z && !p.fs.disable_ez);
        });
    }

    #[test]
    fn a_shader_that_writes_gl_fragdepth_writes_its_own_z() {
        /* GLSL ES 3.00 (gl_FragDepth is ES 3.00's): a report-es2 build
         * refuses it in the front end */
        if cfg!(feature = "report-es2") {
            return;
        }
        /* emit_frag_end's first branch (nir_to_vir.c:2097-2108): `mov tlbu,
         * <depth>` with TLB_V42_DEPTH_TYPE_PER_PIXEL, after the last thread
         * switch and before the colour; writes_z, and disable_ez for the
         * late tests; no discard, so uses_discard stays false and there is
         * no pass-through write. tests/es3_fragdepth_v3d.rs runs it. */
        let vs = "#version 300 es\nin vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
        let fs = "#version 300 es\nprecision mediump float;\nout vec4 o;\n\
                  void main() { o = vec4(1.0); gl_FragDepth = 0.25; }\n";
        with_program(vs, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!((p.fs.uses_discard, p.fs.writes_z, p.fs.disable_ez) == (false, true, true));
            assert_eq!(z_per_pixel_writes("fs", &p.fs.code), 1);
            assert_eq!(z_from_fep_writes("fs", &p.fs.code), 0);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let z = ops.iter().position(|o| o.contains("tlbu") && o.contains("mov")).expect("the Z write");
            let colour = ops.iter().position(|o| o.contains("vfpack")).expect("a colour write");
            assert!(z < colour, "{ops:#?}");
        });
        /* With a discard too: one depth write, still per pixel, and the
         * discard's late tests. */
        let fs = "#version 300 es\nprecision mediump float;\nin vec4 v;\nout vec4 o;\n\
                  void main() { if (v.x > 0.5) discard; o = v; gl_FragDepth = v.y; }\n";
        let vs = "#version 300 es\nin vec4 a_position;\nout vec4 v;\n\
                  void main() { gl_Position = a_position; v = a_position; }\n";
        with_program(vs, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!((p.fs.uses_discard, p.fs.writes_z, p.fs.disable_ez) == (true, true, true));
            assert_eq!((z_per_pixel_writes("fs", &p.fs.code), z_from_fep_writes("fs", &p.fs.code)), (1, 0));
        });
    }

    #[test]
    fn nested_counted_loops_pass_and_each_broken_loop_rule_is_refused() {
        /* Two loops with uniform bounds, one inside the other: two back
         * edges, the inner one's range inside the outer one's. */
        let fs = "precision mediump float; varying vec4 v_color; uniform int ui_two, ui_three; \
                  void main() { vec4 r = v_color; \
                  for (int i = 0; i < ui_two; i++) { for (int j = 0; j < ui_three; j++) r = r.yzwx; } \
                  gl_FragColor = r; }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            assert_eq!(c.back_edges.len(), 2, "two loops");
            let (inner, outer) = (c.back_edges[0], c.back_edges[1]);
            assert!(outer.1 < inner.1 && inner.0 < outer.0, "nested: {:?}", c.back_edges);
            /* the outer loop's uniform bound is a break branch to its exit
             * (prepare.rs SOp::LoopBreak); the inner loop's, inside another
             * counted loop, stays its flag */
            assert_eq!(c.fwd_branches.len(), 1, "the outer loop's break: {:?}", c.fwd_branches);
            assert_eq!(c.fwd_branches[0].1, outer.0 + 4, "to the outer loop's exit");
            assert!(c.fwd_branches[0].0 < inner.1, "before the inner loop");
            let rule = |prog: &[Instr], edges: &[(u32, u32)]| {
                branches_are_structured(prog, edges, c.fwd_branches).map_err(|e| e.rule)
            };
            let retarget = |prog: &mut [Instr], b: u32, head: u32| {
                let Instr::Branch(br) = &mut prog[b as usize] else { panic!("a back edge is a branch") };
                br.offset = ((head as i64 - (b as i64 + 4)) * 8) as u32;
            };
            assert_eq!(rule(c.instrs, c.back_edges), Ok(()));
            /* each rule, broken one way */
            assert_eq!(
                rule(c.instrs, &[outer]),
                Err("a branch that is neither a loop's back edge nor a forward branch")
            );
            let mut prog = c.instrs.to_vec();
            let Instr::Branch(b) = &mut prog[inner.0 as usize] else { panic!() };
            b.cond = BranchCond::Always;
            assert_eq!(rule(&prog, c.back_edges), Err("an unconditional back edge"));
            let mut prog = c.instrs.to_vec();
            let Instr::Branch(b) = &mut prog[inner.0 as usize] else { panic!() };
            b.ub = false;
            assert_eq!(rule(&prog, c.back_edges), Err("a back edge that is not REL with the uniform stream moved"));
            assert_eq!(
                rule(c.instrs, &[(inner.0, inner.1 + 1), outer]),
                Err("a back edge whose target is not its loop's head")
            );
            assert_eq!(
                rule(c.instrs, &[inner, outer, (inner.1, inner.1)]),
                Err("a recorded back edge that is not a branch")
            );
            /* Crossing: the outer branch retargeted to a head inside the
             * inner loop, so [inner head, inner edge] and [that head, outer
             * edge] overlap without nesting; every other rule still holds. */
            let mid = inner.1 + 1;
            assert!(mid < inner.0);
            let mut prog = c.instrs.to_vec();
            retarget(&mut prog, outer.0, mid);
            assert_eq!(rule(&prog, &[inner, (outer.0, mid)]), Err("two loops that cross"));
            /* and its control: the same retarget to a head before the inner
             * loop's still nests */
            let mut prog = c.instrs.to_vec();
            retarget(&mut prog, outer.0, inner.1 - 1);
            assert_eq!(rule(&prog, &[inner, (outer.0, inner.1 - 1)]), Ok(()));
        });
    }

    #[test]
    fn a_cube_look_up_is_mesas_sequence() {
        /* v3d_tex.c v3d_vir_emit_tex for a cube (:111-128, 137-151,
         * 371-378): P0, P1, the T and R writes (the direction's y and z),
         * then S (x) on TMUSCM, which retires it; no P2 without a level. */
        let fs = "precision mediump float; varying vec4 v_color; uniform samplerCube s; \
                  void main() { gl_FragColor = textureCube(s, v_color.xyz); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let at = |needle: &str| {
                ops.iter().position(|o| o.contains(needle)).unwrap_or_else(|| panic!("{needle}: {ops:#?}"))
            };
            let (t, r, s) = (at("tmut"), at("tmur"), at("tmuscm"));
            assert!(t < s && r < s, "T and R before the retiring S: {ops:#?}");
            assert!(!ops.iter().any(|o| o.contains("tmus,") || o.contains("tmuslod")), "{ops:#?}");
            let wrtmuc = ops.iter().filter(|o| o.contains("wrtmuc")).count();
            assert_eq!(wrtmuc, 2, "P0 and P1 only: {ops:#?}");
            assert!(!p.fs.code.uniforms.contains(&Uniform::constant(super::super::select::TMU_P2_CUBE_LOD)));
        });
        /* In the vertex shader the look-up is at level 0 (Lod(0.0)): the
         * level on TMUB, P2 with disable_autolod after P1, and still TMUSCM. */
        let vs = "attribute vec4 a_pos; attribute vec4 a_col; uniform samplerCube s; varying vec4 v_color; \
                  void main() { gl_Position = a_pos; v_color = textureCube(s, a_col.xyz); }";
        with_program(vs, INTERP_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.vs.code.instrs.iter().map(text).collect();
            assert!(ops.iter().any(|o| o.contains("tmub")), "{ops:#?}");
            assert!(ops.iter().any(|o| o.contains("tmuscm")), "{ops:#?}");
            assert!(!ops.iter().any(|o| o.contains("tmuslod")), "{ops:#?}");
            assert_eq!(ops.iter().filter(|o| o.contains("wrtmuc")).count(), 3, "P0, P1, P2: {ops:#?}");
            assert!(p.vs.code.uniforms.contains(&Uniform::constant(super::super::select::TMU_P2_CUBE_LOD)));
        });
    }

    /// Where each THRSW signal stands, and the first `ldtmu`.
    fn thrsw_shape(c: &Code<'_>) -> (Vec<usize>, Option<usize>) {
        let sig = |i: &Instr| match i {
            Instr::Alu(a) => Some(a.sig),
            Instr::Branch(_) => None,
        };
        let thrsw =
            c.instrs.iter().enumerate().filter(|(_, i)| sig(i).is_some_and(|s| s.thrsw)).map(|(n, _)| n).collect();
        let ldtmu = c.instrs.iter().position(|i| sig(i).is_some_and(|s| s.ldtmu));
        (thrsw, ldtmu)
    }

    /// The first `ip` in `from..to - 1` where `prog[ip]` and `prog[ip + 1]`
    /// are both ALU words: a place a last-thread-switch pair could stand.
    fn pair_site(prog: &[Instr], from: usize, to: usize) -> Option<usize> {
        (from..to.saturating_sub(1)).find(|&i| matches!((&prog[i], &prog[i + 1]), (Instr::Alu(_), Instr::Alu(_))))
    }

    /// `prog` with every THRSW signal cleared and a pair set at `at` and
    /// `at + 1`: the last-thread-switch pair moved there (a structural
    /// mutant for verify.rs branches_are_structured, never run).
    fn pair_moved(prog: &[Instr], at: usize) -> Vec<Instr> {
        let mut m = prog.to_vec();
        for (ip, i) in m.iter_mut().enumerate() {
            if let Instr::Alu(a) = i {
                a.sig.thrsw = ip == at || ip == at + 1;
            }
        }
        m
    }

    /// A vertex shader sampling twelve textures, past the eight every GPU
    /// used to report (GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS, backend.rs
    /// GLES_VS_TEX_UNITS: 16 on the V3D): it compiles, passes check_all,
    /// and its P0 words name the twelve bindings 0..11 (the unit in bits
    /// 24..31, as the fragment stage's do). dEQP-GLES2 uniform_api needs up
    /// to 14 (records/pi4/record_SW28_U1_2c87c2e4.txt).
    #[test]
    fn a_vertex_shader_samples_twelve_textures() {
        let names: Vec<String> = (0..12).map(|k| std::format!("u_t{k}")).collect();
        let mut vs = std::string::String::from("attribute vec2 a_uv; varying vec4 v_color; ");
        for n in &names {
            vs += &std::format!("uniform sampler2D {n}; ");
        }
        vs += "void main() { vec4 c = vec4(0.0); ";
        for n in &names {
            vs += &std::format!("c += texture2DLod({n}, a_uv, 0.0); ");
        }
        vs += "v_color = c; gl_Position = vec4(a_uv, 0.0, 1.0); }";
        with_program(&vs, INTERP_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let mut units: Vec<u32> =
                p.vs.code.uniforms.iter().filter(|u| u.contents == 40).map(|u| u.data >> 24).collect();
            units.sort();
            units.dedup();
            assert_eq!(units, (0..12).collect::<Vec<u32>>(), "one P0 per binding");
        });
        /* the chain's tests also run in the PowerVR and GC7000 online builds,
         * whose GLES_VS_TEX_UNITS is 8 */
        #[cfg(feature = "gpu-v3d")]
        assert_eq!(crate::backend::GLES_VS_TEX_UNITS, 16, "the V3D's vertex texture units");
    }

    #[test]
    fn a_vertex_look_up_switches_threads_once() {
        /* Mesa's vertex shader switches threads once: the look-up's own
         * THRSW becomes the last-thread-switch pair (nir_to_vir.c:5203-5207,
         * vir_restore_last_thrsw), so the code has the pair, then the
         * results, then only the program end. gl_test 126's VS, whose
         * earlier form (a switch for the look-up and a second pair before
         * the VPM writes) hung the render stage on the Pi 4. */
        let vs = "attribute vec2 a_uv; uniform sampler2D u_vtex; uniform float u_lod; varying vec4 v_color; \
                  void main() { v_color = texture2DLod(u_vtex, a_uv, u_lod); \
                  gl_Position = vec4(a_uv * 2.0 - 1.0 + vec2(1.0 / 64.0), 0.0, 1.0); gl_PointSize = 1.0; }";
        with_program(vs, INTERP_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let (thrsw, ldtmu) = thrsw_shape(&p.vs.code);
            let n = p.vs.code.instrs.len();
            assert_eq!(thrsw.len(), 3, "the pair and the end: {thrsw:?}");
            assert_eq!(thrsw[1], thrsw[0] + 1, "the pair is two in a row: {thrsw:?}");
            /* the switch takes effect after the first THRSW's two delay slots */
            assert!(ldtmu.is_some_and(|l| l > thrsw[0] + 2), "the results after the switch: {thrsw:?} {ldtmu:?}");
            assert_eq!(thrsw[2], n - 3, "then only the program end: {thrsw:?} of {n}");
            assert!(!p.vs.single_seg);
        });
        /* A look-up inside a counted loop switches on every pass, so its
         * switch cannot be the last one (last_thrsw_at_top_level,
         * nir_to_vir.c:5007): a new pair follows the loop. */
        let vs = "attribute vec2 a_uv; uniform sampler2D u_vtex; uniform int u_n; varying vec4 v_color; \
                  void main() { vec4 c = vec4(0.0); \
                  for (int i = 0; i < 64; i++) { if (i >= u_n) break; c += texture2DLod(u_vtex, a_uv + vec2(float(i)), 0.0); } \
                  v_color = c; gl_Position = vec4(a_uv, 0.0, 1.0); }";
        with_program(vs, INTERP_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!(!p.vs.code.back_edges.is_empty(), "the loop is kept as a loop");
            let (thrsw, _) = thrsw_shape(&p.vs.code);
            let (b, _) = p.vs.code.back_edges[p.vs.code.back_edges.len() - 1];
            let pair: Vec<usize> = thrsw.windows(2).filter(|w| w[1] == w[0] + 1).map(|w| w[0]).collect();
            assert_eq!(pair.len(), 1, "one last-thread-switch pair: {thrsw:?}");
            assert!(pair[0] > b as usize, "the pair after the loop's back edge {b}: {thrsw:?}");
        });
    }

    /// V3D 4.2 makes one peripheral access per instruction, bar two pairs
    /// (qpu_compatible_peripheral_access, qpu_schedule.c:895-930). The first
    /// `wrtmuc` of a look-up used to merge into whatever the word held: an
    /// `rsqrt` in dEQP random all_features.fragment.1's shader, an
    /// `ldvpmv_in` in gl_test 126's and struct.uniform
    /// sampler_in_array_function_arg's vertex shaders. Each of them faulted
    /// on the Pi 4 (TMU fetch from a wild address, MMU fault L2T), while
    /// every look-up whose `wrtmuc` shared a word only with ALU work passed
    /// (es100/textured, random.texture.vertex.5, gl_test 131's literal and
    /// centre programs). `check_all` runs `verify`, which now refuses the
    /// pairs; this pins the three programs by name.
    ///
    /// Revert check: drop the `peripherals_compatible` refusal at the end of
    /// sched.rs `merge` and `check_all` fails on all three.
    #[test]
    fn a_look_up_config_word_shares_no_word_with_another_peripheral() {
        static RSG_F1_VS: &str = "attribute vec4 dEQP_Position;\nvoid main()\n{\n\tgl_Position = dEQP_Position;\n}\n";
        static RSG_F1_FS: &str = "precision mediump float;\n\
            const int a = (ivec2(true, 4).t - 0 * 1) * (ivec4(0.75, -4.5, 1, true).z * int(1));\n\
            int b = ((ivec4(-1.25, true, true, true))).sp.s;\n\
            const int c = 1;\nconst int d = 0;\n\
            int e = int(-26.5 + float(7.5) - log2(16.0) - float(float(d) - 4.0));\n\
            uniform mediump int f;\n\
            int g = (10) - (int(log2(float(32))));\n\
            const float h = ((vec4(-3.5, false, 6, -10.0)) + vec4(bool(false), int(-1), int(true), int(4.25))).g;\n\
            const int i = (int((vec2(false, 7)).g));\n\
            int j = int(h - float(6.0)) * (ivec4(true, a, c, d)).b - (ivec3(-4, h, true) * ivec3(true, c, true)).r;\n\
            const bool k = atan(float(int(-1.0))) < vec2(int(i), int(-4)).t * h;\n\
            uniform sampler2D l;\n\
            int m = ((ivec2(c, i))).y - (-3 + 6 * c);\n\
            void main()\n{\n\
            \tgl_FragColor = (texture2D(l, inversesqrt((vec2(k, m)))));\n\
            \tif (k)\n\t\t(vec3(j, bool(int(i) + int(h) - g), (float(f)) * float(float(1.0)) - float(e - -9)));\n\
            \telse \n\t\td * int(int(0 + c)) < b * (-3 + a);\n}\n";
        static VSTEXLOD_VS: &str =
            "attribute vec2 a_uv; uniform sampler2D u_vtex; uniform float u_lod; varying vec4 v_color; \
            void main() { v_color = texture2DLod(u_vtex, a_uv, u_lod); \
            gl_Position = vec4(a_uv * 2.0 - 1.0 + vec2(1.0 / 64.0), 0.0, 1.0); gl_PointSize = 1.0; }";
        static SARR_VS: &str =
            "attribute highp vec4 a_position;\nattribute highp vec4 a_coords;\nvarying mediump vec4 v_color;\n\
            struct S { sampler2D source; };\n\
            mediump vec4 fun(S s[2]) { return texture2D(s[0].source, vec2(0.5)); }\n\
            uniform S s[2];\nvoid main (void) { v_color = fun(s); gl_Position = a_position; }\n";
        static COLOR_FS: &str = "varying mediump vec4 v_color;\nvoid main (void) { gl_FragColor = v_color; }\n";
        for (what, vs, fs, stage) in [
            ("fragment.1", RSG_F1_VS, RSG_F1_FS, 'f'),
            ("126", VSTEXLOD_VS, COLOR_FS, 'v'),
            ("sarr", SARR_VS, COLOR_FS, 'v'),
        ] {
            with_program(vs, fs, Prim::Triangles, |p| {
                let p = p.unwrap_or_else(|e| panic!("{what}: {e:?}"));
                check_all(p);
                let code = if stage == 'f' { &p.fs.code } else { &p.vs.code };
                let ops: Vec<String> = code.instrs.iter().map(text).collect();
                let wrtmuc: Vec<&String> = ops.iter().filter(|o| o.contains("wrtmuc")).collect();
                assert_eq!(wrtmuc.len(), 2, "{what}: P0 and P1: {ops:#?}");
                for o in wrtmuc {
                    for other in ["rsqrt", "recip", "exp ", "log ", "sin ", "ldvpm", "stvpm", "vpmwt", "ldtmu", "tlb"] {
                        assert!(!o.contains(other), "{what}: wrtmuc with {other}: {o}");
                    }
                }
            });
        }
    }

    /// The rule itself, instruction by instruction: what 4.2 allows
    /// together and what it does not.
    #[test]
    fn the_peripheral_pairs_4_2_allows() {
        use super::super::verify::peripherals_compatible;
        let with = |f: &dyn Fn(&mut Alu)| {
            let mut a = Alu::nop();
            f(&mut a);
            peripherals_compatible(&a)
        };
        assert!(with(&|a| a.sig.wrtmuc = true), "a lone wrtmuc");
        assert!(!with(&|a| {
            a.sig.wrtmuc = true;
            a.add.op = AddOp::Rsqrt;
        }));
        assert!(!with(&|a| {
            a.sig.wrtmuc = true;
            a.add.op = AddOp::LdvpmvIn;
        }));
        assert!(
            with(&|a| {
                a.sig.wrtmuc = true;
                a.mul.op = MulOp::Mov;
                a.mul.magic = true;
                a.mul.waddr = 34; /* tmut */
            }),
            "wrtmuc with a TMU write"
        );
        assert!(
            !with(&|a| {
                a.sig.wrtmuc = true;
                a.mul.op = MulOp::Mov;
                a.mul.magic = true;
                a.mul.waddr = 32; /* tmuc */
            }),
            "not with a TMUC write"
        );
        assert!(
            with(&|a| {
                a.sig.ldtmu = true;
                a.add.op = AddOp::LdvpmvIn;
            }),
            "a TMU read with a VPM read"
        );
        assert!(
            with(&|a| {
                a.sig.ldtmu = true;
                a.add.op = AddOp::Stvpmv;
            }),
            "a TMU read with a VPM write"
        );
        assert!(
            !with(&|a| {
                a.sig.ldtmu = true;
                a.add.op = AddOp::Rsqrt;
            }),
            "a TMU read with an SFU op"
        );
        assert!(
            with(&|a| {
                a.sig.wrtmuc = true;
                a.add.op = AddOp::Fadd;
            }),
            "wrtmuc with ALU work"
        );
    }

    /// Float operations on constants fold when compiling, exactly, as Mesa
    /// folds them in NIR and as a GLSL `const` initializer is evaluated.
    /// dEQP random all_features.fragment.53 holds these two constants and
    /// the comparison between them: on the QPU's SFU, sqrt(12.25) was
    /// rsqrt then recip = 3.4999998, `n` truncated to 1 instead of 2, the
    /// branch dEQP's reference takes (2 >= 2) was skipped, and the Pi 4
    /// drew a constant colour (host: our code 0.4724121 = exp(-0.75)
    /// against the IR's 1). Folded, the choice is made when compiling: no
    /// SFU operation is left and the colour is a constant.
    ///
    /// Revert check: drop the `fold_float` call in prepare.rs `fold` and
    /// the rsqrt, recip and log come back.
    #[test]
    fn float_operations_on_constants_fold() {
        let fs = "precision mediump float;\n\
            const float o = (exp2(float(6.5) + -7.5)) * vec2(-9 - 5, (float(-1))).y;\n\
            const int n = ivec2(exp(o), sqrt(float(12.25)) + (-1.5)).g;\n\
            const float l = log2((float(20.5) * 1.0 - (float(4.5))));\n\
            void main() { gl_FragColor = n * 1 >= (int(float(l)) + -2) ? vec4(0.0, 1.0, 0.0, 1.0) : vec4(1.0, 0.0, 0.0, 1.0); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for sfu in ["rsqrt", "recip", "log", "exp", "sin"] {
                assert!(!ops.iter().any(|o| o.contains(sfu)), "{sfu} left: {ops:#?}");
            }
            /* the comparison is made when compiling: no flag is pushed */
            assert!(!ops.iter().any(|o| o.contains("push")), "a run-time comparison: {ops:#?}");
            /* the colour is a constant; which one (green, n = 2 and l = 4)
             * is the three-way's to check against the IR */
            let vals: Vec<u32> = p.fs.code.uniforms.iter().map(|u| u.data).collect();
            assert!(vals.iter().all(|&v| v == 0 || v == 1.0f32.to_bits()), "{vals:x?} {ops:#?}");
        });
    }

    /// A cube direction reaches the TMU divided by its major axis, as
    /// Mesa's nir_normalize_cubemap_coords makes it for every cube look-up
    /// (gallium v3d_program.c:374): two fmax of the absolute values, one
    /// recip, and T, R and SCM written from the three products. The host's
    /// cube model divides by the major axis itself, so only the sequence is
    /// pinned here; the board is the measurement (dEQP random cube shaders).
    ///
    /// Revert check: drop the normalisation in prepare.rs's Tex arm and
    /// the recip and the fmax pair disappear.
    #[test]
    fn a_cube_direction_is_divided_by_its_major_axis() {
        let fs = "precision mediump float; varying vec4 v_color; uniform samplerCube s; \
                  void main() { gl_FragColor = textureCube(s, v_color.xyz * 7.0); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let at = |needle: &str| ops.iter().position(|o| o.contains(needle));
            let n = |needle: &str| ops.iter().filter(|o| o.contains(needle)).count();
            assert_eq!(n("fmax"), 2, "max(max(|x|, |y|), |z|): {ops:#?}");
            assert!(ops.iter().any(|o| o.contains("fmax") && o.contains(".abs")), "on absolute values: {ops:#?}");
            let recip = at("recip").unwrap_or_else(|| panic!("no recip: {ops:#?}"));
            for w in ["tmut", "tmur", "tmuscm"] {
                let k = at(w).unwrap_or_else(|| panic!("no {w}: {ops:#?}"));
                assert!(k > recip, "{w} after the recip: {ops:#?}");
            }
        });
    }

    /// Two attributes the link binds to one location (glBindAttribLocation
    /// aliasing, `with_attrib_map`) are fetched through that location's one
    /// record and read its one VPM row: run in the interpreter, the vertex
    /// shader's `a` and `b` both come back as the row's value. The same
    /// shader bound apart (a at 0, b at 1) reads two rows, each name its
    /// own: the control that shows the run can tell the two layouts apart.
    #[test]
    fn aliased_attributes_read_one_vpm_row() {
        use crate::shaderc::online::powervr::abi::with_attrib_map;
        use crate::shaderc::online::v3d::sim::{self, Env, Inputs, VsInputs, LANES};
        use crate::shaderc::{ShcAttribBinding, ShcAttribMap};
        let vs = "attribute float a; attribute float b; uniform float u; varying vec4 v; \
                  void main() { v = vec4(a, b, u, 0.0); gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }";
        let fs = "precision mediump float; varying vec4 v; void main() { gl_FragColor = v; }";
        /* per lane: row 0 holds 10 + lane, row 1 (bound apart) 100 + lane */
        let row = |base: f32| -> [u32; LANES] { core::array::from_fn(|l| (base + l as f32).to_bits()) };
        let run = |loc_b: u8| -> Vec<[u32; LANES]> {
            let mut outs = Vec::new();
            store::with_scratch(|a| {
                let vsrc = a.alloc_str(vs).unwrap();
                let fsrc = a.alloc_str(fs).unwrap();
                let v = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
                let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
                let mut map = ShcAttribMap::ZERO;
                for (i, (name, loc)) in [("a", 0u8), ("b", loc_b)].into_iter().enumerate() {
                    let mut b = ShcAttribBinding {
                        location: loc,
                        columns: 1,
                        gl_type: 0x1406,
                        active: 1,
                        ..ShcAttribBinding::ZERO
                    };
                    b.name[0] = name.as_bytes()[0] as core::ffi::c_char;
                    map.b[i] = b;
                }
                map.count = 2;
                let module = a.alloc_copy(core::slice::from_ref(&v.module)).unwrap();
                let (m, _) = with_attrib_map(a, &module[0], v.reflection.attribs, &map).expect("mapped");
                let p = compile_program(m, &fr.module, Prim::Triangles, TARGET, a).expect("compiles");
                let records = p.attributes.iter().filter(|e| e.1.is_some()).count();
                assert_eq!(records, if loc_b == 0 { 1 } else { 2 }, "records: {:?}", p.attributes);
                /* the uniform stream, resolved: constants as they are, `u`
                 * (dword 0 of the block) 7.0, the viewport words 1.0 */
                let uniforms: Vec<u32> =
                    p.vs.code
                        .uniforms
                        .iter()
                        .map(|un| match un.contents {
                            0 => un.data,
                            1 => {
                                assert_eq!(un.data, 0, "u is the block's first dword");
                                7.0f32.to_bits()
                            }
                            2..=5 => 1.0f32.to_bits(),
                            c => panic!("uniform contents {c} not modelled here"),
                        })
                        .collect();
                let rows = [row(10.0), row(100.0)][..records].to_vec();
                let env = Env { threads: p.vs.threads, ..Env::default() };
                let got = sim::run(p.vs.code.words, &uniforms, &Inputs::Vertex(VsInputs { vpm: rows }), &env)
                    .expect("the vertex shader runs");
                outs = got.vpm_out.iter().map(|r| r.expect("every output row written")).collect();
            })
            .expect("scratch");
            outs
        };
        /* v's rows are the last four the vertex shader writes */
        let v_of = |out: &[[u32; LANES]]| -> Vec<[u32; LANES]> { out[out.len() - 4..].to_vec() };
        let aliased = v_of(&run(0));
        assert_eq!(aliased[2], [7.0f32.to_bits(); LANES], "u, so these rows are v's");
        assert_eq!(aliased[0], row(10.0), "a reads row 0");
        assert_eq!(aliased[1], row(10.0), "b, bound to a's location, reads the same row");
        let apart = v_of(&run(1));
        assert_eq!(apart[0], row(10.0), "control: a reads row 0");
        assert_eq!(apart[1], row(100.0), "control: b bound apart reads its own row");
    }

    /// A loop the compiler cannot count stops at UNIFORM_LOOP_CAP (4096), the
    /// structural termination guarantee (CLAUDE.md): the V3D keeps it as a
    /// counted loop with the shared unroller's count, and select.rs loads that
    /// count before the head and takes the back edge only while a lane has
    /// neither broken nor counted down to 0.
    ///
    /// The cap is the SHARED unroller's (powervr/unroll.rs:93, applied at
    /// :522-523 to every data-dependent exit, uniform or divergent), which the
    /// V3D reaches through chain.rs `unrolled`. If the unroller is ever split
    /// per GPU, the V3D's copy must keep the cap: this test fails if it does
    /// not.
    /// verify::branches_are_counted_loops checks the structure; this pins the
    /// VALUE, run in the interpreter:
    /// - gl_test 104's divloop (tools/shaders/es300/divloop.frag): band b = 0..6
    ///   loops b times, and band 7's bound of 1e9 stops at 4096 (blue 240/255,
    ///   red and green 0), as gl_test.c case_divloop expects;
    /// - its divnest: both loops are counted 4096 and it ends;
    /// - `while (true)` with a data break past the cap: every lane ends at 4096;
    /// - a CONSTANT bound above the cap, `for (i = 0; i < 5000; i++)`, runs
    ///   exactly 5000 passes: past its 256-pass simulation the shared unroller
    ///   reads a constant `for` loop's count from its index
    ///   (online/loop_count.rs, exact up to EXACT_PASSES_MAX = 65,536 passes) and
    ///   keeps it as a loop with that exact count. The GC7000 applies the same
    ///   recognizer (since 9d413725), so the three GPUs agree. Before (C')
    ///   (imx8mp, 2026-09-25) such a loop was cut at 4096 on the PowerVR and
    ///   the V3D. A constant bound of 1000 is the control, exact at 1000.
    ///
    /// The GC7000 reset on 104 because its path had no cap (imx8mp,
    /// 2026-09-25); this makes the V3D's cap a test, not only a comment. The
    /// first three are GLSL ES 3.00 (gl_test 104's own sources) and run where
    /// ES 3.00 compiles; the constant-bound pair is GLSL ES 1.00 (legal under
    /// Appendix A), so it runs in every build, report-es2 (the dEQP-GLES2
    /// images) included.
    #[test]
    fn a_loop_the_compiler_cannot_count_stops_at_the_cap() {
        use crate::shaderc::online::powervr::unroll::UNIFORM_LOOP_CAP;
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
        assert_eq!(UNIFORM_LOOP_CAP, 4096, "gl_test 104 and the colours below assume 4096");
        const WHILE_TRUE: &str = "#version 300 es\nprecision highp float;\nin float v_s;\n\
            layout(location = 0) out vec4 o;\nvoid main() { float n = 0.0; \
            while (true) { n += 1.0; if (n > v_s * 1.0e9) break; } \
            o = vec4(vec3(mod(n, 16.0), mod(floor(n / 16.0), 16.0), min(floor(n / 256.0), 15.0)) * (16.0 / 255.0), 1.0); }";
        const BANDS_VS: &str = include_str!("../../../../tools/shaders/es300/bands.vert");
        const ES100_VS: &str = "attribute vec4 p;\nvarying float v_s;\nvoid main() { v_s = p.x; gl_Position = p; }";
        /* per lane: v_s at the centre of band (lane % 8), so all eight bands run */
        let v_s = |l: usize| ((l % 8) as f32 + 0.5) / 8.0;
        /* the f16 colour gl_test.c divloop_colour draws for n passes: (r|g<<16, b|a<<16);
         * f16 of a normal f32 or 0, rounded to nearest even as the TLB's f16
         * write does */
        let f16 = |x: f32| -> u32 {
            let b = x.to_bits();
            if b == 0 {
                return 0;
            }
            let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
            assert!((1..31).contains(&exp), "{x} is not a normal f16");
            let (mant, rem) = ((b >> 13) & 0x3ff, b & 0x1fff);
            let h = ((exp as u32) << 10) | mant;
            if rem > 0x1000 || (rem == 0x1000 && h & 1 == 1) {
                h + 1
            } else {
                h
            }
        };
        let colour = |n: u32| -> (u32, u32) {
            let (r, g, b) = (n % 16, (n / 16) % 16, (n / 256).min(15));
            let h = |k: u32| f16(k as f32 * 16.0 / 255.0);
            (h(r) | h(g) << 16, h(b) | 0x3c00 << 16)
        };
        let run = |vs: &str, fs: &str| -> (Vec<u32>, Vec<(u32, u32)>, usize) {
            let mut out = (Vec::new(), Vec::new(), 0);
            store::with_scratch(|a| {
                let vsrc = a.alloc_str(vs).unwrap();
                let fsrc = a.alloc_str(fs).unwrap();
                let v = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
                let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
                let (_, trips) = unrolled(&fr.module, a).unwrap();
                let p = compile_program(&v.module, &fr.module, Prim::Triangles, TARGET, a).expect("compiles");
                check_all(&p);
                let uniforms: Vec<u32> =
                    p.fs.code
                        .uniforms
                        .iter()
                        .map(|u| match u.contents {
                            0 => u.data,
                            c => panic!("uniform contents {c} not modelled here"),
                        })
                        .collect();
                let vary = Varying { vary: core::array::from_fn(|l| v_s(l).to_bits()), c: [0; LANES] };
                let inputs = FsInputs {
                    w: [1.0f32.to_bits(); LANES],
                    w_centroid: [1.0f32.to_bits(); LANES],
                    z: [0; LANES],
                    x: [0; LANES],
                    y: [0; LANES],
                    back_facing: [false; LANES],
                    varyings: std::vec![vary; p.fs.num_inputs as usize],
                };
                let env = Env { threads: p.fs.threads, ..Env::default() };
                let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env)
                    .expect("the program ends (a loop that does not end is a GPU reset on the board)");
                assert_eq!(o.tlb.len(), 2, "one f16 colour, two TLB words");
                let px: Vec<(u32, u32)> =
                    (0..LANES).map(|l| (o.tlb[0].value[l].unwrap(), o.tlb[1].value[l].unwrap())).collect();
                out = (trips.iter().map(|t| t.count).collect(), px, p.fs.code.back_edges.len());
            })
            .expect("scratch");
            out
        };
        /* GLSL ES 3.00: a report-es2 build refuses it in the front end */
        if !cfg!(feature = "report-es2") {
            let (trips, px, edges) = run(BANDS_VS, include_str!("../../../../tools/shaders/es300/divloop.frag"));
            assert_eq!((trips, edges), (std::vec![UNIFORM_LOOP_CAP], 1), "divloop: one loop, counted to the cap (anything else, and band 7's bound of 1e9 is an unbounded loop: a GPU reset on the board, as the GC7000 had on gl_test 104)");
            for (l, &p) in px.iter().enumerate() {
                let b = (l % 8) as u32;
                let n = if b == 7 { UNIFORM_LOOP_CAP } else { b };
                assert_eq!(
                    p,
                    colour(n),
                    "divloop lane {l} (band {b}): {n} passes (band 7: a different count means the cap moved, and gl_test 104 fails on the board)"
                );
            }
            let (trips, _, edges) = run(BANDS_VS, include_str!("../../../../tools/shaders/es300/divnest.frag"));
            assert_eq!(
                (trips, edges),
                (std::vec![UNIFORM_LOOP_CAP; 2], 2),
                "divnest: two loops, each counted to the cap (an uncapped loop is a GPU reset on the board)"
            );
            let (trips, px, _) = run(BANDS_VS, WHILE_TRUE);
            assert_eq!(
                trips,
                std::vec![UNIFORM_LOOP_CAP],
                "while (true): counted to the cap (uncapped, it never ends: a GPU reset on the board)"
            );
            assert!(
                px.iter().all(|&p| p == colour(UNIFORM_LOOP_CAP)),
                "while (true): every lane ends at the cap: {px:x?}"
            );
        }
        let constant = |bound: u32| {
            std::format!(
                "precision highp float;\nvarying float v_s;\n\
                 void main() {{ float n = 0.0; for (int i = 0; i < {bound}; i++) n += 1.0; \
                 gl_FragColor = vec4(vec3(mod(n, 16.0), mod(floor(n / 16.0), 16.0), min(floor(n / 256.0), 15.0)) * (16.0 / 255.0), 1.0); }}"
            )
        };
        let (_, px, _) = run(ES100_VS, &constant(5000));
        assert!(
            px.iter().all(|&p| p == colour(5000)),
            "a constant bound of 5000 runs exactly 5000 passes (online/loop_count.rs counts a constant `for` \
             loop up to 65,536 entries on all three GPUs); 4096 here means the unroller cuts constant loops at \
             the cap again: {px:x?}"
        );
        let (_, px, _) = run(ES100_VS, &constant(1000));
        assert!(
            px.iter().all(|&p| p == colour(1000)),
            "control: a constant bound of 1000 runs exactly 1000 passes: {px:x?}"
        );
    }

    /* GLSL ES 3.00: a report-es2 build refuses it in the front end */
    #[cfg(not(feature = "report-es2"))]
    /// Run the vertex (`coord` false) or coordinate shader of `vs` + `fs` in
    /// the interpreter on the VPM input `rows` (one value per lane each), the
    /// viewport words 1.0; returns the program facts and the output rows.
    fn run_vertex_stage(
        vs: &str,
        fs: &str,
        coord: bool,
        rows: &[[u32; 16]],
    ) -> ((bool, bool), [u8; 16], Vec<[u32; 16]>) {
        use crate::shaderc::online::v3d::sim::{self, Env, Inputs, VsInputs};
        let mut out = ((false, false), [0u8; 16], Vec::new());
        store::with_scratch(|a| {
            let vsrc = a.alloc_str(vs).unwrap();
            let fsrc = a.alloc_str(fs).unwrap();
            let v = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
            let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
            let p = compile_program(&v.module, &fr.module, Prim::Triangles, TARGET, a).expect("compiles");
            check_all(&p);
            let st = if coord { &p.cs } else { &p.vs };
            let uniforms: Vec<u32> = st
                .code
                .uniforms
                .iter()
                .map(|u| match u.contents {
                    0 => u.data,
                    2..=5 => 1.0f32.to_bits(),
                    c => panic!("uniform contents {c} not modelled here"),
                })
                .collect();
            let env = Env { threads: st.threads, ..Env::default() };
            let got = sim::run(st.code.words, &uniforms, &Inputs::Vertex(VsInputs { vpm: rows.to_vec() }), &env)
                .expect("the stage runs");
            out = (
                (st.uses_vid, st.uses_iid),
                st.vattr_sizes,
                got.vpm_out.iter().map(|r| r.expect("every output row written")).collect(),
            );
        })
        .expect("scratch");
        out
    }

    /* GLSL ES 3.00: a report-es2 build refuses it in the front end */
    #[cfg(not(feature = "report-es2"))]
    /// gl_VertexID is VPM input row 0, ahead of the attributes (Mesa
    /// ntq_setup_vs_inputs, nir_to_vir.c:2402-2421; the attribute index skips
    /// the builtin rows, :2890-2922), and the stage says it reads it
    /// (uses_vid: the shader record's "reads vertex ID" bit, v3d_job.c). Run in
    /// the interpreter with IDs 0..15 in row 0: the colour gl_test 98's
    /// es300/vid.vert makes of `gl_VertexID % 4` comes back per lane, and an
    /// attribute read in the same shader comes back from ITS rows, so the
    /// attribute index is offset by the ID row. On the board the ID was refused
    /// before this (gl_test 98: NotYet("gl_VertexID"), records CPB/CPF).
    #[test]
    fn gl_vertex_id_is_vpm_row_0_ahead_of_the_attributes() {
        const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 pos;\nlayout(location = 1) in vec4 extra;\n\
            out vec4 v_col;\nout vec4 v_extra;\nvoid main() {\n    int i = gl_VertexID % 4;\n    \
            v_col = vec4(i == 0 || i == 3 ? 1.0 : 0.0, i == 1 || i == 3 ? 1.0 : 0.0, i == 2 || i == 3 ? 1.0 : 0.0, 1.0);\n    \
            v_extra = extra;\n    gl_Position = pos;\n}\n";
        const FS: &str = "#version 300 es\nprecision highp float;\nin vec4 v_col;\nin vec4 v_extra;\n\
            layout(location = 0) out vec4 o;\nvoid main() { o = v_col + v_extra; }\n";
        let f = |x: f32| -> u32 { x.to_bits() };
        let lanes = |g: &dyn Fn(usize) -> u32| -> [u32; 16] { core::array::from_fn(g) };
        /* row 0 the ID (an int), 1..4 pos, 5..8 extra */
        let mut rows = std::vec![lanes(&|l| l as u32)];
        for c in 0..4 {
            rows.push(lanes(&|_| f(if c == 3 { 1.0 } else { 0.0 })));
        }
        for c in 0..4 {
            rows.push(lanes(&|l| f(100.0 + 16.0 * c as f32 + l as f32)));
        }
        let ((uses_vid, _), sizes, out) = run_vertex_stage(VS, FS, false, &rows);
        assert!(uses_vid, "the vertex shader reads the ID: the record's bit must be set");
        assert_eq!(sizes[..2], [4, 4], "pos and extra: 4 rows each, after the ID row");
        let colour = |c: usize| -> [u32; 16] {
            lanes(&|l| {
                let i = l % 4;
                f(match c {
                    0 => (i == 0 || i == 3) as u32 as f32,
                    1 => (i == 1 || i == 3) as u32 as f32,
                    2 => (i == 2 || i == 3) as u32 as f32,
                    _ => 1.0,
                })
            })
        };
        let find = |want: &[[u32; 16]]| out.windows(want.len()).any(|w| w == want);
        let col: Vec<[u32; 16]> = (0..4).map(colour).collect();
        assert!(find(&col), "v_col = the colour of gl_VertexID % 4 per lane: {out:x?}");
        assert!(find(&rows[5..9]), "v_extra = extra's rows 5..8: the attribute index skips the ID row: {out:x?}");
    }

    /* GLSL ES 3.00: a report-es2 build refuses it in the front end */
    #[cfg(not(feature = "report-es2"))]
    /// GFXH-1602 (Mesa nir_to_vir.c:2907-2915): a coordinate shader that reads
    /// a builtin but none of attribute 0 still has attribute 0 active, one
    /// row the driver loads (v3d_job.c, the attribute records, after
    /// v3dx_draw.c:832-843), so its later attributes start one row further.
    /// Here the coordinate shader reads the ID and attribute 1 only; row 1 is
    /// the dummy, filled with a poison value the result must not show.
    #[test]
    fn a_coordinate_shader_reading_the_id_skips_the_gfxh_1602_row() {
        const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 col;\nlayout(location = 1) in vec4 off;\n\
            out vec4 v;\nvoid main() { v = col; gl_Position = vec4(float(gl_VertexID), 0.0, 0.0, 1.0) + off; }\n";
        const FS: &str = "#version 300 es\nprecision highp float;\nin vec4 v;\n\
            layout(location = 0) out vec4 o;\nvoid main() { o = v; }\n";
        let f = |x: f32| -> u32 { x.to_bits() };
        let lanes = |g: &dyn Fn(usize) -> u32| -> [u32; 16] { core::array::from_fn(g) };
        let poison = f(-7777.0);
        /* the coordinate shader: row 0 the ID, row 1 the GFXH-1602 dummy, 2..5 off */
        let mut rows = std::vec![lanes(&|l| l as u32), lanes(&|_| poison)];
        for c in 0..4 {
            rows.push(lanes(&|l| f(0.5 * c as f32 + 1000.0 * (l as f32 + 1.0))));
        }
        let ((uses_vid, _), sizes, out) = run_vertex_stage(VS, FS, true, &rows);
        assert!(uses_vid, "the coordinate shader reads the ID (its position does)");
        assert_eq!(sizes[..2], [0, 4], "the coordinate shader reads none of attribute 0 (col) and all of off");
        /* clip x y z w at rows 0..3 (select_vertex, the coordinate shader) */
        let want: Vec<[u32; 16]> = (0..4)
            .map(|c| {
                lanes(&|l| {
                    let off = 0.5 * c as f32 + 1000.0 * (l as f32 + 1.0);
                    f(match c {
                        0 => l as f32 + off,
                        3 => 1.0 + off,
                        _ => off,
                    })
                })
            })
            .collect();
        assert_eq!(out[..4], want[..], "clip position = (ID, 0, 0, 1) + off, off read from rows 2..5");
        assert!(!out.iter().flatten().any(|&x| x == poison), "the GFXH-1602 row is never read");
    }

    /// A `centroid in` is smooth with the centroid W (Mesa
    /// emit_fragment_varying, nir_to_vir.c:1094-1097: payload_w_centroid,
    /// rf1) and sets its input's bit of `centroid_flags`, which the job
    /// builder emits as the CENTROID varying flags; the smooth input beside
    /// it keeps the centre W (rf0). Run in the interpreter with the two W
    /// apart, each input's value comes back with its own. Single-sampled the
    /// hardware gives both the same W. These were refused (`NotYet("centroid
    /// varying")`, dEQP's 9 linkage / qualification_order programs). Revert
    /// check: with the centroid input reading rf0 the first lane's x is off.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_centroid_input_reads_the_centroid_w() {
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
        const VS: &str = "#version 300 es\nin vec4 p;\ncentroid out vec2 c;\nout vec2 s;\n\
            void main() { c = p.xy; s = p.zw; gl_Position = p; }\n";
        const FS: &str = "#version 300 es\nprecision highp float;\ncentroid in vec2 c;\nin vec2 s;\n\
            layout(location = 0) out vec4 o;\nvoid main() { o = vec4(c, s); }\n";
        with_program(VS, FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let slots: Vec<(u8, u8)> = p.fs.input_slots.to_vec();
            assert_eq!(slots.len(), 4, "c.xy and s.xy: {slots:?}");
            /* which inputs are c's: the vertex shader's first output */
            let centroid_inputs: u32 = (0..4).filter(|&i| p.fs.centroid_flags & (1 << i) != 0).map(|i| 1 << i).sum();
            assert_eq!(p.fs.centroid_flags.count_ones(), 2, "two centroid inputs: {:#x}", p.fs.centroid_flags);
            assert!(p.fs.uses_center_w, "s reads the centre W");
            let uniforms: Vec<u32> = p.fs.code.uniforms.iter().map(|u| u.data).collect();
            /* vary 0.25 * (i + 1), C 0.125: value = vary * W + C */
            let varyings = (0..4)
                .map(|i| Varying { vary: [(0.25 * (i as f32 + 1.0)).to_bits(); LANES], c: [0.125f32.to_bits(); LANES] })
                .collect();
            let inputs = FsInputs {
                w: [1.0f32.to_bits(); LANES],
                w_centroid: [0.5f32.to_bits(); LANES],
                z: [0; LANES],
                x: [0; LANES],
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings,
            };
            let env = Env { threads: p.fs.threads, ..Env::default() };
            let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env)
                .expect("runs");
            let value = |i: usize| {
                let w = if centroid_inputs & (1 << i) != 0 { 0.5 } else { 1.0 };
                0.25 * (i as f32 + 1.0) * w + 0.125
            };
            /* o = (c.x, c.y, s.x, s.y): inputs in the order the slots list */
            let mut want = [0f32; 4];
            for (i, &(slot, comp)) in slots.iter().enumerate() {
                let k = if slot == slots[0].0 { comp as usize } else { 2 + comp as usize };
                want[k] = value(i);
            }
            assert!(centroid_inputs & 0b11 == 0b11 || centroid_inputs & 0b1100 == 0b1100, "c's two lanes together");
            let h = |x: f32| u32::from(sim::f32_to_half(x));
            let wanted = [h(want[0]) | h(want[1]) << 16, h(want[2]) | h(want[3]) << 16];
            assert_eq!([o.tlb[0].value[0].unwrap(), o.tlb[1].value[0].unwrap()], wanted, "want {want:?}");
            assert!(want[0] != want[2], "the two W give different values");
        });
    }

    /// A non-square matrix attribute (ES 3.00 `matCxR`) takes C consecutive
    /// locations of R components each, one attribute record per column, as
    /// Mesa slots a matrix input per column: a `mat4x3` at location 1 reads
    /// rows 4..15 in four records of three rows, a `mat3x2` three of two
    /// (every column's last component is read: a record is as tall as the
    /// highest component read). Each column comes back from its own rows in
    /// the interpreter.
    /// These were refused ("an attribute location with no declaration": the
    /// columns past the first had no location), 132 programs of dEQP's
    /// shaders corpus (`conversions.matrix_to_*` and the matrix inputs of
    /// `functions` and `linkage`). Revert check: with attribute_locations
    /// counting square matrices only, both programs are refused again.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_non_square_matrix_attribute_takes_a_location_per_column() {
        const FS: &str = "#version 300 es\nprecision highp float;\nin vec4 v;\n\
            layout(location = 0) out vec4 o;\nvoid main() { o = v; }\n";
        let f = |x: f32| -> u32 { x.to_bits() };
        let lanes = |g: &dyn Fn(usize) -> u32| -> [u32; 16] { core::array::from_fn(g) };
        let row = |r: usize| lanes(&|l| f(100.0 * r as f32 + l as f32));
        let rows: Vec<[u32; 16]> = (0..16).map(row).collect();
        let sum = |a: &[u32; 16], b: &[u32; 16]| lanes(&|l| f(f32::from_bits(a[l]) + f32::from_bits(b[l])));
        for (decl, body, sizes, want) in [
            (
                "mat4x3",
                "v = vec4(m[0][2] + m[0][0], m[1][2] + m[1][1], m[2][2], m[3][2] + m[3][0]);",
                &[4u8, 3, 3, 3, 3][..],
                /* pos rows 0..3, column k rows 4 + 3k .. 6 + 3k */
                [sum(&rows[6], &rows[4]), sum(&rows[9], &rows[8]), rows[12], sum(&rows[15], &rows[13])],
            ),
            (
                "mat3x2",
                "v = vec4(m[0][1], m[1][1] + m[1][0], m[2][1], m[2][0]);",
                &[4u8, 2, 2, 2][..],
                [rows[5], sum(&rows[7], &rows[6]), rows[9], rows[8]],
            ),
        ] {
            let vs = std::format!(
                "#version 300 es\nlayout(location = 0) in vec4 pos;\nlayout(location = 1) in {decl} m;\n\
                 out vec4 v;\nvoid main() {{ {body} gl_Position = pos; }}\n"
            );
            let (_, got_sizes, out) = run_vertex_stage(&vs, FS, false, &rows);
            assert_eq!(&got_sizes[..sizes.len()], sizes, "{decl}: a record per column, as tall as a column");
            assert!(out.windows(4).any(|w| w == want), "{decl}: each column read from its own rows: {out:x?}");
        }
    }

    /// gl_InstanceID is VPM input row 0 and pushes gl_VertexID to row 1
    /// (Mesa ntq_setup_vs_inputs, nir_to_vir.c:2415-2421: instance ID, base
    /// instance, vertex ID), and the attributes start after both
    /// (:2890-2905). On the board the driver draws one instance, so the
    /// row holds 0; here every row holds a distinct value per lane, so a
    /// read of the wrong row shows. The pairs that read gl_InstanceID were
    /// refused before this (NotYet("gl_InstanceID"), tests/v3d_sim_mesa.rs).
    /* GLSL ES 3.00: a report-es2 build refuses it in the front end */
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn gl_instance_id_is_vpm_row_0_ahead_of_the_vertex_id() {
        const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 pos;\nlayout(location = 1) in vec4 extra;\n\
            out vec4 v;\nvoid main() {\n    v = vec4(float(gl_InstanceID), float(gl_VertexID), extra.x, extra.w);\n    \
            gl_Position = pos;\n}\n";
        const FS: &str = "#version 300 es\nprecision highp float;\nin vec4 v;\n\
            layout(location = 0) out vec4 o;\nvoid main() { o = v; }\n";
        let f = |x: f32| -> u32 { x.to_bits() };
        let lanes = |g: &dyn Fn(usize) -> u32| -> [u32; 16] { core::array::from_fn(g) };
        /* row 0 the instance ID, 1 the vertex ID (ints), 2..5 pos, 6..9 extra */
        let mut rows = std::vec![lanes(&|l| 1000 + l as u32), lanes(&|l| l as u32)];
        for c in 0..4 {
            rows.push(lanes(&|_| f(if c == 3 { 1.0 } else { 0.0 })));
        }
        for c in 0..4 {
            rows.push(lanes(&|l| f(100.0 + 16.0 * c as f32 + l as f32)));
        }
        let (facts, sizes, out) = run_vertex_stage(VS, FS, false, &rows);
        assert_eq!(facts, (true, true), "the vertex shader reads both IDs: (uses_vid, uses_iid)");
        assert_eq!(sizes[..2], [4, 4], "pos: 4 rows; extra: x and w, so 4 rows (w is component 3)");
        let want = [lanes(&|l| f(1000.0 + l as f32)), lanes(&|l| f(l as f32)), rows[6], rows[9]];
        assert!(
            out.windows(4).any(|w| w == want),
            "v = (instance ID, vertex ID, extra.x, extra.w) from rows 0, 1, 6, 9: {out:x?}"
        );
    }

    /// GFXH-1602 with both IDs: the coordinate shader reads the instance ID
    /// (row 0), the vertex ID (row 1) and none of attribute 0, so the
    /// driver's attribute 0 row is row 2 and attribute 1 starts at row 3.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_coordinate_shader_reading_both_ids_skips_the_gfxh_1602_row() {
        const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 col;\nlayout(location = 1) in vec4 off;\n\
            out vec4 v;\nvoid main() { v = col; \
            gl_Position = vec4(float(gl_InstanceID), float(gl_VertexID), 0.0, 1.0) + off; }\n";
        const FS: &str = "#version 300 es\nprecision highp float;\nin vec4 v;\n\
            layout(location = 0) out vec4 o;\nvoid main() { o = v; }\n";
        let f = |x: f32| -> u32 { x.to_bits() };
        let lanes = |g: &dyn Fn(usize) -> u32| -> [u32; 16] { core::array::from_fn(g) };
        let poison = f(-7777.0);
        let mut rows = std::vec![lanes(&|l| 500 + l as u32), lanes(&|l| l as u32), lanes(&|_| poison)];
        for c in 0..4 {
            rows.push(lanes(&|l| f(0.5 * c as f32 + 1000.0 * (l as f32 + 1.0))));
        }
        let (facts, sizes, out) = run_vertex_stage(VS, FS, true, &rows);
        assert_eq!(facts, (true, true), "the coordinate shader reads both IDs (its position does)");
        assert_eq!(sizes[..2], [0, 4], "none of attribute 0 (col), all of off");
        let want: Vec<[u32; 16]> = (0..4)
            .map(|c| {
                lanes(&|l| {
                    let off = 0.5 * c as f32 + 1000.0 * (l as f32 + 1.0);
                    f(match c {
                        0 => (500 + l) as f32 + off,
                        1 => l as f32 + off,
                        3 => 1.0 + off,
                        _ => off,
                    })
                })
            })
            .collect();
        assert_eq!(out[..4], want[..], "clip position = (iid, vid, 0, 1) + off, off from rows 3..6");
        assert!(!out.iter().flatten().any(|&x| x == poison), "the GFXH-1602 row is never read");
    }

    /// A flat varying is the C coefficient alone (Mesa emit_flat_varying:
    /// MOV of r5, the ldvary result unread), and its inputs' bits are set in
    /// flat_shade_flags, which makes the hardware put the provoking vertex's
    /// value in C (the job builder's FLAT_SHADE_FLAGS). Here a smooth vec2
    /// (inputs 0, 1) and a flat vec2 (inputs 2, 3): the flags are 0b1100, and
    /// in the interpreter the flat inputs carry noise in the ldvary result
    /// and their value in C, the smooth ones the reverse, so a flat read of
    /// the ldvary result, or a smooth read of C alone, shows in the colour.
    /// Before this, prepare refused "flat varying" (17 corpus pairs, gl_test
    /// 89 flatlast among them).
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_flat_varying_is_the_c_coefficient_and_sets_its_flag() {
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
        const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 p;\nout vec2 s;\nflat out vec2 fl;\n\
            void main() { s = p.xy; fl = p.zw; gl_Position = p; }\n";
        const FS: &str = "#version 300 es\nprecision highp float;\nin vec2 s;\nflat in vec2 fl;\n\
            layout(location = 0) out vec4 o;\nvoid main() { o = vec4(s, fl); }\n";
        /* per lane and input: a value exact in f16 */
        let value = |l: usize, i: usize| (l as f32 + 16.0 * i as f32) / 64.0;
        let noise = 1000.0f32.to_bits();
        store::with_scratch(|a| {
            let vsrc = a.alloc_str(VS).unwrap();
            let fsrc = a.alloc_str(FS).unwrap();
            let v = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
            let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
            let p = compile_program(&v.module, &fr.module, Prim::Triangles, TARGET, a).expect("compiles");
            check_all(&p);
            assert_eq!(p.fs.num_inputs, 4);
            assert_eq!(p.fs.flat_shade_flags, 0b1100, "fl.x and fl.y are inputs 2 and 3");
            let uniforms: Vec<u32> =
                p.fs.code
                    .uniforms
                    .iter()
                    .map(|u| match u.contents {
                        0 => u.data,
                        c => panic!("uniform contents {c} not modelled here"),
                    })
                    .collect();
            let varyings = (0..4)
                .map(|i| {
                    let v: [u32; LANES] = core::array::from_fn(|l| value(l, i).to_bits());
                    if p.fs.flat_shade_flags & (1 << i) != 0 {
                        Varying { vary: [noise; LANES], c: v }
                    } else {
                        /* W is 1: vary * W + C with C 0 */
                        Varying { vary: v, c: [0; LANES] }
                    }
                })
                .collect();
            let inputs = FsInputs {
                w: [1.0f32.to_bits(); LANES],
                w_centroid: [1.0f32.to_bits(); LANES],
                z: [0; LANES],
                x: [0; LANES],
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings,
            };
            let env = Env { threads: p.fs.threads, ..Env::default() };
            let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env)
                .expect("runs");
            assert_eq!(o.tlb.len(), 2, "one f16 colour, two TLB words");
            let h = |x: f32| u32::from(sim::f32_to_half(x));
            for l in 0..LANES {
                let want = [h(value(l, 0)) | h(value(l, 1)) << 16, h(value(l, 2)) | h(value(l, 3)) << 16];
                let got = [o.tlb[0].value[l].unwrap(), o.tlb[1].value[l].unwrap()];
                assert_eq!(got, want, "lane {l}");
            }
        })
        .expect("scratch");
    }

    /// Multiple render targets, the compiler's half (docs, "Multiple render
    /// targets", step 1): one f16 vec4 write per RT the shader writes, in RT
    /// order, the first word of RT n > 0 through TLBU with Mesa's config
    /// (vir_emit_tlb_color_write, nir_to_vir.c:1953-1984: RT number reversed,
    /// "7 = RT 0"). A shader writing locations 0 and 2 (RT 1 skipped) runs in
    /// the interpreter: four TLB words, RT 0's with no config (the default,
    /// as today), RT 2's first with 0xffffffef, and the program reports
    /// rt_mask 0b101, which the backend checks against the draw's
    /// attachments.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn each_render_target_is_one_tlb_write_with_its_config() {
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
        assert_eq!(crate::shaderc::online::v3d::select::tlb_config_f16(0, 4), !0, "RT 0: the TLB's default, no TLBU");
        assert_eq!(crate::shaderc::online::v3d::select::tlb_config_f16(1, 4), 0xffff_fff7, "RT 1: (7 - 1) << 3");
        assert_eq!(crate::shaderc::online::v3d::select::tlb_config_f16(2, 4), 0xffff_ffef, "RT 2: (7 - 2) << 3");
        assert_eq!(
            crate::shaderc::online::v3d::select::tlb_config_f16(0, 2),
            0xffff_fffe,
            "RT 0, 2 components: not the default"
        );
        assert_eq!(
            crate::shaderc::online::v3d::select::tlb_config_f16(3, 1),
            0xffff_ffe6,
            "RT 3, 1 component: (7 - 3) << 3, vec2 size"
        );
        const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 p;\nout vec4 v;\n\
            void main() { v = p; gl_Position = p; }\n";
        const FS: &str = "#version 300 es\nprecision highp float;\nin vec4 v;\n\
            layout(location = 0) out vec4 o0;\nlayout(location = 2) out vec4 o2;\n\
            void main() { o0 = v; o2 = v.wzyx; }\n";
        let value = |l: usize, c: usize| (l as f32 + 16.0 * c as f32) / 64.0;
        store::with_scratch(|a| {
            let vsrc = a.alloc_str(VS).unwrap();
            let fsrc = a.alloc_str(FS).unwrap();
            let v = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
            let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
            let p = compile_program(&v.module, &fr.module, Prim::Triangles, TARGET, a).expect("compiles");
            assert_eq!(p.fs.rt_mask, 0b101, "RT 0 and RT 2: the backend checks it against the attachments");
            check_all(&p);
            let uniforms: Vec<u32> =
                p.fs.code
                    .uniforms
                    .iter()
                    .map(|u| match u.contents {
                        0 => u.data,
                        c => panic!("uniform contents {c} not modelled here"),
                    })
                    .collect();
            let varyings = (0..4)
                .map(|c| Varying { vary: core::array::from_fn(|l| value(l, c).to_bits()), c: [0; LANES] })
                .collect();
            let inputs = FsInputs {
                w: [1.0f32.to_bits(); LANES],
                w_centroid: [1.0f32.to_bits(); LANES],
                z: [0; LANES],
                x: [0; LANES],
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings,
            };
            let env = Env { threads: p.fs.threads, ..Env::default() };
            let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env)
                .expect("runs");
            let configs: Vec<Option<u32>> = o.tlb.iter().map(|t| t.config).collect();
            assert_eq!(configs, [None, None, Some(0xffff_ffef), None], "RT 0 as today, then RT 2 with its config");
            let h = |x: f32| u32::from(sim::f32_to_half(x));
            for l in 0..LANES {
                let got: Vec<u32> = o.tlb.iter().map(|t| t.value[l].unwrap()).collect();
                let rt0 = [h(value(l, 0)) | h(value(l, 1)) << 16, h(value(l, 2)) | h(value(l, 3)) << 16];
                let rt2 = [h(value(l, 3)) | h(value(l, 2)) << 16, h(value(l, 1)) | h(value(l, 0)) << 16];
                assert_eq!(got, [rt0[0], rt0[1], rt2[0], rt2[1]], "lane {l}");
            }
        })
        .expect("scratch");
    }

    /// dFdx and dFdy are Mesa's (nir_to_vir.c:4052-4065): FDX of the value,
    /// and FDY of the value times the window transform's y scale, the word
    /// QUNIFORM_FB_WPOS_Y_SCALE that gl_FragCoord.y reads (st/mesa's
    /// nir_lower_wpos_ytransform lower_ddy: ddy(p * transform.x), -1 for a
    /// window, +1 for an FBO). The interpreter does not model a quad's lanes,
    /// so the values are the board's to measure; this pins the sequence.
    /// Before this, prepare refused "Fddx" (5 corpus pairs).
    #[test]
    fn derivatives_are_fdx_and_fdy_of_the_y_scaled_value() {
        /* gl_test's own case shaders (gl_test.c "deriv") */
        const VS: &str = include_str!("../../../../tools/shaders/es100/deriv.vert");
        const FS: &str = include_str!("../../../../tools/shaders/es100/deriv.frag");
        store::with_scratch(|a| {
            let vsrc = a.alloc_str(VS).unwrap();
            let fsrc = a.alloc_str(FS).unwrap();
            let v = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
            let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
            let p = compile_program(&v.module, &fr.module, Prim::Triangles, TARGET, a).expect("compiles");
            check_all(&p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let has = |needle: &str| ops.iter().filter(|o| o.contains(needle)).count();
            assert_eq!((has("fdx"), has("fdy")), (2, 2), "two of each: {ops:#?}");
            let codes: Vec<u32> = p.fs.code.uniforms.iter().map(|u| u.contents).collect();
            assert!(codes.contains(&QUNIFORM_FB_WPOS_Y_SCALE), "dFdy reads the y scale: {codes:x?}");
            /* The data path, in select's output (a word in the stream is
             * not enough: an unread uniform is loaded all the same): FDY's
             * operand is an FMUL's result, and one of that FMUL's operands
             * is the value loaded from the y-scale word. */
            use crate::shaderc::online::v3d::isa::{AddOp, MulOp};
            use crate::shaderc::online::v3d::select::{select_fragment, Dst, Operand, Pressure, VOp};
            let fsp = prepare_fragment_with(&fr.module, &[], 0, a).expect("prepares");
            let inputs = fragment_inputs(&fsp, a).expect("inputs");
            let sel = select_fragment(&fsp, inputs, 0, 0, Pressure::None, a).expect("selects");
            let def = |v: Operand| {
                sel.ops.iter().find(|o| match (o, v) {
                    (VOp::Add { dst: Dst::V(d), .. } | VOp::Mul { dst: Dst::V(d), .. }, Operand::V(x)) => *d == x,
                    (VOp::Ldunif { dst, .. }, Operand::V(x)) => *dst == x,
                    _ => false,
                })
            };
            let is_scale =
                |v: Operand| matches!(def(v), Some(VOp::Ldunif { u, .. }) if u.contents == QUNIFORM_FB_WPOS_Y_SCALE);
            let mut fdys = 0;
            for o in sel.ops.iter() {
                let VOp::Add { op: AddOp::Fdy, a: x, .. } = o else { continue };
                fdys += 1;
                let Some(VOp::Mul { op: MulOp::Fmul, a: m0, b: m1, .. }) = def(*x) else {
                    panic!("FDY's operand is not an FMUL's result: {:#?}", sel.ops)
                };
                assert!(is_scale(*m0) || is_scale(*m1), "the FMUL feeding FDY takes the y scale: {:#?}", sel.ops);
            }
            assert_eq!(fdys, 2, "dFdy(v.y) and dFdy(gl_FragCoord.y)");
        })
        .expect("scratch");
    }

    /// `length(x)` (`fsqrt`, which is `frcp(frsq)`) and `normalize(x)`
    /// (`frsq`) of one vector share one RSQRT (select.rs `Sel::rsqrts`,
    /// glmark2 terrain.frag's `lVector`), and a uniform branch between two
    /// of them keeps both: the first may not have run (an `if` prepare
    /// makes selects runs both arms, and shares). Revert check: making
    /// `Sel::rsqrt` always issue a new RSQRT gives 2 in the first program.
    #[test]
    fn length_and_normalize_of_one_vector_share_one_rsqrt() {
        const VS: &str = "attribute vec4 p; varying vec4 v; void main() { v = p; gl_Position = p; }\n";
        let rsqrts = |fs: &str| {
            store::with_scratch(|a| {
                let vsrc = a.alloc_str(VS).unwrap();
                let fsrc = a.alloc_str(fs).unwrap();
                let v = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
                let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
                let p = compile_program(&v.module, &fr.module, Prim::Triangles, TARGET, a).expect("compiles");
                check_all(&p);
                p.fs.code.instrs.iter().map(text).filter(|o| o.starts_with("rsqrt")).count()
            })
            .expect("scratch")
        };
        let shared = "precision mediump float;\nvarying vec4 v;\n\
            void main() { vec3 n = normalize(v.xyz); gl_FragColor = vec4(n * length(v.xyz), 1.0); }\n";
        assert_eq!(rsqrts(shared), 1);
        /* a look-up in the arm keeps the `if` a branch (prepare.rs
         * a_uniform_if_with_a_look_up_is_a_branch) */
        let branched = "precision mediump float;\nvarying vec4 v;\nuniform float u;\nuniform sampler2D t;\n\
            void main() { vec3 c = vec3(0.0); if (u > 0.0) { c = normalize(v.xyz) * texture2D(t, v.xy).xyz; }\n\
            gl_FragColor = vec4(c * length(v.xyz), 1.0); }\n";
        assert_eq!(rsqrts(branched), 2);
    }

    /// Merging a loop's two exits into one branch (select.rs merge_exits)
    /// leaves the loop's bound where it was: the counted back edge (ES 1.00
    /// Appendix A; verify.rs branches_are_counted_loops in check_all). With
    /// a constant bound it counts the bound; with a bound read at run time it
    /// counts to UNIFORM_LOOP_CAP (powervr/unroll.rs, the deliberate cap), so
    /// the merged exit is never the only way out. A `while (true)` with two
    /// breaks on data (no bound at all in GLSL) is no exception: it is
    /// counted to the cap too, its two breaks merged into one exit, so an
    /// unbounded loop still cannot run on (the assembler's guarantee, and
    /// what a merge must not weaken). Revert check: with merge_exits off the
    /// exit counts are 2.
    #[test]
    fn a_merged_exit_leaves_the_loop_bound_to_the_back_edge() {
        use crate::shaderc::online::powervr::unroll::UNIFORM_LOOP_CAP;
        use crate::shaderc::online::v3d::select::Uniform;
        const VS: &str = "attribute vec4 p; void main() { gl_Position = p; }";
        let head = "precision mediump float; uniform float u_n; uniform float u_k;\nvoid main() { float acc = 0.0; float i = 0.0;\n";
        let tail = " gl_FragColor = vec4(acc, 0.0, 0.0, 1.0); }";
        let for_loop = |bound: &str| {
            std::format!(
                "{head}for (float j = 0.0; j < {bound}; j += 1.0) {{ if (j >= u_k) break; acc += 0.25; }}{tail}"
            )
        };
        let run = |src: &str| -> Result<(usize, usize, bool), std::string::String> {
            store::with_scratch(|a| {
                let vs = a.alloc_str(VS).unwrap();
                let fsrc = a.alloc_str(src).unwrap();
                let v = lower::compile_to_ir(a, Stage::Vertex, vs).map_err(|e| std::format!("{:?}", e.msg))?;
                let f = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| std::format!("{:?}", e.msg))?;
                let p = compile_program(&v.module, &f.module, Prim::Triangles, TARGET, a)
                    .map_err(|e| std::format!("{e:?}"))?;
                check_all(&p);
                let c = &p.fs.code;
                let (edge, head) = c.back_edges[0];
                let exits = c.fwd_branches.iter().filter(|&&(b, _)| b >= head && b < edge).count();
                let cap = c.uniforms.contains(&Uniform::constant(UNIFORM_LOOP_CAP));
                Ok((c.back_edges.len(), exits, cap))
            })
            .unwrap()
        };
        assert_eq!(run(&for_loop("8.0")), Ok((1, 1, false)), "constant bound: counted by it, one merged exit");
        assert_eq!(run(&for_loop("u_n")), Ok((1, 1, true)), "bound read at run time: counted to the cap");
        let w =
            run(&std::format!("{head}while (true) {{ if (i >= u_n) break; if (i >= u_k) break; i += 1.0; }}{tail}"));
        assert_eq!(w, Ok((1, 1, true)), "while (true), two data breaks: one exit, counted to the cap");
    }

    /// A uniform defined before a counted loop and read inside it is loaded
    /// before the loop's head (select.rs SOp::LoopHead, Mesa's nir_opt_move
    /// stays in the block), not on every pass: femtovg filter_image's
    /// direction (dir.x, dir.y) was loaded twice a pass. Revert check:
    /// without the loads at the head, both are between LoopHead and
    /// BackEdge and this fails.
    #[test]
    fn a_uniform_read_in_a_loop_is_loaded_before_its_head() {
        use crate::shaderc::online::v3d::select::{select_fragment, Pressure, VOp, QUNIFORM_UNIFORM};
        const VS: &str = include_str!("../../../../tools/shaders/femtovg/main.vert");
        const FS: &str = include_str!("../../../../tools/shaders/femtovg/filter_image.nodiscard.frag");
        store::with_scratch(|a| {
            let fsrc = a.alloc_str(FS).unwrap();
            let vsrc = a.alloc_str(VS).unwrap();
            let _ = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
            let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
            let (fm, trips) = unrolled(&fr.module, a).expect("the loop's trip count");
            let fsp = prepare_fragment_with(fm, trips, 0, a).expect("prepares");
            let inputs = fragment_inputs(&fsp, a).expect("inputs");
            let sel = select_fragment(&fsp, inputs, 0, 0, Pressure::None, a).expect("selects");
            let head = sel.ops.iter().position(|o| *o == VOp::LoopHead).expect("a loop");
            let edge = sel.ops.iter().position(|o| matches!(o, VOp::BackEdge { .. })).expect("a back edge");
            let user = |o: &VOp| matches!(o, VOp::Ldunif { u, .. } if u.contents == QUNIFORM_UNIFORM);
            let inside = sel.ops[head..edge].iter().filter(|o| user(o)).count();
            let before = sel.ops[..head].iter().filter(|o| user(o)).count();
            assert_eq!(inside, 0, "no user uniform loaded in the body: {:#?}", &sel.ops[head..edge]);
            assert!(before >= 2, "dir.x and dir.y before the head: {before}");
        })
        .expect("scratch");
    }

    /// One flag push serves every conditional move that follows it while
    /// it holds (select.rs Sel::push): a vec4 select on one condition is ONE
    /// push and four conditional moves. A texture look-up in between (its
    /// thread switch loses the flags) makes the same condition push again.
    /// And no plain move copies a register onto itself (sched.rs drops the
    /// select's else move that coalescing made `mov rX, rX`). Revert checks:
    /// without the reuse the first program has 4 pushes; reusing across the
    /// thread switch leaves the second with 1; without the drop the third
    /// has 6 `mov rX, rX`.
    #[test]
    fn a_flag_push_is_reused_until_something_changes_it() {
        const VS: &str = "attribute vec4 p;\nvarying vec4 v;\nvoid main() { v = p; gl_Position = p; }\n";
        const FS1: &str = "precision mediump float;\nvarying vec4 v;\nuniform vec4 u;\n\
            void main() { gl_FragColor = u.x > 0.5 ? v : v.wzyx; }\n";
        const FS2: &str = "precision mediump float;\nvarying vec4 v;\nuniform vec4 u;\nuniform sampler2D s;\n\
            void main() { float a = u.x > 0.5 ? v.x : v.y; vec4 t = texture2D(s, v.xy); \
            float b = u.x > 0.5 ? t.x : v.z; gl_FragColor = vec4(a, b, 0.0, 1.0); }\n";
        let pushes = |fs: &str| -> (usize, usize) {
            let mut out = (0, 0);
            with_program(VS, fs, Prim::Triangles, |p| {
                let p = p.expect("compiles");
                check_all(p);
                let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
                let push = ops.iter().filter(|o| o.contains(".push")).count();
                let self_mov = ops
                    .iter()
                    .filter(|o| {
                        o.split(';').any(|part| {
                            let w: Vec<&str> = part.split([' ', ',']).filter(|x| !x.is_empty()).collect();
                            w.len() == 3 && w[0] == "mov" && w[1] == w[2]
                        })
                    })
                    .count();
                out = (push, self_mov);
            });
            out
        };
        assert_eq!(pushes(FS1), (1, 0), "one push for the four lanes, and no mov rX, rX");
        assert_eq!(pushes(FS2).0, 2, "the same test pushed again after the look-up's thread switch");
        /* FemtoVG's texType shape: the texel's own value is the else of two
         * selects and dead after, so coalescing gives the else move one
         * register for source and destination (6 of them without the drop) */
        const FS3: &str = "precision mediump float;\nvarying vec4 v;\nuniform vec4 u;\nuniform sampler2D s;\n\
            void main() { vec4 c = texture2D(s, v.xy); int k = int(u.x); \
            if (k == 1) c = vec4(c.xyz * c.w, c.w); if (k == 2) c = vec4(c.x); gl_FragColor = c * u.y; }\n";
        assert_eq!(pushes(FS3), (2, 0), "one push per test, and no mov rX, rX");
    }

    /// `LodKey::ret32` (a depth texture's R32F storage, Mesa's return size
    /// 32): a keyed binding's look-up sets TMU Config Parameter 1's "Output
    /// Type 32-bit" (bit 0, v3d_packet.xml: P1 0x5 instead of 0x4), asks one
    /// word per channel in P0 (0xf for a vec4 instead of 0x3), reads them with
    /// one ldtmu each (4 instead of 2), and a channel is its word: the TLB
    /// write packs `r0, r1`, not the f16 halves `r0.l, r0.h`. A key bit at a
    /// binding the shader does not read changes nothing, and no key compiles
    /// the program as before. Revert checks: without the P1 bit or with the
    /// f16 word mask the first assertion fails; reading lane l / 2 fails the
    /// pack.
    #[test]
    fn a_ret32_binding_reads_one_32_bit_word_per_channel() {
        const VS: &str = "attribute vec4 p;\nvarying vec4 v;\nvoid main() { v = p; gl_Position = p; }\n";
        const FS: &str = "precision mediump float;\nvarying vec4 v;\nuniform sampler2D s;\n\
            void main() { gl_FragColor = texture2D(s, v.xy); }\n";
        let compile = |ret32: u32| -> (Vec<(u32, u32)>, Vec<String>) {
            let _serial = store::test_lock();
            let key = crate::shaderc::LodKey { ret32, ..crate::shaderc::LodKey::NONE };
            let old = crate::shaderc::set_compile_lod_key(key);
            let mut out = (Vec::new(), Vec::new());
            with_program(VS, FS, Prim::Triangles, |p| {
                let p = p.expect("compiles");
                check_all(p);
                out.0 =
                    p.fs.code
                        .uniforms
                        .iter()
                        .filter(|u| u.contents == 40 || u.contents == 41)
                        .map(|u| (u.contents, u.data))
                        .collect();
                out.1 = p.fs.code.instrs.iter().map(text).collect();
            });
            crate::shaderc::set_compile_lod_key(old);
            out
        };
        let count = |ops: &[String], w: &str| ops.iter().filter(|o| o.contains(w)).count();
        let (plain_cfg, plain) = compile(0);
        let (keyed_cfg, keyed) = compile(1);
        let (other_cfg, other) = compile(2);
        assert_eq!(plain_cfg, [(40, 0x3), (41, 0x4)], "f16: two words, 16-bit output");
        assert_eq!(keyed_cfg, [(40, 0xf), (41, 0x5)], "32-bit: four words, Output Type 32-bit");
        assert_eq!((count(&plain, "ldtmu"), count(&keyed, "ldtmu")), (2, 4));
        assert!(count(&plain, "r0.l, r0.h") == 1 && count(&keyed, ".l") == 0 && count(&keyed, ".h") == 0, "{keyed:?}");
        assert_eq!(count(&keyed, "vfpack tlb, r0, r1"), 1, "{keyed:?}");
        assert_eq!((other_cfg, other), (plain_cfg, plain), "a key bit at a binding not read changes nothing");
    }

    /// The fragment key is [`compile_program_keyed`]'s argument and never the
    /// ambient compile key (issue #10540: tests on parallel threads changed
    /// each other's code through it). With the ambient key 0 the argument's
    /// `ret32` bit gives the 32-bit look-up, and with the ambient bit set an
    /// argument of 0 keeps the f16 one. Revert check: `Sel::ret32` read from
    /// `compile_lod_key()` in select_fragment_keyed fails both assertions.
    #[test]
    fn the_fragment_key_is_the_argument_not_the_ambient_key() {
        const VS: &str = "attribute vec4 p;\nvarying vec4 v;\nvoid main() { v = p; gl_Position = p; }\n";
        const FS: &str = "precision mediump float;\nvarying vec4 v;\nuniform sampler2D s;\n\
            void main() { gl_FragColor = texture2D(s, v.xy); }\n";
        let compile = |ambient: u32, argument: u32| -> Vec<(u32, u32)> {
            let _serial = store::test_lock();
            let key = |ret32| crate::shaderc::LodKey { ret32, ..crate::shaderc::LodKey::NONE };
            let old = crate::shaderc::set_compile_lod_key(key(ambient));
            let cfg = store::with_scratch(|a| {
                let vs = a.alloc_str(VS).unwrap();
                let fs = a.alloc_str(FS).unwrap();
                let v = lower::compile_to_ir(a, Stage::Vertex, vs).map_err(|e| e.msg).unwrap();
                let fr = lower::compile_to_ir(a, Stage::Fragment, fs).map_err(|e| e.msg).unwrap();
                let p = compile_program_keyed(
                    &v.module,
                    &fr.module,
                    Prim::Triangles,
                    TARGET,
                    crate::shaderc::LodKey::NONE,
                    key(argument),
                    a,
                )
                .expect("compiles");
                check_all(&p);
                p.fs.code
                    .uniforms
                    .iter()
                    .filter(|u| u.contents == 40 || u.contents == 41)
                    .map(|u| (u.contents, u.data))
                    .collect()
            })
            .expect("scratch");
            crate::shaderc::set_compile_lod_key(old);
            cfg
        };
        assert_eq!(compile(0, 1), [(40, 0xf), (41, 0x5)], "the argument's bit alone: 32-bit, four words");
        assert_eq!(compile(1, 0), [(40, 0x3), (41, 0x4)], "the ambient bit alone: f16, two words");
    }

    /// The vertex twin of [`a_ret32_binding_reads_one_32_bit_word_per_channel`]
    /// (docs/notes/v3d-vs-ret32.md): the vertex key's `ret32` reaches both the
    /// vertex and the coordinate shader (the position reads the look-up, so
    /// the coordinate shader samples too): P0 0xf, P1 0x5, four ldtmu and no
    /// f16 half read in each, where key 0 keeps 0x3 / 0x4 and two ldtmu. The
    /// ambient (fragment) key does not key the vertex stage: the stages
    /// number their bindings apart. A key bit at a binding the vertex shader
    /// does not read changes nothing. Revert checks: `Sel::ret32` left 0 in
    /// select_vertex fails the keyed assertions; the coordinate shader
    /// compiled without the key fails its half.
    #[test]
    fn a_ret32_vertex_binding_reads_one_32_bit_word_per_channel() {
        const VS: &str = "attribute vec4 p;\nuniform sampler2D s;\nvarying vec4 v;\n\
            void main() { v = texture2DLod(s, p.xy, 0.0); gl_Position = p + v; }\n";
        const FS: &str = "precision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }\n";
        type Streams = (Vec<(u32, u32)>, Vec<String>);
        let compile = |vs_ret32: u32, fs_ret32: u32| -> [Streams; 2] {
            let _serial = store::test_lock();
            store::with_scratch(|a| {
                let vs = a.alloc_str(VS).unwrap();
                let fs = a.alloc_str(FS).unwrap();
                let v = lower::compile_to_ir(a, Stage::Vertex, vs).map_err(|e| e.msg).unwrap();
                let fr = lower::compile_to_ir(a, Stage::Fragment, fs).map_err(|e| e.msg).unwrap();
                let key = |ret32| crate::shaderc::LodKey { ret32, ..crate::shaderc::LodKey::NONE };
                let p = compile_program_keyed(
                    &v.module,
                    &fr.module,
                    Prim::Triangles,
                    TARGET,
                    key(vs_ret32),
                    key(fs_ret32),
                    a,
                )
                .expect("compiles");
                check_all(&p);
                let of = |c: &Code<'_>| -> Streams {
                    (
                        c.uniforms
                            .iter()
                            .filter(|u| u.contents == 40 || u.contents == 41)
                            .map(|u| (u.contents, u.data))
                            .collect(),
                        c.instrs.iter().map(text).collect(),
                    )
                };
                [of(&p.vs.code), of(&p.cs.code)]
            })
            .expect("scratch")
        };
        let count = |ops: &[String], w: &str| ops.iter().filter(|o| o.contains(w)).count();
        let plain = compile(0, 0);
        let keyed = compile(1, 0);
        for (which, (p, k)) in ["vs", "cs"].iter().zip(plain.iter().zip(keyed.iter())) {
            assert_eq!(p.0, [(40, 0x3), (41, 0x4)], "{which}: f16, two words, 16-bit output");
            assert_eq!(k.0, [(40, 0xf), (41, 0x5)], "{which}: 32-bit, four words, Output Type 32-bit");
            assert_eq!((count(&p.1, "ldtmu"), count(&k.1, "ldtmu")), (2, 4), "{which}");
            assert!(count(&k.1, ".l") == 0 && count(&k.1, ".h") == 0, "{which}: no f16 half read {:?}", k.1);
        }
        assert_eq!(compile(0, 1), plain, "the fragment key does not key the vertex stage");
        assert_eq!(compile(2, 0), plain, "a key bit at a binding not read changes nothing");
    }

    /// abs() is an input unpack on the operation that reads it (select.rs
    /// fold_unpacks, Mesa's copy propagation of the unpacking move): FSUB, FMAX
    /// and FMUL read `.abs` straight from the varying's register, and only
    /// FFLOOR, which has no ABS code, keeps the `fmov .abs`. The program
    /// runs in the interpreter on inputs of both signs, so a read that lost
    /// its `.abs` (or took it where the hardware has none) shows in the
    /// colour. Revert check: without the fold there are 4 `fmov .abs`.
    /// A second program is `max(a, a)`: FMAX of two identical inputs has no
    /// encoding (encode.rs: the order of the inputs is the opcode), and it
    /// was refused at scheduling (NotEncodable, ReadsBackAs) until prepare
    /// made it `a` (nir_opt_algebraic's fmax(a, a) rule).
    #[test]
    fn abs_is_the_readers_input_unpack() {
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
        const VS: &str = "attribute vec4 p;\nvarying vec4 v;\nvoid main() { v = p; gl_Position = p; }\n";
        const FS: &str = "precision highp float;\nvarying vec4 v;\n\
            void main() { gl_FragColor = vec4(1.0 - abs(v.x), max(abs(v.y), 0.25), abs(v.z) * v.y, \
            floor(abs(v.w))); }\n";
        const FS2: &str = "precision highp float;\nvarying vec4 v;\n\
            void main() { float a = abs(v.x); gl_FragColor = vec4(max(a, a), v.y, v.z, v.w); }\n";
        /* per lane and component: both signs, multiples of 1/8 */
        let value = |l: usize, i: usize| (l as f32 - 8.0 + 0.25 * i as f32) / 2.0;
        store::with_scratch(|a| {
            let vsrc = a.alloc_str(VS).unwrap();
            let fsrc = a.alloc_str(FS).unwrap();
            let v = lower::compile_to_ir(a, Stage::Vertex, vsrc).map_err(|e| e.msg).unwrap();
            let fr = lower::compile_to_ir(a, Stage::Fragment, fsrc).map_err(|e| e.msg).unwrap();
            let p = compile_program(&v.module, &fr.module, Prim::Triangles, TARGET, a).expect("compiles");
            check_all(&p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let fmov_abs =
                ops.iter().filter(|o| o.split(';').any(|x| x.contains("fmov") && x.contains(".abs"))).count();
            assert_eq!(fmov_abs, 1, "only FFLOOR's operand is moved: {ops:#?}");
            let reads: usize = ops.iter().map(|o| o.matches(".abs").count()).sum();
            assert_eq!(reads, 4, "FSUB, FMAX, FMUL and the move read .abs: {ops:#?}");
            let uniforms: Vec<u32> =
                p.fs.code
                    .uniforms
                    .iter()
                    .map(|u| match u.contents {
                        0 => u.data,
                        c => panic!("uniform contents {c} not modelled here"),
                    })
                    .collect();
            let varyings = (0..4)
                .map(|i| Varying { vary: core::array::from_fn(|l| value(l, i).to_bits()), c: [0; LANES] })
                .collect();
            let inputs = FsInputs {
                w: [1.0f32.to_bits(); LANES],
                w_centroid: [1.0f32.to_bits(); LANES],
                z: [0; LANES],
                x: [0; LANES],
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings,
            };
            let env = Env { threads: p.fs.threads, ..Env::default() };
            let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env)
                .expect("runs");
            let h = |x: f32| u32::from(sim::f32_to_half(x));
            for l in 0..LANES {
                let [x, y, z, w] = [0, 1, 2, 3].map(|i| value(l, i));
                let c = [1.0 - x.abs(), y.abs().max(0.25), z.abs() * y, w.abs().floor()];
                let want = [h(c[0]) | h(c[1]) << 16, h(c[2]) | h(c[3]) << 16];
                let got = [o.tlb[0].value[l].unwrap(), o.tlb[1].value[l].unwrap()];
                assert_eq!(got, want, "lane {l}: inputs {x} {y} {z} {w}");
            }
            assert!((0..LANES).any(|l| value(l, 0) < 0.0) && (0..LANES).any(|l| value(l, 0) > 0.0), "both signs");
        })
        .expect("scratch");
        with_program(VS, FS2, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            assert!(!ops.iter().any(|o| o.contains("fmax")), "max(a, a) is a: {ops:#?}");
        });
    }

    /// Runs the ES 3.00 fragment shader `fs` (reading `in vec4 v`) in the
    /// interpreter on 16 lanes, varying component c of lane l being
    /// `input(l)[c]`, and checks each lane's colour against `want` of those
    /// inputs (the RT is f16, so every wanted value is exact in f16).
    #[cfg(not(feature = "report-es2"))]
    fn run_es3_fs(fs: &str, input: impl Fn(usize) -> [f32; 4], want: impl Fn([f32; 4]) -> [f32; 4]) {
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
        const VS: &str = "#version 300 es\nin vec4 p;\nout vec4 v;\nvoid main() { v = p; gl_Position = p; }\n";
        with_program(VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let uniforms: Vec<u32> =
                p.fs.code
                    .uniforms
                    .iter()
                    .map(|u| match u.contents {
                        0 => u.data,
                        c => panic!("uniform contents {c} not modelled here"),
                    })
                    .collect();
            let varyings =
                p.fs.input_slots
                    .iter()
                    .map(|&(_, comp)| Varying {
                        vary: core::array::from_fn(|l| input(l)[comp as usize].to_bits()),
                        c: [0; LANES],
                    })
                    .collect();
            let inputs = FsInputs {
                w: [1.0f32.to_bits(); LANES],
                w_centroid: [1.0f32.to_bits(); LANES],
                z: [0; LANES],
                x: [0; LANES],
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings,
            };
            let env = Env { threads: p.fs.threads, ..Env::default() };
            let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env)
                .expect("runs");
            let h = |x: f32| u32::from(sim::f32_to_half(x));
            for l in 0..LANES {
                let c = want(input(l));
                let wanted = [h(c[0]) | h(c[1]) << 16, h(c[2]) | h(c[3]) << 16];
                let got = [o.tlb[0].value[l].unwrap(), o.tlb[1].value[l].unwrap()];
                assert_eq!(got, wanted, "lane {l}: inputs {:?}, want {c:?}: {fs}", input(l));
            }
        });
    }

    /// GLSL ES 3.00's `trunc`, integer shifts, integer and unsigned
    /// min/max, `~` and the unsigned orderings, each Mesa's one operation
    /// (nir_to_vir.c: FTRUNC, SHL, ASR, SHR, MIN, MAX, UMIN, UMAX, NOT;
    /// ult32 / uge32 as SUB.pushc), run in the interpreter on both signs
    /// (the shift right of a negative int is arithmetic, of a uint
    /// logical). Revert check: with these out of prepare.rs SELECTED the
    /// programs are refused (`NotYet("Ftrunc")`, `NotYet("Ishl")`, the
    /// dEQP corpus's 8 indexing and 2 constant_expressions refusals); with
    /// Ule's operands in Ult's order the third program fails at lane 0.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn trunc_shifts_and_integer_min_max_are_one_operation_each() {
        let head = "#version 300 es\nprecision highp float;\nprecision highp int;\nin vec4 v;\n\
                    layout(location = 0) out vec4 o;\nvoid main() { int i = int(v.y); uint u = uint(v.z); ";
        /* x: non-integers of both signs; y: -8..7; z: 0..15; w: 3 */
        let input = |l: usize| [(l as f32 - 8.0) * 0.75 + 0.125, l as f32 - 8.0, l as f32, 3.0];
        let trunc_shift = std::format!(
            "{head} o = vec4(trunc(v.x), float(i << 2), float(i >> 1), float(u >> 1u) + float(i << int(v.w))); }}"
        );
        run_es3_fs(&trunc_shift, input, |[x, y, z, w]| {
            let (i, u) = (y as i32, z as u32);
            [x.trunc(), (i << 2) as f32, (i >> 1) as f32, (u >> 1) as f32 + (i << w as i32) as f32]
        });
        let min_max = std::format!(
            "{head} o = vec4(float(min(i, -2)), float(max(i, 1)), float(min(u, 5u)), float(max(u, 9u))); }}"
        );
        run_es3_fs(&min_max, input, |[_, y, z, _]| {
            let (i, u) = (y as i32, z as u32);
            [i.min(-2) as f32, i.max(1) as f32, u.min(5) as f32, u.max(9) as f32]
        });
        let not_cmp =
            std::format!("{head} o = vec4(float(~i), u < 5u ? 1.0 : 0.0, u <= 5u ? 1.0 : 0.0, float(~u & 7u)); }}");
        run_es3_fs(&not_cmp, input, |[_, y, z, _]| {
            let (i, u) = (y as i32, z as u32);
            [(!i) as f32, f32::from(u8::from(u < 5)), f32::from(u8::from(u <= 5)), (!u & 7) as f32]
        });
        assert!(input(0)[0] < 0.0 && input(15)[0] > 0.0 && input(0)[1] < 0.0, "both signs");
        /* gl_test 199's fragment shader, from the file it compiles, on the
         * case's v = (2.75, -6, 200, 0): (0.5, 0.25, 45/64, 50/64) */
        run_es3_fs(
            include_str!("../../../../tools/shaders/gltest/es3trunc_fs.frag"),
            |_| [2.75, -6.0, 200.0, 0.0],
            |_| [0.5, 0.25, 45.0 / 64.0, 50.0 / 64.0],
        );
    }

    /// A look-up inside a uniform branch's arm (step (b)): the `if` is a
    /// branch, as Mesa never flattens an `if` with a look-up in an arm
    /// (nir_opt_peephole_select), and the look-up's switch, which the arm
    /// may skip, is not the last one (Mesa's last_thrsw_at_top_level is
    /// false in control flow): a new pair follows the `if`, after every
    /// forward branch's target. Then gl_test 148's own shader
    /// (es100/texbranch.frag) at 4 threads, its loop kept, in the
    /// interpreter with the case's three draws: each gives the case's
    /// colour, and a look-up in an untaken arm or a pass past the break is
    /// not requested (8, 1 and 50 look-ups). Revert checks: with the in-arm
    /// switch taken as the last one, verify refuses the program ("the
    /// last-thread-switch pair where a forward branch skips it"); with
    /// look-ups kept out of branch arms, no branch. verify.rs's two new
    /// refusals are also checked directly, on the compiled programs with
    /// the pair moved into the arm and into the loop body.
    #[test]
    fn a_look_up_in_a_uniform_branch_switches_again_after_it() {
        let vs = "attribute vec2 a_uv; varying vec2 v_uv; \
                  void main() { v_uv = a_uv; gl_Position = vec4(a_uv, 0.0, 1.0); }";
        let fs = "precision mediump float; uniform float u; uniform sampler2D t; varying vec2 v_uv; \
                  void main() { vec4 c = vec4(0.25); if (u > 0.5) { c = texture2D(t, v_uv); } gl_FragColor = c; }";
        with_program(vs, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            assert!(!c.fwd_branches.is_empty(), "the `if` is a branch");
            let (thrsw, ldtmu) = thrsw_shape(c);
            let end = c.fwd_branches.iter().map(|&(_, t)| t as usize).max().unwrap();
            let pair: Vec<usize> = thrsw.windows(2).filter(|w| w[1] == w[0] + 1).map(|w| w[0]).collect();
            assert_eq!(pair.len(), 1, "one last-thread-switch pair: {thrsw:?}");
            assert!(pair[0] >= end, "the pair after the arm (targets end at {end}): {thrsw:?}");
            assert!(ldtmu.is_some_and(|l| l < end), "the look-up inside the arm: {ldtmu:?}, {end}");
            assert!(!p.fs.single_seg);
            /* verify.rs's rule, directly: the same program with its pair moved
             * between the branch's delay slots and its target is refused */
            let rule = |prog: &[Instr], edges: &[(u32, u32)], fwd: &[(u32, u32)]| {
                branches_are_structured(prog, edges, fwd).map_err(|e| e.rule)
            };
            assert_eq!(rule(c.instrs, c.back_edges, c.fwd_branches), Ok(()));
            let (b, t) = c.fwd_branches[0];
            let at = pair_site(c.instrs, b as usize + 4, t as usize).expect("two ALU words in the arm");
            assert_eq!(
                rule(&pair_moved(c.instrs, at), c.back_edges, c.fwd_branches),
                Err("the last-thread-switch pair where a forward branch skips it")
            );
        });
        /* gl_test 148 texbranch: its shader in the interpreter, the case's
         * three draws, with its two one-texel textures (ta binding 0, tb 1) */
        use crate::shaderc::online::texref::{Level, MinFilter};
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Texture, LANES};
        static TEXBRANCH_VS: &str = include_str!("../../../../tools/shaders/es100/deriv.vert");
        static TEXBRANCH_FS: &str = include_str!("../../../../tools/shaders/es100/texbranch.frag");
        const TA: [f32; 4] = [0.8, 0.6, 0.0, 1.0];
        const TB: [f32; 4] = [0.2, 0.0, 1.0, 1.0];
        let one_texel = |c: [f32; 4]| Texture {
            cube: false,
            min: MinFilter::Nearest,
            levels: vec![Level { width: 1, height: 1, faces: vec![vec![c]] }],
        };
        with_program(TEXBRANCH_VS, TEXBRANCH_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            assert_eq!(p.fs.threads, 4, "4 threads, as Mesa's filter_image");
            assert!(!c.back_edges.is_empty(), "the 24-pass loop is kept as a loop");
            /* verify.rs's rule: the pair moved into the loop body is refused */
            let (b, h) = c.back_edges[0];
            let at = pair_site(c.instrs, h as usize, b as usize).expect("two ALU words in the loop body");
            assert_eq!(
                branches_are_structured(&pair_moved(c.instrs, at), c.back_edges, c.fwd_branches).map_err(|e| e.rule),
                Err("the last-thread-switch pair in a loop body")
            );
            assert!(c.fwd_branches.len() >= 4, "the two ifs and the loop's break guard branch: {:?}", c.fwd_branches);
            /* (u, the colour the case reads back) */
            let draws: [([f32; 4], [f32; 3]); 3] = [
                ([1.0, 1.0, 4.0, 0.0], [TA[0], TA[1], 6.0 / 48.0]),
                ([0.0, 0.0, 1.0, 0.0], [TB[0], 0.0, 0.0]),
                ([0.0, 1.0, 25.0, 0.0], [TB[0], TA[1], 1.0]),
            ];
            let mut executed = Vec::new();
            for (u, want) in draws {
                let stream: Vec<u32> = c
                    .uniforms
                    .iter()
                    .map(|w| match w.contents {
                        0 | 40 | 41 => w.data,
                        1 => u[w.data as usize].to_bits(),
                        k => panic!("uniform contents {k} not modelled here"),
                    })
                    .collect();
                let inputs = FsInputs {
                    w: [1.0f32.to_bits(); LANES],
                    w_centroid: [1.0f32.to_bits(); LANES],
                    z: [0; LANES],
                    x: [0; LANES],
                    y: [0; LANES],
                    back_facing: [false; LANES],
                    varyings: vec![],
                };
                let env = Env { threads: p.fs.threads, textures: vec![one_texel(TA), one_texel(TB)], ..Env::default() };
                let o =
                    sim::run(c.words, &stream, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env).expect("runs");
                let h = |x: f32| u32::from(sim::f32_to_half(x));
                let rg = h(want[0]) | h(want[1]) << 16;
                let ba = h(want[2]) | h(1.0) << 16;
                let got: Vec<_> = o.tlb.iter().map(|t| t.value).collect();
                assert_eq!(got, vec![[Some(rg); LANES], [Some(ba); LANES]], "gl_test 148, u = {u:?}");
                executed.push((o.instructions, o.tmu_lookups));
            }
            /* the draw that takes neither `if` nor a pass requests one look-up
             * (the else arm's); the full one 1 + 1 + 48 */
            assert_eq!(
                executed.iter().map(|e| e.1).collect::<Vec<_>>(),
                vec![1 + 1 + 6, 1, 1 + 1 + 48],
                "{executed:?}"
            );
        });
    }

    /// A THRSW goes onto one of the last three words already placed, which
    /// become its delay slots (sched.rs merge_back, Mesa's emit_thrsw), and
    /// a fragment shader's last look-up switch is its last-thread-switch
    /// pair (select.rs Sel::last_thrsw, Mesa's vir_restore_last_thrsw). For
    /// es100/textured that is Mesa's own shape (femtovg fill_image, Mesa
    /// words 15-18): the pair on the second `wrtmuc` and the T write, the S
    /// write in the last slot, the first `ldtmu` right after; three THRSW
    /// signals in all (the pair and the thrend). A fragment shader with no
    /// look-up gets a pair of its own, on the last words of its body.
    /// Revert checks: with every THRSW in a word of its own the pair is not
    /// on the `wrtmuc`; with a new pair at the end the count is not 3.
    #[test]
    fn a_thread_switch_takes_the_words_before_it_as_delay_slots() {
        static TEXTURED_VS: &str = include_str!("../../../../tools/shaders/es100/textured.vert");
        static TEXTURED_FS: &str = include_str!("../../../../tools/shaders/es100/textured.frag");
        let thrsw_at = |ops: &[String]| -> Vec<usize> {
            ops.iter().enumerate().filter(|(_, o)| o.contains("thrsw")).map(|(i, _)| i).collect()
        };
        /* Mesa's shape on the selected order (order.rs off); the list
         * order (on, what ships) moves both wrtmuc signals up to the
         * varyings, and the pair lands on the words before T, with the same
         * slots */
        for off in [true, false] {
            super::super::order::ORDER_OFF.with(|h| h.set(off));
            with_program(TEXTURED_VS, TEXTURED_FS, Prim::Triangles, |p| {
                let p = p.expect("compiles");
                check_all(p);
                let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
                let at = |s: &str| ops.iter().position(|o| o.contains(s)).unwrap();
                let sw = thrsw_at(&ops);
                assert_eq!(sw.len(), 3, "the look-up's pair and the thrend: {ops:#?}");
                assert_eq!(sw[1], sw[0] + 1, "a pair: {ops:#?}");
                if off {
                    assert!(ops[sw[0]].contains("wrtmuc"), "on the second wrtmuc: {ops:#?}");
                }
                assert_eq!(at("mov tmut"), sw[0] + 1, "T in slot 1: {ops:#?}");
                assert_eq!(at("mov tmus"), sw[0] + 2, "S in slot 2: {ops:#?}");
                assert_eq!(at("ldtmu"), sw[0] + 3, "the result read right after the slots: {ops:#?}");
            });
            super::super::order::ORDER_OFF.with(|h| h.set(false));
        }
        let fs = "precision mediump float;\nvarying vec4 v_color;\n\
            void main() { gl_FragColor = v_color * v_color.w + v_color.yzwx; }\n";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let sw = thrsw_at(&ops);
            assert_eq!(sw.len(), 3, "a pair of its own and the thrend: {ops:#?}");
            assert_eq!(sw[1], sw[0] + 1, "a pair: {ops:#?}");
            assert!(
                ops[sw[0]].split(';').take(2).any(|x| x.trim() != "nop"),
                "the pair is on a word of the body, not a word of its own: {ops:#?}"
            );
        });
    }

    /// A large `if` on a uniform condition is a branch round each arm
    /// (prepare.rs Walk::if_convert, select.rs SOp::IfBranch, sched.rs
    /// VOp::FwdBranch; Mesa's ntq_emit_uniform_if): `bu.anynap` to the else
    /// arm, `bu` over it at the end of the then arm, and one register per
    /// value the arms leave different. The program runs in the interpreter
    /// with the condition true and false; the inputs are multiples of 1/8,
    /// so every product is exact and the host computes the same colour. Each
    /// run executes fewer instructions than the program holds (an arm is
    /// skipped). Hand mutants that must be caught: the first branch's
    /// condition inverted (each run takes the other arm), and each branch
    /// with its uniform stream not moved (`ub` off), on the run where it is
    /// taken: the code after it reads the uniform of the arm it skipped (on
    /// the other run the mutant is equivalent). Controls: the
    /// same `if` with small arms, and with a varying condition, stays a
    /// select (no branch); and a large one whose values nothing reads leaves
    /// no branch at all (prepare.rs compact, femtovg's stencil: without it
    /// the empty skeleton cost 6 to 10 instructions). A third program reads gl_FragCoord.x in the
    /// then arm and again after the `if`: the second read must not reuse the
    /// first (prepare.rs: FXCD is computed where it stands, so it is reused
    /// from an open region only), or the else path reads a register nothing
    /// wrote. Revert check: with FragCoord deduplicated from anywhere, as
    /// before, the else run of that program fails. And verify.rs's rules for
    /// forward branches, each broken one way on the first program. Last,
    /// gl_test 142's own shader (es100/unibranch.frag) is a branch, and each
    /// arm gives the colour the case expects.
    #[test]
    fn a_large_uniform_if_is_a_branch_round_each_arm() {
        use crate::shaderc::online::v3d::isa::{Branch, BranchDest};
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
        const VS: &str = "attribute vec4 p;\nvarying vec4 v;\nvoid main() { v = p; gl_Position = p; }\n";
        let fs = |cond: &str, then_: &str, else_: &str| {
            std::format!(
                "precision highp float;\nvarying vec4 v;\nuniform vec4 u;\nvoid main() {{\n vec4 c;\n \
                 if ({cond}) {{ {then_} }} else {{ {else_} }}\n gl_FragColor = c * u.y;\n}}\n"
            )
        };
        /* each arm reads a uniform of its own (u.w, u.z): skipping either
         * one moves the uniform stream */
        const THEN: &str = "c = v * v.yzwx + v.zwxy * v.wxyz - v * u.w; c = c * c.yzwx + v;";
        const ELSE: &str = "c = v.wzyx * 2.0 - v * v.xxyy + v.zzww * u.z; c = c * c + v.yzwx;";
        const U_Z: f32 = 0.5;
        const U_W: f32 = 0.25;
        let value = |l: usize, i: usize| ((l as f32) - 7.0 + 2.0 * i as f32) / 8.0;
        let host = |l: usize, then_: bool| -> [f32; 4] {
            let v: [f32; 4] = core::array::from_fn(|i| value(l, i));
            let sw = |k: [usize; 4]| k.map(|i| v[i]);
            let (yzwx, zwxy, wxyz) = (sw([1, 2, 3, 0]), sw([2, 3, 0, 1]), sw([3, 0, 1, 2]));
            let (wzyx, xxyy, zzww) = (sw([3, 2, 1, 0]), sw([0, 0, 1, 1]), sw([2, 2, 3, 3]));
            if then_ {
                let c: [f32; 4] = core::array::from_fn(|i| v[i] * yzwx[i] + zwxy[i] * wxyz[i] - v[i] * U_W);
                core::array::from_fn(|i| c[i] * c[(i + 1) % 4] + v[i])
            } else {
                let c: [f32; 4] = core::array::from_fn(|i| wzyx[i] * 2.0 - v[i] * xxyy[i] + zzww[i] * U_Z);
                core::array::from_fn(|i| c[i] * c[i] + yzwx[i])
            }
        };
        /* the colour words of one run, or why it stopped */
        let fx = |l: usize| l as f32 + 0.5;
        let run = |words: &[u64], uniforms: &[Uniform], threads: u32, u: [f32; 4]| {
            let stream: Vec<u32> = uniforms
                .iter()
                .map(|w| match w.contents {
                    0 => w.data,
                    1 => u[w.data as usize].to_bits(),
                    c => panic!("uniform contents {c} not modelled here"),
                })
                .collect();
            let inputs = FsInputs {
                w: [1.0f32.to_bits(); LANES],
                w_centroid: [1.0f32.to_bits(); LANES],
                z: [0; LANES],
                x: core::array::from_fn(|l| fx(l).to_bits()),
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings: (0..4)
                    .map(|i| Varying { vary: core::array::from_fn(|l| value(l, i).to_bits()), c: [0; LANES] })
                    .collect(),
            };
            let env = Env { threads, ..Env::default() };
            sim::run(words, &stream, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env)
                .map(|o| (o.tlb.iter().map(|t| t.value).collect::<Vec<_>>(), o.instructions))
        };
        let h = |x: f32| Some(u32::from(sim::f32_to_half(x)));
        let want_with = |c: Vec<[f32; 4]>| -> Vec<[Option<u32>; LANES]> {
            [0, 2]
                .iter()
                .map(|&k| core::array::from_fn(|l| Some(h(c[l][k]).unwrap() | h(c[l][k + 1]).unwrap() << 16)))
                .collect()
        };
        let want = |then_: bool| want_with((0..LANES).map(|l| host(l, then_)).collect());
        with_program(VS, &fs("u.x > 0.5", THEN, ELSE), Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            let ops: Vec<String> = c.instrs.iter().map(text).collect();
            assert_eq!(c.fwd_branches.len(), 2, "to the else arm, and over it: {ops:#?}");
            assert!(ops.iter().any(|o| o.starts_with("bu.anynap")), "{ops:#?}");
            assert!(ops.iter().any(|o| o.starts_with("bu ")), "{ops:#?}");
            for then_ in [true, false] {
                let u = [if then_ { 1.0 } else { 0.0 }, 1.0, U_Z, U_W];
                let (got, executed) = run(c.words, c.uniforms, p.fs.threads, u).expect("runs");
                assert_eq!(got, want(then_), "then arm taken: {then_}");
                assert!(executed < c.instrs.len(), "{executed} of {} executed: an arm is skipped", c.instrs.len());
            }
            /* the mutants */
            let mutate = |b: u32, f: &dyn Fn(&mut Branch)| {
                let mut instrs = c.instrs.to_vec();
                let Instr::Branch(br) = &mut instrs[b as usize] else { panic!("a branch") };
                f(br);
                let mut words = std::vec![0u64; instrs.len()];
                encode_program(&instrs, &mut words).expect("encodes");
                words
            };
            let (to_else, over_else) = (c.fwd_branches[0].0, c.fwd_branches[1].0);
            let flipped = mutate(to_else, &|br| {
                br.cond = if br.cond == BranchCond::AnyNA { BranchCond::AnyA } else { BranchCond::AnyNA }
            });
            let unmoved = |b: u32| {
                mutate(b, &|br| {
                    br.ub = false;
                    br.bdu = BranchDest::Abs;
                })
            };
            for then_ in [true, false] {
                let u = [if then_ { 1.0 } else { 0.0 }, 1.0, U_Z, U_W];
                /* caught: the run stops, or its colour is not the right one */
                let caught = |words: &[u64]| run(words, c.uniforms, p.fs.threads, u).map(|r| r.0) != Ok(want(then_));
                assert!(caught(&flipped), "the inverted branch, then {then_}");
                let taken = if then_ { over_else } else { to_else };
                assert!(caught(&unmoved(taken)), "the stream not moved, then {then_}");
            }
            /* the verifier's rules */
            let rule = |prog: &[Instr], edges: &[(u32, u32)], fwd: &[(u32, u32)]| {
                branches_are_structured(prog, edges, fwd).map_err(|e| e.rule)
            };
            let (b, t) = c.fwd_branches[0];
            assert_eq!(rule(c.instrs, &[], c.fwd_branches), Ok(()));
            assert_eq!(
                rule(c.instrs, &[], &[]),
                Err("a branch that is neither a loop's back edge nor a forward branch")
            );
            assert_eq!(
                rule(c.instrs, &[], &[(b, t + 1), c.fwd_branches[1]]),
                Err("a forward branch whose target is not its label")
            );
            let mut prog = c.instrs.to_vec();
            let Instr::Branch(br) = &mut prog[b as usize] else { panic!("a branch") };
            br.offset = (-8i32) as u32;
            assert_eq!(
                rule(&prog, &[], &[(b, b + 3), c.fwd_branches[1]]),
                Err("a forward branch that is not forward inside the program")
            );
            /* a loop body (as recorded) holding the target and not the branch */
            assert_eq!(rule(c.instrs, &[(t, t)], c.fwd_branches), Err("a forward branch into a loop body"));
        });
        /* gl_FragCoord.x in the then arm and after the `if` */
        let fs_xy = std::format!(
            "precision highp float;\nvarying vec4 v;\nuniform vec4 u;\nvoid main() {{\n vec4 c;\n \
             if (u.x > 0.5) {{ {THEN} c.x = c.x + gl_FragCoord.x; }} else {{ {ELSE} }}\n \
             gl_FragColor = c * u.y + vec4(gl_FragCoord.x);\n}}\n"
        );
        with_program(VS, &fs_xy, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            assert_eq!(c.fwd_branches.len(), 2);
            for then_ in [true, false] {
                let u = [if then_ { 1.0 } else { 0.0 }, 1.0, U_Z, U_W];
                let got = run(c.words, c.uniforms, p.fs.threads, u).map(|r| r.0);
                let colour = (0..LANES)
                    .map(|l| {
                        let mut k = host(l, then_);
                        if then_ {
                            k[0] += fx(l);
                        }
                        k.map(|x| x + fx(l))
                    })
                    .collect();
                assert_eq!(got, Ok(want_with(colour)), "gl_FragCoord after the if, then arm taken: {then_}");
            }
        });
        /* gl_test 142 unibranch: its shader, both arms */
        static UNIBRANCH_VS: &str = include_str!("../../../../tools/shaders/es100/deriv.vert");
        static UNIBRANCH_FS: &str = include_str!("../../../../tools/shaders/es100/unibranch.frag");
        let unibranch = |then_: bool, y: f32, z: f32, w: f32| -> [f32; 4] {
            let clamp = |x: f32| x.clamp(0.0, 1.0);
            if then_ {
                let a = [y, z, w, 0.5];
                let b: [f32; 4] = core::array::from_fn(|i| a[i] * a[(i + 1) % 4] + a[(i + 2) % 4] * a[(i + 3) % 4]);
                let c: [f32; 4] = core::array::from_fn(|i| b[i] * 0.5 - a[i] * 0.25 + a[3 - i] * 0.125);
                core::array::from_fn(|i| clamp(c[i] * c[(i + 1) % 4] + a[i] * 0.5))
            } else {
                let a = [w, z, y, 0.25];
                let b: [f32; 4] = core::array::from_fn(|i| a[i] * a[i] + a[(i + 1) % 4] * 0.5);
                let c: [f32; 4] =
                    core::array::from_fn(|i| b[i] * a[(i + 2) % 4] - a[i] * 0.125 + a[(i + 3) % 4] * 0.25);
                core::array::from_fn(|i| clamp(c[i] + c[(i + 1) % 4] * 0.25))
            }
        };
        with_program(UNIBRANCH_VS, UNIBRANCH_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            assert_eq!(c.fwd_branches.len(), 2, "gl_test 142's shader is a branch");
            for then_ in [true, false] {
                let (got, _) =
                    run(c.words, c.uniforms, p.fs.threads, [f32::from(u8::from(then_)), 0.9, 0.3, 0.6]).expect("runs");
                let k = unibranch(then_, 0.9, 0.3, 0.6);
                let colour = (0..LANES).map(|_| [k[0], k[1], k[2], 1.0]).collect();
                assert_eq!(got, want_with(colour), "gl_test 142, then arm taken: {then_}");
            }
        });
        /* controls: no branch */
        with_program(VS, &fs("u.x > 0.5", "c = v * 2.0;", "c = v * 0.5;"), Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!(p.fs.code.fwd_branches.is_empty(), "small arms are selects");
        });
        with_program(VS, &fs("v.x > 0.5", THEN, ELSE), Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!(p.fs.code.fwd_branches.is_empty(), "a varying condition is a select");
        });
        let dead = "precision highp float;\nvarying vec4 v;\nuniform vec4 u;\nvoid main() {\n vec4 c;\n \
            if (u.x > 0.5) { c = v * v.yzwx + v.zwxy * v.wxyz; c = c * c.yzwx + v; } \
            else { c = v.wzyx * 2.0 - v * v.xxyy + v.zzww; c = c * c + v.yzwx; }\n \
            gl_FragColor = v;\n}\n";
        with_program(VS, dead, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert!(p.fs.code.fwd_branches.is_empty(), "a branch whose values are all dead goes whole");
        });
    }

    /// Varyings take one word each, as in Mesa's listings: each `ldvary`
    /// moves into the word of the varying before it's FMUL (sched.rs
    /// ldvary_back, Mesa's fixup_pipelined_ldvary), which works because an
    /// ldvary's register is taken round-robin (alloc.rs). es100/textured's
    /// six inputs are read in words 0..=5, one per word, and its FADDs
    /// follow two words after their ldvary. Revert check: without the move
    /// every other word has one (0, 2, 4, ...).
    #[test]
    fn varyings_take_one_word_each() {
        static TEXTURED_VS: &str = include_str!("../../../../tools/shaders/es100/textured.vert");
        static TEXTURED_FS: &str = include_str!("../../../../tools/shaders/es100/textured.frag");
        with_program(TEXTURED_VS, TEXTURED_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            assert_eq!(p.fs.num_inputs, 6);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let at: Vec<usize> = ops.iter().enumerate().filter(|(_, o)| o.contains("ldvary")).map(|(i, _)| i).collect();
            assert_eq!(at, [0, 1, 2, 3, 4, 5], "one ldvary per word: {ops:#?}");
            for w in 2..=7 {
                assert!(ops[w].starts_with("fadd ") && ops[w].contains(", r5"), "word {w} is a FADD of r5: {ops:#?}");
            }
        });
    }

    /// textureSize of a 2D sampler (prepare.rs, Mesa's ntq_emit_txs): each
    /// lane is the base level's size, a uniform word the driver fills
    /// (QUNIFORM_TEXTURE_WIDTH / _HEIGHT, data = the sampler's binding),
    /// minified as Mesa's ntq_minify does, max(size >> lod, 1). Run in the
    /// interpreter for a 64x16 texture at levels 0, 1 and 5; level 5 is past
    /// the height's chain (16 >> 5 = 0), so the clamp to 1 shows.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn texture_size_is_the_base_size_minified() {
        use crate::shaderc::online::v3d::select::{QUNIFORM_TEXTURE_HEIGHT, QUNIFORM_TEXTURE_WIDTH};
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, LANES};
        const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }\n";
        const FS: &str = "#version 300 es\nprecision highp float;\nuniform highp sampler2D t;\nuniform int lod;\n\
            layout(location = 0) out vec4 o;\n\
            void main() { ivec2 s = textureSize(t, lod); o = vec4(vec2(s) / 64.0, 0.0, 1.0); }\n";
        with_program(VS, FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            let words: Vec<(u32, u32)> = c.uniforms.iter().map(|u| (u.contents, u.data)).collect();
            assert!(
                words.contains(&(QUNIFORM_TEXTURE_WIDTH, 0)) && words.contains(&(QUNIFORM_TEXTURE_HEIGHT, 0)),
                "{words:?}"
            );
            let h = |x: f32| u32::from(sim::f32_to_half(x));
            for (lod, w, ht) in [(0i32, 64.0f32, 16.0f32), (1, 32.0, 8.0), (5, 2.0, 1.0)] {
                let stream: Vec<u32> = c
                    .uniforms
                    .iter()
                    .map(|u| match u.contents {
                        0 => u.data,
                        1 => lod as u32,
                        QUNIFORM_TEXTURE_WIDTH => 64,
                        QUNIFORM_TEXTURE_HEIGHT => 16,
                        k => panic!("uniform contents {k} not modelled here"),
                    })
                    .collect();
                let inputs = FsInputs {
                    w: [1.0f32.to_bits(); LANES],
                    w_centroid: [1.0f32.to_bits(); LANES],
                    z: [0; LANES],
                    x: [0; LANES],
                    y: [0; LANES],
                    back_facing: [false; LANES],
                    varyings: std::vec::Vec::new(),
                };
                let env = Env { threads: p.fs.threads, ..Env::default() };
                let o =
                    sim::run(c.words, &stream, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env).expect("runs");
                let want = [h(w / 64.0) | h(ht / 64.0) << 16, h(0.0) | h(1.0) << 16];
                for l in 0..LANES {
                    assert_eq!([o.tlb[0].value[l], o.tlb[1].value[l]], want.map(Some), "lod {lod}, lane {l}");
                }
            }
        });
    }

    /// textureSize of a 3D and of a 2D-array sampler (Mesa's ntq_emit_txs):
    /// the third lane is the depth word (QUNIFORM_TEXTURE_DEPTH), minified
    /// like width and height, or the layer count (_ARRAY_SIZE), which is
    /// not. Run for a 64x16x8 volume and a 64x16 array of 8 layers at
    /// levels 0, 1 and 5: the volume's depth goes 8, 4, 1 and the array's
    /// count stays 8. Revert check: minifying the array size gives 4 at
    /// level 1.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn texture_size_of_a_volume_and_an_array() {
        use crate::shaderc::online::v3d::select::{
            QUNIFORM_TEXTURE_ARRAY_SIZE, QUNIFORM_TEXTURE_DEPTH, QUNIFORM_TEXTURE_HEIGHT, QUNIFORM_TEXTURE_WIDTH,
        };
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, LANES};
        const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }\n";
        for (sampler, third) in [("sampler3D", QUNIFORM_TEXTURE_DEPTH), ("sampler2DArray", QUNIFORM_TEXTURE_ARRAY_SIZE)]
        {
            let fs = std::format!(
                "#version 300 es\nprecision highp float;\nuniform highp {sampler} t;\nuniform int lod;\n\
                 layout(location = 0) out vec4 o;\n\
                 void main() {{ ivec3 s = textureSize(t, lod); o = vec4(vec3(s) / 64.0, 1.0); }}\n"
            );
            with_program(VS, &fs, Prim::Triangles, |p| {
                let p = p.unwrap_or_else(|e| panic!("{sampler}: {e:?}"));
                check_all(p);
                let c = &p.fs.code;
                let words: Vec<(u32, u32)> = c.uniforms.iter().map(|u| (u.contents, u.data)).collect();
                assert!(words.contains(&(third, 0)), "{sampler}: {words:?}");
                let h = |x: f32| u32::from(sim::f32_to_half(x));
                for (lod, w, ht) in [(0i32, 64.0f32, 16.0f32), (1, 32.0, 8.0), (5, 2.0, 1.0)] {
                    let d = if third == QUNIFORM_TEXTURE_DEPTH { (8u32 >> lod).max(1) as f32 } else { 8.0 };
                    let stream: Vec<u32> = c
                        .uniforms
                        .iter()
                        .map(|u| match u.contents {
                            0 => u.data,
                            1 => lod as u32,
                            QUNIFORM_TEXTURE_WIDTH => 64,
                            QUNIFORM_TEXTURE_HEIGHT => 16,
                            QUNIFORM_TEXTURE_DEPTH | QUNIFORM_TEXTURE_ARRAY_SIZE => 8,
                            k => panic!("uniform contents {k} not modelled here"),
                        })
                        .collect();
                    let inputs = FsInputs {
                        w: [1.0f32.to_bits(); LANES],
                        w_centroid: [1.0f32.to_bits(); LANES],
                        z: [0; LANES],
                        x: [0; LANES],
                        y: [0; LANES],
                        back_facing: [false; LANES],
                        varyings: std::vec::Vec::new(),
                    };
                    let env = Env { threads: p.fs.threads, ..Env::default() };
                    let o = sim::run(c.words, &stream, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env)
                        .expect("runs");
                    let want = [h(w / 64.0) | h(ht / 64.0) << 16, h(d / 64.0) | h(1.0) << 16];
                    for l in 0..LANES {
                        assert_eq!(
                            [o.tlb[0].value[l], o.tlb[1].value[l]],
                            want.map(Some),
                            "{sampler} lod {lod}, lane {l}"
                        );
                    }
                }
            });
        }
    }

    /// The corpus's 2D-array and 3D sources compile (refused by name until
    /// the look-ups were selected) with the TMU writes Mesa's v3d_tex.c
    /// makes: an array's layer on TMUI, a 3D's r on TMUR with no TMUSCM
    /// (a cube's retire), texelFetch by TMUSF, an explicit level by
    /// TMUSLOD. Their word counts are printed beside Mesa's for the same
    /// source with es300/cube.vert (tools/v3d/qpu_counts_42.tsv); the
    /// programs themselves are compared with Mesa's in
    /// tests/v3d_sim_mesa.rs.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn the_corpus_array_and_3d_sources_compile() {
        static CUBE_VS: &str = include_str!("../../../../tools/shaders/es300/cube.vert");
        static ARRAY_FS: &str = include_str!("../../../../tools/shaders/es300/array.frag");
        static VOL_FS: &str = include_str!("../../../../tools/shaders/es300/vol.frag");
        static LAYERS2_FS: &str = include_str!("../../../../tools/shaders/es300/layers2.frag");
        static TEXSIZE_FS: &str = include_str!("../../../../tools/shaders/es300/texsize.frag");
        for (name, fs, mesa, has, hasnt) in [
            ("es300/array.frag", ARRAY_FS, 25usize, &["tmui", "tmusf", "tmus,"][..], &["tmur", "tmuscm"][..]),
            ("es300/vol.frag", VOL_FS, 25, &["tmur", "tmusf", "tmuslod", "tmus,"], &["tmui", "tmuscm"]),
            ("es300/layers2.frag", LAYERS2_FS, 27, &["tmui", "tmus,"], &["tmur", "tmuscm"]),
            ("es300/texsize.frag", TEXSIZE_FS, 18, &[], &["tmu"]),
        ] {
            with_program(CUBE_VS, fs, Prim::Triangles, |p| {
                let p = p.unwrap_or_else(|e| panic!("{name}: {e:?}"));
                check_all(p);
                let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
                for w in has {
                    assert!(ops.iter().any(|o| o.contains(w)), "{name} has {w}: {ops:#?}");
                }
                for w in hasnt {
                    assert!(!ops.iter().any(|o| o.contains(w)), "{name} has no {w}: {ops:#?}");
                }
                std::println!("{name}: {} words (Mesa {mesa})", ops.len());
            });
        }
    }

    /// dEQP-GLES2 uniform_api's nested_structs_arrays mat4/mat2 "both"
    /// program (es2fUniformApiTests.cpp's generator: struct arrays of mat4
    /// and mat2, every leaf compared in both stages), compiled with the list
    /// scheduler's order (order.rs) and without it: its scratch high-water
    /// with the order stays under twice the one without, and both compile.
    /// 26eca726 took 4.4x (2,995,032 against 680,440 bytes) and larger
    /// programs of the group ran the 4 MiB scratch out on the Pi 4 (UC6A:
    /// "out of compiler memory on this fragment shader"). Revert check: an
    /// edge for every earlier operation in order.rs runs the 4 MiB scratch
    /// out on this program ("compiles: OutOfScratch").
    #[test]
    fn deqps_nested_struct_arrays_program_keeps_the_order_passes_scratch_small() {
        const DECL: &str = "struct subSubStructType { mediump mat4 mss0; mediump mat2 mss1; };\n\
            struct subStructType { mediump mat2 ms0; mediump mat4 ms1[2]; subSubStructType ms2[2]; };\n\
            struct structType { mediump mat4 m0; subStructType m1; mediump mat2 m2; };\n\
            uniform structType u_var;\n\
            mediump float compare_float(mediump float a, mediump float b) { return abs(a - b) < 0.05 ? 1.0 : 0.0; }\n\
            mediump float compare_vec2(mediump vec2 a, mediump vec2 b) { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }\n\
            mediump float compare_vec4(mediump vec4 a, mediump vec4 b) { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }\n\
            mediump float compare_mat2(mediump mat2 a, mediump mat2 b) { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }\n\
            mediump float compare_mat4(mediump mat4 a, mediump mat4 b) { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }\n";
        let leaves: [(&str, u32); 9] = [
            ("u_var.m0", 4),
            ("u_var.m1.ms0", 2),
            ("u_var.m1.ms1[0]", 4),
            ("u_var.m1.ms1[1]", 4),
            ("u_var.m1.ms2[0].mss0", 4),
            ("u_var.m1.ms2[0].mss1", 2),
            ("u_var.m1.ms2[1].mss0", 4),
            ("u_var.m1.ms2[1].mss1", 2),
            ("u_var.m2", 2),
        ];
        let compares = |var: &str| -> String {
            let mut s = String::new();
            for (k, (name, n)) in leaves.iter().enumerate() {
                let vals: Vec<String> =
                    (0..n * n).map(|i| std::format!("{:.2}", ((k as u32 * 7 + i) % 19) as f32 / 10.0 - 0.9)).collect();
                s += &std::format!("\t{var} *= compare_mat{n}({name}, mat{n}({}));\n", vals.join(", "));
            }
            s
        };
        let vs = std::format!(
            "attribute highp vec4 a_position;\nvarying mediump float v_vtxOut;\n{DECL}\nvoid main (void)\n{{\n    gl_Position = a_position;\n    v_vtxOut = 1.0;\n{}}}\n",
            compares("v_vtxOut")
        );
        let fs = std::format!(
            "varying mediump float v_vtxOut;\n{DECL}\nvoid main (void)\n{{\n    mediump float result = v_vtxOut;\n{}    gl_FragColor = vec4(result, result, result, 1.0);\n}}\n",
            compares("result")
        );
        let peak = |off: bool| {
            super::super::order::ORDER_OFF.with(|h| h.set(off));
            let p = store::with_scratch(|a| {
                let v = lower::compile_to_ir(a, Stage::Vertex, a.alloc_str(&vs).unwrap()).map_err(|e| e.msg).unwrap();
                let f = lower::compile_to_ir(a, Stage::Fragment, a.alloc_str(&fs).unwrap()).map_err(|e| e.msg).unwrap();
                compile_program(&v.module, &f.module, Prim::Triangles, TARGET, a).expect("compiles");
                a.peak()
            })
            .expect("scratch");
            super::super::order::ORDER_OFF.with(|h| h.set(false));
            p
        };
        let (off, on) = (peak(true), peak(false));
        assert!(on < 2 * off, "scratch high-water with the order {on} bytes, without {off}");
    }

    /// sched.rs hoist, an A/B in one process (its switch is per thread):
    /// femtovg's fill_color.nodiscard is shorter with operations moved into
    /// earlier free units than without, and both pass check_all; in the
    /// selected order alone (2026-11-27: with the list order and `PAIRING`
    /// tried, the packing without the hoist is as short, 59 words). The
    /// values are v3d_sim_mesa's to vouch for (every pair agrees with the IR
    /// with the hoist on).
    #[test]
    fn hoisting_packs_femtovg_fill_color_tighter() {
        static VS: &str = include_str!("../../../../tools/shaders/femtovg/main.vert");
        static FS: &str = include_str!("../../../../tools/shaders/femtovg/fill_color.nodiscard.frag");
        let len = |off: bool| {
            super::super::sched::HOIST_OFF.with(|h| h.set(off));
            super::super::order::ORDER_OFF.with(|h| h.set(true));
            let mut n = 0;
            with_program(VS, FS, Prim::Triangles, |p| {
                let p = p.expect("compiles");
                check_all(p);
                n = p.fs.code.instrs.len();
            });
            super::super::sched::HOIST_OFF.with(|h| h.set(false));
            super::super::order::ORDER_OFF.with(|h| h.set(false));
            n
        };
        let (off, on) = (len(true), len(false));
        assert!(on < off, "with the hoist {on} words, without {off}");
    }

    /// order.rs, an A/B in one process (its switch is per thread):
    /// femtovg's fill_image_gradient.nodiscard (an image read beside a
    /// gradient's arithmetic) packs shorter with the list scheduler's order
    /// tried than with the selected order alone, and both pass check_all.
    /// The values are v3d_sim_mesa's to vouch for.
    #[test]
    fn the_list_order_packs_femtovg_fill_image_gradient_tighter() {
        static VS: &str = include_str!("../../../../tools/shaders/femtovg/main.vert");
        static FS: &str = include_str!("../../../../tools/shaders/femtovg/fill_image_gradient.nodiscard.frag");
        let len = |off: bool| {
            super::super::order::ORDER_OFF.with(|h| h.set(off));
            let mut n = 0;
            with_program(VS, FS, Prim::Triangles, |p| {
                let p = p.expect("compiles");
                check_all(p);
                n = p.fs.code.instrs.len();
            });
            super::super::order::ORDER_OFF.with(|h| h.set(false));
            n
        };
        let (off, on) = (len(true), len(false));
        assert!(on < off, "with the list order {on} words, without {off}");
    }

    #[test]
    fn a_2d_look_up_is_mesas_sequence() {
        /* es100/textured's FS, as Mesa's v3d_vir_emit_tex writes it
         * (v3d_tex.c:227-386) and as its output in the fixture has it: P0
         * (40, binding << 24 | the two result words), P1 (41, binding << 24 |
         * per-pixel mask enable 4), the T write, then S (which retires the
         * look-up), then two ldtmu read through the .l / .h f16 unpacks. */
        static TEXTURED_VS: &str = include_str!("../../../../tools/shaders/es100/textured.vert");
        static TEXTURED_FS: &str = include_str!("../../../../tools/shaders/es100/textured.frag");
        with_program(TEXTURED_VS, TEXTURED_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            let tmu: Vec<Uniform> =
                p.fs.code.uniforms.iter().copied().filter(|u| u.contents == 40 || u.contents == 41).collect();
            assert_eq!(tmu, [Uniform { contents: 40, data: 0x3 }, Uniform { contents: 41, data: 0x4 }]);
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!((n("wrtmuc"), n("mov tmut"), n("mov tmus"), n("ldtmu")), (2, 1, 1, 2), "{ops:#?}");
            let at = |s: &str| ops.iter().position(|o| o.contains(s)).unwrap();
            assert!(
                at("mov tmut") < at("mov tmus") && at("mov tmus") < at("ldtmu"),
                "T, then S, then the result: {ops:#?}"
            );
            assert!(n(".l") >= 2 && n(".h") >= 2, "four channels from two words: {ops:#?}");
        });
        /* A projective look-up divides s and t by w first (a reciprocal and
         * two multiplies), and a bias goes to TMUB. */
        let fs = |body: &str| {
            std::format!("precision mediump float; uniform sampler2D s; varying vec4 v_color; void main() {{ {body} }}")
        };
        with_program(PASSTHROUGH_VS, &fs("gl_FragColor = texture2DProj(s, v_color);"), Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            assert!(ops.iter().any(|o| o.starts_with("recip ")), "{ops:#?}");
        });
        with_program(
            PASSTHROUGH_VS,
            &fs("gl_FragColor = texture2D(s, v_color.xy, v_color.z);"),
            Prim::Triangles,
            |p| {
                let p = p.expect("compiles");
                check_all(p);
                let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
                assert!(ops.iter().any(|o| o.contains("mov tmub")), "{ops:#?}");
            },
        );
    }

    /// A shadow look-up is Mesa's sequence with one more write (docs/notes/
    /// v3d-shadow.md (c), v3d_tex.c handle_tex_src's comparator write): P0
    /// (one result word), P1 (the per-pixel mask), T, DREF, then S, which
    /// retires it, then one ldtmu; no P2 for the plain form. A level goes
    /// to TMUB before DREF and retires by TMUSLOD; a cube's direction to
    /// TMUR, retired by TMUSCM, its explicit level (textureGrad's: GLSL ES
    /// 3.00 8.8 has no textureLod of a cube or 2D-array shadow sampler)
    /// with the P2 word; a 2D array's layer to TMUI, its offset in P2. A
    /// look-up of five writes (a cube or an array with a level: T, R or I,
    /// B, DREF, S) runs the program at 2 threads
    /// (`select::tmu_input_writes`); the four-write forms stay at 4. A
    /// vertex shader's shadow look-up is level 0 on TMUB, DREF, TMUSLOD.
    /// Revert checks: DREF left out fails the counts; the thread rule left
    /// out fails the cube-gradient case.
    #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses
    #[test]
    fn a_shadow_look_up_is_mesas_sequence_with_dref_before_s() {
        const VS: &str = "#version 300 es\nin highp vec4 a_pos;\nout highp vec4 p;\n\
                          void main() { p = a_pos; gl_Position = a_pos; }\n";
        let fs = |sampler: &str, expr: &str| {
            std::format!(
                "#version 300 es\nprecision highp float;\nuniform highp {sampler} t;\nuniform highp float b;\n\
                 uniform highp vec3 gx, gy;\nin highp vec4 p;\nout vec4 o;\nvoid main() {{ o = vec4({expr}); }}\n"
            )
        };
        /* (sampler, expression, wrtmuc, the writes in order, threads) */
        let cases: [(&str, &str, usize, &[&str], u32); 8] = [
            ("sampler2DShadow", "texture(t, p.xyz)", 2, &["tmut", "tmudref", "tmus,"], 4),
            ("sampler2DShadow", "texture(t, p.xyz, b)", 2, &["tmut", "tmub", "tmudref", "tmus,"], 4),
            ("sampler2DShadow", "textureLod(t, p.xyz, b)", 2, &["tmut", "tmub", "tmudref", "tmuslod"], 4),
            ("sampler2DShadow", "textureOffset(t, p.xyz, ivec2(1, -1))", 3, &["tmut", "tmudref", "tmus,"], 4),
            ("samplerCubeShadow", "texture(t, p)", 2, &["tmut", "tmur", "tmudref", "tmuscm"], 4),
            ("samplerCubeShadow", "textureGrad(t, p, gx, gy)", 3, &["tmut", "tmur", "tmub", "tmudref", "tmuscm"], 2),
            ("sampler2DArrayShadow", "texture(t, p)", 2, &["tmut", "tmui", "tmudref", "tmus,"], 4),
            (
                "sampler2DArrayShadow",
                "textureGrad(t, p, gx.xy, gy.xy)",
                2,
                &["tmut", "tmui", "tmub", "tmudref", "tmuslod"],
                2,
            ),
        ];
        for (sampler, expr, wrtmuc, writes, threads) in cases {
            with_program(VS, &fs(sampler, expr), Prim::Triangles, |p| {
                let p = p.unwrap_or_else(|e| panic!("{sampler} {expr}: {e:?}"));
                check_all(p);
                let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
                let what = std::format!("{sampler} {expr}: {ops:#?}");
                let tmu: Vec<Uniform> =
                    p.fs.code.uniforms.iter().copied().filter(|u| u.contents == 40 || u.contents == 41).collect();
                assert_eq!(tmu, [Uniform { contents: 40, data: 0x1 }, Uniform { contents: 41, data: 0x4 }], "{what}");
                let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
                assert_eq!((n("wrtmuc"), n("ldtmu"), n("tmudref")), (wrtmuc, 1, 1), "{what}");
                let at = |s: &str| ops.iter().position(|o| o.contains(s)).unwrap_or_else(|| panic!("no {s}: {what}"));
                for w in writes.windows(2) {
                    assert!(at(w[0]) < at(w[1]), "{} before {}: {what}", w[0], w[1]);
                }
                assert!(at(writes[writes.len() - 1]) < at("ldtmu"), "{what}");
                assert_eq!(p.fs.threads, threads, "{what}");
            });
        }
        /* the vertex stage: level 0 on TMUB, then DREF, retired by TMUSLOD */
        let vs = "#version 300 es\nuniform highp sampler2DShadow t;\nin highp vec4 a_pos;\nout highp vec4 c;\n\
                  void main() { c = vec4(texture(t, a_pos.xyz)); gl_Position = a_pos; }\n";
        let fs_c = "#version 300 es\nprecision mediump float;\nin vec4 c;\nout vec4 o;\nvoid main() { o = c; }\n";
        with_program(vs, fs_c, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.vs.code.instrs.iter().map(text).collect();
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!((n("tmub"), n("tmudref"), n("tmuslod"), n("ldtmu")), (1, 1, 1, 1), "{ops:#?}");
            let at = |s: &str| ops.iter().position(|o| o.contains(s)).unwrap();
            assert!(at("tmub") < at("tmudref") && at("tmudref") < at("tmuslod"), "{ops:#?}");
            let tmu: Vec<Uniform> =
                p.vs.code.uniforms.iter().copied().filter(|u| u.contents == 40 || u.contents == 41).collect();
            assert_eq!(tmu, [Uniform { contents: 40, data: 0x1 }, Uniform { contents: 41, data: 0x4 }]);
        });
    }

    #[test]
    fn gl_fragcoord_is_mesas_sequence_then_the_window_transform() {
        /* emit_fragcoord_input (nir_to_vir.c:1017-1024): x = FXCD, y = FYCD,
         * z = the payload's Z (rf2), w = RECIP(the payload's W, rf0); then
         * y * scale + offset, the words QUNIFORM_FB_WPOS_Y_SCALE then
         * QUNIFORM_FB_WPOS_Y_OFFSET, data 0 in both (select.rs). */
        let fs = |body: &str| std::format!("precision mediump float; void main() {{ {body} }}");
        with_program(PASSTHROUGH_VS, &fs("gl_FragColor = gl_FragCoord;"), Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            /* each word once; their order is the words' (the scheduler may
             * load either first), and the driver fills each by its contents
             * (v3d_wpos_uniform) */
            let mut wpos: Vec<Uniform> =
                p.fs.code.uniforms.iter().copied().filter(|u| u.contents >= QUNIFORM_FB_WPOS_Y_SCALE).collect();
            wpos.sort_by_key(|u| u.contents);
            assert_eq!(
                wpos,
                [
                    Uniform { contents: QUNIFORM_FB_WPOS_Y_SCALE, data: 0 },
                    Uniform { contents: QUNIFORM_FB_WPOS_Y_OFFSET, data: 0 }
                ]
            );
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!((n("fxcd"), n("fycd"), n("recip")), (1, 1, 1), "{ops:#?}");
            let recip = ops.iter().find(|o| o.contains("recip")).unwrap();
            assert!(recip.contains("rf0"), "w is 1 / the payload's W: {recip}");
            assert!(ops.iter().any(|o| o.contains("rf2")), "z is the payload's Z: {ops:#?}");
            /* No varyings, and still rf0 is read: the flag follows the read,
             * as Mesa's vir_check_payload_w decides it. */
            assert!(p.fs.uses_center_w);
        });
        /* x and y only: no reciprocal, no rf0 read, so no centre W. Two
         * reads of gl_FragCoord.y are one FYCD. */
        with_program(
            PASSTHROUGH_VS,
            &fs("gl_FragColor = vec4(gl_FragCoord.xy, gl_FragCoord.y * 2.0, 1.0);"),
            Prim::Triangles,
            |p| {
                let p = p.expect("compiles");
                check_all(p);
                let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
                let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
                assert_eq!((n("fxcd"), n("fycd"), n("recip")), (1, 1, 0), "{ops:#?}");
                assert!(!p.fs.uses_center_w);
            },
        );
    }

    #[test]
    fn transcendentals() {
        /* inversesqrt, sqrt, exp2, log2, 1/x, sin and cos, one each. */
        let fs = "precision mediump float; varying vec4 v_color; void main() { vec4 v = v_color; \
                  gl_FragColor = vec4(inversesqrt(v.x) + sqrt(v.y), exp2(v.z) + log2(v.w), \
                  1.0 / v.x, sin(v.y) + cos(v.z)); }";
        with_program(PASSTHROUGH_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            for o in &ops {
                std::println!("{o}");
            }
            /* the add op opens the line */
            let n = |s: &str| ops.iter().filter(|o| o.starts_with(&std::format!("{s} "))).count();
            /* rsqrt: inversesqrt + sqrt's; recip: sqrt's, 1/x, and none else
             * (the FS has no 1/Wc) */
            assert_eq!(n("rsqrt"), 2, "{ops:#?}");
            assert_eq!(n("recip"), 2, "{ops:#?}");
            assert_eq!(n("exp"), 1, "{ops:#?}");
            assert_eq!(n("log"), 1, "{ops:#?}");
            assert_eq!(n("sin"), 2, "one SIN each for sin and cos: {ops:#?}");
            assert_eq!(n("fround"), 2, "{ops:#?}");
            assert_eq!(n("ftoin"), 2, "{ops:#?}");
        });
    }
    /// femtovg's filter_image (the cluster's blur: a 24-pass loop, two
    /// look-ups a pass, `if (i >= sampleCount) break;` on a uniform) in the
    /// interpreter, at four sigmas: 0, 2, 23 and 24 passes (the last leaves
    /// by the loop's own test, `i <= 24`, the others by the break). Both are
    /// uniform breaks, so each is a branch to the loop's exit (prepare.rs
    /// SOp::LoopBreak): two forward branches out of the loop, no guard round
    /// the rest of a pass, and a back edge on the counter alone. Each run's
    /// colour is the host's blur of the same texels (a box of 2n + 1 taps,
    /// read back per lane), its look-ups 1 + 2n, and its executed
    /// instructions are pinned: 49 + 36 per pass (the 24th pass leaves by
    /// the loop's test, 5 fewer). Before step (c) (origin/main 6ced5426, the
    /// same test with the branch asserts dropped: the same colours and
    /// look-ups) it was 99 + 71 per pass: 99 / 241 / 1732 / 1797; step (c)
    /// made it 63 + 56 (63 / 175 / 1351 / 1402); step (d) issues a pass's
    /// two look-ups under one thread switch (one THRSW in the body): 63 +
    /// 54; step (f) reads the texels' f16 halves through the FMULs' own
    /// input unpack, with no unpacking FMOV (8 a pass): 61 + 45; step (g)
    /// counts the pass with one `sub c, c, 1` (the flag push reads the
    /// counter after its Copy, select.rs SOp::LoopEnd), the push shares a
    /// word (sched.rs hoist's flag rule) and the back edge takes the two
    /// FMULs after it as delay slots (sched.rs branch_back): 61 + 41, as
    /// Mesa's loop (its fixture program: head at 21, `bu` at 58, slots
    /// 59-61); step (l) (alloc.rs, the hoist-aware register choice) moves
    /// two words of the prologue into earlier free slots: 59 + 41, and the
    /// counter lands in another register (read here from the `sub`); step
    /// (m): the loop-carried sums are written where they are kept (alloc.rs,
    /// a MOV into the register file puts its source there: five prologue
    /// MOVs gone), the direction is loaded before the loop (select.rs
    /// SOp::LoopHead: one signal-only word a pass gone): 53 + 40; step (p):
    /// the loop's test and the break take one branch (select.rs
    /// merge_exits: the break's FCMP folds into flag A, `fcmp.andnc`), 4
    /// words a pass and on the path that leaves at once: 49 + 36, against
    /// Mesa's 57 + 41; 2026-11-27 (`PAIRING`: the accumulators kept for
    /// short values, allocated again on the list order): 47 + 34, the push
    /// two words before the branch and work in all three delay slots
    /// (47 / 115 / 829 / 863). Revert checks: with uniform_break returning None, no forward
    /// branch leaves the loop and this fails; with select.rs issue_order
    /// returning p's own order, the body has two switches; with the push on
    /// t (the value before the Copy), the counter has a move and a `sub r0`;
    /// with branch_back off (sched.rs BRANCH_BACK_OFF), the slots are NOPs.
    #[test]
    fn a_uniform_break_leaves_filter_images_loop_by_a_branch() {
        use crate::shaderc::online::texref::{Level, MinFilter};
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Texture, Varying, LANES};
        static FV_VS: &str = include_str!("../../../../tools/shaders/femtovg/main.vert");
        static FV_FS: &str = include_str!("../../../../tools/shaders/femtovg/filter_image.nodiscard.frag");
        const W: usize = 64;
        /* texel x: red (x * x mod 64) / 64, exact in f16, so the mean of a
         * window says how wide it was */
        let red = |x: usize| ((x * x) % 64) as f32 / 64.0;
        let texture = Texture {
            cube: false,
            min: MinFilter::Nearest,
            levels: vec![Level {
                width: W as u32,
                height: 1,
                faces: vec![(0..W).map(|x| [red(x), 0.25, 0.5, 1.0]).collect()],
            }],
        };
        /* lane l at texel 24 + l's centre; the blur runs along x */
        let fpos_x = |l: usize| 24.5 + l as f32;
        with_program(FV_VS, FV_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            assert_eq!(c.back_edges.len(), 1, "the loop is kept");
            let (edge, head) = c.back_edges[0];
            let exit = edge + 4;
            let breaks: Vec<_> = c.fwd_branches.iter().filter(|&&(b, _)| b >= head && b < edge).collect();
            /* the loop's test and its break, one branch (select.rs
             * merge_exits): the break's compare folds into flag A */
            assert_eq!(breaks.len(), 1, "the loop's test and its break in one branch: {:?}", c.fwd_branches);
            let mut before = std::string::String::new();
            crate::shaderc::online::v3d::listing::write_instr(&mut before, &c.instrs[breaks[0].0 as usize - 1])
                .unwrap();
            assert!(before.contains(".and") || before.contains(".nor"), "the second compare updates A: {before}");
            assert!(breaks.iter().all(|&&(_, t)| t == exit), "both to the exit: {:?}", c.fwd_branches);
            let (thrsw, _) = thrsw_shape(c);
            let in_body: Vec<_> = thrsw.iter().filter(|&&t| t > head as usize && t < edge as usize).collect();
            assert_eq!(in_body.len(), 1, "a pass's two look-ups under one switch: {thrsw:?}, body {head}..{edge}");
            assert_eq!(p.fs.input_slots.len(), 2, "fpos.xy only: {:?}", p.fs.input_slots);
            /* The counter: one `sub c, c, 1` a pass and no move of it; the
             * back edge's flag push shares a word, and the two coefficient
             * FMULs after it run in the back edge's delay slots. */
            let text: Vec<std::string::String> = c.instrs[head as usize..edge as usize + 4]
                .iter()
                .map(|i| {
                    let mut s = std::string::String::new();
                    crate::shaderc::online::v3d::listing::write_instr(&mut s, i).unwrap();
                    s
                })
                .collect();
            let sub: Vec<_> = text.iter().filter(|t| t.starts_with("sub ")).collect();
            assert_eq!(sub.len(), 1, "one decrement: {text:#?}");
            /* the counter's register, whichever the allocator gave it */
            let ctr = sub[0].trim_start_matches("sub ").split(',').next().unwrap_or("");
            assert!(sub[0].starts_with(&std::format!("sub {ctr}, {ctr}, 1")), "the decrement in place: {text:#?}");
            assert!(!text.iter().any(|t| t.contains(&std::format!("mov {ctr},"))), "no move of the counter: {text:#?}");
            let push = text.iter().rfind(|t| t.contains(&std::format!("mov.pushz -, {ctr}")));
            assert!(push.is_some_and(|t| !t.starts_with("nop ")), "a shared push word: {text:#?}");
            let slots = &text[text.len() - 3..];
            let works = |t: &&std::string::String| !t.starts_with("nop ") || t.contains("; fmul ");
            assert!(slots.iter().filter(works).count() >= 2, "work in two of the delay slots: {text:#?}");
            let mut runs = Vec::new();
            for (sigma, n) in [(0.0f32, 0usize), (1.0, 2), (8.0, 23), (9.0, 24)] {
                /* frag[14]: extent (9.xy), texType 0 (10.z), direction
                 * (11.yz), sigma (11.w), the coefficients (12.xyz: 1, 1, 1,
                 * every tap weighs 1), scissorRadius 0 (12.w) */
                let mut frag = [0f32; 56];
                (frag[36], frag[37]) = (W as f32, 1.0);
                (frag[45], frag[46], frag[47]) = (1.0, 0.0, sigma);
                (frag[48], frag[49], frag[50]) = (1.0, 1.0, 1.0);
                let stream: Vec<u32> = c
                    .uniforms
                    .iter()
                    .map(|w| match w.contents {
                        0 | 40 | 41 => w.data,
                        1 => frag[w.data as usize].to_bits(),
                        k => panic!("uniform contents {k} not modelled here"),
                    })
                    .collect();
                let varyings = [0, 1]
                    .iter()
                    .map(|&k| Varying {
                        vary: core::array::from_fn(|l| if k == 0 { fpos_x(l) } else { 0.5f32 }.to_bits()),
                        c: [0; LANES],
                    })
                    .collect();
                let inputs = FsInputs {
                    w: [1.0f32.to_bits(); LANES],
                    w_centroid: [1.0f32.to_bits(); LANES],
                    z: [0; LANES],
                    x: [0; LANES],
                    y: [0; LANES],
                    back_facing: [false; LANES],
                    varyings,
                };
                let env = Env { threads: p.fs.threads, textures: vec![texture.clone()], ..Env::default() };
                let o =
                    sim::run(c.words, &stream, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env).expect("runs");
                for (l, got) in o.tlb[0].value[..LANES].iter().enumerate() {
                    let centre = 24 + l;
                    let want = (centre - n..=centre + n).map(|x| f64::from(red(x))).sum::<f64>() / (2 * n + 1) as f64;
                    let got = got.expect("red and green written");
                    let got = f64::from(sim::half_to_f32((got & 0xffff) as u16));
                    assert!(
                        (got - want).abs() <= 1.0 / 1024.0,
                        "sigma {sigma}, lane {l}: red {got}, the host's {want}"
                    );
                }
                runs.push((o.instructions, o.tmu_lookups));
            }
            assert_eq!(runs.iter().map(|r| r.1).collect::<Vec<_>>(), vec![1, 5, 47, 49], "look-ups: {runs:?}");
            let executed: Vec<usize> = runs.iter().map(|r| r.0).collect();
            assert_eq!(executed, vec![45, 113, 827, 861], "executed per sigma: {runs:?}");
        });
    }

    /// Runs `fs` (reading `v_uv.x` and a 64 x 1 texture, nearest) in the
    /// interpreter on 16 lanes, lane l at texel 8 + l, and checks each
    /// lane's colour against `want(l)`; the texels are [`texel`]'s, exact in
    /// f16, so a result read into another look-up's register shows. Returns
    /// the fragment program's THRSW signal count and its `ldtmu`s after the
    /// first THRSW.
    fn run_lookups(fs: &str, want: impl Fn(usize) -> [f32; 4]) -> (usize, usize) {
        use crate::shaderc::online::texref::{Level, MinFilter};
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Texture, Varying, LANES};
        let vs = "attribute vec2 a_uv; varying vec2 v_uv; \
                  void main() { v_uv = a_uv; gl_Position = vec4(a_uv, 0.0, 1.0); }";
        const W: usize = 64;
        let texture = Texture {
            cube: false,
            min: MinFilter::Nearest,
            levels: vec![Level { width: W as u32, height: 1, faces: vec![(0..W).map(texel).collect()] }],
        };
        let mut shape = (0, 0);
        with_program(vs, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            let stream: Vec<u32> = c
                .uniforms
                .iter()
                .map(|w| match w.contents {
                    0 | 40 | 41 => w.data,
                    k => panic!("uniform contents {k} not modelled here"),
                })
                .collect();
            let varyings =
                p.fs.input_slots
                    .iter()
                    .map(|&(_, comp)| Varying {
                        vary: core::array::from_fn(|l| {
                            if comp == 0 { (8.5 + l as f32) / W as f32 } else { 0.5f32 }.to_bits()
                        }),
                        c: [0; LANES],
                    })
                    .collect();
            let inputs = FsInputs {
                w: [1.0f32.to_bits(); LANES],
                w_centroid: [1.0f32.to_bits(); LANES],
                z: [0; LANES],
                x: [0; LANES],
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings,
            };
            let env = Env { threads: p.fs.threads, textures: vec![texture], ..Env::default() };
            let o = sim::run(c.words, &stream, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env).expect("runs");
            let h = |x: f32| u32::from(sim::f32_to_half(x));
            for l in 0..LANES {
                let [r, g, b, a] = want(l);
                assert_eq!(
                    (o.tlb[0].value[l], o.tlb[1].value[l]),
                    (Some(h(r) | h(g) << 16), Some(h(b) | h(a) << 16)),
                    "lane {l}: {fs}"
                );
            }
            let (thrsw, _) = thrsw_shape(c);
            let ldtmu = |i: &Instr| matches!(i, Instr::Alu(a) if a.sig.ldtmu);
            shape = (thrsw.len(), c.instrs.iter().skip(thrsw[0] + 1).filter(|i| ldtmu(i)).count());
        });
        shape
    }

    /// [`run_lookups`]'s texel x: (x / 64, 0.5, (63 - x) / 64, 1).
    fn texel(x: usize) -> [f32; 4] {
        [x as f32 / 64.0, 0.5, (63 - x) as f32 / 64.0, 1.0]
    }

    /// A GLSL ES 3.00 vertex shader passing `a_uv` through as `v_uv`.
    #[cfg(not(feature = "report-es2"))]
    const ES3_UV_VS: &str = "#version 300 es\nlayout(location = 0) in vec2 a_uv;\nout vec2 v_uv;\n\
        void main() { v_uv = a_uv; gl_Position = vec4(a_uv, 0.0, 1.0); }\n";

    /// Compiles the GLSL ES 3.00 fragment shader `fs` (reading `v_uv`, a vec2
    /// varying lane l gets as `uv(l)`) with [`ES3_UV_VS`], checks it, runs
    /// it in the interpreter on `textures` (bound at their index, every
    /// sampler state `sampler`) with the block uniform at dword d read from
    /// `uniform(d)`, and hands the program and the outcome to `f`.
    #[cfg(not(feature = "report-es2"))]
    fn run_es3_lookup(
        fs: &str,
        textures: Vec<crate::shaderc::online::v3d::sim::Texture>,
        sampler: Option<crate::shaderc::online::v3d::sim::Sampler>,
        uniform: &dyn Fn(u32) -> u32,
        uv: &dyn Fn(usize) -> (f32, f32),
        f: &mut dyn FnMut(&V3dProgram<'_>, &crate::shaderc::online::v3d::sim::Outcome),
    ) {
        use crate::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
        with_program(ES3_UV_VS, fs, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let c = &p.fs.code;
            let stream: Vec<u32> = c
                .uniforms
                .iter()
                .map(|w| match w.contents {
                    0 | 40 | 41 => w.data,
                    1 => uniform(w.data),
                    k => panic!("uniform contents {k} not modelled here"),
                })
                .collect();
            let varyings =
                p.fs.input_slots
                    .iter()
                    .map(|&(_, comp)| Varying {
                        vary: core::array::from_fn(|l| {
                            let (x, y) = uv(l);
                            if comp == 0 { x } else { y }.to_bits()
                        }),
                        c: [0; LANES],
                    })
                    .collect();
            let inputs = FsInputs {
                w: [1.0f32.to_bits(); LANES],
                w_centroid: [1.0f32.to_bits(); LANES],
                z: [0; LANES],
                x: [0; LANES],
                y: [0; LANES],
                back_facing: [false; LANES],
                varyings,
            };
            let env =
                Env { threads: p.fs.threads, textures, samplers: sampler.into_iter().collect(), ..Env::default() };
            let o = sim::run(c.words, &stream, &Inputs::Fragment(std::boxed::Box::new(inputs)), &env).expect("runs");
            f(p, &o);
        });
    }

    /// The two f16 words of RT0's colour, as [`run_lookups`] expects them.
    #[cfg(not(feature = "report-es2"))]
    fn rt0_words(c: [f32; 4]) -> (Option<u32>, Option<u32>) {
        let h = |x: f32| u32::from(crate::shaderc::online::v3d::sim::f32_to_half(x));
        (Some(h(c[0]) | h(c[1]) << 16), Some(h(c[2]) | h(c[3]) << 16))
    }

    /// texelFetch (Mesa's txf, v3d_tex.c): P0 and P1 only (no P2: a fetch
    /// has no automatic level to disable), the integer T, the integer level
    /// on TMUB, then the integer S on TMUSF, which retires it; two ldtmu. In
    /// the interpreter on a chain of 16x1, 8x1 and 4x1 (texel i of level k
    /// is (i / 64 + k / 4, 0.5, k / 8, 1)), lane l fetching texel int(l *
    /// scale) of level `lvl` reads that texel of that level: no filter, no
    /// wrap, the level the integer names. A vertex-stage fetch is the same
    /// sequence.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_texel_fetch_is_mesas_sequence_and_reads_the_texel_of_its_level() {
        use crate::shaderc::online::texref::{Level, MinFilter};
        use crate::shaderc::online::v3d::select::is_tmu_p2;
        use crate::shaderc::online::v3d::sim::{Texture, LANES};
        const FS: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
            uniform highp sampler2D t;\nuniform int lvl;\nin vec2 v_uv;\nlayout(location = 0) out vec4 o;\n\
            void main() { o = texelFetch(t, ivec2(int(v_uv.x), int(v_uv.y)), lvl); }\n";
        let want = |i: u32, k: u32| [i as f32 / 64.0 + k as f32 / 4.0, 0.5, k as f32 / 8.0, 1.0];
        let tex = Texture {
            cube: false,
            min: MinFilter::NearestMipmapNearest,
            levels: (0..3u32)
                .map(|k| Level { width: 16 >> k, height: 1, faces: vec![(0..16 >> k).map(|i| want(i, k)).collect()] })
                .collect(),
        };
        for (lvl, scale) in [(0u32, 1.0f32), (1, 0.5), (2, 0.25)] {
            run_es3_lookup(FS, vec![tex.clone()], None, &|_| lvl, &|l| (l as f32 * scale, 0.0), &mut |p, o| {
                let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
                let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
                assert_eq!(
                    (n("wrtmuc"), n("mov tmut"), n("mov tmub"), n("mov tmusf"), n("ldtmu")),
                    (2, 1, 1, 1, 2),
                    "{ops:#?}"
                );
                assert!(!ops.iter().any(|o| o.contains("tmus,") || o.contains("tmuslod") || o.contains("tmuscm")));
                let at = |s: &str| ops.iter().position(|o| o.contains(s)).unwrap();
                assert!(
                    at("mov tmut") < at("mov tmusf")
                        && at("mov tmub") < at("mov tmusf")
                        && at("mov tmusf") < at("ldtmu")
                );
                assert!(!p.fs.code.uniforms.iter().any(|u| u.contents == 0 && is_tmu_p2(u.data)), "no P2");
                for l in 0..LANES {
                    let i = (l as f32 * scale) as u32;
                    assert_eq!((o.tlb[0].value[l], o.tlb[1].value[l]), rt0_words(want(i, lvl)), "level {lvl} lane {l}");
                }
                assert_eq!((o.levels, o.tmu_lookups), (1 << lvl, 1), "level {lvl}");
            });
        }
        const VS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) in vec4 a_pos;\n\
            uniform highp sampler2D t;\nout vec4 v_c;\n\
            void main() { gl_Position = a_pos; v_c = texelFetch(t, ivec2(a_pos.xy), 1); }\n";
        const PASS_FS: &str =
            "#version 300 es\nprecision highp float;\nin vec4 v_c;\nlayout(location = 0) out vec4 o;\n\
            void main() { o = v_c; }\n";
        with_program(VS, PASS_FS, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.vs.code.instrs.iter().map(text).collect();
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!((n("wrtmuc"), n("mov tmut"), n("mov tmub"), n("mov tmusf")), (2, 1, 1, 1), "{ops:#?}");
            assert!(!ops.iter().any(|o| o.contains("tmuslod")), "a fetch is not a txl: {ops:#?}");
        });
    }

    /// A constant texel offset is TMU config parameter 2's Offset S / T
    /// (4-bit signed; Mesa's p2_unpacked.offset_s/_t, v3d_tex.c), a third
    /// `wrtmuc` after P1, with the look-up's own retiring write: TMUS for
    /// textureOffset and textureProjOffset (the division first), TMUSLOD for
    /// textureLodOffset, TMUSF for texelFetchOffset. In the interpreter on
    /// the 64x1 NEAREST texture of [`run_lookups`] (lane l at texel 8 + l)
    /// the offset moves the texel, and at the texture's edge the wrap mode
    /// applies after it: CLAMP_TO_EDGE reads texel 0, REPEAT texel 63.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_texel_offset_is_p2_and_moves_the_texel_before_the_wrap() {
        use crate::shaderc::online::texref::{Filter, Level, MinFilter, Wrap};
        use crate::shaderc::online::v3d::select::{is_tmu_p2, tmu_p2};
        use crate::shaderc::online::v3d::sim::{Sampler, Texture, LANES};
        /* the four forms at once, as tools/shaders/es300/texoffset.frag
         * (which Mesa compiles to 36 words, tools/v3d/qpu_counts_42.tsv) */
        const FS4: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
            uniform highp sampler2D s;\nuniform vec2 uv;\nuniform float level;\nuniform ivec2 p;\n\
            layout(location = 0) out vec4 colour;\n\
            void main() { colour = textureOffset(s, uv, ivec2(-1, 0)) + textureLodOffset(s, uv, level, ivec2(0, -1)) \
            + texelFetchOffset(s, p, 0, ivec2(7, -8)) + textureProjOffset(s, vec3(uv, 2.0), ivec2(3, 2)); }\n";
        with_program(ES3_UV_VS, FS4, Prim::Triangles, |p| {
            let p = p.expect("compiles");
            check_all(p);
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            /* the projection's constant divisor folds into two multiplies by
             * 0.5 (s and t) */
            assert_eq!(
                (n("wrtmuc"), n("tmus,"), n("tmuslod"), n("tmusf"), n("tmub"), n("0x3f000000")),
                (12, 2, 1, 1, 2, 2),
                "{ops:#?}"
            );
            let mut p2: Vec<u32> =
                p.fs.code.uniforms.iter().filter(|u| u.contents == 0 && is_tmu_p2(u.data)).map(|u| u.data).collect();
            p2.sort_unstable();
            let mut want = vec![
                tmu_p2([-1, 0, 0], false),
                tmu_p2([0, -1, 0], false),
                tmu_p2([7, -8, 0], false),
                tmu_p2([3, 2, 0], false),
            ];
            want.sort_unstable();
            assert_eq!(p2, want, "{ops:#?}");
            assert_eq!(want, [0x00f0_0f00, 0x00f0_2300, 0x00f0_8700, 0x00f0_f000]);
        });
        const W: usize = 64;
        let texture = Texture {
            cube: false,
            min: MinFilter::Nearest,
            levels: vec![Level { width: W as u32, height: 1, faces: vec![(0..W).map(texel).collect()] }],
        };
        /* lane l at texel 8 + l: textureOffset by -1 reads 7 + l, a fetch of
         * texel 8 + l offset by 7 reads 15 + l */
        const FS_A: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
            uniform highp sampler2D t;\nin vec2 v_uv;\nlayout(location = 0) out vec4 o;\n\
            void main() { vec4 a = textureOffset(t, v_uv, ivec2(-1, 0)); \
            vec4 b = texelFetchOffset(t, ivec2(int(v_uv.x * 64.0), 0), 0, ivec2(7, 0)); o = vec4(a.r, b.r, a.b, b.b); }\n";
        let uv = |l: usize| ((8.5 + l as f32) / W as f32, 0.5);
        run_es3_lookup(FS_A, vec![texture.clone()], None, &|_| 0, &uv, &mut |p, o| {
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!((n("wrtmuc"), n("tmus,"), n("tmusf")), (6, 1, 1), "{ops:#?}");
            for l in 0..LANES {
                let want = [texel(7 + l)[0], texel(15 + l)[0], texel(7 + l)[2], texel(15 + l)[2]];
                assert_eq!((o.tlb[0].value[l], o.tlb[1].value[l]), rt0_words(want), "lane {l}");
            }
            assert_eq!(o.tmu_lookups, 2);
        });
        /* textureLodOffset (TMUSLOD) by +1 reads 9 + l; textureProjOffset
         * (the coordinate doubled, divided by 2) by +2 reads 10 + l */
        const FS_B: &str = "#version 300 es\nprecision highp float;\n\
            uniform highp sampler2D t;\nin vec2 v_uv;\nlayout(location = 0) out vec4 o;\n\
            void main() { vec4 c = textureLodOffset(t, v_uv, 0.0, ivec2(1, 0)); \
            vec4 d = textureProjOffset(t, vec3(v_uv * 2.0, 2.0), ivec2(2, 0)); o = vec4(c.r, d.r, c.b, d.b); }\n";
        run_es3_lookup(FS_B, vec![texture.clone()], None, &|_| 0, &uv, &mut |p, o| {
            let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
            let n = |s: &str| ops.iter().filter(|o| o.contains(s)).count();
            assert_eq!((n("wrtmuc"), n("tmus,"), n("tmuslod"), n("tmub")), (6, 1, 1, 1), "{ops:#?}");
            for l in 0..LANES {
                let want = [texel(9 + l)[0], texel(10 + l)[0], texel(9 + l)[2], texel(10 + l)[2]];
                assert_eq!((o.tlb[0].value[l], o.tlb[1].value[l]), rt0_words(want), "lane {l}");
            }
        });
        /* lane l at texel l, offset -1: lane 0 falls off the edge, and the
         * sampler's wrap mode decides, after the offset */
        const FS_C: &str = "#version 300 es\nprecision highp float;\n\
            uniform highp sampler2D t;\nin vec2 v_uv;\nlayout(location = 0) out vec4 o;\n\
            void main() { o = textureOffset(t, v_uv, ivec2(-1, 0)); }\n";
        let edge = |l: usize| ((0.5 + l as f32) / W as f32, 0.5);
        for (wrap, lane0) in [(Wrap::ClampToEdge, 0usize), (Wrap::Repeat, 63), (Wrap::MirroredRepeat, 0)] {
            let sampler =
                Sampler { mag: Filter::Nearest, min: MinFilter::Nearest, wrap_s: wrap, wrap_t: Wrap::ClampToEdge };
            run_es3_lookup(FS_C, vec![texture.clone()], Some(sampler), &|_| 0, &edge, &mut |_, o| {
                for l in 0..LANES {
                    let want = texel(if l == 0 { lane0 } else { l - 1 });
                    assert_eq!((o.tlb[0].value[l], o.tlb[1].value[l]), rt0_words(want), "{wrap:?} lane {l}");
                }
            });
        }
    }

    /// The corpus's texelFetch and offset sources compile (refused by name
    /// until the fetch and offset forms were selected) and retire through the
    /// write their form takes; their word counts are printed beside Mesa's
    /// for the same source with es300/cube.vert (tools/v3d/qpu_counts_42.tsv:
    /// es300/texfetch.frag 21, texoffset.frag 36, gltest/isamp.frag 35). The
    /// pins of these programs against Mesa are the corpus item's.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn the_corpus_fetch_and_offset_sources_compile() {
        static CUBE_VS: &str = include_str!("../../../../tools/shaders/es300/cube.vert");
        static TEXFETCH_FS: &str = include_str!("../../../../tools/shaders/es300/texfetch.frag");
        static TEXOFFSET_FS: &str = include_str!("../../../../tools/shaders/es300/texoffset.frag");
        static ISAMP_FS: &str = include_str!("../../../../tools/shaders/gltest/isamp.frag");
        for (name, fs, mesa, retire) in [
            ("es300/texfetch.frag", TEXFETCH_FS, 21usize, "tmusf"),
            ("es300/texoffset.frag", TEXOFFSET_FS, 36, "tmus,"),
            ("gltest/isamp.frag", ISAMP_FS, 35, "tmusf"),
        ] {
            with_program(CUBE_VS, fs, Prim::Triangles, |p| {
                let p = p.unwrap_or_else(|e| panic!("{name}: {e:?}"));
                check_all(p);
                let ops: Vec<String> = p.fs.code.instrs.iter().map(text).collect();
                assert!(ops.iter().any(|o| o.contains(retire)), "{name}: {ops:#?}");
                std::println!("{name}: {} words (Mesa {mesa})", ops.len());
            });
        }
    }

    /// Step (d): independent look-ups of one stretch share one thread
    /// switch, their `ldtmu`s after it in the order the look-ups were
    /// requested (the TMU returns words in that order: Mesa's ntq_flush_tmu,
    /// nir_to_vir.c:262-293). Two look-ups of two words each and three of
    /// one word each fill at most the output FIFO's 4 words (16 / 4 threads,
    /// ntq_tmu_fifo_overflow), so each group has one switch: 3 THRSW signals
    /// in all (that switch made the last-thread-switch pair, and the
    /// thrend), every `ldtmu` after the first. Three look-ups of two words
    /// each are 6: two groups, 4 signals. Every lane's colour is its
    /// texels' own, so an `ldtmu` read into another look-up's register
    /// fails the colour. Revert checks: with issue_order returning p's own
    /// order, or with pipelining off (Pressure::Serial), the 2- and
    /// 3-look-up programs have more switches; with Sel::flush_tmu reading
    /// the queue newest first, the colours swap.
    #[test]
    fn independent_look_ups_share_one_switch_in_request_order() {
        let two = "precision mediump float; uniform sampler2D t; varying vec2 v_uv; void main() { \
                   vec4 a = texture2D(t, vec2(v_uv.x, 0.5)); \
                   vec4 b = texture2D(t, vec2(v_uv.x + 0.125, 0.5)); \
                   gl_FragColor = vec4(a.r, b.r, a.b, b.b); }";
        let want = |l: usize| [texel(8 + l)[0], texel(16 + l)[0], texel(8 + l)[2], texel(16 + l)[2]];
        assert_eq!(run_lookups(two, want), (3, 4), "two look-ups, 2 + 2 words: one switch, 4 ldtmu after it");
        let three = "precision mediump float; uniform sampler2D t; varying vec2 v_uv; void main() { \
                     float a = texture2D(t, vec2(v_uv.x, 0.5)).r; \
                     float b = texture2D(t, vec2(v_uv.x + 0.125, 0.5)).r; \
                     float c = texture2D(t, vec2(v_uv.x + 0.25, 0.5)).r; \
                     gl_FragColor = vec4(a, b, c, 1.0); }";
        let want = |l: usize| [texel(8 + l)[0], texel(16 + l)[0], texel(24 + l)[0], 1.0];
        assert_eq!(run_lookups(three, want), (3, 3), "three look-ups, 1 word each: one switch, 3 ldtmu after it");
        let six = "precision mediump float; uniform sampler2D t; varying vec2 v_uv; void main() { \
                   vec4 a = texture2D(t, vec2(v_uv.x, 0.5)); \
                   vec4 b = texture2D(t, vec2(v_uv.x + 0.125, 0.5)); \
                   vec4 c = texture2D(t, vec2(v_uv.x + 0.25, 0.5)); \
                   gl_FragColor = vec4(a.r, b.r, c.r, a.b * b.b * c.b); }";
        let want = |l: usize| {
            [texel(8 + l)[0], texel(16 + l)[0], texel(24 + l)[0], texel(8 + l)[2] * texel(16 + l)[2] * texel(24 + l)[2]]
        };
        assert_eq!(run_lookups(six, want), (4, 6), "three look-ups, 2 words each: past the FIFO, two switches");
    }

    /// Step (d): a look-up whose coordinates read an earlier look-up's
    /// result is not queued with it (select.rs issue_order: a dependent
    /// read), so it has a switch of its own: 4 THRSW signals (the first
    /// look-up's, the second's made the last pair, the thrend), and the
    /// colour is the texel the first result points at (texel 16 + l for
    /// lane l). Revert check: with issue_order's dependent test off, the
    /// first look-up's lane moves above the look-up and selection fails
    /// (Select(NotSelected)).
    #[test]
    fn a_dependent_look_up_has_its_own_switch() {
        let fs = "precision mediump float; uniform sampler2D t; varying vec2 v_uv; void main() { \
                  float a = texture2D(t, vec2(v_uv.x, 0.5)).r; \
                  gl_FragColor = texture2D(t, vec2(a + 0.1328125, 0.5)); }";
        assert_eq!(run_lookups(fs, |l| texel(16 + l)), (4, 3), "two switches: 1 + 2 ldtmu after the first");
    }

    /// The fragment program of `fs` (with [`run_lookups`]'s vertex shader):
    /// its FMOVs with an L or H input unpack that write a register (the
    /// unpacking moves), and its other operand reads through an L or H
    /// unpack (a flag-pushing FMOV, which writes no register, is a reader).
    fn half_unpacks(fs: &str) -> (usize, usize) {
        use crate::shaderc::online::v3d::isa::Unpack;
        let vs = "attribute vec2 a_uv; varying vec2 v_uv; \
                  void main() { v_uv = a_uv; gl_Position = vec4(a_uv, 0.0, 1.0); }";
        let half = |u: Unpack| usize::from(matches!(u, Unpack::L | Unpack::H));
        let mut counts = (0, 0);
        with_program(vs, fs, Prim::Triangles, |p| {
            for i in p.expect("compiles").fs.code.instrs {
                let Instr::Alu(al) = i else { continue };
                let flag_push = al.mul.magic && al.mul.waddr == crate::shaderc::online::v3d::isa::WADDR_NOP;
                if al.mul.op == MulOp::Fmov && !flag_push {
                    counts.0 += half(al.mul.a.unpack);
                } else {
                    counts.1 += half(al.mul.a.unpack) + half(al.mul.b.unpack);
                }
                counts.1 += half(al.add.a.unpack) + half(al.add.b.unpack);
            }
        });
        counts
    }

    /// Steps (f) and (h): a look-up lane is read as `word.l` / `word.h`
    /// through the reader's own input unpack wherever the selected
    /// operation has that field (select.rs fold_unpacks; Mesa folds the
    /// FMOV the same way: vir_opt_copy_propagate.c:167-216), and its FMOV
    /// goes when no reader is left. Here FMUL, FADD and FMIN (step (f)),
    /// then the colour written through VFPACK and a comparison's FCMP
    /// (step (h)). Colours per lane in the interpreter against the texels.
    /// Revert checks: with fold_unpacks's `takes_unpack` false for L and H,
    /// every program here keeps its FMOVs; with VFPACK left out of
    /// `takes_unpack`, the colour program has one FMOV.
    #[test]
    fn a_lane_read_only_through_an_unpack_has_no_fmov() {
        let head = "precision mediump float; uniform sampler2D t; varying vec2 v_uv; void main() { \
                    vec4 a = texture2D(t, vec2(v_uv.x, 0.5)); ";
        /* a.r and a.b: every reader is an FMUL, an FADD or an FMIN */
        let folded = std::format!("{head} gl_FragColor = vec4(a.r * 2.0, a.b + 0.25, min(a.r, a.b), 1.0); }}");
        let want = |l: usize| {
            let [r, _, b, _] = texel(8 + l);
            [r * 2.0, b + 0.25, r.min(b), 1.0]
        };
        run_lookups(&folded, want);
        assert_eq!(half_unpacks(&folded), (0, 4), "no FMOV; a.r and a.b each read twice through L/H");
        /* a.r is read by an FMUL and written as the colour: VFPACK reads a.l */
        let colour = std::format!("{head} gl_FragColor = vec4(a.r * 2.0, a.r, 0.5, 1.0); }}");
        run_lookups(&colour, |l| [texel(8 + l)[0] * 2.0, texel(8 + l)[0], 0.5, 1.0]);
        assert_eq!(half_unpacks(&colour), (0, 2), "no FMOV; the FMUL and the VFPACK read a.l");
        /* a.r is read by an FMUL and a comparison: FCMP reads a.l */
        let compare = std::format!("{head} gl_FragColor = vec4(a.r * 2.0, a.r < 0.25 ? 1.0 : 0.0, 0.5, 1.0); }}");
        let want = |l: usize| {
            let r = texel(8 + l)[0];
            [r * 2.0, if r < 0.25 { 1.0 } else { 0.0 }, 0.5, 1.0]
        };
        run_lookups(&compare, want);
        assert_eq!(half_unpacks(&compare), (0, 2), "no FMOV; the FMUL and the FCMP read a.l");
    }

    /// Step (h): FFLOOR and FCEIL take the L/H unpack on their one input,
    /// and FMOV on its one (sign() pushes flags from `FMOV a.l`), so those
    /// lanes have no FMOV either. Colours per lane in the interpreter.
    /// Revert check: with FFLOOR/FCEIL left out of `takes_unpack`, the
    /// first program has two FMOVs; with FMOV left out, the second has one.
    #[test]
    fn a_lane_read_by_ffloor_fceil_or_a_flag_fmov_has_no_fmov() {
        let head = "precision mediump float; uniform sampler2D t; varying vec2 v_uv; void main() { \
                    vec4 a = texture2D(t, vec2(v_uv.x, 0.5)); ";
        /* fract(a.r) is a.r - floor(a.r): FFLOOR and FSUB read a.l */
        let round = std::format!("{head} gl_FragColor = vec4(fract(a.r), ceil(a.b), floor(a.b), 1.0); }}");
        let want = |l: usize| {
            let [r, _, b, _] = texel(8 + l);
            [r - r.floor(), b.ceil(), b.floor(), 1.0]
        };
        run_lookups(&round, want);
        assert_eq!(half_unpacks(&round), (0, 4), "no FMOV; FFLOOR, FSUB, FCEIL and FFLOOR read a.l / a.b's L");
        /* sign(a.r - 0.25) would read an FSUB's result; sign(a.r) reads the
         * lane: FMOV.pushz and FMOV.pushn of a.l */
        let sign = std::format!("{head} gl_FragColor = vec4(sign(a.r), 0.5, 0.5, 1.0); }}");
        run_lookups(&sign, |l| [texel(8 + l)[0].signum(), 0.5, 0.5, 1.0]);
        assert_eq!(half_unpacks(&sign), (0, 2), "no FMOV; the two flag-pushing FMOVs read a.l");
    }

    /// Step (h): a lane with one reader that has no f32 unpack field keeps
    /// its FMOV, and every reader reads the FMOV's register: a select's
    /// value (MOV / CondMov), FTOIZ (our encoder refuses L/H there as
    /// unmeasured on silicon), and fabs (the fabs FMOV has its own ABS
    /// unpack: no composing, Mesa vir_opt_copy_propagate.c:192-194). Mesa
    /// folds into the other readers too; here that measured 1-4 words
    /// longer (select.rs fold_unpacks). Colours per lane in the interpreter.
    /// Revert check: with the every-reader rule off, the first two
    /// programs read a lane through L/H beside the FMOV.
    #[test]
    fn a_lane_another_reader_cannot_unpack_keeps_its_fmov() {
        let head = "precision mediump float; uniform sampler2D t; varying vec2 v_uv; void main() { \
                    vec4 a = texture2D(t, vec2(v_uv.x, 0.5)); ";
        /* a.b is a select's value: MOV/CondMov take no unpack */
        let select = std::format!("{head} gl_FragColor = vec4(a.r < 0.25 ? a.b : 0.5, a.b * 2.0, 0.5, 1.0); }}");
        let want = |l: usize| {
            let [r, _, b, _] = texel(8 + l);
            [if r < 0.25 { b } else { 0.5 }, b * 2.0, 0.5, 1.0]
        };
        run_lookups(&select, want);
        assert_eq!(
            half_unpacks(&select),
            (1, 1),
            "a.b's FMOV stays for the select, and the FMUL reads it; the FCMP reads a.r's L"
        );
        /* FTOIZ keeps a.r's FMOV; the FMUL reads its register too */
        let ftoi = std::format!("{head} gl_FragColor = vec4(float(int(a.r)), a.r * 2.0, 0.5, 1.0); }}");
        run_lookups(&ftoi, |l| [0.0, texel(8 + l)[0] * 2.0, 0.5, 1.0]);
        assert_eq!(half_unpacks(&ftoi), (1, 0), "a.r's FMOV stays for FTOIZ and the FMUL");
        /* 1.0 - abs(a.r): the ABS folds into the FSUB, on the lane's FMOV */
        let abs = std::format!("{head} gl_FragColor = vec4(1.0 - abs(a.r), 0.5, 0.5, 1.0); }}");
        run_lookups(&abs, |l| [1.0 - texel(8 + l)[0].abs(), 0.5, 0.5, 1.0]);
        assert_eq!(half_unpacks(&abs), (1, 0), "the lane's FMOV stays: the FSUB reads it as rf.abs");
    }

    /// abs(abs(x)): fabs's move read through ABS by a second fabs move,
    /// whose ABS folds into the FSUB. The first move is still read, through
    /// an unpack, so it stays. Before step (h) fold_unpacks (then fold_abs)
    /// counted only plain reads, dropped it, and the program was refused
    /// (Alloc(UseBeforeDef), measured on 8472118d). Colours per lane in the
    /// interpreter.
    #[test]
    fn abs_of_abs_keeps_the_inner_move() {
        let fs = "precision mediump float; uniform sampler2D t; varying vec2 v_uv; void main() { \
                  vec4 a = texture2D(t, vec2(v_uv.x, 0.5)); \
                  gl_FragColor = vec4(1.0 - abs(abs(a.r - 0.25)), 0.5, 0.5, 1.0); }";
        run_lookups(fs, |l| [1.0 - (texel(8 + l)[0] - 0.25).abs(), 0.5, 0.5, 1.0]);
    }
}
