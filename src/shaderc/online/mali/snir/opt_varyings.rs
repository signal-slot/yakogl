// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2023 Advanced Micro Devices, Inc.
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_varyings.c (MIT; holder
// from that file's header). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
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
//! nothing (`max_varying_expression_cost` 0). The shapes of the other
//! stage pairs (tessellation, geometry, mesh, transform feedback,
//! indirect indexing, colours, texture coordinates, 16-bit IO) are
//! refused by name; so is control flow (one block each, as `gl_nir_opts`
//! leaves a linked shader here).

use super::super::MaliError;
use super::nir_builder::src_as_const;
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
}

impl Slot {
    const EMPTY: Slot = Slot { stores: List::EMPTY, loads: List::EMPTY, value: None, num_slots: 0 };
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
        }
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
/// non-zero constant offset was folded before; an indirect one is not
/// ported).
fn direct(sh: &Shader, i: InstrId) -> R<()> {
    match src_as_const(sh, sh.instr_src(i, io_offset_src(sh, i))) {
        Some(0) => Ok(()),
        Some(_) => refuse("an IO offset other than 0"),
        None => refuse("an indirectly indexed varying"),
    }
}

// ---- gathering inputs and outputs (:1343-1800) ----

/// The barycentric of a fragment shader's `load_interpolated_input`:
/// the qualifier index (`PERSP_PIXEL` ..), from `get_interp_vec4_type`
/// (:1061-1092) with a 32-bit load and no colour.
fn interp_qualifier(sh: &Shader, load: InstrId) -> R<usize> {
    let baryc = sh.def_instr(sh.src_def(sh.instr_src(load, 0)));
    match sh.instr(baryc).kind {
        Kind::Intrinsic { op: NirIntrinsic::LoadBarycentricPixel, .. } => {}
        _ => return refuse("an interpolation other than at the pixel centre"),
    }
    /* INTERP_MODE_NOPERSPECTIVE is 3 (glsl_interp_mode) */
    let linear = sh.index(baryc, NirIndex::InterpMode) == Some(3);
    Ok(if linear { 3 } else { 0 })
}

/// `gather_inputs` (:1343-1580) on the fragment shader.
fn gather_inputs(fs: &Shader, lk: &mut Linkage) -> R<()> {
    let b = fs.one_block(PASS)?;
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
        direct(fs, i)?;
        let sem = fs.io_semantics(i).unwrap_or_default();
        /* can_remove_varying (:1170-1241): the generic varyings; the
         * colours, texture coordinates, fog, clip distances, layer and
         * viewport of desktop GL are not ported */
        if sem.location < VARYING_SLOT_VAR0 || sem.location as usize >= NUM_LOCATIONS {
            return refuse("an input other than a generic varying");
        }
        if sem.num_slots != 1 {
            return refuse("a varying of more than one slot");
        }
        let slot = scalar_slot(fs, i);
        let s = &mut lk.slot[slot];
        s.loads.push(i)?;
        s.num_slots = s.num_slots.max(sem.num_slots);
        if !sem.no_signed_zero && op != NirIntrinsic::LoadInterpolatedInput {
            lk.signed_zero.set(slot);
        }
        lk.removable.set(slot);
        /* the vec4 type; can_optimize_varying(..).compact holds for a
         * generic varying */
        if op == NirIntrinsic::LoadInput {
            lk.flat32.set(slot);
        } else {
            let q = interp_qualifier(fs, i)?;
            lk.interp_fp32_qual[q].set(slot);
            /* the centroid flag goes when another qualifier loads the
             * slot too (:1528-1538): only the pixel centre here */
        }
    }
    Ok(())
}

/// `gather_outputs` (:1582-1800) on the vertex shader, its divergence
/// computed.
fn gather_outputs(vs: &Shader, lk: &mut Linkage) -> R<()> {
    let b = vs.one_block(PASS)?;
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
        /* the block is not divergent (one block) */
        let divergent = vs.def(vs.src_def(vs.instr_src(i, 0))).divergent;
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
    lk.output_equal.clear(i);
    lk.convergent32.clear(i);
    for q in lk.interp_fp32_qual.iter_mut() {
        q.clear(i);
    }
    lk.flat32.clear(i);
    lk.slot[i].num_slots = 0;
    lk.removable.clear(i);
}

/// `remove_all_stores` (:2082-2111): `nir_remove_varying` (nir.c:
/// 3925-3941) removes a generic varying's store, which feeds no
/// fixed-function logic and no transform feedback.
fn remove_all_stores(vs: &mut Shader, lk: &mut Linkage, i: usize, progress: &mut Progress) {
    for &st in lk.slot[i].stores.get() {
        progress.producer = true;
        vs.instr_remove(st);
    }
    lk.slot[i].stores = List::EMPTY;
}

/// `remove_dead_varyings` (:2112-2535) for direct varyings of one slot:
/// a component the fragment shader does not load loses its stores, a
/// component the vertex shader does not store has its loads replaced by
/// an undef. (The `no_varying` marks it sets first are for output loads
/// of a tessellation control shader; the array shrinking is for
/// indirectly indexed arrays.)
fn remove_dead_varyings(vs: &mut Shader, fs: &mut Shader, lk: &mut Linkage, progress: &mut Progress) -> R<()> {
    for i in lk.removable.ones() {
        let (stores, loads) = (!lk.slot[i].stores.is_empty(), !lk.slot[i].loads.is_empty());
        if !stores && !loads {
            continue;
        }
        if stores && loads {
            continue;
        }
        if !stores {
            /* replace all loads with an undef (:2228-2275) */
            for k in 0..lk.slot[i].loads.n as usize {
                let load = lk.slot[i].loads.at[k];
                let bits = fs.def(fs.instr(load).def).bits;
                let mut b = Builder::at(fs, Cursor::BeforeInstr(load));
                let undef = b.undef(1, bits)?;
                let d = fs.instr(load).def;
                fs.def_rewrite_uses(d, undef);
                fs.instr_remove(load);
                progress.consumer = true;
            }
            lk.slot[i].loads = List::EMPTY;
        } else {
            remove_all_stores(vs, lk, i, progress);
        }
        clear_slot_info_after_removal(lk, i);
    }
    Ok(())
}

/// `init_linkage` (:5918-5984): the facts of both shaders, then
/// `remove_dead_varyings`. Its regathering is for shrunk arrays only.
fn init_linkage<'a>(vs: &mut Shader<'_, 'a>, fs: &mut Shader, progress: &mut Progress) -> R<Linkage<'a>> {
    let slot = vs.arena.alloc_filled(NUM_SCALAR_SLOTS, Slot::EMPTY).map_err(|_| MaliError::OutOfScratch)?;
    let mut lk = Linkage::new(slot);
    gather_inputs(fs, &mut lk)?;
    gather_outputs(vs, &mut lk)?;
    determine_movability(vs, fs, &mut lk);
    remove_dead_varyings(vs, fs, &mut lk, progress)?;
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

/// `is_uniform_expression` (:2846-2886): whether the def of instruction
/// `i` is made of constants, undefs, uniform loads and ALU instructions
/// only, adding the cost of each instruction once (`pass_flags`).
fn is_uniform_expression(vs: &mut Shader, lk: &Linkage, i: InstrId, cost: &mut u32) -> bool {
    match vs.instr(i).kind {
        Kind::LoadConst { .. } | Kind::Undef => return true,
        Kind::Alu { .. } | Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {}
        Kind::Deref(_) => {
            if !can_move_deref_between_shaders(vs, lk, i) {
                return false;
            }
        }
        _ => return false,
    }
    if vs.instr(i).pass_flags == 0 {
        *cost += estimate_instr_cost(vs, i);
        vs.instr_mut(i).pass_flags = 1;
        let n = vs.instr_num_srcs(i);
        for k in 0..n {
            let src = vs.def_instr(vs.src_def(vs.instr_src(i, k)));
            if !is_uniform_expression(vs, lk, src, cost) {
                return false;
            }
        }
    }
    true
}

/// `nir_shader_clear_pass_flags` on the one block.
fn clear_pass_flags(sh: &mut Shader) {
    let b = sh.start_block();
    let mut i = sh.block_first_instr(b);
    while !i.is_none() {
        sh.instr_mut(i).pass_flags = 0;
        i = sh.instr_next(i);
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
fn propagate_uniform_expressions(
    vs: &mut Shader,
    fs: &mut Shader,
    lk: &mut Linkage,
    progress: &mut Progress,
) -> R<bool> {
    let mut consumer_progress = false;
    for i in lk.output_equal.ones() {
        let Some(value) = lk.slot[i].value else { continue };
        clear_pass_flags(vs);
        let mut cost = 0;
        if !is_uniform_expression(vs, lk, vs.def_instr(value.0), &mut cost) {
            continue;
        }
        if cost > 0 {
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
            progress.consumer = true;
            consumer_progress = true;
        }
        lk.slot[i].loads = List::EMPTY;
        remove_all_stores(vs, lk, i, progress);
        clear_slot_info_after_removal(lk, i);
    }
    Ok(consumer_progress)
}

// ---- output deduplication (:3008-3443) ----

/// `get_input_qualifier` (:3042-3149) of a generic varying with one
/// qualifier: `QUAL_VAR_FLAT` (1), `QUAL_VAR_PERSP_PIXEL` (9) or
/// `QUAL_VAR_LINEAR_PIXEL` (12) (`enum var_qualifier`, :3008-3040).
fn input_qualifier(fs: &Shader, load: InstrId) -> R<u8> {
    if intrinsic_op(fs, load) == Some(NirIntrinsic::LoadInput) {
        return Ok(1);
    }
    Ok(if interp_qualifier(fs, load)? == 3 { 12 } else { 9 })
}

/// `deduplicate_outputs` (:3253-3443): an output whose stores, with the
/// same input qualifier, store the same values in the same blocks as an
/// output met before is a duplicate: its loads move to the first one's
/// slot (its location and component, and the base of its first load so
/// that `nir_opt_cse` merges them) and its stores go. With one block and
/// one store per slot, the set of <block, value> entries is the store's
/// resolved value. Returns whether a consumer load changed.
fn deduplicate_outputs(vs: &mut Shader, fs: &mut Shader, lk: &mut Linkage, progress: &mut Progress) -> R<bool> {
    let mut consumer_progress = false;
    let mut seen = [(0u8, DefId::NONE, 0u8, 0usize); NUM_SCALAR_SLOTS / 2];
    let mut n = 0;
    for i in lk.removable.ones() {
        let qual = match lk.slot[i].loads.get().first() {
            None => 1,
            Some(&l) => input_qualifier(fs, l)?,
        };
        if lk.slot[i].stores.n != 1 {
            return refuse("an output stored more than once");
        }
        let (d, c) = scalar_resolved(vs, vs.src_def(vs.instr_src(lk.slot[i].stores.at[0], 0)), 0);
        let Some(&(_, _, _, found)) = seen[..n].iter().find(|e| (e.0, e.1, e.2) == (qual, d, c)) else {
            seen[n] = (qual, d, c, i);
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
            progress.consumer = true;
            consumer_progress = true;
        }
        remove_all_stores(vs, lk, i, progress);
        clear_slot_info_after_removal(lk, i);
    }
    Ok(consumer_progress)
}

// ---- signed zeros, convergent varyings (:4810-4836, :1846-1937) ----

/// `link_no_signed_zero` (:4814-4836): a store whose slot no load reads
/// with its sign of zero is marked `no_signed_zero`.
fn link_no_signed_zero(vs: &mut Shader, lk: &Linkage, progress: &mut Progress) {
    for i in 0..NUM_SCALAR_SLOTS {
        for &st in lk.slot[i].stores.get() {
            let mut sem = vs.io_semantics(st).unwrap_or_default();
            let no_signed_zero = !lk.signed_zero.test(i);
            if sem.no_signed_zero != no_signed_zero {
                progress.producer = true;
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
        if !interp && !lk.flat32.test(i) {
            lk.convergent32.clear(i);
        } else if lk.flat32.test(i) {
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

/// Whether the def `d` of the fragment shader could move into the vertex
/// shader as far as `update_movable_flags` (:3806-3990) decides: `None`
/// when it is unmovable (`FLAG_UNMOVABLE`), else whether it is
/// convergent (`FLAG_INTERP_CONVERGENT`) or interpolated. A constant, an
/// undef, a uniform load and the load of a convergent slot are
/// convergent, another interpolated input load is interpolated (every input here interpolates alike, so no two sources
/// conflict), and a scalar ALU instruction is movable when each source is
/// and `can_move_alu_across_interp` (:3734-3787) allows it across an
/// interpolated source: not exact, no Inf or NaN kept, `fadd`, `fsub`,
/// `fneg`, `mov`, a product (`fmul`, `ffma`, ...) with a convergent
/// factor, `fdiv` by a convergent value, `flrp` and `bcsel` by their
/// rules. A vector ALU instruction and any other intrinsic do not move.
fn fs_movable(sh: &Shader, lk: &Linkage, d: DefId, depth: u32) -> R<Option<bool>> {
    if depth > 256 {
        return refuse("an expression deeper than 256 instructions");
    }
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } | Kind::Undef => Ok(Some(true)),
        /* a load of a convergent slot is convergent (:4613-4615) */
        Kind::Intrinsic { op: NirIntrinsic::LoadInterpolatedInput, .. } => {
            Ok(Some(lk.convergent32.test(scalar_slot(sh, i))))
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
            let dr = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
            let uniform = matches!(sh.instr(dr).kind, Kind::Deref(x) if x.modes == mode::UNIFORM);
            Ok(uniform.then_some(true))
        }
        Kind::Alu { op, fp_math_ctrl, .. } => {
            if sh.def(d).comps > 1 {
                return Ok(None);
            }
            let n = op.info().num_inputs as u32;
            let mut conv = [true; 4];
            for k in 0..n {
                match fs_movable(sh, lk, sh.src_def(sh.instr_src(i, k)), depth + 1)? {
                    None => return Ok(None),
                    Some(c) => conv[k as usize] = c,
                }
            }
            if conv[..n as usize].iter().all(|c| *c) {
                return Ok(Some(true));
            }
            if fp_math_ctrl & (fp::EXACT | fp::PRESERVE_INF | fp::PRESERVE_NAN) != 0 {
                return Ok(None);
            }
            let across = match op {
                NirOp::Fadd | NirOp::Fsub | NirOp::Fneg | NirOp::Mov => true,
                NirOp::Fmul
                | NirOp::Fmulz
                | NirOp::Ffma
                | NirOp::FfmaWeak
                | NirOp::Ffmaz
                | NirOp::Fmad
                | NirOp::Fmadz => conv[0] || conv[1],
                NirOp::Fdiv => conv[1],
                NirOp::Flrp => (conv[0] && conv[1]) || conv[2],
                NirOp::Bcsel => conv[0],
                _ => false,
            };
            Ok(across.then_some(false))
        }
        _ => Ok(None),
    }
}

/// Whether `backward_inter_shader_code_motion` (:4497-4800) may move an
/// instruction of the fragment shader into the vertex shader: an
/// interpolated input load has a use that is movable ([`fs_movable`]).
/// The pass walks each load's use post-dominators while they are movable
/// (:4711-4727); every post-dominator depends on the load through one of
/// its uses, and an instruction with an unmovable source is unmovable,
/// so with no movable use none moves. The rest of the choice (the
/// farthest such post-dominator, `try_move_postdominator`, :4090-4495,
/// which moves it only when it does not cost a varying more) is not
/// ported, so `true` means "may": the caller refuses.
fn may_move_backward(fs: &Shader, lk: &Linkage) -> R<bool> {
    let b = fs.one_block(PASS)?;
    for i in fs.block_instrs(b) {
        if intrinsic_op(fs, i) != Some(NirIntrinsic::LoadInterpolatedInput) {
            continue;
        }
        for s in fs.foreach_use(fs.instr(i).def) {
            let super::Parent::Instr(u) = fs.src_parent(s) else { continue };
            if !matches!(fs.instr(u).kind, Kind::Alu { .. }) {
                continue;
            }
            if fs_movable(fs, lk, fs.instr(u).def, 0)?.is_some() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

// ---- compaction (:4838-5489) ----

/// `relocate_slot` (:4847-5090): every store and load of slot `i` moves
/// to the 16-bit slot `new_index`, its type a float of its size unless
/// it is of medium precision (to let `nir_opt_vectorize_io` join them).
#[allow(clippy::too_many_arguments)]
fn relocate_slot(
    vs: &mut Shader,
    fs: &mut Shader,
    lk: &mut Linkage,
    i: usize,
    new_index: usize,
    fs_vec4_type: u8,
    convergent: bool,
    progress: &mut Progress,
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
            progress.consumer = true;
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
                let mode = match fs_vec4_type - FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL {
                    0 => 1,
                    3 => 3,
                    _ => return refuse("an interpolation other than at the pixel centre"),
                };
                let mut b = Builder::at(fs, Cursor::BeforeInstr(load));
                let baryc = b.intrinsic(
                    NirIntrinsic::LoadBarycentricPixel,
                    0,
                    32,
                    &[],
                    &[Ix::Set(NirIndex::InterpMode, mode)],
                )?;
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
#[allow(clippy::too_many_arguments)]
fn fs_assign_slots(
    vs: &mut Shader,
    fs: &mut Shader,
    lk: &mut Linkage,
    assigned: &mut Bits,
    assigned_type: &mut [u8; NUM_LOCATIONS],
    input: &mut Bits,
    fs_vec4_type: u8,
    max_assigned: usize,
    convergent: bool,
    progress: &mut Progress,
) -> R<usize> {
    const SLOT_SIZE: usize = 2;
    let mut slot_index = VARYING_SLOT_VAR0 as usize * 8;
    let mut num_assigned = 0;
    for i in input.ones() {
        loop {
            if slot_index >= NUM_SCALAR_SLOTS {
                return refuse("more varyings than VAR31 holds");
            }
            let t = assigned_type[vec4_slot(slot_index) as usize];
            if fs_vec4_type != FS_VEC4_TYPE_NONE && t != FS_VEC4_TYPE_NONE && t != fs_vec4_type {
                slot_index = (slot_index + SLOT_SIZE).next_multiple_of(8);
                continue;
            }
            if assigned.test(slot_index) {
                slot_index += SLOT_SIZE;
                continue;
            }
            break;
        }
        relocate_slot(vs, fs, lk, i, slot_index, fs_vec4_type, convergent, progress)?;
        for k in 0..SLOT_SIZE {
            assigned.set(slot_index + k);
        }
        assigned_type[vec4_slot(slot_index) as usize] = fs_vec4_type;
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
        if assigned_type[loc] != fs_vec4_type {
            continue;
        }
        let mask = (0..8).filter(|&k| assigned.test(loc * 8 + k)).fold(0u32, |m, k| m | 1 << k);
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
fn compact_varyings(vs: &mut Shader, fs: &mut Shader, lk: &mut Linkage, progress: &mut Progress) -> R<()> {
    let mut assigned = Bits::default();
    let mut assigned_type = [FS_VEC4_TYPE_NONE; NUM_LOCATIONS];
    let mut unused_interp = [0usize; NUM_INTERP_QUALIFIERS];
    for q in 0..NUM_INTERP_QUALIFIERS {
        let mut m = lk.interp_fp32_qual[q];
        let t = FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL + q as u8;
        unused_interp[q] =
            fs_assign_slots(vs, fs, lk, &mut assigned, &mut assigned_type, &mut m, t, usize::MAX, false, progress)?;
        lk.interp_fp32_qual[q] = m;
    }
    let mut m = lk.flat32;
    let unused_flat = fs_assign_slots(
        vs,
        fs,
        lk,
        &mut assigned,
        &mut assigned_type,
        &mut m,
        FS_VEC4_TYPE_FLAT,
        usize::MAX,
        false,
        progress,
    )?;
    lk.flat32 = m;
    let mut m = lk.convergent32;
    if unused_flat != 0 {
        fs_assign_slots(
            vs,
            fs,
            lk,
            &mut assigned,
            &mut assigned_type,
            &mut m,
            FS_VEC4_TYPE_FLAT,
            unused_flat,
            true,
            progress,
        )?;
    }
    for q in 0..NUM_INTERP_QUALIFIERS {
        if unused_interp[q] != 0 {
            let t = FS_VEC4_TYPE_INTERP_FP32_PERSP_PIXEL + q as u8;
            fs_assign_slots(
                vs,
                fs,
                lk,
                &mut assigned,
                &mut assigned_type,
                &mut m,
                t,
                unused_interp[q],
                true,
                progress,
            )?;
        }
    }
    fs_assign_slots(
        vs,
        fs,
        lk,
        &mut assigned,
        &mut assigned_type,
        &mut m,
        FS_VEC4_TYPE_FLAT,
        usize::MAX,
        true,
        progress,
    )?;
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
    if vs.stage != Stage::Vertex || fs.stage != Stage::Fragment {
        return refuse("a stage pair other than a vertex and a fragment shader");
    }
    divergence_analysis::vertex_divergence(vs)?;
    let mut progress = Progress::default();
    let mut lk = init_linkage(vs, fs, &mut progress)?;
    /* part 1 and 2: the passes that only remove varyings */
    let mut prop_dedup_consumer_progress = propagate_uniform_expressions(vs, fs, &mut lk, &mut progress)?;
    prop_dedup_consumer_progress |= deduplicate_outputs(vs, fs, &mut lk, &mut progress)?;
    if prop_dedup_consumer_progress {
        consumer_opts(fs)?;
    }
    let mut lk = init_linkage(vs, fs, &mut progress)?;
    link_no_signed_zero(vs, &lk, &mut progress);
    tidy_up_convergent_varyings(&mut lk);
    /* part 3 */
    if may_move_backward(fs, &lk)? {
        return refuse("the link moves a fragment shader expression into the vertex shader");
    }
    /* part 4 */
    compact_varyings(vs, fs, &mut lk, &mut progress)?;
    vs.progress(progress.producer, metadata::CONTROL_FLOW);
    fs.progress(progress.consumer, metadata::CONTROL_FLOW);
    Ok(progress)
}

/// `nir_opt_varyings` on a vertex shader whose fragment shader is not
/// known. A vertex shader that stores no generic varying links alike with
/// every fragment shader: `can_remove_varying` keeps its position and
/// point size, no fragment load reads their slots, so the pass only marks
/// their stores `no_signed_zero` (`link_no_signed_zero`; the fragment
/// shader's own change does not reach the vertex shader). A generic
/// varying is refused.
pub fn opt_varyings_alone(vs: &mut Shader) -> R<Progress> {
    let b = vs.one_block(PASS)?;
    let mut progress = Progress::default();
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
    vs.progress(progress.producer, metadata::CONTROL_FLOW);
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn may_move(text: &'static str) -> bool {
        extern crate std;
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
        let sh = super::super::parse::shader(&arena, Stage::Fragment, text);
        let mut slots = [Slot::EMPTY; NUM_SCALAR_SLOTS];
        may_move_backward(&sh, &Linkage::new(&mut slots)).unwrap()
    }

    /// deqp_fclane_op_pair_x's fragment shader at `nir_opt_varyings` (its
    /// print after the `nir_opt_cse` of the gl_nir_opts that follows
    /// `nir_lower_io_to_scalar`): the product of the load by a constant
    /// can move into the vertex shader, and Mesa moves it (the next print,
    /// after `nir_opt_dce`, has `fexp2` of a load at component x).
    #[test]
    fn a_product_by_a_constant_may_move() {
        assert!(may_move(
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
"
        ));
    }

    /// cmp_fne's fragment shader at `nir_opt_varyings`: the loads' one use
    /// is a comparison that preserves Inf and NaN, which cannot move, and
    /// Mesa moves nothing (no print follows until `nir_opt_vectorize_io`).
    #[test]
    fn a_comparison_does_not_move() {
        assert!(!may_move(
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
"
        ));
    }

    /// s4_ffma's fragment shader (`v.x * v.y + v.z`) at `nir_opt_varyings`,
    /// written after cmp_fne's print: the `fadd` may cross an
    /// interpolation, but its other source, the product of two loads, may
    /// not, so neither moves. Mesa moves nothing: the pair's vertex
    /// variants at selection are Mesa's with no expression moved.
    #[test]
    fn a_sum_of_an_unmovable_product_does_not_move() {
        assert!(!may_move(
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
"
        ));
    }
}
