// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Where a highp value of a mediump fragment shader meets a mediump
//! variable through a kernel the walk already builds at fp32 (contract
//! F-MIXPREC of the host measure; `tests/mali_c1_fmixprec.rs`).
//!
//! GLSL's lower_precision lowers no operation that reads a highp value, so
//! Mesa computes `sin(in0)` of a highp `in0` at fp32 and narrows the result
//! (`f2fmp`) where a mediump variable takes it. The walk's kernels of a
//! varying's lane are the same rows: the kernel on the load's fp32 word,
//! the narrowing after it (`transc_rows`, `exp2_rows`; a mediump varying's
//! own `f2fmp` is gone at the link, so its rows are these too). Nothing is
//! of the wrong width as long as the kernel's result reaches nothing but
//! stores down to a mediump variable ([`stored`]); any other reader would
//! be an fp32 operation in Mesa's program and stays refused.

use super::*;

/// The walk's depth through highp locals and `pow`'s expansion.
const DEPTH: u8 = 6;

/// Every reader of IR value `id` is a whole store to a local, and each
/// highp local that takes it is in turn read by such stores alone: the
/// value stays as it is until a mediump variable takes it, which is where
/// Mesa narrows it. `chain` also admits the next step of `pow`'s
/// expansion ([`kernel`]) as a reader.
fn stored(m: &Module<'_>, id: u32, chain: bool, depth: u8) -> Result<bool, MaliError> {
    if depth > DEPTH {
        return Ok(false);
    }
    let mut readers = 0usize;
    for (at, op) in m.instrs.iter().enumerate() {
        let mut reads = false;
        op.for_each_src(|s| reads |= s.val.0 == id);
        if !reads {
            continue;
        }
        readers += 1;
        let ok = match *op {
            ir::Op::StoreLocal { local, index: None, .. } => {
                super::super::nir::local_class_of(m, local)? != ir::Prec::High || local_stored(m, local, depth + 1)?
            }
            ir::Op::Alu(AluOp::Fmul | AluOp::Fexp2, _) if chain => kernel(m, at as u32, depth + 1)?,
            _ => false,
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(readers > 0)
}

/// Every read of highp local `l` is a whole one that [`stored`] holds for.
fn local_stored(m: &Module<'_>, l: ir::LocalId, depth: u8) -> Result<bool, MaliError> {
    for (at, op) in m.instrs.iter().enumerate() {
        match *op {
            ir::Op::LoadLocal { local, index: None, .. } if local.0 == l.0 => {
                if !stored(m, at as u32, false, depth)? {
                    return Ok(false);
                }
            }
            ir::Op::LoadLocal { local, .. } if local.0 == l.0 => return Ok(false),
            _ => {}
        }
    }
    Ok(true)
}

/// IR value `id` is a scalar kernel whose result is narrowed where Mesa
/// narrows it: `sin`, `cos`, `log2` or `exp2` read by stores alone
/// ([`stored`]), or a step of `pow`'s expansion `exp2(y * log2(x))` whose
/// last step is. One lane only: the narrowings of a vector's lanes are
/// paired another way (not lowered here).
fn kernel(m: &Module<'_>, id: u32, depth: u8) -> Result<bool, MaliError> {
    let v = ir::ValueId(id);
    if width_of(m, v) != 1 {
        return Ok(false);
    }
    let is_log = |s: ir::Src| matches!(m.def(s.val), Some(ir::Op::Alu(AluOp::Flog2, _)));
    match m.def(v) {
        Some(ir::Op::Alu(AluOp::Fsin | AluOp::Fcos | AluOp::Fexp2, _)) => stored(m, id, false, depth),
        Some(ir::Op::Alu(AluOp::Flog2, _)) => stored(m, id, true, depth),
        Some(ir::Op::Alu(AluOp::Fmul, s)) if is_log(s[0]) != is_log(s[1]) => {
            /* the product of `pow`: read by its `exp2` alone */
            let mut exp = true;
            let mut readers = 0usize;
            for op in m.instrs.iter() {
                let mut reads = false;
                op.for_each_src(|s| reads |= s.val.0 == id);
                if reads {
                    readers += 1;
                    exp &= matches!(op, ir::Op::Alu(AluOp::Fexp2, _));
                }
            }
            Ok(exp && readers > 0 && stored(m, id, true, depth)?)
        }
        _ => Ok(false),
    }
}

impl<'s> Fs<'s> {
    /// The operand `v` of the mediump walk's operation `id`, as
    /// [`Fs::fp16_operand`] gives it, except that a highp varying's lane
    /// under a scalar kernel narrowed at its store ([`kernel`]) does not
    /// make the shader mixed: the kernel reads the load's fp32 word and
    /// its result is narrowed after it, Mesa's rows for the highp value
    /// (measured: `sin`, `cos`, `log2`, `exp2` and `pow` of
    /// `highp float in0 = v_in0.z`, `tests/mali_c1_fmixprec.rs`).
    pub(super) fn kernel_operand(&mut self, m: &Module<'_>, id: u32, v: Val) -> Result<Val, MaliError> {
        if self.hp_lane(v) && self.varying_lane(v) && kernel(m, id, 0)? {
            return Ok(v);
        }
        Ok(self.fp16_operand(v))
    }

    /// `v` is a value a highp local may hold without the shader being
    /// mixed, beside the island's own ([`highp_locals_copy`]): a kernel's
    /// result on highp varyings' lanes ([`Fs::kernel_operand`]), or the
    /// island's value the walk narrowed already (`acos`'s and `asin`'s
    /// polynomial, [`asincos`]), given that the local is read by stores
    /// alone ([`narrowed_stores`]).
    pub(super) fn narrowed_kernel(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        let nd = self.nir.nodes[n as usize];
        match nd.kind {
            Kind::Alu(Alu::F2f16) => nd.bits == 16 && nd.width == 1 && self.hp32_float(nd.src[0]),
            Kind::Alu(op @ (Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2 | Alu::Fpow)) => {
                nd.width == 1 && nd.src[..op.arity()].iter().all(|&s| self.hp_lane(s))
            }
            _ => false,
        }
    }
}

/// Every highp local that holds a narrowed value ([`Fs::narrowed_kernel`])
/// is read by stores alone, down to a mediump variable ([`local_stored`]):
/// the narrowing the walk made is then the one Mesa makes at that
/// variable. A highp reader (fp32 arithmetic on the local in Mesa's
/// program) would read the narrowed value: refused.
pub(super) fn narrowed_stores(f: &Fs<'_>, m: &Module<'_>, vals: &[[Val; 4]]) -> Result<bool, MaliError> {
    for op in m.instrs.iter() {
        let ir::Op::StoreLocal { local, src, write_mask, .. } = *op else { continue };
        let narrowed = (0..4).filter(|&i| write_mask & (1 << i) != 0).any(|i| {
            let v = vals.get(src.val.0 as usize).map_or(Val::Undef, |v| v[src.swizzle[i] as usize & 3]);
            f.narrowed_kernel(v)
        });
        if narrowed && super::super::nir::local_class_of(m, local)? == ir::Prec::High && !local_stored(m, local, 0)? {
            return Ok(false);
        }
    }
    Ok(true)
}
