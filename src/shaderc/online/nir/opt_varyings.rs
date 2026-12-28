// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2023 Advanced Micro Devices, Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_varyings.c
// Upstream-Copyright: Copyright (C) 2023 Advanced Micro Devices, Inc.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_varyings(vs, fs)` (nir_opt_varyings.c:6003-6136): the link of
//! a vertex shader with a fragment shader, both with their IO lowered to
//! scalar intrinsics (`nir_opt_varyings_bulk`, :6191-6215). The pass works
//! on scalar 16-bit slots (`location * 8 + component * 2 + high_16bits`,
//! :530-537, :619-629) and, in Mesa's order:
//!
//! 1. the producer's vertex divergence (:6019-6026);
//! 2. `init_linkage` (:5918-5984): the loads and stores of each slot
//!    (`gather_inputs`, `gather_outputs`), then `remove_dead_varyings`;
//! 3. `propagate_uniform_expressions`, `deduplicate_outputs`, the
//!    consumer's clean-up loop, `init_linkage` again;
//! 4. `link_no_signed_zero`, `tidy_up_convergent_varyings`,
//!    `backward_inter_shader_code_motion`;
//! 5. `compact_varyings`.
//!
//! The options are panfrost's for an OpenGL ES program
//! (bifrost_compile.h:80-161 sets no `io_options` and no varying cost,
//! gl_nir_linker.c:1478-1525 passes `spirv` false): no flexible
//! interpolation, convergent inputs are not mixed with flat ones, a
//! uniform expression moves into the fragment shader only when it costs
//! nothing (`max_varying_expression_cost` 0), and only 32-bit (or 1-bit)
//! values become new varyings. The shapes of the other stage pairs
//! (tessellation, geometry, mesh, transform feedback, indirect indexing,
//! colours, texture coordinates, 16-bit IO, centroid and sample
//! interpolation) are refused by name. A code motion goes through a
//! uniform array's element or a structure's member as Mesa's does (the
//! chain from the variable rebuilt in the vertex shader, a structure type
//! taken over by its name, `import_type`). The fragment shader may have
//! control flow: Mesa gathers its loads in every block and its use
//! post-dominance is over the SSA use graph, the blocks only ordering the
//! numbering (`nir_calc_use_dominance_impl`); a phi is not movable
//! (`update_movable_flags`, :4000-4002). So may the vertex shader: its
//! stores are gathered in every block, a store in a divergent block stores
//! a divergent value (:1721-1728), deduplication compares the stores'
//! blocks too (:3331-3357), and a moved expression goes to the end of the
//! block of its stores, which must be one block (:4115-4139, :4395-4413).

use super::super::MaliError;
use super::nir_builder::src_as_const;
use super::opt_loop::block_cf_tree_prev;
use super::shader::InstrNumbers;
use super::{
    divergence_analysis, fp, metadata, mode, Builder, Cursor, DefId, DerefType, InstrId, IoSemantics, Ix, Kind,
    NirIndex, NirIntrinsic, NirOp, PassError, Shader, Stage,
};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_opt_varyings";

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// `nir_opt_varyings_progress`: which shaders changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub producer: bool,
    pub consumer: bool,
}

/// `VARYING_SLOT_*` (shader_enums.h) of the slots here.
const VARYING_SLOT_POS: u8 = 0;
const VARYING_SLOT_PSIZ: u8 = 12;
const VARYING_SLOT_VAR0: u8 = 32;
/// The locations up to `VARYING_SLOT_VAR31`: the slots an ES program's
/// two stages link through.
const NUM_LOCATIONS: usize = 64;
/// `NUM_SCALAR_SLOTS` (:537) over those locations.
const NUM_SCALAR_SLOTS: usize = NUM_LOCATIONS * 8;
const WORDS: usize = NUM_SCALAR_SLOTS / 64;
/// The most loads or stores of one scalar slot here (after `nir_opt_cse`
/// a fragment shader has one load per slot, and a vertex shader that
/// stores its outputs through temporaries one store).
const MAX_ACCESSES: usize = 4;

/// The limits `gl_nir_lower_optimize_varyings` passes
/// (gl_nir_linker.c:1497-1503): the lower of the two stages'
/// `MaxUniformComponents` (st_extensions.c:231-251 on panfrost v10:
/// `max_const_buffer0_size` 16384 floats, less 4 * `MAX_CLIP_PLANES` and 4
/// for the point size in the vertex shader, pan_screen.c:576, :696-697,
/// :862) and `MaxUniformBlocks` (st_extensions.c:265-269: 16 buffers,
/// pan_device.h:42, less the default one).
const MAX_UNIFORM_COMPONENTS: u32 = 16384 - 4 * 8 - 4;
const MAX_UBOS: u32 = 15;

/// `enum fs_vec4_type` (:539-569), the values used here.
const FS_VEC4_TYPE_NONE: u8 = 0;
const FS_VEC4_TYPE_FLAT: u8 = 1;
const FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL: u8 = 8;

/// `PERSP_PIXEL` .. `LINEAR_SAMPLE` (:571-579).
const NUM_INTERP_QUALIFIERS: usize = 6;

/// A `BITSET` over the scalar slots.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Bits([u64; WORDS]);

impl Bits {
    fn test(&self, i: usize) -> bool {
        self.0[i / 64] & (1 << (i % 64)) != 0
    }

    fn set(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }

    fn clear(&mut self, i: usize) {
        self.0[i / 64] &= !(1 << (i % 64));
    }

    /// The set slots in order (`BITSET_FOREACH_SET` over a copy).
    fn ones(self) -> impl Iterator<Item = usize> {
        (0..NUM_SCALAR_SLOTS).filter(move |&i| self.test(i))
    }
}

/// A slot's loads or stores, in program order (a `list_head` of
/// `list_node`s).
#[derive(Clone, Copy)]
struct List {
    at: [InstrId; MAX_ACCESSES],
    n: u8,
}

impl List {
    const EMPTY: List = List { at: [InstrId::NONE; MAX_ACCESSES], n: 0 };

    fn get(&self) -> &[InstrId] {
        &self.at[..self.n as usize]
    }

    fn is_empty(&self) -> bool {
        self.n == 0
    }

    fn push(&mut self, i: InstrId) -> R<()> {
        if self.n as usize == MAX_ACCESSES {
            return refuse("more than four loads or stores of one varying component");
        }
        self.at[self.n as usize] = i;
        self.n += 1;
        Ok(())
    }
}

/// `struct scalar_slot` (:651-693): the producer's stores and the value
/// they store, the consumer's loads. A vertex shader has no output loads
/// (`producer.loads` is for tessellation control shaders).
#[derive(Clone, Copy)]
struct Slot {
    stores: List,
    loads: List,
    /// `producer.value`: the stored scalar, when every store stores it.
    value: Option<(DefId, u8)>,
    num_slots: u8,
    /// `indirect_slot_index`: in an indirectly indexed array, the
    /// distance from the first element's slot.
    indirect_slot_index: u8,
}

impl Slot {
    const EMPTY: Slot =
        Slot { stores: List::EMPTY, loads: List::EMPTY, value: None, num_slots: 0, indirect_slot_index: 0 };
}

/// `struct linkage_info` (:695-838), the fields a vertex to fragment
/// link uses.
struct Linkage<'l> {
    slot: &'l mut [Slot],
    can_move_uniforms: bool,
    can_move_ubos: bool,
    removable: Bits,
    output_equal: Bits,
    convergent32: Bits,
    flat32: Bits,
    interp_fp32_qual: [Bits; NUM_INTERP_QUALIFIERS],
    signed_zero: Bits,
    /// `indirect_mask` and `indirect_consumer_load_mask`: the slots of
    /// the arrays the fragment shader loads at a run-time offset (a
    /// vertex shader's stores are direct after
    /// `nir_lower_io_vars_to_temporaries`, and it loads no output).
    indirect: Bits,
    indirect_consumer_load: Bits,
    /// `fs_vec4_type` of each location, from its loads.
    fs_vec4_type: [u8; NUM_LOCATIONS],
    /// The pass's progress so far (`nir_opt_varyings_progress`).
    progress: Progress,
    /// The compaction's taken 16-bit slots and the vec4 type of each
    /// location (`assigned_mask`, `assigned_fs_vec4_type`, :5505-5507).
    assigned: Bits,
    assigned_type: [u8; NUM_LOCATIONS],
    /// The compaction's moves: the 16-bit slot each taken 16-bit slot
    /// came from ([`Origins`]).
    origin: Origins,
}

impl<'l> Linkage<'l> {
    fn new(slot: &'l mut [Slot]) -> Linkage<'l> {
        Linkage {
            slot,
            can_move_uniforms: false,
            can_move_ubos: false,
            removable: Bits::default(),
            output_equal: Bits::default(),
            convergent32: Bits::default(),
            flat32: Bits::default(),
            interp_fp32_qual: [Bits::default(); NUM_INTERP_QUALIFIERS],
            signed_zero: Bits::default(),
            indirect: Bits::default(),
            indirect_consumer_load: Bits::default(),
            fs_vec4_type: [FS_VEC4_TYPE_NONE; NUM_LOCATIONS],
            progress: Progress::default(),
            assigned: Bits::default(),
            assigned_type: [FS_VEC4_TYPE_NONE; NUM_LOCATIONS],
            origin: Origins::NONE,
        }
    }
}

/// Where `compact_varyings` took each slot it filled from: no part of
/// Mesa's pass (it keeps no such record), but what a caller that names a
/// varying slot by the variable it held before the link needs (the Mali
/// record's `VaryingSlot::varying`, snir/product.rs). A slot the
/// compaction did not fill has no origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origins {
    /// By 16-bit slot after the compaction, the 16-bit slot before it
    /// ([`Origins::NO_SLOT`]: not filled).
    from: [u16; NUM_SCALAR_SLOTS],
}

impl Origins {
    const NO_SLOT: u16 = u16::MAX;
    /// No slot filled.
    pub const NONE: Origins = Origins { from: [Origins::NO_SLOT; NUM_SCALAR_SLOTS] };

    /// The location and 32-bit component that the compaction moved to
    /// 32-bit component `component` of `location`, if it filled it.
    pub fn of(&self, location: u8, component: u8) -> Option<(u8, u8)> {
        let at = usize::from(location) * 8 + usize::from(component) * 2;
        let from = *self.from.get(at)?;
        (from != Origins::NO_SLOT).then_some((vec4_slot(usize::from(from)), (from % 8 / 2) as u8))
    }
}

/// `get_scalar_16bit_slot` (:619-623) of an IO intrinsic.
fn scalar_slot(sh: &Shader, i: InstrId) -> usize {
    let sem = sh.io_semantics(i).unwrap_or_default();
    let c = sh.index(i, NirIndex::Component).unwrap_or(0) as usize;
    sem.location as usize * 8 + c * 2 + sem.high_16bits as usize
}

/// `vec4_slot` (:631-635).
fn vec4_slot(i: usize) -> u8 {
    (i / 8) as u8
}

fn intrinsic_op(sh: &Shader, i: InstrId) -> Option<NirIntrinsic> {
    match sh.instr(i).kind {
        Kind::Intrinsic { op, .. } => Some(op),
        _ => None,
    }
}

/// `nir_scalar_chase_movs` (nir.c:3151-3168) from lane `c` of `d`
/// (`nir_scalar_resolved`).
fn scalar_resolved(sh: &Shader, d: DefId, c: u8) -> (DefId, u8) {
    let (mut d, mut c) = (d, c);
    loop {
        let i = sh.def_instr(d);
        let Kind::Alu { op, .. } = sh.instr(i).kind else { return (d, c) };
        if op == NirOp::Mov {
            let s = sh.instr_src(i, 0);
            c = sh.src(s).swizzle[c as usize];
            d = sh.src_def(s);
        } else if super::op_is_vec(op) {
            let s = sh.instr_src(i, c as u32);
            c = sh.src(s).swizzle[0];
            d = sh.src_def(s);
        } else {
            return (d, c);
        }
    }
}

/// The offset source of an IO intrinsic (`nir_get_io_offset_src`).
fn io_offset_src(sh: &Shader, i: InstrId) -> u32 {
    match intrinsic_op(sh, i) {
        Some(NirIntrinsic::LoadInput) => 0,
        _ => 1,
    }
}

/// Checks the offset is the constant 0 (:1358-1363, :1641-1645: a
/// non-zero constant offset was folded before; an indirect store is not
/// ported: `nir_lower_io_vars_to_temporaries` leaves a vertex shader
/// none).
fn direct(sh: &Shader, i: InstrId) -> R<()> {
    match src_as_const(sh, sh.instr_src(i, io_offset_src(sh, i))) {
        Some(0) => Ok(()),
        Some(_) => refuse("an IO offset other than 0"),
        None => refuse("an indirectly indexed output store"),
    }
}

// ---- gathering inputs and outputs (:1343-1800) ----

/// The barycentric of a fragment shader's `load_interpolated_input`:
/// the qualifier index (`PERSP_PIXEL` ..), from `get_interp_vec4_type`
/// (:1061-1092) with a 32-bit load and no colour.
fn interp_qualifier(sh: &Shader, load: InstrId) -> R<usize> {
    let baryc = sh.def_instr(sh.src_def(sh.instr_src(load, 0)));
    let location = match sh.instr(baryc).kind {
        Kind::Intrinsic { op: NirIntrinsic::LoadBarycentricPixel, .. } => 0,
        Kind::Intrinsic { op: NirIntrinsic::LoadBarycentricCentroid, .. } => 1,
        _ => return refuse("an interpolation other than at the pixel centre or the centroid"),
    };
    /* INTERP_MODE_NOPERSPECTIVE is 3 (glsl_interp_mode) */
    let linear = sh.index(baryc, NirIndex::InterpMode) == Some(3);
    Ok(if linear { 3 } else { 0 } + location)
}

/// The barycentric of a qualifier index ([`interp_qualifier`]):
/// `nir_load_barycentric_pixel` or `_centroid`, `INTERP_MODE_SMOOTH` (1) or
/// `INTERP_MODE_NOPERSPECTIVE` (3) (:4212-4240, :5021-5046).
fn load_barycentric(b: &mut Builder, qualifier: u8) -> R<DefId> {
    let (op, mode) = match qualifier {
        0 => (NirIntrinsic::LoadBarycentricPixel, 1),
        1 => (NirIntrinsic::LoadBarycentricCentroid, 1),
        3 => (NirIntrinsic::LoadBarycentricPixel, 3),
        4 => (NirIntrinsic::LoadBarycentricCentroid, 3),
        _ => return refuse("an interpolation other than at the pixel centre or the centroid"),
    };
    Ok(b.intrinsic(op, 0, 32, &[], &[Ix::Set(NirIndex::InterpMode, mode)])?)
}

/// `gather_inputs` (:1343-1580) on the fragment shader: the input loads
/// of every block (`nir_shader_intrinsics_pass`, :5965).
fn gather_inputs(fs: &Shader, lk: &mut Linkage) -> R<()> {
    let mut b = fs.start_block();
    while !b.is_none() {
        gather_block_inputs(fs, lk, b)?;
        b = fs.block_cf_tree_next(b);
    }
    Ok(())
}

/// [`gather_inputs`] on one block.
fn gather_block_inputs(fs: &Shader, lk: &mut Linkage, b: super::BlockId) -> R<()> {
    for i in fs.block_instrs(b) {
        let Some(op) = intrinsic_op(fs, i) else { continue };
        match op {
            NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput => {}
            _ => continue,
        }
        let d = fs.instr(i).def;
        if fs.def(d).comps != 1 {
            return refuse("a vector input load");
        }
        if fs.def(d).bits != 32 {
            return refuse("an input other than of 32 bits");
        }
        let indirect = match src_as_const(fs, fs.instr_src(i, io_offset_src(fs, i))) {
            Some(0) => false,
            Some(_) => return refuse("an IO offset other than 0"),
            None => true,
        };
        let sem = fs.io_semantics(i).unwrap_or_default();
        /* can_remove_varying (:1170-1241): the generic varyings; the
         * colours, texture coordinates, fog, clip distances, layer and
         * viewport of desktop GL are not ported */
        if sem.location < VARYING_SLOT_VAR0 || sem.location as usize >= NUM_LOCATIONS {
            return refuse("an input other than a generic varying");
        }
        if indirect {
            if sem.num_slots == 0 || sem.location as usize + sem.num_slots as usize > NUM_LOCATIONS {
                return refuse("an indirectly indexed varying past the last generic varying");
            }
        } else if sem.num_slots != 1 {
            return refuse("a varying of more than one slot");
        }
        let slot = scalar_slot(fs, i);
        let s = &mut lk.slot[slot];
        s.loads.push(i)?;
        s.num_slots = s.num_slots.max(sem.num_slots);
        if !sem.no_signed_zero && op != NirIntrinsic::LoadInterpolatedInput {
            /* every element of an indirectly indexed array (:1379-1384) */
            for e in 0..sem.num_slots as usize {
                lk.signed_zero.set(slot + e * 8);
            }
        }
        lk.removable.set(slot);
        if indirect {
            /* indirect indexing (:1432-1447): the elements' slots are
             * marked and every element's location takes the first one's
             * vec4 type; no compaction mask is set */
            let t = if op == NirIntrinsic::LoadInput {
                FS_VEC4_TYPE_FLAT
            } else {
                FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL + interp_qualifier(fs, i)? as u8
            };
            for e in 0..sem.num_slots as usize {
                lk.indirect.set(slot + e * 8);
                lk.indirect_consumer_load.set(slot + e * 8);
                lk.fs_vec4_type[sem.location as usize + e] = t;
            }
            continue;
        }
        /* the vec4 type; can_optimize_varying(..).compact holds for a
         * generic varying */
        if op == NirIntrinsic::LoadInput {
            lk.flat32.set(slot);
            lk.fs_vec4_type[sem.location as usize] = FS_VEC4_TYPE_FLAT;
        } else {
            let q = interp_qualifier(fs, i)?;
            lk.interp_fp32_qual[q].set(slot);
            lk.fs_vec4_type[sem.location as usize] = FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL + q as u8;
            /* the centroid flag goes when another qualifier loads the
             * slot too (:1526-1558) */
            for p in [0, 3] {
                if lk.interp_fp32_qual[p + 1].test(slot) && lk.interp_fp32_qual[p].test(slot) {
                    lk.interp_fp32_qual[p + 1].clear(slot);
                }
            }
        }
    }
    Ok(())
}

/// `gather_outputs` (:1582-1800) on the vertex shader, its divergence
/// computed: the output stores of every block
/// (`nir_shader_intrinsics_pass`, :5966).
fn gather_outputs(vs: &Shader, lk: &mut Linkage) -> R<()> {
    let mut b = vs.start_block();
    while !b.is_none() {
        gather_block_outputs(vs, lk, b)?;
        b = vs.block_cf_tree_next(b);
    }
    Ok(())
}

/// [`gather_outputs`] on one block.
fn gather_block_outputs(vs: &Shader, lk: &mut Linkage, b: super::BlockId) -> R<()> {
    for i in vs.block_instrs(b) {
        let Some(op) = intrinsic_op(vs, i) else { continue };
        match op {
            NirIntrinsic::StoreOutput => {}
            _ => continue,
        }
        let value = vs.src_def(vs.instr_src(i, 0));
        if vs.def(value).comps != 1 {
            return refuse("a vector output store");
        }
        if matches!(vs.instr(vs.def_instr(value)).kind, Kind::Undef) {
            return refuse("an output store of an undef (nir_opt_undef removes it first)");
        }
        direct(vs, i)?;
        let sem = vs.io_semantics(i).unwrap_or_default();
        let generic = sem.location >= VARYING_SLOT_VAR0 && (sem.location as usize) < NUM_LOCATIONS;
        if !generic && sem.location != VARYING_SLOT_POS && sem.location != VARYING_SLOT_PSIZ {
            return refuse("an output other than a position, a point size or a generic varying");
        }
        if sem.num_slots != 1 {
            return refuse("a varying of more than one slot");
        }
        let slot = scalar_slot(vs, i);
        let s = &mut lk.slot[slot];
        s.num_slots = s.num_slots.max(sem.num_slots);
        s.stores.push(i)?;
        /* signed zeros: is_sz_sysval is false for the position and the
         * point size (:1139-1166), and nothing here has transform
         * feedback (has_xfb) */
        /* can_remove_varying: the position and the point size stay */
        if !generic {
            continue;
        }
        lk.removable.set(slot);
        if vs.def(value).bits != 32 {
            return refuse("an output other than of 32 bits");
        }
        let value = scalar_resolved(vs, value, 0);
        /* :1721-1728: a store in a divergent block stores a divergent
         * value */
        let divergent =
            vs.block(vs.instr(i).block).divergent || divergence_analysis::src_is_divergent(vs, vs.instr_src(i, 0));
        let s = &mut lk.slot[slot];
        match s.value {
            None => {
                lk.output_equal.set(slot);
                s.value = Some(value);
                if !divergent {
                    lk.convergent32.set(slot);
                }
            }
            Some(v) => {
                if v != value {
                    lk.output_equal.clear(slot);
                }
                if divergent {
                    lk.convergent32.clear(slot);
                }
            }
        }
    }
    Ok(())
}

/// `get_uniform_components` (:1955-1966) of a uniform's type.
fn uniform_components(t: super::Type) -> u32 {
    t.array.max(1) * t.cols as u32 * 4
}

/// Whether the shader `sh` declares a variable of `mode` named `name`
/// (`is_variable_present`, :1942-1952, not SPIR-V).
fn is_variable_present(sh: &Shader, name: &str, m: u32) -> bool {
    (0..sh.num_vars()).map(super::VarId).any(|v| sh.var(v).mode == m && sh.var(v).name == name)
}

/// `determine_uniform_movability` (:1985-2014) and
/// `determine_ubo_movability` (:2016-2044): every uniform or UBO of both
/// stages fits the limits. ES has no UBO variable before the state
/// tracker's lowering; a UBO is counted as one slot (`get_ubo_slots`
/// of a block that is not an array).
fn determine_movability(vs: &Shader, fs: &Shader, lk: &mut Linkage) {
    let count = |m: u32, size: &dyn Fn(super::Type) -> u32| {
        let mut n = 0;
        for v in (0..vs.num_vars()).map(super::VarId) {
            if vs.var(v).mode == m {
                n += size(vs.var(v).ty);
            }
        }
        for v in (0..fs.num_vars()).map(super::VarId) {
            if fs.var(v).mode == m && !is_variable_present(vs, fs.var(v).name, m) {
                n += size(fs.var(v).ty);
            }
        }
        n
    };
    lk.can_move_uniforms = count(mode::UNIFORM, &uniform_components) <= MAX_UNIFORM_COMPONENTS;
    lk.can_move_ubos = count(mode::MEM_UBO, &|_| 1) <= MAX_UBOS;
}

// ---- removing dead varyings (:2046-2535) ----

/// `slot_disable_optimizations_and_compaction` (:947-975) and
/// `clear_slot_info_after_removal` (:977-996) without transform
/// feedback.
fn clear_slot_info_after_removal(lk: &mut Linkage, i: usize) {
    slot_disable_optimizations_and_compaction(lk, i);
    lk.slot[i].num_slots = 0;
    lk.indirect.clear(i);
    lk.indirect_consumer_load.clear(i);
    lk.removable.clear(i);
}

/// `slot_disable_optimizations_and_compaction` (:947-975), the masks of
/// 32-bit generic varyings.
fn slot_disable_optimizations_and_compaction(lk: &mut Linkage, i: usize) {
    lk.output_equal.clear(i);
    lk.convergent32.clear(i);
    for q in lk.interp_fp32_qual.iter_mut() {
        q.clear(i);
    }
    lk.flat32.clear(i);
}

/// `init_indirect_varyings_info` (:1805-1828): every element of an
/// indirectly indexed array knows the array's length and its own place
/// in it.
fn init_indirect_varyings_info(lk: &mut Linkage) {
    for i in lk.indirect.ones() {
        let first = lk.slot[i];
        if first.num_slots <= 1 || first.indirect_slot_index != 0 {
            continue;
        }
        for elem in 1..first.num_slots {
            let other = &mut lk.slot[i + elem as usize * 8];
            other.num_slots = first.num_slots;
            other.indirect_slot_index = elem;
        }
    }
}

/// `disable_unsafe_indirect_varying_opts` (:1830-1843): a slot of an
/// indirectly indexed array may be accessed directly too, and so be in
/// the masks of the optimizations and of the compaction.
fn disable_unsafe_indirect_varying_opts(lk: &mut Linkage) {
    for i in lk.indirect.ones() {
        slot_disable_optimizations_and_compaction(lk, i);
    }
}

/// `remove_all_stores` (:2082-2111): `nir_remove_varying` (nir.c:
/// 3925-3941) removes a generic varying's store, which feeds no
/// fixed-function logic and no transform feedback.
fn remove_all_stores(vs: &mut Shader, lk: &mut Linkage, i: usize) {
    for &st in lk.slot[i].stores.get() {
        lk.progress.producer = true;
        vs.instr_remove(st);
    }
    lk.slot[i].stores = List::EMPTY;
}

/// `remove_dead_varyings` (:2112-2535): a component the fragment shader
/// does not load loses its stores, a component the vertex shader does
/// not store has its loads replaced by an undef. An indirectly indexed
/// array is walked from its first element, and each of its elements is
/// loaded. (The `no_varying` marks the pass sets first are for output
/// loads of a tessellation control shader.)
///
/// Refused: an indirectly indexed array with an element the vertex
/// shader does not store (its direct loads become undefs and the
/// array may shrink), and one that shrinks to one element (:2302-2520).
fn remove_dead_varyings(vs: &mut Shader, fs: &mut Shader, lk: &mut Linkage) -> R<()> {
    for i in lk.removable.ones() {
        /* an array is traversed from its first element */
        if lk.slot[i].indirect_slot_index != 0 {
            continue;
        }
        let any_indirect_consumer_loads = lk.indirect_consumer_load.test(i);
        let num_slots = lk.slot[i].num_slots as usize;
        for e in (0..num_slots).map(|elem| i + elem * 8) {
            let stores = !lk.slot[e].stores.is_empty();
            let loads = any_indirect_consumer_loads || !lk.slot[e].loads.is_empty();
            if !stores && !loads {
                continue;
            }
            if stores && loads {
                continue;
            }
            if !stores {
                if any_indirect_consumer_loads {
                    return refuse("an indirectly indexed varying with an element the vertex shader does not store");
                }
                /* replace all loads with an undef (:2228-2275) */
                for k in 0..lk.slot[e].loads.n as usize {
                    let load = lk.slot[e].loads.at[k];
                    let bits = fs.def(fs.instr(load).def).bits;
                    let mut b = Builder::at(fs, Cursor::BeforeInstr(load));
                    let undef = b.undef(1, bits)?;
                    let d = fs.instr(load).def;
                    fs.def_rewrite_uses(d, undef);
                    fs.instr_remove(load);
                    lk.progress.consumer = true;
                }
                lk.slot[e].loads = List::EMPTY;
            } else {
                remove_all_stores(vs, lk, e);
            }
            clear_slot_info_after_removal(lk, e);
        }
        /* shrinking an indirectly indexed array (:2302-2520): the last
         * element stored (no store is indirect) against the array the
         * loads index */
        if num_slots >= 2 && any_indirect_consumer_loads {
            let last_stored = (0..num_slots).rev().find(|&elem| !lk.slot[i + elem * 8].stores.is_empty());
            if last_stored.map_or(0, |l| l + 1).min(num_slots) == 1 {
                return refuse("an indirectly indexed varying array that shrinks to one element");
            }
        }
    }
    Ok(())
}

/// `init_linkage` (:5918-5984): the facts of both shaders, then
/// `remove_dead_varyings`. Its regathering is for shrunk arrays only.
fn init_linkage<'a>(vs: &mut Shader<'_, 'a>, fs: &mut Shader, progress: Progress) -> R<Linkage<'a>> {
    let slot = vs.arena.alloc_filled(NUM_SCALAR_SLOTS, Slot::EMPTY).map_err(|_| MaliError::OutOfScratch)?;
    let mut lk = Linkage::new(slot);
    gather_inputs(fs, &mut lk)?;
    gather_outputs(vs, &mut lk)?;
    init_indirect_varyings_info(&mut lk);
    determine_movability(vs, fs, &mut lk);
    lk.progress = progress;
    remove_dead_varyings(vs, fs, &mut lk)?;
    /* after the dead IO removal */
    disable_unsafe_indirect_varying_opts(&mut lk);
    Ok(lk)
}

// ---- uniform expression propagation (:2814-3006) ----

/// `can_move_deref_between_shaders` (:2562-2595).
fn can_move_deref_between_shaders(sh: &Shader, lk: &Linkage, i: InstrId) -> bool {
    let Kind::Deref(dr) = sh.instr(i).kind else { return false };
    let allowed =
        if lk.can_move_uniforms { mode::UNIFORM } else { 0 } | if lk.can_move_ubos { mode::MEM_UBO } else { 0 };
    if dr.modes & !allowed != 0 {
        return false;
    }
    if !matches!(dr.deref_type, DerefType::Var | DerefType::Struct(_) | DerefType::Array) {
        return false;
    }
    /* subroutine uniforms stay (:2582-2592) */
    !sh.var(dr.var).name.starts_with("__subu_")
}

/// `default_varying_estimate_instr_cost` (:5785-5910) of an ALU
/// instruction, a uniform load or a deref.
fn estimate_instr_cost(sh: &Shader, i: InstrId) -> u32 {
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => {
            let dst = sh.def(sh.instr(i).def).bits as u32;
            let src = sh.def(sh.src_def(sh.instr_src(i, 0))).bits as u32;
            let dwords = dst.div_ceil(32);
            match op {
                NirOp::Mov
                | NirOp::Vec2
                | NirOp::Vec3
                | NirOp::Vec4
                | NirOp::Vec5
                | NirOp::Vec8
                | NirOp::Vec16
                | NirOp::Fabs
                | NirOp::Fneg
                | NirOp::Fsat => 0,
                NirOp::Imul | NirOp::Umul16x16 | NirOp::Imul2x32_64 | NirOp::Umul2x32_64 => {
                    if dst <= 16 {
                        1
                    } else {
                        4 * dwords
                    }
                }
                NirOp::ImulHigh | NirOp::UmulHigh | NirOp::Fsign => 4,
                NirOp::Fexp2
                | NirOp::Flog2
                | NirOp::Frcp
                | NirOp::Frsq
                | NirOp::Fsqrt
                | NirOp::Fsin
                | NirOp::Fcos
                | NirOp::FsinNormalized2Pi
                | NirOp::FcosNormalized2Pi => {
                    if dst == 64 {
                        32
                    } else {
                        4
                    }
                }
                NirOp::Fpow => 4 + 1 + 4,
                NirOp::Idiv | NirOp::Udiv | NirOp::Imod | NirOp::Umod | NirOp::Irem => {
                    if dst == 64 {
                        80
                    } else {
                        40
                    }
                }
                NirOp::Fdiv => {
                    if dst == 64 {
                        80
                    } else {
                        5
                    }
                }
                NirOp::Fmod | NirOp::Frem => {
                    if dst == 64 {
                        80
                    } else {
                        8
                    }
                }
                _ => {
                    let info = op.info();
                    let float = super::alu_type::FLOAT;
                    if (dst == 64 && info.output_type & float != 0)
                        || (src == 64 && info.input_types.first().is_some_and(|t| t & float != 0))
                    {
                        16
                    } else {
                        dst.max(src).div_ceil(32)
                    }
                }
            }
        }
        /* a uniform load: 2 per 32 bits */
        Kind::Intrinsic { .. } => 2 * (sh.def(sh.instr(i).def).bits as u32).div_ceil(32),
        Kind::Deref(dr) => match dr.deref_type {
            DerefType::Array => {
                if src_as_const(sh, sh.instr_src(i, 1)).is_some() {
                    0
                } else {
                    128
                }
            }
            _ => 0,
        },
        _ => 0,
    }
}

/// `is_uniform_expression` (:2846-2886) and the cost test its caller makes
/// of it (:2915-2919): whether the def of instruction `root` is made of
/// constants, undefs, uniform loads and ALU instructions only, of no cost
/// at all together (`max_varying_expression_cost` is 0).
///
/// Mesa recurses over the sources. A chain of values has no length limit
/// and the compiling thread's stack has, so this walks the program back
/// from `root` instead: a def comes before its uses (a phi is no part of an
/// expression), so an instruction is marked (`pass_flags`) before the walk
/// meets it, and `ahead` counts the marked ones not met yet.
fn is_free_uniform_expression(vs: &mut Shader, lk: &Linkage, root: InstrId) -> bool {
    clear_pass_flags(vs);
    vs.instr_mut(root).pass_flags = 1;
    let mut ahead = 1u32;
    let mut block = vs.instr(root).block;
    let mut i = root;
    while ahead > 0 {
        while i.is_none() {
            block = block_cf_tree_prev(vs, block);
            debug_assert!(!block.is_none(), "a source comes before its use");
            if block.is_none() {
                return false;
            }
            i = vs.block_last_instr(block);
        }
        if vs.instr(i).pass_flags != 0 {
            ahead -= 1;
            let leaf = match vs.instr(i).kind {
                Kind::LoadConst { .. } | Kind::Undef => true,
                Kind::Alu { .. } | Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => false,
                Kind::Deref(_) if can_move_deref_between_shaders(vs, lk, i) => false,
                _ => return false,
            };
            if !leaf {
                if estimate_instr_cost(vs, i) > 0 {
                    return false;
                }
                for k in 0..vs.instr_num_srcs(i) {
                    let src = vs.def_instr(vs.src_def(vs.instr_src(i, k)));
                    if vs.instr(src).pass_flags == 0 {
                        vs.instr_mut(src).pass_flags = 1;
                        ahead += 1;
                    }
                }
            }
        }
        i = vs.instr_prev(i);
    }
    true
}

/// `nir_shader_clear_pass_flags`: every instruction of every block.
fn clear_pass_flags(sh: &mut Shader) {
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            sh.instr_mut(i).pass_flags = 0;
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
}

/// `uses_preserve_nans` (:1094-1109) as Mesa writes it: an `if` use
/// keeps NaNs; for an instruction use it asks `nir_src_is_alu(*use)`,
/// which tests the def the source reads (nir.h:3164-3167), that is `d`
/// itself, and asks `nir_alu_instr_is_nan_preserve` of `d`'s own ALU
/// instruction. So `d` keeps NaNs as soon as it has a use, unless it is an
/// ALU instruction that does not preserve NaNs (an IO load here never
/// is).
fn uses_preserve_nans(sh: &Shader, d: DefId) -> bool {
    let own = match sh.instr(sh.def_instr(d)).kind {
        Kind::Alu { fp_math_ctrl, .. } => Some(fp_math_ctrl & fp::PRESERVE_NAN != 0),
        _ => None,
    };
    sh.foreach_use_including_if(d).any(|s| match sh.src_parent(s) {
        super::Parent::If(_) => true,
        super::Parent::Instr(_) => own.unwrap_or(true),
    })
}

/// `build_convert_inf_to_nan` (:1111-1118): `x * 0 + x`, exact and
/// keeping Infs and NaNs (`nir_ffma_weak_imm1`).
fn build_convert_inf_to_nan(b: &mut Builder, x: DefId) -> R<DefId> {
    let bits = b.sh.def(x).bits;
    let zero = b.imm(bits, 0)?;
    let fma = b.alu(NirOp::FfmaWeak, &[x.into(), zero.into(), x.into()])?;
    let i = b.sh.def_instr(fma);
    if let Kind::Alu { ref mut fp_math_ctrl, .. } = b.sh.instr_mut(i).kind {
        *fp_math_ctrl = fp::PRESERVE_NAN | fp::PRESERVE_INF | fp::EXACT;
    }
    Ok(fma)
}

/// `clone_ssa` (:2652-2812) of the vertex shader's scalar `value` into
/// the fragment shader at the builder's cursor, for the expressions that
/// cost nothing: a constant (`nir_build_imm` of all its components) or an
/// undef (`nir_undef`, at the top), then `nir_channel` of the scalar's
/// component. A free ALU instruction of constants (a move, a `vec`, an
/// `fneg`, an `fabs`, an `fsat`) is folded before the link
/// (`nir_opt_constant_folding` in `gl_nir_opts`): its clone is refused.
fn clone_ssa(vs: &Shader, b: &mut Builder, value: (DefId, u8)) -> R<DefId> {
    let (d, c) = value;
    let i = vs.def_instr(d);
    let (comps, bits) = (vs.def(d).comps, vs.def(d).bits);
    let clone = match vs.instr(i).kind {
        Kind::LoadConst { .. } => {
            let mut values = [0u64; 16];
            let n = comps as usize;
            values[..n].copy_from_slice(&vs.const_values(i)[..n]);
            b.load_const(bits, &values[..n])?
        }
        Kind::Undef => b.undef(comps, bits)?,
        _ => return refuse("a uniform expression with an instruction to clone"),
    };
    if comps > 1 {
        return Ok(super::nir_builder::channel(b, clone, c)?);
    }
    Ok(clone)
}

/// `propagate_uniform_expressions` (:2888-3006): an output whose stores
/// all store a uniform expression no costlier than the limit (0 here: a
/// constant, an undef, or free moves of them) moves into the fragment
/// shader: each load becomes a clone of the value (through an Inf to NaN
/// conversion when a use keeps NaNs, which interpolation would have made)
/// and the stores go. Returns whether a consumer load changed.
fn propagate_uniform_expressions(vs: &mut Shader, fs: &mut Shader, lk: &mut Linkage) -> R<bool> {
    let mut consumer_progress = false;
    for i in lk.output_equal.ones() {
        let Some(value) = lk.slot[i].value else { continue };
        if !is_free_uniform_expression(vs, lk, vs.def_instr(value.0)) {
            continue;
        }
        /* colours and texture coordinates are not linked here */
        clear_pass_flags(vs);
        /* the consumer's loads (a vertex shader has no output loads) */
        for k in 0..lk.slot[i].loads.n as usize {
            let load = lk.slot[i].loads.at[k];
            let mut b = Builder::at(fs, Cursor::BeforeInstr(load));
            let mut clone = clone_ssa(vs, &mut b, value)?;
            let d = fs.instr(load).def;
            if intrinsic_op(fs, load) == Some(NirIntrinsic::LoadInterpolatedInput) && uses_preserve_nans(fs, d) {
                let mut b = Builder::at(fs, Cursor::BeforeInstr(load));
                clone = build_convert_inf_to_nan(&mut b, clone)?;
            }
            /* nir_def_replace */
            fs.def_rewrite_uses(d, clone);
            fs.instr_remove(load);
            lk.progress.consumer = true;
            consumer_progress = true;
        }
        lk.slot[i].loads = List::EMPTY;
        remove_all_stores(vs, lk, i);
        clear_slot_info_after_removal(lk, i);
    }
    Ok(consumer_progress)
}

// ---- output deduplication (:3008-3443) ----

/// `get_input_qualifier` (:3042-3149) of a generic varying with one
/// qualifier: `QUAL_VAR_FLAT` (1), or `QUAL_VAR_PERSP_PIXEL` (9) ..
/// `QUAL_VAR_LINEAR_SAMPLE` (14) (`enum var_qualifier`, :3008-3040). Of a
/// slot read at the centroid and elsewhere, the other load's qualifier
/// counts (:3078-3097).
fn input_qualifier(fs: &Shader, loads: &[InstrId]) -> R<u8> {
    let mut qual = 1;
    for &load in loads {
        if intrinsic_op(fs, load) == Some(NirIntrinsic::LoadInput) {
            return Ok(1);
        }
        let q = interp_qualifier(fs, load)?;
        qual = 9 + q as u8;
        if q != 1 && q != 4 {
            break;
        }
    }
    Ok(qual)
}

/// `deduplicate_outputs` (:3253-3443): an output whose stores, with the
/// same input qualifier, store the same values in the same blocks as an
/// output met before is a duplicate: its loads move to the first one's
/// slot (its location and component, and the base of its first load so
/// that `nir_opt_cse` merges them) and its stores go. With one store per
/// slot, the set of <block, value> entries (:3331-3357) is the store's
/// block and resolved value. Returns whether a consumer load changed.
fn deduplicate_outputs(vs: &mut Shader, fs: &mut Shader, lk: &mut Linkage) -> R<bool> {
    let mut consumer_progress = false;
    let mut seen = [(0u8, super::BlockId::NONE, DefId::NONE, 0u8, 0usize); NUM_SCALAR_SLOTS / 2];
    let mut n = 0;
    for i in lk.removable.ones() {
        let qual = input_qualifier(fs, lk.slot[i].loads.get())?;
        if lk.slot[i].stores.n != 1 {
            return refuse("an output stored more than once");
        }
        let store = lk.slot[i].stores.at[0];
        let block = vs.instr(store).block;
        let (d, c) = scalar_resolved(vs, vs.src_def(vs.instr_src(store, 0)), 0);
        let Some(&(_, _, _, _, found)) = seen[..n].iter().find(|e| (e.0, e.1, e.2, e.3) == (qual, block, d, c)) else {
            seen[n] = (qual, block, d, c, i);
            n += 1;
            continue;
        };
        /* a duplicate: redirect the loads to the found slot */
        let store = lk.slot[found].stores.at[0];
        let sem = vs.io_semantics(store).unwrap_or_default();
        let component = vs.index(store, NirIndex::Component).unwrap_or(0);
        let base = lk.slot[found].loads.get().first().map(|&l| fs.index(l, NirIndex::Base).unwrap_or(0));
        let loads = lk.slot[i].loads;
        for &l in loads.get() {
            let mut load_sem = fs.io_semantics(l).unwrap_or_default();
            load_sem.location = sem.location;
            fs.set_io_semantics(l, load_sem);
            fs.set_index(l, NirIndex::Component, component);
            if let Some(base) = base {
                fs.set_index(l, NirIndex::Base, base);
            }
            lk.slot[found].loads.push(l)?;
        }
        if !loads.is_empty() {
            lk.slot[i].loads = List::EMPTY;
            lk.progress.consumer = true;
            consumer_progress = true;
        }
        remove_all_stores(vs, lk, i);
        clear_slot_info_after_removal(lk, i);
    }
    Ok(consumer_progress)
}

// ---- signed zeros, convergent varyings (:4810-4836, :1846-1937) ----

/// `link_no_signed_zero` (:4814-4836): a store whose slot no load reads
/// with its sign of zero is marked `no_signed_zero`.
fn link_no_signed_zero(vs: &mut Shader, lk: &mut Linkage) {
    for i in 0..NUM_SCALAR_SLOTS {
        for &st in lk.slot[i].stores.get() {
            let mut sem = vs.io_semantics(st).unwrap_or_default();
            let no_signed_zero = !lk.signed_zero.test(i);
            if sem.no_signed_zero != no_signed_zero {
                lk.progress.producer = true;
                sem.no_signed_zero = no_signed_zero;
                vs.set_io_semantics(st, sem);
            }
        }
    }
}

/// `tidy_up_convergent_varyings` (:1854-1937) for 32-bit slots: a
/// convergent slot the fragment shader loads interpolated stays
/// convergent only (it may become flat in the compaction), one it loads
/// flat stays flat (`can_mix_convergent_flat_with_interpolated` is off),
/// one it does not load is no longer convergent.
fn tidy_up_convergent_varyings(lk: &mut Linkage) {
    for i in lk.convergent32.ones() {
        let interp = lk.interp_fp32_qual.iter().any(|q| q.test(i));
        /* not loaded: not used by the fragment shader; loaded flat: it
         * keeps its qualifier */
        if !interp || lk.flat32.test(i) {
            lk.convergent32.clear(i);
        } else {
            for q in lk.interp_fp32_qual.iter_mut() {
                q.clear(i);
            }
            lk.flat32.clear(i);
        }
    }
}

// ---- backward inter-shader code motion (:3446-4806) ----

/// The `pass_flags` bits of the code motion (:2540-2558).
mod flag {
    pub const MOVABLE: u8 = 1 << 1;
    pub const UNMOVABLE: u8 = 1 << 2;
    pub const POST_DOMINATOR_PROCESSED: u8 = 1 << 3;
    pub const GATHER_LOADS_VISITED: u8 = 1 << 4;
    pub const INTERP_MASK: u8 = 7 << 5;
    pub const INTERP_CONVERGENT: u8 = 0;
    pub const INTERP_FLAT: u8 = 1 << 5;
    pub const INTERP_PERSP_PIXEL: u8 = 2 << 5;
    pub const INTERP_PERSP_CENTROID: u8 = 3 << 5;
    pub const INTERP_LINEAR_PIXEL: u8 = 5 << 5;
    pub const INTERP_LINEAR_CENTROID: u8 = 6 << 5;
}

/// `NEED_UPDATE_MOVABLE_FLAGS` (:3727-3728).
fn need_update_movable_flags(sh: &Shader, i: InstrId) -> bool {
    sh.instr(i).pass_flags & (flag::MOVABLE | flag::UNMOVABLE) == 0
}

/// `GET_SRC_INTERP` (:3730-3731).
fn src_interp(sh: &Shader, i: InstrId, n: u32) -> u8 {
    sh.instr(sh.def_instr(sh.src_def(sh.instr_src(i, n)))).pass_flags & flag::INTERP_MASK
}

/// `can_move_alu_across_interp` (:3734-3787).
fn can_move_alu_across_interp(sh: &Shader, i: InstrId) -> bool {
    let Kind::Alu { op, fp_math_ctrl, .. } = sh.instr(i).kind else { return false };
    if fp_math_ctrl & fp::EXACT != 0 {
        return false;
    }
    if fp_math_ctrl & (fp::PRESERVE_INF | fp::PRESERVE_NAN) != 0 {
        return false;
    }
    let conv = |n| src_interp(sh, i, n) == flag::INTERP_CONVERGENT;
    match op {
        NirOp::Fadd | NirOp::Fsub | NirOp::Fneg | NirOp::Mov => true,
        NirOp::Fmul | NirOp::Fmulz | NirOp::Ffma | NirOp::FfmaWeak | NirOp::Ffmaz | NirOp::Fmad | NirOp::Fmadz => {
            conv(0) || conv(1)
        }
        NirOp::Fdiv => conv(1),
        NirOp::Flrp => (conv(0) && conv(1)) || conv(2),
        NirOp::Bcsel => conv(0),
        _ => false,
    }
}

/// `update_movable_flags` (:3820-3990): whether the instruction can move
/// from the fragment shader into the vertex shader, and with which
/// interpolation its value would be a new input. No system value is
/// movable here (`is_sysval_movable` names only the view index).
fn update_movable_flags(fs: &mut Shader, lk: &Linkage, i: InstrId) -> R<()> {
    match fs.instr(i).kind {
        Kind::Undef | Kind::LoadConst { .. } => {
            fs.instr_mut(i).pass_flags |= flag::MOVABLE | flag::INTERP_CONVERGENT;
        }
        Kind::Alu { op, .. } => {
            if fs.def(fs.instr(i).def).comps > 1 {
                fs.instr_mut(i).pass_flags |= flag::UNMOVABLE;
                return Ok(());
            }
            let mut alu_interp = flag::INTERP_CONVERGENT;
            for n in 0..op.info().num_inputs as u32 {
                let src = fs.def_instr(fs.src_def(fs.instr_src(i, n)));
                if need_update_movable_flags(fs, src) {
                    update_movable_flags(fs, lk, src)?;
                }
                if fs.instr(src).pass_flags & flag::UNMOVABLE != 0 {
                    fs.instr_mut(i).pass_flags |= flag::UNMOVABLE;
                    return Ok(());
                }
                let src_interp = fs.instr(src).pass_flags & flag::INTERP_MASK;
                if alu_interp == src_interp || src_interp == flag::INTERP_CONVERGENT {
                } else if alu_interp == flag::INTERP_CONVERGENT {
                    alu_interp = src_interp;
                } else {
                    fs.instr_mut(i).pass_flags |= flag::UNMOVABLE;
                    return Ok(());
                }
            }
            if alu_interp > flag::INTERP_FLAT && !can_move_alu_across_interp(fs, i) {
                fs.instr_mut(i).pass_flags |= flag::UNMOVABLE;
                return Ok(());
            }
            fs.instr_mut(i).pass_flags |= flag::MOVABLE | alu_interp;
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
            let deref = fs.def_instr(fs.src_def(fs.instr_src(i, 0)));
            if need_update_movable_flags(fs, deref) {
                update_movable_flags(fs, lk, deref)?;
            }
            let f = fs.instr(deref).pass_flags;
            fs.instr_mut(i).pass_flags |= f;
        }
        Kind::Deref(dr) => {
            if !can_move_deref_between_shaders(fs, lk, i) {
                fs.instr_mut(i).pass_flags |= flag::UNMOVABLE;
                return Ok(());
            }
            /* the chain from the variable: a parent that cannot move
             * keeps its element (:3934-3944) */
            let parent = match dr.deref_type {
                DerefType::Var => InstrId::NONE,
                _ => fs.def_instr(fs.src_def(fs.instr_src(i, 0))),
            };
            if !parent.is_none() {
                if need_update_movable_flags(fs, parent) {
                    update_movable_flags(fs, lk, parent)?;
                }
                if fs.instr(parent).pass_flags & flag::UNMOVABLE != 0 {
                    fs.instr_mut(i).pass_flags |= flag::UNMOVABLE;
                    return Ok(());
                }
            }
            match dr.deref_type {
                DerefType::Var => fs.instr_mut(i).pass_flags |= flag::MOVABLE,
                /* a member: its structure's flags (:3951-3954) */
                DerefType::Struct(_) => {
                    let f = fs.instr(parent).pass_flags;
                    fs.instr_mut(i).pass_flags |= f;
                }
                /* an element: its array's and its index's interpolation
                 * if they agree, the one that is not convergent
                 * (:3956-3991) */
                DerefType::Array => {
                    let index = fs.def_instr(fs.src_def(fs.instr_src(i, 1)));
                    if need_update_movable_flags(fs, index) {
                        update_movable_flags(fs, lk, index)?;
                    }
                    let index_flags = fs.instr(index).pass_flags;
                    let index_interp = index_flags & flag::INTERP_MASK;
                    let parent_flags = fs.instr(parent).pass_flags;
                    let parent_interp = parent_flags & flag::INTERP_MASK;
                    if parent_interp != flag::INTERP_CONVERGENT
                        && index_interp != flag::INTERP_CONVERGENT
                        && parent_interp != index_interp
                    {
                        fs.instr_mut(i).pass_flags |= flag::UNMOVABLE;
                        return Ok(());
                    }
                    let f = if parent_interp == flag::INTERP_CONVERGENT { index_flags } else { parent_flags };
                    fs.instr_mut(i).pass_flags |= f;
                }
                /* can_move_deref_between_shaders takes no other type */
                _ => fs.instr_mut(i).pass_flags |= flag::UNMOVABLE,
            }
        }
        _ => fs.instr_mut(i).pass_flags |= flag::UNMOVABLE,
    }
    Ok(())
}

/// `struct nir_use_dominance_state` (nir_use_dominance.c) over the one
/// block: each instruction's immediate use post-dominator, by node index
/// (`instr->index`, in `num`), node 0 the dummy root.
struct UseDominance<'d> {
    num: InstrNumbers<'d>,
    instr: &'d mut [InstrId],
    imm_dom: &'d mut [i32],
}

impl UseDominance<'_> {
    /// `intersect` (nir_use_dominance.c:96-112).
    fn intersect(&self, mut a: usize, mut b: usize) -> usize {
        while a != b {
            while a > b {
                a = self.imm_dom[a] as usize;
            }
            while b > a {
                b = self.imm_dom[b] as usize;
            }
        }
        a
    }

    /// `nir_get_immediate_use_dominator` (:254-261): `NONE` for the root.
    fn immediate(&self, i: InstrId) -> InstrId {
        self.instr[self.imm_dom[self.num.get(i) as usize] as usize]
    }

    /// `nir_instr_dominates_use` (:275-286).
    fn dominates_use(&self, parent: InstrId, child: InstrId) -> bool {
        let p = self.num.get(parent) as usize;
        let mut c = self.num.get(child) as usize;
        while p < c {
            c = self.imm_dom[c] as usize;
        }
        p == c
    }
}

/// `nir_calc_use_dominance_impl(impl, true)` (nir_use_dominance.c:
/// 185-252): the instructions numbered from the impl's end, the blocks
/// and each block's instructions in reverse (`nir_foreach_block_reverse`,
/// `index`, the root 0), then each one's post-dominator, the common one
/// of its uses (the root for an `if` use, no use, or an intrinsic that
/// cannot be reordered), until nothing changes. The graph is the SSA use
/// graph: the blocks only give the numbering's order.
fn calc_use_post_dominance<'d>(fs: &mut Shader<'_, 'd>) -> R<UseDominance<'d>> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let mut blocks = 0usize;
    let mut n = 1;
    let mut b = fs.start_block();
    while !b.is_none() {
        blocks += 1;
        n += fs.block_instrs(b).count();
        b = fs.block_cf_tree_next(b);
    }
    let order = fs.arena.alloc_filled(blocks, super::BlockId::NONE).map_err(oom)?;
    let mut b = fs.start_block();
    for o in order.iter_mut() {
        *o = b;
        b = fs.block_cf_tree_next(b);
    }
    let mut st = UseDominance {
        num: InstrNumbers::new(fs)?,
        instr: fs.arena.alloc_filled(n, InstrId::NONE).map_err(oom)?,
        imm_dom: fs.arena.alloc_filled(n, -1i32).map_err(oom)?,
    };
    st.imm_dom[0] = 0;
    let mut k = 1;
    for &b in order.iter().rev() {
        let mut i = fs.block_last_instr(b);
        while !i.is_none() {
            st.instr[k] = i;
            st.num.set(i, k as u32);
            k += 1;
            i = fs.instr_prev(i);
        }
    }
    let mut progress = true;
    while progress {
        progress = false;
        for k in 1..n {
            let i = st.instr[k];
            let d = fs.instr(i).def;
            let mut new: Option<usize> = None;
            let update = |st: &UseDominance, pred: usize, new: &mut Option<usize>| {
                if st.imm_dom[pred] != -1 {
                    *new = Some(match *new {
                        Some(x) => st.intersect(pred, x),
                        None => pred,
                    });
                }
            };
            let mut has_use = false;
            let reorders = match fs.instr(i).kind {
                Kind::Intrinsic { .. } => super::opt_sink::intrinsic_can_reorder(fs, i)?,
                _ => true,
            };
            if !d.is_none() && reorders {
                for s in fs.foreach_use_including_if(d) {
                    has_use = true;
                    match fs.src_parent(s) {
                        super::Parent::If(_) => {
                            update(&st, 0, &mut new);
                            break;
                        }
                        super::Parent::Instr(u) => update(&st, st.num.get(u) as usize, &mut new),
                    }
                }
            }
            if !has_use {
                update(&st, 0, &mut new);
            }
            if let Some(x) = new {
                if st.imm_dom[k] != x as i32 {
                    st.imm_dom[k] = x as i32;
                    progress = true;
                }
            }
        }
    }
    fs.progress(true, !metadata::INSTR_INDEX);
    Ok(st)
}

/// `gather_used_input_loads` (:4008-4087): the input loads the
/// post-dominator reads, depth first, each once.
fn gather_used_input_loads(fs: &mut Shader, i: InstrId, loads: &mut [InstrId; 64], n: &mut usize) -> R<()> {
    match fs.instr(i).kind {
        Kind::Undef | Kind::LoadConst { .. } => {}
        Kind::Alu { op, .. } => {
            for k in 0..op.info().num_inputs as u32 {
                let src = fs.def_instr(fs.src_def(fs.instr_src(i, k)));
                gather_used_input_loads(fs, src, loads, n)?;
            }
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
            let src = fs.def_instr(fs.src_def(fs.instr_src(i, 0)));
            gather_used_input_loads(fs, src, loads, n)?;
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput, .. } => {
            if fs.instr(i).pass_flags & flag::GATHER_LOADS_VISITED == 0 {
                if *n == loads.len() {
                    return refuse("a moved expression of more than 64 input loads");
                }
                loads[*n] = i;
                *n += 1;
                fs.instr_mut(i).pass_flags |= flag::GATHER_LOADS_VISITED;
            }
        }
        /* the parent's chain, and an element's index (:4059-4079) */
        Kind::Deref(dr) => {
            if dr.deref_type != DerefType::Var {
                let parent = fs.def_instr(fs.src_def(fs.instr_src(i, 0)));
                gather_used_input_loads(fs, parent, loads, n)?;
            }
            match dr.deref_type {
                DerefType::Var | DerefType::Struct(_) => {}
                DerefType::Array => {
                    let index = fs.def_instr(fs.src_def(fs.instr_src(i, 1)));
                    gather_used_input_loads(fs, index, loads, n)?;
                }
                _ => return refuse("an unexpected deref in a moved expression"),
            }
        }
        _ => return refuse("an unexpected instruction in a moved expression"),
    }
    Ok(())
}

/// `clone_ssa_impl` (:2652-2796) into the vertex shader of a fragment
/// shader expression: constants and undefs, ALU instructions with their
/// swizzles and math flags, a uniform load (the uniform declared in the
/// vertex shader when it is not, `nir_clone_uniform_variable`; its deref
/// chain of elements and members rebuilt from the variable), and an
/// input load replaced by the value the vertex shader stores in its slot
/// (`get_stored_value_for_load`). `memo` is the clones' hash table.
fn clone_into_producer(
    fs: &Shader,
    b: &mut Builder,
    lk: &Linkage,
    d: DefId,
    memo: &mut [(InstrId, DefId); 64],
    n: &mut usize,
) -> R<DefId> {
    let i = fs.def_instr(d);
    if let Some(&(_, c)) = memo[..*n].iter().find(|e| e.0 == i) {
        return Ok(c);
    }
    let (comps, bits) = (fs.def(d).comps, fs.def(d).bits);
    let clone = match fs.instr(i).kind {
        Kind::LoadConst { .. } => {
            let mut values = [0u64; 16];
            values[..comps as usize].copy_from_slice(&fs.const_values(i)[..comps as usize]);
            b.load_const(bits, &values[..comps as usize])?
        }
        Kind::Undef => b.undef(comps, bits)?,
        Kind::Alu { op, fp_math_ctrl, nsw, nuw } => {
            let mut srcs = [super::AluSrc::from(DefId::NONE); 4];
            let k = op.info().num_inputs as usize;
            if k > srcs.len() {
                return refuse("a moved ALU instruction of more than four sources");
            }
            for (m, src) in srcs.iter_mut().enumerate().take(k) {
                let s = fs.instr_src(i, m as u32);
                let def = clone_into_producer(fs, b, lk, fs.src_def(s), memo, n)?;
                *src = super::AluSrc { def, swizzle: fs.src(s).swizzle };
            }
            let ni = b.sh.alu_create(op, &srcs[..k], comps, bits)?;
            b.insert(ni)?;
            if let Kind::Alu { fp_math_ctrl: ref mut f, nsw: ref mut s, nuw: ref mut u, .. } = b.sh.instr_mut(ni).kind {
                *f = fp_math_ctrl;
                *s = nsw;
                *u = nuw;
            }
            b.sh.instr(ni).def
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
            let deref = clone_into_producer(fs, b, lk, fs.src_def(fs.instr_src(i, 0)), memo, n)?;
            b.intrinsic(NirIntrinsic::LoadDeref, comps, bits, &[deref], &[Ix::Set(NirIndex::Access, 0)])?
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput, .. } => {
            let slot = &lk.slot[scalar_slot(fs, i)];
            if slot.stores.n != 1 {
                return refuse("a moved load whose slot is not stored once");
            }
            b.sh.src_def(b.sh.instr_src(slot.stores.at[0], 0))
        }
        Kind::Deref(dr) if dr.deref_type == DerefType::Var => {
            let var = *fs.var(dr.var);
            let ty = import_type(fs, b.sh, var.ty, 0)?;
            let existing = (0..b.sh.num_vars()).map(super::VarId).find(|&v| {
                let w = b.sh.var(v);
                w.mode == var.mode && w.name == var.name && w.ty == ty
            });
            let v = match existing {
                Some(v) => v,
                None => {
                    let name = b.sh.arena.alloc_str(var.name).map_err(|_| MaliError::OutOfScratch)?;
                    b.sh.var_create(super::Var { name, ty, ..var })?
                }
            };
            b.deref_var(v)?
        }
        /* an element or a member: the parent's clone, then the index's
         * (:2764-2785) */
        Kind::Deref(dr) => {
            let parent = clone_into_producer(fs, b, lk, fs.src_def(fs.instr_src(i, 0)), memo, n)?;
            let ni = match dr.deref_type {
                DerefType::Array => {
                    let index = clone_into_producer(fs, b, lk, fs.src_def(fs.instr_src(i, 1)), memo, n)?;
                    b.sh.deref_array_create(parent, index)?
                }
                DerefType::Struct(f) => {
                    /* the member by its name: the field's index in the
                     * vertex shader's structure */
                    let pi = fs.def_instr(fs.src_def(fs.instr_src(i, 0)));
                    let field = match (fs.instr(pi).kind, b.sh.instr(b.sh.def_instr(parent)).kind) {
                        (Kind::Deref(p), Kind::Deref(q)) => match (p.ty.base, q.ty.base) {
                            (super::BaseType::Struct(s), super::BaseType::Struct(t)) => {
                                fs.struct_field(s, f).and_then(|(name, _)| b.sh.struct_field_index(t, name))
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    let Some(field) = field else {
                        return refuse("a moved member the vertex shader's structure does not have");
                    };
                    b.sh.deref_struct_create(parent, field)?
                }
                _ => return refuse("an unexpected instruction to clone into the vertex shader"),
            };
            b.insert(ni)?;
            b.sh.instr(ni).def
        }
        _ => return refuse("an unexpected instruction to clone into the vertex shader"),
    };
    if *n == memo.len() {
        return refuse("a moved expression of more than 64 instructions");
    }
    memo[*n] = (i, clone);
    *n += 1;
    Ok(clone)
}

/// The fragment shader's type `ty` in the vertex shader, for
/// `nir_clone_uniform_variable` (nir_linking_helpers.c:1130-1154). Mesa's
/// GLSL types are shared by both shaders; here a structure type is the
/// shader's own ([`super::StructEntry`]), named by the uniform's path
/// (from_ir/struct_uniforms.rs): the vertex shader's structure of that
/// name when it has one with the same fields, else a copy made there.
/// Refused: a structure of that name with other fields, or one whose
/// layout either shader does not know (its fields only those a print
/// names).
fn import_type(fs: &Shader, vs: &mut Shader, ty: super::Type, depth: u32) -> R<super::Type> {
    let super::BaseType::Struct(s) = ty.base else { return Ok(ty) };
    if depth > 16 || !fs.struct_is_whole(s) {
        return refuse("a moved uniform structure whose layout is not known");
    }
    let name = fs.struct_name(s);
    let nfields = fs.struct_num_known_fields(s);
    let mut fields = [("", ty); 64];
    if nfields as usize > fields.len() {
        return refuse("a moved uniform structure of more than 64 fields");
    }
    for k in 0..nfields {
        let (f, t) = fs.struct_field(s, k).expect("a known field");
        fields[k as usize] = (f, import_type(fs, vs, t, depth + 1)?);
    }
    let fields = &fields[..nfields as usize];
    let t = match vs.struct_by_name(name) {
        Some(t) => {
            let same = vs.struct_is_whole(t)
                && vs.struct_num_known_fields(t) == nfields
                && fields.iter().enumerate().all(|(k, &(f, ft))| vs.struct_field(t, k as u32) == Some((f, ft)));
            if !same {
                return refuse("a moved uniform structure the vertex shader declares otherwise");
            }
            t
        }
        None => {
            let oos = |_| MaliError::OutOfScratch;
            let t = vs.struct_create(vs.arena.alloc_str(name).map_err(oos)?)?;
            for &(f, ft) in fields {
                vs.struct_field_add(t, vs.arena.alloc_str(f).map_err(oos)?, ft)?;
            }
            vs.struct_complete(t);
            t
        }
    };
    Ok(super::Type { base: super::BaseType::Struct(t), ..ty })
}

/// `try_move_postdominator` (:4090-4495): the post-dominator becomes a
/// new input load in the slot of `first_load` (its barycentric chosen by
/// the post-dominator's interpolation), its clone in the vertex shader is
/// stored there (the store moved to the block's end), and the other
/// slots it reads lose their loads and stores when it post-dominates
/// them, or have their uses it post-dominates replaced by undefs.
fn try_move_postdominator(
    vs: &mut Shader,
    fs: &mut Shader,
    lk: &mut Linkage,
    dom: &UseDominance,
    postdom: InstrId,
    load_def: DefId,
    first_load: InstrId,
) -> R<bool> {
    let mut loads = [InstrId::NONE; 64];
    let mut nloads = 0;
    gather_used_input_loads(fs, postdom, &mut loads, &mut nloads)?;
    for &l in &loads[..nloads] {
        fs.instr_mut(l).pass_flags &= !flag::GATHER_LOADS_VISITED;
    }
    /* For all the loads, the previous shader must have the corresponding
     * output stores in the same basic block because they are replaced with
     * 1 store (:4115-4139). */
    let mut block = super::BlockId::NONE;
    for &l in &loads[..nloads] {
        let slot = &lk.slot[scalar_slot(fs, l)];
        if slot.stores.n != 1 {
            return refuse("an output stored more than once");
        }
        let store_block = vs.instr(slot.stores.at[0]).block;
        if block.is_none() {
            block = store_block;
            continue;
        }
        if block != store_block {
            return Ok(false);
        }
    }
    let final_slot = scalar_slot(fs, first_load);
    let postdom_def = fs.instr(postdom).def;
    let alu_interp = fs.instr(postdom).pass_flags & flag::INTERP_MASK;
    let float_alu = match fs.instr(postdom).kind {
        Kind::Alu { op, .. } => op.info().output_type & super::alu_type::FLOAT != 0,
        _ => false,
    };
    let bits = fs.def(postdom_def).bits;
    if alu_interp == flag::INTERP_CONVERGENT && (!float_alu || (bits != 16 && bits != 32)) {
        return Ok(false);
    }
    let new_bit_size = if bits == 1 { 32 } else { bits };
    let base = fs.index(first_load, NirIndex::Base).unwrap_or(0);
    let component = fs.index(first_load, NirIndex::Component).unwrap_or(0);
    let dest_type =
        (fs.index(first_load, NirIndex::DestType).unwrap_or(0) as u8 & super::alu_type::BASE_TYPE_MASK) | new_bit_size;
    let sem = fs.io_semantics(first_load).unwrap_or_default();
    let mut b = Builder::at(fs, Cursor::AfterInstr(fs.def_instr(load_def)));
    let mut new_input;
    if alu_interp != flag::INTERP_FLAT {
        let baryc = match alu_interp {
            flag::INTERP_PERSP_PIXEL
            | flag::INTERP_LINEAR_PIXEL
            | flag::INTERP_PERSP_CENTROID
            | flag::INTERP_LINEAR_CENTROID => load_barycentric(&mut b, (alu_interp - flag::INTERP_PERSP_PIXEL) >> 5)?,
            flag::INTERP_CONVERGENT => b.sh.src_def(b.sh.instr_src(first_load, 0)),
            _ => return refuse("an interpolation other than at the pixel centre or the centroid"),
        };
        let zero = b.imm(32, 0)?;
        new_input = b.intrinsic(
            NirIntrinsic::LoadInterpolatedInput,
            1,
            new_bit_size,
            &[baryc, zero],
            &[
                Ix::Set(NirIndex::Base, base),
                Ix::Set(NirIndex::Component, component),
                Ix::Set(NirIndex::DestType, dest_type as i32),
                Ix::Io(sem),
            ],
        )?;
    } else {
        let zero = b.imm(32, 0)?;
        new_input = b.intrinsic(
            NirIntrinsic::LoadInput,
            1,
            new_bit_size,
            &[zero],
            &[
                Ix::Set(NirIndex::Base, base),
                Ix::Set(NirIndex::Range, 0),
                Ix::Set(NirIndex::Component, component),
                Ix::Set(NirIndex::DestType, dest_type as i32),
                Ix::Io(sem),
            ],
        )?;
    }
    /* re-set the category of the slot to the new input's (:4370-4388) */
    let s = final_slot;
    let categorized = lk.interp_fp32_qual.iter().any(|q| q.test(s)) || lk.flat32.test(s) || lk.convergent32.test(s);
    if categorized {
        for q in lk.interp_fp32_qual.iter_mut() {
            q.clear(s);
        }
        lk.flat32.clear(s);
        lk.convergent32.clear(s);
        match alu_interp {
            flag::INTERP_FLAT => lk.flat32.set(s),
            flag::INTERP_CONVERGENT => lk.convergent32.set(s),
            q => lk.interp_fp32_qual[((q - flag::INTERP_PERSP_PIXEL) >> 5) as usize].set(s),
        }
    }
    if lk.slot[s].loads.n != 1 {
        return refuse("a slot loaded more than once");
    }
    lk.slot[s].loads.at[0] = fs.def_instr(new_input);
    if bits == 1 {
        let mut b = Builder::at(fs, Cursor::AfterInstr(fs.def_instr(new_input)));
        new_input = super::nir_builder::ine_imm(&mut b, new_input, 0)?;
    }
    fs.def_rewrite_uses(postdom_def, new_input);

    /* Clone the post-dominator at the end of the block in the producer
     * where the output stores are (:4395-4401). */
    let mut memo = [(InstrId::NONE, DefId::NONE); 64];
    let mut nmemo = 0;
    let at = vs.after_block_before_jump(block);
    let mut b = Builder::at(vs, at);
    let mut clone = clone_into_producer(fs, &mut b, lk, postdom_def, &mut memo, &mut nmemo)?;
    if b.sh.def(clone).comps > 1 {
        return refuse("a moved expression of a vector");
    }
    if b.sh.def(clone).bits == 1 {
        clone = b.alu(NirOp::B2b32, &[clone.into()])?;
    }
    /* Move the existing store to the end of the block (b->cursor) */
    let cursor = b.cursor;
    let store = lk.slot[final_slot].stores.at[0];
    vs.instr_move(cursor, store)?;
    let store_bits = vs.def(vs.src_def(vs.instr_src(store, 0))).bits;
    if store_bits != vs.def(clone).bits {
        let t = vs.index(store, NirIndex::SrcType).unwrap_or(0) as u8 & super::alu_type::BASE_TYPE_MASK;
        vs.set_index(store, NirIndex::SrcType, (t | vs.def(clone).bits) as i32);
    }
    let s0 = vs.instr_src(store, 0);
    vs.src_rewrite(s0, clone);

    /* the loads and stores the motion leaves dead */
    for &l in &loads[..nloads] {
        let slot = scalar_slot(fs, l);
        if slot == final_slot {
            continue;
        }
        if lk.slot[slot].loads.n != 1 {
            return refuse("a slot loaded more than once");
        }
        let load = lk.slot[slot].loads.at[0];
        if dom.dominates_use(postdom, load) {
            lk.slot[slot].loads = List::EMPTY;
            remove_all_stores(vs, lk, slot);
            clear_slot_info_after_removal(lk, slot);
        } else {
            let d = fs.instr(load).def;
            let mut uses = [super::SrcId::NONE; 64];
            let mut nu = 0;
            for u in fs.foreach_use(d) {
                if nu == uses.len() {
                    return refuse("a load of more than 64 uses");
                }
                uses[nu] = u;
                nu += 1;
            }
            for &u in &uses[..nu] {
                let super::Parent::Instr(ui) = fs.src_parent(u) else { continue };
                if dom.dominates_use(postdom, ui) {
                    let (c, bs) = (fs.def(d).comps, fs.def(d).bits);
                    let mut b = Builder::at(fs, Cursor::BeforeInstr(ui));
                    let undef = b.undef(c, bs)?;
                    fs.src_rewrite(u, undef);
                }
            }
        }
    }
    lk.progress.producer = true;
    lk.progress.consumer = true;
    Ok(true)
}

/// `backward_inter_shader_code_motion` (:4497-4806): for each varying
/// loaded once and stored once, the farthest use post-dominator of its
/// load that is movable moves into the vertex shader
/// ([`try_move_postdominator`]); a move starts the search again.
fn backward_inter_shader_code_motion(vs: &mut Shader, fs: &mut Shader, lk: &mut Linkage) -> R<bool> {
    clear_pass_flags(fs);
    let mut movable = [(DefId::NONE, InstrId::NONE); NUM_SCALAR_SLOTS / 2];
    let mut nm = 0;
    for i in lk.output_equal.ones() {
        let s = lk.slot[i];
        if s.stores.n != 1 || s.loads.n != 1 {
            continue;
        }
        let load = s.loads.at[0];
        let convergent = lk.convergent32.test(i);
        let f = match intrinsic_op(fs, load) {
            Some(NirIntrinsic::LoadInterpolatedInput) => {
                let baryc = fs.def_instr(fs.src_def(fs.instr_src(load, 0)));
                if !matches!(fs.instr(baryc).kind, Kind::Intrinsic { .. }) {
                    continue;
                }
                if convergent {
                    flag::INTERP_CONVERGENT
                } else {
                    flag::INTERP_PERSP_PIXEL + ((interp_qualifier(fs, load)? as u8) << 5)
                }
            }
            Some(NirIntrinsic::LoadInput) => {
                if convergent {
                    flag::INTERP_CONVERGENT
                } else {
                    flag::INTERP_FLAT
                }
            }
            _ => continue,
        };
        fs.instr_mut(load).pass_flags |= f | flag::MOVABLE;
        movable[nm] = (fs.instr(load).def, load);
        nm += 1;
    }
    if nm == 0 {
        return Ok(false);
    }
    /* 32-bit outputs, and 1-bit ones promoted to 32 */
    let supported = |bits: u8| bits == 32 || bits == 1;
    let dom = calc_use_post_dominance(fs)?;
    let mut moved = false;
    for &(load_def, first_load) in &movable[..nm] {
        let mut iter = fs.def_instr(load_def);
        let mut movable_postdom = InstrId::NONE;
        loop {
            iter = dom.immediate(iter);
            if iter.is_none() {
                break;
            }
            if need_update_movable_flags(fs, iter) {
                update_movable_flags(fs, lk, iter)?;
            }
            if fs.instr(iter).pass_flags & flag::UNMOVABLE != 0 {
                break;
            }
            let bits = match fs.instr(iter).kind {
                Kind::Deref(_) => continue,
                Kind::Alu { op, .. } => {
                    let d = fs.instr(iter).def;
                    let k = op.info().num_inputs as u32;
                    let src_is = |n: u32| fs.src_def(fs.instr_src(iter, n));
                    let is_const = |n: u32| src_as_const(fs, fs.instr_src(iter, n)).is_some();
                    if fs.def(d).bits == 1
                        && ((k == 1 && src_is(0) == load_def)
                            || (k == 2
                                && ((src_is(0) == load_def && is_const(1)) || (is_const(0) && src_is(1) == load_def))))
                    {
                        continue;
                    }
                    let input: u32 = (0..k)
                        .map(|n| {
                            let sd = fs.src_def(fs.instr_src(iter, n));
                            fs.def(sd).bits as u32 * fs.def(sd).comps as u32
                        })
                        .sum();
                    if input < fs.def(d).bits as u32 * fs.def(d).comps as u32 {
                        continue;
                    }
                    fs.def(d).bits
                }
                Kind::Intrinsic { num_components, .. } => {
                    if num_components > 1 {
                        continue;
                    }
                    fs.def(fs.instr(iter).def).bits
                }
                _ => return refuse("an unexpected use post-dominator"),
            };
            if !supported(bits) {
                continue;
            }
            movable_postdom = iter;
        }
        if !movable_postdom.is_none() && fs.instr(movable_postdom).pass_flags & flag::POST_DOMINATOR_PROCESSED == 0 {
            if try_move_postdominator(vs, fs, lk, &dom, movable_postdom, load_def, first_load)? {
                moved = true;
                break;
            }
            fs.instr_mut(movable_postdom).pass_flags |= flag::POST_DOMINATOR_PROCESSED;
        }
    }
    dom.num.release(fs.arena);
    Ok(moved)
}

// ---- compaction (:4838-5489) ----

/// `relocate_slot` (:4847-5090): every store and load of slot `i` moves
/// to the 16-bit slot `new_index`, its type a float of its size unless
/// it is of medium precision (to let `nir_opt_vectorize_io` join them).
fn relocate_slot(
    vs: &mut Shader,
    fs: &mut Shader,
    lk: &mut Linkage,
    i: usize,
    new_index: usize,
    fs_vec4_type: u8,
    convergent: bool,
) -> R<()> {
    let location = vec4_slot(new_index);
    let component = ((new_index % 8) / 2) as i32;
    let high_16bits = new_index % 2 == 1;
    let set = |sh: &mut Shader, intr: InstrId, type_index: NirIndex| {
        let mut sem: IoSemantics = sh.io_semantics(intr).unwrap_or_default();
        if !sem.medium_precision {
            let t = sh.index(intr, type_index).unwrap_or(0) as u8;
            let t = (t & super::alu_type::SIZE_MASK) | super::alu_type::FLOAT;
            sh.set_index(intr, type_index, t as i32);
        }
        sem.location = location;
        sem.high_16bits = high_16bits;
        sem.num_slots = 1;
        sh.set_io_semantics(intr, sem);
        sh.set_index(intr, NirIndex::Component, component);
    };
    for &st in lk.slot[i].stores.get() {
        set(vs, st, NirIndex::SrcType);
    }
    for k in 0..lk.slot[i].loads.n as usize {
        let load = lk.slot[i].loads.at[k];
        set(fs, load, NirIndex::DestType);
        if intrinsic_op(fs, load) != Some(NirIntrinsic::LoadInterpolatedInput) {
            continue;
        }
        if fs_vec4_type == FS_VEC4_TYPE_FLAT {
            /* a convergent input promoted to flat: load_input in place of
             * load_interpolated_input (nir_load_input: base and range 0, no
             * name) */
            let d = fs.instr(load).def;
            let bits = fs.def(d).bits;
            let offset = fs.src_def(fs.instr_src(load, 1));
            let sem = fs.io_semantics(load).unwrap_or_default();
            let dest_type = fs.index(load, NirIndex::DestType).unwrap_or(0);
            let mut b = Builder::at(fs, Cursor::BeforeInstr(load));
            let flat = b.intrinsic(
                NirIntrinsic::LoadInput,
                1,
                bits,
                &[offset],
                &[
                    Ix::Set(NirIndex::Base, 0),
                    Ix::Set(NirIndex::Range, 0),
                    Ix::Set(NirIndex::Component, component),
                    Ix::Set(NirIndex::DestType, dest_type),
                    Ix::Io(sem),
                ],
            )?;
            fs.def_rewrite_uses(d, flat);
            lk.slot[i].loads.at[k] = fs.def_instr(flat);
            fs.instr_remove(load);
            lk.progress.consumer = true;
            /* interpolation made Infs NaNs: the stores do it now */
            if uses_preserve_nans(fs, flat) {
                for &st in lk.slot[i].stores.get() {
                    let value = vs.src_def(vs.instr_src(st, 0));
                    let mut b = Builder::at(vs, Cursor::BeforeInstr(st));
                    let repl = build_convert_inf_to_nan(&mut b, value)?;
                    let s0 = vs.instr_src(st, 0);
                    vs.src_rewrite(s0, repl);
                }
            }
            continue;
        }
        /* a convergent input packed with interpolated ones takes their
         * qualifier: a new barycentric when it differs */
        if convergent {
            let current = FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL + interp_qualifier(fs, load)? as u8;
            if current != fs_vec4_type {
                let mut b = Builder::at(fs, Cursor::BeforeInstr(load));
                let baryc = load_barycentric(&mut b, fs_vec4_type - FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL)?;
                let s0 = fs.instr_src(load, 0);
                fs.src_rewrite(s0, baryc);
            }
        }
    }
    Ok(())
}

/// `fs_assign_slots` (:5092-5241) for 32-bit slots without colours:
/// each slot of `input` in order takes the next free component from
/// VAR0.x on, skipping a vec4 of another type; at most `max_assigned`
/// 16-bit slots. Returns the unused 32-bit components (in 16-bit slots)
/// of the vec4s of this type when it assigns a non-convergent type.
fn fs_assign_slots(
    vs: &mut Shader,
    fs: &mut Shader,
    lk: &mut Linkage,
    input: &mut Bits,
    fs_vec4_type: u8,
    max_assigned: usize,
    convergent: bool,
) -> R<usize> {
    const SLOT_SIZE: usize = 2;
    let mut slot_index = VARYING_SLOT_VAR0 as usize * 8;
    let mut num_assigned = 0;
    for i in input.ones() {
        loop {
            if slot_index >= NUM_SCALAR_SLOTS {
                return refuse("more varyings than VAR31 holds");
            }
            let t = lk.assigned_type[vec4_slot(slot_index) as usize];
            if fs_vec4_type != FS_VEC4_TYPE_NONE && t != FS_VEC4_TYPE_NONE && t != fs_vec4_type {
                slot_index = (slot_index + SLOT_SIZE).next_multiple_of(8);
                continue;
            }
            if lk.assigned.test(slot_index) {
                slot_index += SLOT_SIZE;
                continue;
            }
            break;
        }
        relocate_slot(vs, fs, lk, i, slot_index, fs_vec4_type, convergent)?;
        for k in 0..SLOT_SIZE {
            lk.assigned.set(slot_index + k);
            lk.origin.from[slot_index + k] = (i + k) as u16;
        }
        lk.assigned_type[vec4_slot(slot_index) as usize] = fs_vec4_type;
        slot_index += SLOT_SIZE;
        num_assigned += SLOT_SIZE;
        input.clear(i);
        if num_assigned == max_assigned {
            break;
        }
    }
    if convergent || fs_vec4_type == FS_VEC4_TYPE_NONE {
        return Ok(0);
    }
    let mut unused = 0;
    for loc in VARYING_SLOT_VAR0 as usize..NUM_LOCATIONS {
        if lk.assigned_type[loc] != fs_vec4_type {
            continue;
        }
        let mask = (0..8).filter(|&k| lk.assigned.test(loc * 8 + k)).fold(0u32, |m, k| m | 1 << k);
        if mask == 0xff {
            continue;
        }
        for c in 0..4 {
            if mask & (3 << (c * 2)) == 0 {
                unused += 2;
            }
        }
    }
    Ok(unused)
}

/// `compact_varyings` (:5491-5783) with a fragment shader consumer and no
/// indirect, 16-bit, explicit, per-primitive, transform feedback or
/// colour slot: `fs_assign_slot_groups_separate_qual` (:5323-5414) of
/// the 32-bit slots. The interpolated slots by qualifier first, the flat
/// ones next, then the convergent ones: into free components of the flat
/// vec4s, then of the interpolated ones, the rest flat.
fn compact_varyings(vs: &mut Shader, fs: &mut Shader, lk: &mut Linkage) -> R<()> {
    lk.assigned = Bits::default();
    lk.assigned_type = [FS_VEC4_TYPE_NONE; NUM_LOCATIONS];
    /* the indirectly indexed arrays stay where they are (:5508-5536):
     * each element's 32 bits are taken and its vec4 has the array's
     * type, so the compaction goes around them */
    for i in lk.indirect.ones() {
        let slot = lk.slot[i];
        if slot.indirect_slot_index != 0 {
            continue;
        }
        for e in 0..slot.num_slots as usize {
            let vec4 = vec4_slot(i) as usize + e;
            lk.assigned_type[vec4] = lk.fs_vec4_type[vec4];
            lk.assigned.set(i + e * 8);
            lk.assigned.set(i + e * 8 + 1);
            /* not moved: each 16-bit slot is its own origin */
            lk.origin.from[i + e * 8] = (i + e * 8) as u16;
            lk.origin.from[i + e * 8 + 1] = (i + e * 8 + 1) as u16;
        }
    }
    let mut unused_interp = [0usize; NUM_INTERP_QUALIFIERS];
    for q in 0..NUM_INTERP_QUALIFIERS {
        let mut m = lk.interp_fp32_qual[q];
        let t = FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL + q as u8;
        unused_interp[q] = fs_assign_slots(vs, fs, lk, &mut m, t, usize::MAX, false)?;
        lk.interp_fp32_qual[q] = m;
    }
    let mut m = lk.flat32;
    let unused_flat = fs_assign_slots(vs, fs, lk, &mut m, FS_VEC4_TYPE_FLAT, usize::MAX, false)?;
    lk.flat32 = m;
    let mut m = lk.convergent32;
    if unused_flat != 0 {
        fs_assign_slots(vs, fs, lk, &mut m, FS_VEC4_TYPE_FLAT, unused_flat, true)?;
    }
    for q in 0..NUM_INTERP_QUALIFIERS {
        if unused_interp[q] != 0 {
            let t = FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL + q as u8;
            fs_assign_slots(vs, fs, lk, &mut m, t, unused_interp[q], true)?;
        }
    }
    fs_assign_slots(vs, fs, lk, &mut m, FS_VEC4_TYPE_FLAT, usize::MAX, true)?;
    lk.convergent32 = m;
    Ok(())
}

// ---- putting it all together (:6003-6136) ----

/// `nir_opt_varyings(vs, fs, false, ..)` (:6003-6136) on a vertex shader
/// and a fragment shader, each at the point `nir_opt_varyings_bulk`
/// calls it (scalar IO, optimized). `consumer_opts` is the clean-up loop
/// on the fragment shader after a propagation or a deduplication
/// (:6043-6061: `nir_opt_dce`, `nir_opt_cse`, `nir_opt_algebraic`,
/// `nir_opt_constant_folding` until none progresses), each a `NIR_PASS`
/// the caller prints. Returns which shader changed.
pub fn opt_varyings(
    vs: &mut Shader,
    fs: &mut Shader,
    consumer_opts: &mut dyn FnMut(&mut Shader) -> R<()>,
) -> R<Progress> {
    opt_varyings_with_origins(vs, fs, consumer_opts).map(|(p, _)| p)
}

/// [`opt_varyings`], and where the compaction took each slot it filled
/// from ([`Origins`]).
pub fn opt_varyings_with_origins(
    vs: &mut Shader,
    fs: &mut Shader,
    consumer_opts: &mut dyn FnMut(&mut Shader) -> R<()>,
) -> R<(Progress, Origins)> {
    if vs.stage != Stage::Vertex || fs.stage != Stage::Fragment {
        return refuse("a stage pair other than a vertex and a fragment shader");
    }
    divergence_analysis::vertex_divergence(vs)?;
    let mut lk = init_linkage(vs, fs, Progress::default())?;
    /* part 1 and 2: the passes that only remove varyings */
    let mut prop_dedup_consumer_progress = propagate_uniform_expressions(vs, fs, &mut lk)?;
    prop_dedup_consumer_progress |= deduplicate_outputs(vs, fs, &mut lk)?;
    if prop_dedup_consumer_progress {
        consumer_opts(fs)?;
    }
    let mut lk = init_linkage(vs, fs, lk.progress)?;
    link_no_signed_zero(vs, &mut lk);
    tidy_up_convergent_varyings(&mut lk);
    /* part 3 */
    while backward_inter_shader_code_motion(vs, fs, &mut lk)? {}
    /* part 4 */
    compact_varyings(vs, fs, &mut lk)?;
    let progress = lk.progress;
    vs.progress(progress.producer, metadata::CONTROL_FLOW);
    fs.progress(progress.consumer, metadata::CONTROL_FLOW);
    Ok((progress, lk.origin))
}

/// `nir_opt_varyings` on a vertex shader whose fragment shader is not
/// known. A vertex shader that stores no generic varying links alike with
/// every fragment shader: `can_remove_varying` keeps its position and
/// point size, no fragment load reads their slots, so the pass only marks
/// their stores `no_signed_zero` (`link_no_signed_zero`; the fragment
/// shader's own change does not reach the vertex shader). A generic
/// varying is refused.
pub fn opt_varyings_alone(vs: &mut Shader) -> R<Progress> {
    let mut progress = Progress::default();
    let mut b = vs.start_block();
    while !b.is_none() {
        opt_block_alone(vs, b, &mut progress)?;
        b = vs.block_cf_tree_next(b);
    }
    vs.progress(progress.producer, metadata::CONTROL_FLOW);
    Ok(progress)
}

/// [`opt_varyings_alone`] on the stores of one block.
fn opt_block_alone(vs: &mut Shader, b: super::BlockId, progress: &mut Progress) -> R<()> {
    let mut i = vs.block_first_instr(b);
    while !i.is_none() {
        if intrinsic_op(vs, i) == Some(NirIntrinsic::StoreOutput) {
            let mut sem = vs.io_semantics(i).unwrap_or_default();
            if sem.location != VARYING_SLOT_POS && sem.location != VARYING_SLOT_PSIZ {
                return refuse("the fragment shader is not known");
            }
            if !sem.no_signed_zero {
                sem.no_signed_zero = true;
                vs.set_io_semantics(i, sem);
                progress.producer = true;
            }
        }
        i = vs.instr_next(i);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    /// A vertex shader at `nir_opt_varyings` that stores an attribute in
    /// VAR0, one store per component.
    const VS_VAR0: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x4  %1 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    32    %2 = mov %1.x
               @store_output (%2, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
    32    %3 = mov %1.y
               @store_output (%3, %0 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
    32    %4 = mov %1.z
               @store_output (%4, %0 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
    32    %5 = mov %1.w
               @store_output (%5, %0 (0x0)) (base=0, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b1
    block b1:
}
";

    /// The vertex shader's print after `nir_opt_varyings` with the
    /// fragment shader `text`.
    fn linked(text: &'static str) -> std::string::String {
        extern crate std;
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
        let mut fbuf = std::vec![0u8; 1 << 20];
        let farena = crate::shaderc::online::arena::Arena::new(&mut fbuf);
        let mut vs = super::super::parse::shader(&arena, Stage::Vertex, VS_VAR0);
        let mut fs = super::super::parse::shader(&farena, Stage::Fragment, text);
        opt_varyings(&mut vs, &mut fs, &mut |_| Ok(())).unwrap();
        super::super::parse::printed(&mut vs)
    }

    /// Whether an expression of `ops` moved into the vertex shader.
    fn moves(text: &'static str, ops: &[&str]) -> bool {
        let vs = linked(text);
        ops.iter().any(|op| vs.contains(&std::format!(" = {op} ")))
    }

    /// deqp_fclane_op_pair_x's fragment shader at `nir_opt_varyings` (its
    /// print after the `nir_opt_cse` of the gl_nir_opts that follows
    /// `nir_lower_io_to_scalar`): the product of the load by a constant
    /// can move into the vertex shader, and Mesa moves it (the next print,
    /// after `nir_opt_dce`, has `fexp2` of a load at component x).
    #[test]
    fn a_product_by_a_constant_moves() {
        assert!(moves(
            r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v_in0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=2, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v_in0
    32     %4 = load_const (0x3fb8aa3b = 1.442695)
    32     %5 = fmul %3, %4 (1.442695)
    32     %6 = fexp2 %5
    16x4   %7 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    16     %8 = f2fmp %6
    16x4   %9 = vec4 %8, %7 (0x0, 0x0, 0x0, 0x3c00).y, %7 (0x0, 0x0, 0x0, 0x3c00).z, %7 (0x0, 0x0, 0x0, 0x3c00).w
    16x4  %10 = fmul %9, %0 (0.500000).xxxx
    32x4  %11 = f2f32 %10
                @store_output (%11, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
",
            &["fmul"]
        ));
    }

    /// cmp_fne's fragment shader at `nir_opt_varyings`: the loads' one use
    /// is a comparison that preserves Inf and NaN, which cannot move, and
    /// Mesa moves nothing (no print follows until `nir_opt_vectorize_io`).
    #[test]
    fn a_comparison_does_not_move() {
        assert!(!moves(
            r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x00000000)
    32x2  %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %4 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=1, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    1     %5 = fneu %3, %4 // preserve:inf,nan
    32    %6 = b2f32 %5
    32x4  %7 = vec4 %6, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
               @store_output (%7, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
",
            &["fneu", "b2f32"]
        ));
    }

    /// s4_ffma's fragment shader (`v.x * v.y + v.z`) at `nir_opt_varyings`,
    /// written after cmp_fne's print: the `fadd` may cross an
    /// interpolation, but its other source, the product of two loads, may
    /// not, so neither moves. Mesa moves nothing: the pair's vertex
    /// variants at selection are Mesa's with no expression moved.
    #[test]
    fn a_sum_of_an_unmovable_product_does_not_move() {
        assert!(!moves(
            r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x00000000)
    32x2  %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %4 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=1, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %5 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=2, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %6 = fmul %3, %4
    32    %7 = fadd %6, %5
    32x4  %8 = vec4 %7, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
               @store_output (%8, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
",
            &["fmul", "fadd", "ffma"]
        ));
    }

    /// The prints of a vertex shader and a fragment shader after
    /// `nir_opt_varyings` links them.
    fn linked_pair(vs_text: &'static str, fs_text: &'static str) -> (std::string::String, std::string::String) {
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
        let mut fbuf = std::vec![0u8; 1 << 20];
        let farena = crate::shaderc::online::arena::Arena::new(&mut fbuf);
        let mut vs = super::super::parse::shader(&arena, Stage::Vertex, vs_text);
        let mut fs = super::super::parse::shader(&farena, Stage::Fragment, fs_text);
        opt_varyings(&mut vs, &mut fs, &mut |_| Ok(())).unwrap();
        (super::super::parse::printed(&mut vs), super::super::parse::printed(&mut fs))
    }

    /// The (location, component) pairs the fragment shader's input loads
    /// read, without repeats.
    fn fs_slots(fs: &str) -> std::vec::Vec<(std::string::String, std::string::String)> {
        let mut v = std::vec::Vec::new();
        for l in fs.lines().filter(|l| l.contains("@load_interpolated_input") || l.contains("@load_input")) {
            let comp = l.split("component=").nth(1).unwrap().split(',').next().unwrap().to_string();
            let loc = l.split("io location=").nth(1).unwrap().split(' ').next().unwrap().to_string();
            if !v.contains(&(loc.clone(), comp.clone())) {
                v.push((loc, comp));
            }
        }
        v
    }

    /// `is_uniform_expression` as Mesa writes it, over the sources.
    fn by_recursion(vs: &mut Shader, lk: &Linkage, i: InstrId, cost: &mut u32) -> bool {
        match vs.instr(i).kind {
            Kind::LoadConst { .. } | Kind::Undef => return true,
            Kind::Alu { .. } | Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {}
            Kind::Deref(_) if can_move_deref_between_shaders(vs, lk, i) => {}
            _ => return false,
        }
        if vs.instr(i).pass_flags != 0 {
            return true;
        }
        *cost += estimate_instr_cost(vs, i);
        vs.instr_mut(i).pass_flags = 1;
        (0..vs.instr_num_srcs(i)).all(|k| {
            let src = vs.def_instr(vs.src_def(vs.instr_src(i, k)));
            by_recursion(vs, lk, src, cost)
        })
    }

    /// Whether each def of `vs` is a free uniform expression, asked of both
    /// walks, which must agree.
    fn both_walks(vs: &mut Shader, lk: &Linkage) -> std::vec::Vec<bool> {
        let mut free = std::vec::Vec::new();
        let mut b = vs.start_block();
        while !b.is_none() {
            let mut i = vs.block_first_instr(b);
            while !i.is_none() {
                if !vs.instr(i).def.is_none() {
                    clear_pass_flags(vs);
                    let mut cost = 0;
                    let want = by_recursion(vs, lk, i, &mut cost) && cost == 0;
                    assert_eq!(is_free_uniform_expression(vs, lk, i), want, "{:?}", vs.instr(i).kind);
                    free.push(want);
                }
                i = vs.instr_next(i);
            }
            b = vs.block_cf_tree_next(b);
        }
        free
    }

    /// The walk back through the program says of every def what the walk
    /// over the sources says: free expressions of constants and undefs
    /// (one reached twice, one in an earlier block), an expression with a
    /// cost, an attribute under free moves, a phi.
    #[test]
    fn the_walk_back_agrees_with_the_walk_over_the_sources() {
        const VS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    32    %2 = undefined
    32    %3 = fneg %0 (0x0)
    1     %4 = flt %0 (0x0), %1
               // succs: b1 b2
    if %4 {
        block b1:  // preds: b0
        32    %5 = fneg %3
        32    %6 = fadd %5, %5
                   // succs: b3
    } else {
        block b2:  // preds: b0
        32    %7 = fabs %1
                   // succs: b3
    }
    block b3:  // preds: b1 b2
    32    %8 = phi b1: %5, b2: %7
    32    %9 = fneg %3
    32x4  %10 = vec4 %9, %3, %2, %0 (0x0)
    32x4  %11 = fneg %10
    32x4  %12 = vec4 %9, %1, %2, %0 (0x0)
    32    %13 = fmul %9, %3
    32    %14 = fneg %13
    32    %15 = fneg %8
               @store_output (%11, %0 (0x0)) (base=0, range=0, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b4
    block b4:
}
";
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
        let mut vs = super::super::parse::shader(&arena, Stage::Vertex, VS);
        let free = both_walks(&mut vs, &Linkage::new(&mut []));
        let t = true;
        assert_eq!(free, [t, !t, t, t, !t, t, !t, !t, !t, t, t, t, !t, !t, !t, !t]);
    }

    /// The two walks agree on generated programs, whose instructions read
    /// defs taken at random among those that dominate them: operands share
    /// sub-expressions, at any distance and out of the `if` they stand in.
    /// The leaves are a constant, an undef and an intrinsic no expression
    /// may have; one operation in twelve has a cost.
    #[test]
    fn the_two_walks_agree_where_operands_share_sub_expressions() {
        let mut seed = 0x2545_f491u32;
        let mut pick = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as usize % n
        };
        let (mut free, mut all) = (0, 0);
        for _ in 0..300 {
            let mut buf = std::vec![0u8; 1 << 20];
            let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
            let mut vs = Shader::new(&arena, Stage::Vertex).unwrap();
            let at = vs.after_impl();
            let mut b = Builder::at(&mut vs, at);
            let condition = b.undef(1, 1).unwrap();
            let mut defs = std::vec![b.load_const(32, &[0]).unwrap(), b.undef(1, 32).unwrap()];
            /* the open `if`s, each with how many defs were there before it */
            let mut open = std::vec::Vec::new();
            for _ in 0..60 {
                let (x, y, z) = (defs[pick(defs.len())], defs[pick(defs.len())], defs[pick(defs.len())]);
                let d = match pick(24) {
                    0 | 1 => b.alu(NirOp::Fadd, &[x.into(), y.into()]).unwrap(),
                    2 => b.intrinsic(NirIntrinsic::LoadShaderOutputPan, 1, 32, &[], &[]).unwrap(),
                    3..=7 => b.alu(NirOp::Fneg, &[x.into()]).unwrap(),
                    8 => b.alu(NirOp::Fabs, &[x.into()]).unwrap(),
                    9 | 10 => {
                        open.push((b.push_if(condition).unwrap(), defs.len()));
                        continue;
                    }
                    11 | 12 => {
                        if let Some((nif, before)) = open.pop() {
                            b.pop_if(nif);
                            defs.truncate(before);
                        }
                        continue;
                    }
                    k => {
                        let v = b.alu(NirOp::Vec3, &[x.into(), y.into(), z.into()]).unwrap();
                        super::super::nir_builder::channel(&mut b, v, (k % 3) as u8).unwrap()
                    }
                };
                defs.push(d);
            }
            let got = both_walks(&mut vs, &Linkage::new(&mut []));
            free += got.iter().filter(|&&f| f).count();
            all += got.len();
        }
        assert!(free > all / 5 && free < all * 4 / 5, "{free} of {all} are free: one answer is hardly asked for");
    }

    /// A chain of 20,000 free instructions is walked on a stack of 64 KiB,
    /// to its end: the constant it starts from makes it free. Over the
    /// sources, each instruction was a call within the last.
    #[test]
    fn a_long_chain_takes_no_stack() {
        let run = || {
            let mut buf = std::vec![0u8; 16 << 20];
            let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
            let mut vs = Shader::new(&arena, Stage::Vertex).unwrap();
            let at = vs.after_impl();
            let mut b = Builder::at(&mut vs, at);
            let mut d = b.load_const(32, &[0]).unwrap();
            for _ in 0..20_000 {
                d = b.alu(NirOp::Fneg, &[d.into()]).unwrap();
            }
            let root = vs.def_instr(d);
            is_free_uniform_expression(&mut vs, &Linkage::new(&mut []), root)
        };
        let small = std::thread::Builder::new().stack_size(64 << 10).spawn(run).unwrap();
        assert!(small.join().unwrap());
    }

    /// A fragment shader that adds `v.x` and `w.x`.
    const FS_V_W: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 w (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x2  %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %2 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %3 = @load_interpolated_input (%1, %0 (0x0)) (base=1, component=0, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1)  // w
    32    %4 = fadd %2, %3
    32x4  %5 = vec4 %4, %4, %4, %4
               @store_output (%5, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
";

    /// Two outputs that store the same value in different blocks are not
    /// duplicates (`deduplicate_outputs`, nir_opt_varyings.c:3311-3357,
    /// Mesa's "VS proof"): both slots stay.
    #[test]
    fn stores_of_a_value_in_two_blocks_are_not_duplicates() {
        const VS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 w (VARYING_SLOT_VAR1.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    1     %2 = flt %0 (0x0), %1
               // succs: b1 b2
    if %2 {
        block b1:  // preds: b0
                   @store_output (%1, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR1 slots=1, xfb())  // w
                   // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
               @store_output (%1, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b4
    block b4:
}
";
        let (_, fs) = linked_pair(VS, FS_V_W);
        assert_eq!(fs_slots(&fs).len(), 2, "{fs}");
    }

    /// The same two stores in one block are duplicates: the load of `w.x`
    /// reads `v.x`.
    #[test]
    fn stores_of_a_value_in_one_block_are_duplicates() {
        const VS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 w (VARYING_SLOT_VAR1.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    1     %2 = flt %0 (0x0), %1
               // succs: b1 b2
    if %2 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
               @store_output (%1, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR1 slots=1, xfb())  // w
               @store_output (%1, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b4
    block b4:
}
";
        let (_, fs) = linked_pair(VS, FS_V_W);
        assert_eq!(fs_slots(&fs).len(), 1, "{fs}");
    }

    /// A product of a load by a constant moves into the vertex shader at
    /// the end of the block of the load's store, after the `if`
    /// (`try_move_postdominator`, :4395-4413), and the store follows it.
    #[test]
    fn a_moved_product_goes_to_its_stores_block() {
        const VS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x3f800000)
    32    %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    1     %3 = flt %0 (0x0), %2
               // succs: b1 b2
    if %3 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %4 = phi b1: %2, b2: %1 (0x3f800000)
               @store_output (%4, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b4
    block b4:
}
";
        const FS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x2  %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %2 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %3 = load_const (0x3fb8aa3b = 1.442695)
    32    %4 = fmul %2, %3 (1.442695)
    32    %5 = fexp2 %4
    32x4  %6 = vec4 %5, %5, %5, %5
               @store_output (%6, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
";
        let (vs, _) = linked_pair(VS, FS);
        let b3 = vs.find("block b3").unwrap();
        let fmul = vs.find(" = fmul ").expect(&vs);
        let store = vs.find("@store_output").unwrap();
        assert!(b3 < fmul && fmul < store, "{vs}");
    }
}
