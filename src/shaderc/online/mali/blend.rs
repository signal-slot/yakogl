// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018, 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c (the selection:
//    bi_emit_alu, bi_alu_src_index, bi_make_vec_to, bi_emit_ld_tile, bi_emit_intrinsic)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_lower_swizzle.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_lower_mkvec_swz.c
// Upstream: Mesa 26.2.1 src/gallium/drivers/panfrost/pan_blend_cso.c
// Upstream-Copyright: Copyright (C) 2018, 2019, 2022 Alyssa Rosenzweig (pan_blend.c,
//    pan_blend_cso.c, nir_lower_blend.c, bifrost_nir.c, bifrost_compile.c)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (nir_lower_blend.c, pan_blend.c,
//    pan_blend_cso.c, pan_nir.h, bifrost_nir.c, bifrost_compile.c, bi_lower_swizzle.c,
//    bi_lower_mkvec_swz.c, bifrost_nir_algebraic.py)
// Upstream-Copyright: Copyright (C) 2025 Arm Ltd. (bifrost_nir.c, bifrost_compile.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The blend shader: the program the fragment shader's `BRANCHZI` calls
//! when the draw's blend descriptor is in Shader mode (Mesa's
//! `panfrost_get_blend`, pan_context.c:163-229): a blend the fixed-function
//! unit cannot run (a factor pair it has no operands for, min or max,
//! SRC_ALPHA_SATURATE) or one reading constant channels that differ, which
//! the one constant of a fixed-function descriptor cannot hold.
//!
//! Mesa builds it as NIR and runs the bifrost back end's NIR passes on it
//! (`GENX(pan_blend_get_shader_locked)`, pan_blend_cso.c:59-132); that NIR
//! and those passes are [`super::blend_nir`]. This module selects the NIR
//! Mesa's passes leave into the back end's instructions as
//! bifrost_compile.c's `bi_emit_*` do (in NIR order, each preloaded
//! register read through one MOV at the start), then runs this back end's
//! passes with Mesa's blend-shader rules (`inputs->is_blend`): no pushed
//! words and no promoted immediates, r0-r15 only and no precoloured BLEND
//! (ra.rs `allocate_blend`), no wait before the BLEND or the LD_TILE
//! (flow.rs with `fragment` false). The constants are the sysval UBO's first
//! four words, which every fragment shader pushes as its first four FAU
//! words (`bi_pick_blend_constants`): the blend shader runs in the fragment
//! shader's thread and reads them there as `u0`, `u1`.
//!
//! The selection reads either engine's NIR (`View`): the blend engine's
//! ([`shader`], the product's) or the shader NIR's (`shader_snir`, run by
//! the tests beside it until the product moves to it, step S8b of
//! docs/notes/mali-shader-nir.md).
//!
//! The bytes are Mesa's (tools/mali/testdata/blend_deqp.words, every blend
//! shader of dEQP-GLES2 fragment_ops.blend; blend_*.expect.json and
//! blend_case*.words, the shim driver's; tests.rs).

use super::bir::{clamp, Dest, Idx, Ins, Op, Prog, RegFmt, Src, Swz};
pub use super::blend_nir::{Base, Channel, Factor, Func, Key, Target};
use super::blend_nir::{Intr, Kind, Nir, Op as N};
use super::select::{alu, split};
#[cfg(any(test, feature = "host-test"))]
use super::snir;
use super::{flow, opt, pack, ra, sched, MaliError};
use crate::shaderc::online::arena::Arena;

/// `BI_PRELOAD_SAMPLE_ID`: r61, the sample id in bits 16-23
/// (bifrost_compile.c:887-896), five bits of it read.
const SAMPLE_ID_REG: u8 = 61;
const SAMPLE_ID_SHIFT: u32 = 16;
const SAMPLE_ID_MASK: u32 = 0x1f;

/// `-0.0`, the addend of a product alone (an `fmul` as an `FMA`) and of
/// `bi_f32_to_f16_to`'s `FADD`.
const NEG_ZERO: Src = Src { neg: true, ..Src::of(Idx::Const(0)) };

#[cfg(test)]
#[path = "blend_tests.rs"]
mod blend_tests;

/// The blend shader's words (padded as every program is) and its work
/// register count.
pub struct BlendShader<'s> {
    pub code: &'s [u64],
    pub work_reg_count: u8,
}

/// A NIR value as the back end holds it.
#[derive(Clone, Copy)]
enum V {
    None,
    /// One register: a 32-bit scalar, or a 16-bit scalar or pair.
    Word(u16),
    /// A 16-bit register read through a swizzle: an `FCLAMP` whose source
    /// was swizzled, the swizzle moved out (`bi_lower_swizzle`,
    /// bi_lower_swizzle.c:117-130) to a `SWZ.v2i16` that copy propagation
    /// folds into the readers.
    Swz(u16, Swz),
    /// A 16-bit vec4 in two registers, and the vector of both when one
    /// was made (the LD_TILE's).
    Pair([u16; 2], Option<u16>),
    /// A 16-bit vec4 as the COLLECT `bi_make_vec_to` makes: read whole only
    /// (the colour the BLEND stores).
    Collected(u16),
    /// The blend constants, FAU words 0-3, from the given one on.
    Ubo(u16),
    /// An fp32 colour, r0-r3 (four registers).
    Quad([u16; 4]),
    /// `u2u8` of a 32-bit value.
    U8(u16),
}

/// The NIR the selection reads, in either engine's form: the blend
/// engine's [`Nir`] (`blend_nir.rs`'s own passes) or the shader NIR
/// ([`snir::Shader`] after [`snir::pipeline::blend`]). Each instruction is
/// named by `Self::I`; a value by its instruction.
trait View {
    type I: Copy;
    /// The instructions in program order (one block).
    fn order<'s>(&'s self, scratch: &Arena<'s>) -> Result<&'s [Self::I], MaliError>;
    /// The number of value slots ([`View::slot`] is below it).
    fn slots(&self) -> usize;
    /// A slot for the value of `i` in the selection's table.
    fn slot(&self, i: Self::I) -> usize;
    /// What `i` is, in the blend engine's terms: [`N::Other`] for an ALU
    /// operation outside them, `BlendVariantNotLowered` for any other
    /// instruction outside them.
    fn kind(&self, i: Self::I) -> Result<Kind, MaliError>;
    fn comps(&self, i: Self::I) -> u8;
    fn bits(&self, i: Self::I) -> u8;
    /// Source `k` of `i`: the instruction of its value and its swizzle.
    fn operand(&self, i: Self::I, k: usize) -> (Self::I, [u8; 4]);
    /// Component `c` of a constant.
    fn konst(&self, i: Self::I, c: usize) -> u64;
}

impl View for Nir<'_> {
    type I = u16;

    fn order<'s>(&'s self, _scratch: &Arena<'s>) -> Result<&'s [u16], MaliError> {
        Ok(&self.order[..self.len])
    }

    fn slots(&self) -> usize {
        super::blend_nir::MAX
    }

    fn slot(&self, i: u16) -> usize {
        i as usize
    }

    fn kind(&self, i: u16) -> Result<Kind, MaliError> {
        Ok(self.ins[i as usize].kind)
    }

    fn comps(&self, i: u16) -> u8 {
        self.ins[i as usize].comps
    }

    fn bits(&self, i: u16) -> u8 {
        self.ins[i as usize].bits
    }

    fn operand(&self, i: u16, k: usize) -> (u16, [u8; 4]) {
        let s = self.ins[i as usize].srcs[k];
        (s.def, s.swz)
    }

    fn konst(&self, i: u16, c: usize) -> u64 {
        self.ins[i as usize].k[c]
    }
}

#[cfg(any(test, feature = "host-test"))]
impl View for snir::Shader<'_, '_> {
    type I = snir::InstrId;

    fn order<'s>(&'s self, scratch: &Arena<'s>) -> Result<&'s [snir::InstrId], MaliError> {
        let b = self.one_block("blend::shader_snir").map_err(|_| MaliError::BlendVariantNotLowered)?;
        let n = self.block_instrs(b).count();
        let order = scratch.alloc_filled(n, snir::InstrId::NONE).map_err(|_| MaliError::OutOfScratch)?;
        for (slot, i) in order.iter_mut().zip(self.block_instrs(b)) {
            *slot = i;
        }
        Ok(order)
    }

    /// The defs are numbered in program order ([`snir::Shader::index_ssa_defs`]
    /// before the selection); an instruction without one takes the last
    /// slot, which no source reads.
    fn slots(&self) -> usize {
        self.imp.ssa_alloc as usize + 1
    }

    fn slot(&self, i: snir::InstrId) -> usize {
        let d = self.instr(i).def;
        if d.is_none() {
            self.imp.ssa_alloc as usize
        } else {
            self.def(d).index as usize
        }
    }

    fn kind(&self, i: snir::InstrId) -> Result<Kind, MaliError> {
        use snir::{NirIntrinsic as I, NirOp as O};
        Ok(match self.instr(i).kind {
            snir::Kind::LoadConst { .. } => Kind::Const,
            snir::Kind::Undef => Kind::Undef,
            snir::Kind::Alu { op, .. } => Kind::Alu(match op {
                O::Mov => N::Mov,
                O::Vec2 => N::Vec2,
                O::Vec3 => N::Vec3,
                O::Vec4 => N::Vec4,
                O::Fadd => N::Fadd,
                O::Fmul => N::Fmul,
                O::Ffma => N::Ffma,
                O::Fneg => N::Fneg,
                O::Fsat => N::Fsat,
                O::Fmin => N::Fmin,
                O::Fmax => N::Fmax,
                O::Fsub => N::Fsub,
                O::Fcanonicalize => N::Fcanonicalize,
                O::F2f16 => N::F2f16,
                O::Iand => N::Iand,
                O::U2u8 => N::U2u8,
                O::Pack32_4x8Split => N::Pack32_4x8Split,
                _ => N::Other,
            }),
            snir::Kind::Intrinsic { op, .. } => Kind::Intr(match op {
                I::LoadBlendInputPan if self.io_semantics(i).is_some_and(|io| io.dual_source_blend_index) => {
                    Intr::BlendInputDual
                }
                I::LoadBlendInputPan => Intr::BlendInput,
                I::LoadCumulativeCoveragePan => Intr::Coverage,
                I::LoadSampleId => Intr::SampleId,
                I::LoadTilePan => Intr::LoadTile,
                I::LoadUbo => Intr::LoadUbo,
                I::BlendPan => Intr::Blend,
                I::BlendReturnPan => Intr::BlendReturn,
                _ => return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }),
            }),
            _ => return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }),
        })
    }

    fn comps(&self, i: snir::InstrId) -> u8 {
        let d = self.instr(i).def;
        if d.is_none() {
            0
        } else {
            self.def(d).comps
        }
    }

    fn bits(&self, i: snir::InstrId) -> u8 {
        let d = self.instr(i).def;
        if d.is_none() {
            0
        } else {
            self.def(d).bits
        }
    }

    fn operand(&self, i: snir::InstrId, k: usize) -> (snir::InstrId, [u8; 4]) {
        let s = self.instr_src(i, k as u32);
        let sw = self.src(s).swizzle;
        (self.def_instr(self.src_def(s)), [sw[0], sw[1], sw[2], sw[3]])
    }

    fn konst(&self, i: snir::InstrId, c: usize) -> u64 {
        self.const_values(i)[c]
    }
}

struct Sel<'n, 'v, X: View> {
    nir: &'n X,
    vals: &'v mut [V],
    /// The preloaded registers in the order of their first read, and the
    /// value of each (`bi_preload`).
    preload: [(u8, u16); 8],
    np: usize,
}

impl<X: View> Sel<'_, '_, X> {
    fn preload(&mut self, p: &mut Prog<'_>, reg: u8) -> Result<u16, MaliError> {
        if let Some(&(_, v)) = self.preload[..self.np].iter().find(|x| x.0 == reg) {
            return Ok(v);
        }
        let v = p.temp()?;
        self.preload[self.np] = (reg, v);
        self.np += 1;
        Ok(v)
    }

    fn val(&self, d: X::I) -> V {
        self.vals[self.nir.slot(d)]
    }

    fn is_const(&self, d: X::I) -> Result<bool, MaliError> {
        Ok(self.nir.kind(d)? == Kind::Const)
    }

    /// A 32-bit source of an intrinsic (`bi_src_index`).
    fn word(&self, d: X::I) -> Result<Src, MaliError> {
        match (self.nir.kind(d)?, self.val(d)) {
            (Kind::Const, _) => Ok(Src::of(Idx::Const(self.nir.konst(d, 0) as u32))),
            (_, V::Word(v)) => Ok(Src::ssa(v)),
            _ => Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }),
        }
    }

    /// `bi_alu_src_index` (bifrost_compile.c:2261-2340): the word holding
    /// the components read, and a 16-bit source's halves.
    fn src(&self, user: X::I, k: usize) -> Result<Src, MaliError> {
        let (d, swz) = self.nir.operand(user, k);
        let comps = self.nir.comps(user) as usize;
        let bits = self.nir.bits(d) as usize;
        let offset = swz[0] as usize * bits / 32;
        if (1..comps).any(|c| swz[c] as usize * bits / 32 != offset) {
            return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered });
        }
        let lanes = if bits == 16 {
            let c0 = swz[0] & 1;
            let c1 = if comps > 1 { swz[1] & 1 } else { c0 };
            match (c0, c1) {
                (0, 0) => Swz::H00,
                (0, _) => Swz::H01,
                (_, 0) => Swz::H10,
                _ => Swz::H11,
            }
        } else if bits == 32 {
            Swz::H01
        } else {
            return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered });
        };
        let src = match (self.nir.kind(d)?, self.val(d)) {
            (Kind::Const, _) => {
                /* bi_emit_load_const: the word's components packed */
                let v = if bits == 16 {
                    let w = offset * 2;
                    let hi = if w + 1 < self.nir.comps(d) as usize { self.nir.konst(d, w + 1) } else { 0 };
                    (self.nir.konst(d, w) & 0xffff) as u32 | ((hi & 0xffff) as u32) << 16
                } else {
                    self.nir.konst(d, offset) as u32
                };
                Src::of(Idx::Const(v))
            }
            (_, V::Word(v)) if offset == 0 => Src::ssa(v),
            (_, V::Swz(v, inner)) if offset == 0 => return Ok(Src::ssa(v).swz(compose(inner, lanes))),
            (_, V::Pair(w, _)) => Src::ssa(w[offset]),
            _ => return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }),
        };
        Ok(src.swz(lanes))
    }

    /// `bi_half(bi_extract(v, c >> 1), c & 1)` for `bi_make_vec_to`.
    fn half(&self, d: X::I, c: u8) -> Result<Src, MaliError> {
        let lane = if c & 1 == 1 { Swz::H11 } else { Swz::H00 };
        let w = (c >> 1) as usize;
        Ok(match (self.nir.kind(d)?, self.val(d)) {
            (Kind::Const, _) => Src::of(Idx::Const((self.nir.konst(d, c as usize) & 0xffff) as u32)).swz(lane),
            (_, V::Word(v)) if w == 0 => Src::ssa(v).swz(lane),
            (_, V::Swz(v, inner)) if w == 0 => Src::ssa(v).swz(compose(inner, lane)),
            (_, V::Pair(ws, _)) => Src::ssa(ws[w]).swz(lane),
            _ => return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }),
        })
    }
}

/// The lanes of a 16-bit swizzle.
fn lanes(s: Swz) -> (u8, u8) {
    match s {
        Swz::H00 => (0, 0),
        Swz::H10 => (1, 0),
        Swz::H11 => (1, 1),
        _ => (0, 1),
    }
}

/// `outer` read through `inner` (`bi_compose_swizzle_16`).
fn compose(inner: Swz, outer: Swz) -> Swz {
    let i = lanes(inner);
    let o = lanes(outer);
    let pick = |l: u8| if l == 0 { i.0 } else { i.1 };
    match (pick(o.0), pick(o.1)) {
        (0, 0) => Swz::H00,
        (0, _) => Swz::H01,
        (_, 0) => Swz::H10,
        _ => Swz::H11,
    }
}

/// Build and compile the blend shader of `key` for a target whose memory
/// format (the internal descriptor's conversion word) is `conversion`,
/// into `out`: `conversion` is the key's target's ([`Target::conversion`]),
/// any other is refused. A shader this compiler does not build as Mesa
/// does is refused (`BlendVariantNotLowered`), never approximated.
pub fn shader<'s>(
    out: &'s mut [u64],
    scratch: &Arena<'_>,
    key: Key,
    conversion: u32,
) -> Result<BlendShader<'s>, MaliError> {
    if conversion != key.target.conversion() || !matches!(key.samples, 1 | 4) || key.mask & 0xf == 0 {
        return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered });
    }
    let mut nir = Nir::new(scratch)?;
    super::blend_nir::build(&mut nir, key)?;
    nir.optimize()?;
    finish(select_all(&nir, scratch)?, out, scratch)
}

/// [`shader`] through the shader NIR: the NIR built on `snir`
/// ([`super::blend_nir::build_snir`]) and lowered by its passes in Mesa's
/// order ([`snir::pipeline::blend`]), then the same selection and back
/// end. A key a `snir` pass refuses is refused with that pass's name
/// (`Err(Ok(..))`); a key the selection or the back end refuses gives
/// their error (`Err(Err(..))`).
#[cfg(any(test, feature = "host-test"))]
pub fn shader_snir<'s>(
    out: &'s mut [u64],
    scratch: &Arena<'_>,
    key: Key,
    conversion: u32,
) -> Result<BlendShader<'s>, Result<snir::PassError, MaliError>> {
    if conversion != 0xed000 || !matches!(key.samples, 1 | 4) || key.mask & 0xf == 0 {
        return Err(Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }));
    }
    let mut sh = snir::Shader::new(scratch, snir::Stage::Fragment).map_err(Err)?;
    super::blend_nir::build_snir(&mut sh, key).map_err(Ok)?;
    snir::pipeline::blend(&mut sh, None).map_err(Ok)?;
    sh.index_ssa_defs();
    let p = select_all(&sh, scratch).map_err(Err)?;
    finish(p, out, scratch).map_err(Err)
}

/// The back end's instructions of every NIR instruction, in NIR order,
/// with the preloads' MOVs first.
fn select_all<'s, X: View>(nir: &X, scratch: &'s Arena<'_>) -> Result<Prog<'s>, MaliError> {
    let ins = scratch.alloc_filled(super::bir::MAX_INSTRS, Ins::NOP).map_err(|_| MaliError::OutOfScratch)?;
    let mut p = Prog::new(ins);
    let vals = scratch.alloc_filled(nir.slots(), V::None).map_err(|_| MaliError::OutOfScratch)?;
    let order = nir.order(scratch)?;
    let mut sel = Sel { nir, vals, preload: [(0, 0); 8], np: 0 };
    for &i in order {
        let v = select(&mut sel, &mut p, i)?;
        sel.vals[nir.slot(i)] = v;
    }
    /* the preloads' MOVs, each put first when made (`bi_preload`) */
    for &(reg, v) in &sel.preload[..sel.np] {
        p.insert(0, Ins::new(Op::MovI32, &[Dest::ssa(v)], &[Src::of(Idx::Reg(reg))]))?;
    }
    Ok(p)
}

/// One NIR instruction's back-end instructions (`bi_emit_instr`).
fn select<X: View>(s: &mut Sel<'_, '_, X>, p: &mut Prog<'_>, i: X::I) -> Result<V, MaliError> {
    let w = |v: u16| Ok(V::Word(v));
    let nir = s.nir;
    let operand = |k: usize| nir.operand(i, k).0;
    match nir.kind(i)? {
        Kind::Const | Kind::Undef => Ok(V::None),
        Kind::Intr(Intr::BlendInput) if nir.bits(i) == 32 => {
            let mut r = [0u16; 4];
            for (k, v) in r.iter_mut().enumerate() {
                *v = s.preload(p, k as u8)?;
            }
            Ok(V::Quad(r))
        }
        Kind::Intr(Intr::BlendInput) => {
            let r0 = s.preload(p, 0)?;
            let r1 = s.preload(p, 1)?;
            Ok(V::Pair([r0, r1], None))
        }
        Kind::Intr(Intr::BlendInputDual) => Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }),
        Kind::Intr(Intr::Coverage) => w(s.preload(p, ra::CUMULATIVE_COVERAGE)?),
        Kind::Intr(Intr::SampleId) => {
            /* bi_load_sample_id_to: (r61 >> 16) & 0x1f */
            let r61 = s.preload(p, SAMPLE_ID_REG)?;
            let c = |v: u32| Src::of(Idx::Const(v));
            w(alu(p, Op::RshiftAndI32, &[Src::ssa(r61), c(SAMPLE_ID_MASK), c(SAMPLE_ID_SHIFT)])?)
        }
        Kind::Intr(Intr::LoadTile) => {
            let srcs = [s.word(operand(0))?, s.word(operand(1))?, s.word(operand(2))?];
            let t = alu(p, Op::LdTile { vecsize: 4, f16: true }, &srcs)?;
            let d = split(p, t, 2)?;
            Ok(V::Pair([d[0], d[1]], Some(t)))
        }
        Kind::Intr(Intr::LoadUbo) => {
            /* the sysval UBO's words, pushed as FAU words 0-3
             * (`bi_opt_push_ubo`): the first one this load reads */
            let (index, offset) = (operand(0), operand(1));
            if !s.is_const(index)? || nir.konst(index, 0) != 1 || !s.is_const(offset)? {
                return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered });
            }
            let offset = nir.konst(offset, 0);
            if offset % 4 != 0 || offset / 4 + nir.comps(i) as u64 > 4 || nir.bits(i) != 32 {
                return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered });
            }
            Ok(V::Ubo(offset as u16 / 4))
        }
        Kind::Intr(Intr::Blend) => {
            let cd = operand(2);
            let col = match (nir.kind(cd)?, s.val(cd)) {
                (_, V::Pair(_, Some(c)) | V::Collected(c)) => c,
                (Kind::Const, _) if nir.bits(cd) == 16 && nir.comps(cd) == 4 => {
                    /* bi_emit_load_const: a MOV of each word's
                     * immediate, then COLLECT */
                    /* (copy propagation takes the immediates into the
                     * COLLECT) */
                    let word = |w: usize| {
                        Src::of(Idx::Const(
                            (nir.konst(cd, 2 * w) & 0xffff | (nir.konst(cd, 2 * w + 1) & 0xffff) << 16) as u32,
                        ))
                    };
                    alu(p, Op::Collect, &[word(0), word(1)])?
                }
                _ => return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }),
            };
            let desc = operand(1);
            if !s.is_const(desc)? {
                return Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered });
            }
            let desc = nir.konst(desc, 0);
            alu(
                p,
                Op::Blend { sr_count: 2, fmt: RegFmt::F16 },
                &[
                    Src::ssa(col),
                    s.word(operand(0))?,
                    Src::of(Idx::Const(desc as u32)),
                    Src::of(Idx::Const((desc >> 32) as u32)),
                    Src::NULL,
                ],
            )?;
            Ok(V::None)
        }
        Kind::Intr(Intr::BlendReturn) => {
            /* blend_return_pan: back through r48 when it is not zero */
            let link = s.preload(p, ra::BLEND_LINK)?;
            p.push(Ins::new(Op::BranchzI { eq: false }, &[], &[Src::ssa(link), Src::ssa(link)]))?;
            Ok(V::None)
        }
        Kind::Alu(op) => select_alu(s, p, i, op),
    }
}

fn select_alu<X: View>(s: &mut Sel<'_, '_, X>, p: &mut Prog<'_>, i: X::I, op: N) -> Result<V, MaliError> {
    let nir = s.nir;
    let refused = Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered });
    let src = |k: usize| s.src(i, k);
    let v2 = |p: &mut Prog<'_>, o: Op, srcs: &[Src]| alu(p, o, srcs).map(V::Word);
    let operand = |k: usize| nir.operand(i, k).0;
    if op == N::Pack32_4x8Split {
        /* the tile word of the thread's sample: (sample, rt 0, 0, 255),
         * a v4i8 `bi_make_vec_to` as `bi_lower_mkvec_swz` leaves it on
         * Valhall (bi_lower_mkvec_swz.c:189-203): the high half `MKVEC.v2i8
         * 0, 255, #0` first, then the low bytes with it */
        let k = |j: usize| -> Result<Option<u64>, MaliError> {
            let d = operand(j);
            Ok(s.is_const(d)?.then(|| nir.konst(d, 0)))
        };
        let V::U8(id) = s.val(operand(0)) else { return refused };
        if (k(1)?, k(2)?, k(3)?) != (Some(0), Some(0), Some(255)) {
            return refused;
        }
        let c = |v: u32| Src::of(Idx::Const(v));
        let hi = alu(p, Op::MkvecV2i8, &[c(0), c(255), c(0)])?;
        return v2(p, Op::MkvecV2i8, &[Src::ssa(id).swz(Swz::B0), c(0), Src::ssa(hi)]);
    }
    if nir.bits(i) == 32 {
        return match op {
            /* iand: LSHIFT_AND by 0 */
            N::Iand => v2(p, Op::LshiftAndI32, &[src(0)?, src(1)?, Src::of(Idx::Const(0))]),
            _ => refused,
        };
    }
    if nir.bits(i) == 8 {
        return match op {
            N::U2u8 => match s.val(operand(0)) {
                V::Word(v) => Ok(V::U8(v)),
                _ => refused,
            },
            _ => refused,
        };
    }
    match (op, nir.comps(i)) {
        (N::F2f16, n) => {
            /* the blend constants' words (bi_extract of the pushed UBO
             * load): V2F32_TO_V2F16 of a pair, or bi_f32_to_f16_to's
             * FADD.f32 to the low half of one */
            let (d, swz) = nir.operand(i, 0);
            let u = |c: usize| match s.val(d) {
                V::Ubo(first) => Ok(Src::of(Idx::Uniform(first + swz[c] as u16))),
                /* an fp32 colour's registers */
                V::Quad(r) => Ok(Src::ssa(r[swz[c] as usize & 3])),
                _ => Err({ std::eprintln!("CFTRACE BlendVariantNotLowered {}:{}", file!(), line!()); MaliError::BlendVariantNotLowered }),
            };
            if n == 2 {
                v2(p, Op::V2f32ToV2f16, &[u(0)?, u(1)?])
            } else {
                let t = p.temp()?;
                let d = Dest { idx: Idx::Ssa(t, 0), swz: Swz::H00 };
                p.push(Ins::new(Op::FaddF32, &[d], &[u(0)?, NEG_ZERO]))?;
                Ok(V::Word(t))
            }
        }
        (N::Fsat, _) => {
            /* a swizzled source moves out of the FCLAMP (bi_lower_swizzle.c:
             * 117-130) */
            let a = src(0)?;
            let t = p.temp()?;
            let mut x = Ins::new(Op::FclampV2f16, &[Dest::ssa(t)], &[a.swz(Swz::H01)]);
            x.clamp = clamp::ZERO_ONE;
            p.push(x)?;
            Ok(if a.swz == Swz::H01 { V::Word(t) } else { V::Swz(t, a.swz) })
        }
        (N::Fneg, _) => {
            let a = src(0)?;
            v2(p, Op::FabsnegV2f16, &[Src { neg: !a.neg, ..a }])
        }
        (N::Fadd, _) => v2(p, Op::FaddV2f16, &[src(0)?, src(1)?]),
        (N::Fmul, _) => v2(p, Op::FmaV2f16, &[src(0)?, src(1)?, NEG_ZERO]),
        (N::Ffma, _) => v2(p, Op::FmaV2f16, &[src(0)?, src(1)?, src(2)?]),
        (N::Fmin, _) => v2(p, Op::FminV2f16, &[src(0)?, src(1)?]),
        (N::Fmax, _) => v2(p, Op::FmaxV2f16, &[src(0)?, src(1)?]),
        (N::Vec4, 4) => {
            /* bi_make_vec_to: a word of each pair of halves (a pair that
             * is one value's two lanes moved whole), then COLLECT */
            let mut words = [Src::NULL; 2];
            for (wk, word) in words.iter_mut().enumerate() {
                let (a, sa) = nir.operand(i, 2 * wk);
                let (b, sb) = nir.operand(i, 2 * wk + 1);
                let ha = s.half(a, sa[0])?;
                let hb = s.half(b, sb[0])?;
                *word = if let (Idx::Const(x), Idx::Const(y)) = (ha.idx, hb.idx) {
                    /* two constant halves fold (bi_opt_constant_fold), the
                     * immediate copied into the COLLECT */
                    let half = |v: u32, s: Swz| if s == Swz::H11 { v >> 16 } else { v & 0xffff };
                    Src::of(Idx::Const(half(x, ha.swz) | half(y, hb.swz) << 16))
                } else if ha.idx == hb.idx && ha.swz == Swz::H00 && hb.swz == Swz::H11 {
                    Src::ssa(alu(p, Op::MovI32, &[ha.swz(Swz::H01)])?)
                } else {
                    Src::ssa(alu(p, Op::MkvecV2i16, &[ha, hb])?)
                };
            }
            Ok(V::Collected(alu(p, Op::Collect, &words)?))
        }
        _ => refused,
    }
}

/// The passes after selection in `bi_compile_variant_nir`'s order, as for a
/// fragment shader, with the blend shader's differences: no push words, no
/// promoted immediate (`inputs.fau.promote_immediates` unset,
/// pan_blend_cso.c:135-139), no helper analysis
/// (bi_helper_invocations.c:178), the blend register allocation and flow.
fn finish<'s>(mut p: Prog<'_>, out: &'s mut [u64], scratch: &Arena<'_>) -> Result<BlendShader<'s>, MaliError> {
    opt::mod_prop_forward(&mut p)?;
    opt::mod_prop_backward(&mut p);
    opt::dce(&mut p);
    opt::lower_opt_instructions(&mut p);
    opt::lower_mkvec_swz(&mut p)?;
    opt::lower_isel(&mut p)?;
    opt::fuse_add_imm(&mut p);
    let mut fau = super::fau::Layout::EMPTY;
    super::fau::lower_constants(&mut p, &mut fau, false)?;
    if fau.count != 0 {
        return Err(MaliError::Defect(super::Defect::FauOverflow));
    }
    sched::pressure_schedule(&mut p, scratch)?;
    let work_reg_count = ra::allocate_blend(&mut p, scratch)?;
    opt::control_flow(&mut p);
    flow::assign_slots(&mut p);
    flow::insert_flow_control_nops(&mut p, false)?;
    flow::merge_flow(&mut p, false);
    flow::mark_last(&mut p);
    let n = pack::pack(&p, out)?;
    Ok(BlendShader { code: &out[..n], work_reg_count })
}
