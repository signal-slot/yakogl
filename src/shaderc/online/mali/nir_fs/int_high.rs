// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fp32 arm of [`instr_arith`] for a mediump shader's product or sum
//! that GLSL's lower_precision leaves highp because an integer's float is
//! among its leaves ([`int_high`]).
//!
//! lower_precision cannot lower an int (`can_lower_type`,
//! lower_precision.cpp:153-182: `caps->int16` is false), assigning a
//! non-constant int's float makes a constructor's temporary highp
//! (`visit_leave(ir_assignment)`, :585-608), and a child that cannot be
//! lowered makes its parent so (`pop_stack_entry`, :224-283). So `vec4(f,
//! e, float(dg), c) * b + a` of an `int dg = -2` is computed at fp32 even
//! though NIR folds `dg` to a constant long after: the front end's class
//! of the operation is High ([`Module::prec_of`], precision.rs
//! `temp_rule`). A `const int` is folded by `ast_to_hir` first and the tree
//! stays mediump.

use super::*;

/// How many steps [`int_leaf`] goes from the value it is asked about.
const LEAF_STEPS: usize = 16;

/// The IR value `v` is, or is computed from, an integer's float (`I2f`,
/// `U2f`): through float operations and the locals they load, as far as
/// the front end's tree reaches, [`LEAF_STEPS`] at the most.
///
/// Step by step, every value and every local once, at the first step that
/// reaches it. A local's load reads each of its stores and a store of
/// `res += x` loads it again, so a walk of the paths takes the number of
/// stores to the power of the steps.
fn int_leaf(m: &Module<'_>, v: ir::ValueId) -> bool {
    let mut seen = [0u64; MAX_VALUES.div_ceil(64)];
    let mut locals = [0u64; MAX_LOCALS.div_ceil(64)];
    let mut now = [0u64; MAX_VALUES.div_ceil(64)];
    let ask = |v: ir::ValueId, seen: &mut [u64], step: &mut [u64]| {
        let (w, bit) = (v.0 as usize / 64, 1 << (v.0 % 64));
        if seen.get(w).is_some_and(|s| s & bit == 0) {
            seen[w] |= bit;
            step[w] |= bit;
        }
    };
    ask(v, &mut seen, &mut now);
    for _ in 0..=LEAF_STEPS {
        let mut next = [0u64; MAX_VALUES.div_ceil(64)];
        for (w, &word) in now.iter().enumerate() {
            let mut left = word;
            while left != 0 {
                let v = ir::ValueId((w * 64) as u32 + left.trailing_zeros());
                left &= left - 1;
                match m.def(v) {
                    Some(ir::Op::Alu(AluOp::I2f | AluOp::U2f, _)) => return true,
                    Some(ir::Op::Alu(a, s)) => s[..ir_arity(*a)].iter().for_each(|s| ask(s.val, &mut seen, &mut next)),
                    Some(ir::Op::LoadLocal { local, index: None, .. }) => {
                        let (l, bit) = (local.0 as usize / 64, 1 << (local.0 % 64));
                        if locals[l] & bit != 0 {
                            continue;
                        }
                        locals[l] |= bit;
                        for op in m.instrs {
                            if let ir::Op::StoreLocal { local: l, index: None, src, .. } = op {
                                if l == local {
                                    ask(src.val, &mut seen, &mut next);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if next.iter().all(|&w| w == 0) {
            return false;
        }
        now = next;
    }
    false
}

/// The live IR instructions that read value `v`.
fn readers<'a>(f: &'a Fs<'_>, m: &'a Module<'_>, v: ir::ValueId) -> impl Iterator<Item = (usize, &'a ir::Op)> + 'a {
    m.instrs.iter().enumerate().filter(move |&(i, op)| {
        let mut reads = false;
        op.for_each_src(|s| reads |= s.val == v);
        reads && f.ir_live.get(i).copied().unwrap_or(false)
    })
}

/// Every live reader of the highp value `v` (IR instruction `at`) takes it
/// to the colour: the colour's store, the colour's own local whose later
/// loads only the colour's store reads, or a highp product or sum of the
/// same tree that does so in turn. A mediump operation reading it again
/// (deqp scalar_conversion.fragment.11's `b * gl_FragColor * a`) has no
/// reference on this route.
fn to_colour(f: &Fs<'_>, m: &Module<'_>, at: usize, depth: u8) -> bool {
    let v = ir::ValueId(at as u32);
    let mut any = false;
    for (i, op) in readers(f, m, v) {
        any = true;
        let ok = match *op {
            ir::Op::StoreOutput { slot: IoSlot::FragColor(0), .. } => true,
            ir::Op::StoreLocal { local, index: None, .. } if layout::ir_colour_local(m, local) => {
                m.instrs.iter().enumerate().skip(i + 1).all(|(j, l)| match *l {
                    ir::Op::LoadLocal { local: x, .. } if x == local && f.ir_live.get(j) == Some(&true) => {
                        readers(f, m, ir::ValueId(j as u32))
                            .all(|(_, r)| matches!(r, ir::Op::StoreOutput { slot: IoSlot::FragColor(0), .. }))
                    }
                    _ => true,
                })
            }
            ir::Op::Alu(AluOp::Fmul | AluOp::Fadd, _) => {
                depth < 8 && m.prec_of(ir::ValueId(i as u32)) == ir::Prec::High && to_colour(f, m, i, depth + 1)
            }
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    any
}

/// Every live reader of the highp value `v` (IR instruction `at`) is a
/// cube look-up that takes it as its direction. The cube rows read the
/// fp32 lanes as they are and nothing narrows them: Mesa subtracts a
/// varying's lanes from the constants at fp32 (deqp_tc5_rnd_135's
/// `vec3(-2, -5.25, m) - l` of an `int m`: `FADD.f32 r0, 0x40000000.neg,
/// r0^.neg`, `FADD.f32 r1, u2.w0, r1^.neg`, `FADD.f32 r2, u2.w1, r2^.neg`,
/// then `CUBEFACE1 r3, r0, r1, r2`).
fn to_cube(f: &Fs<'_>, m: &Module<'_>, at: usize) -> bool {
    let v = ir::ValueId(at as u32);
    let mut any = false;
    for (_, op) in readers(f, m, v) {
        any = true;
        if !matches!(*op, ir::Op::Tex { dim: ir::TexDim::Cube, coord, .. } if coord.val == v) {
            return false;
        }
    }
    any
}

/// The lanes of IR instruction `at`, an `fmul` or `fadd` `a` of operands
/// `s` and `w` lanes, when lower_precision leaves it highp for an
/// integer's float among its leaves (the module's doc): `None` when it is
/// not such an operation, or one of a form no reference draws, which the
/// fp16 arms take as before.
///
/// Each lane is built at fp32 in lane order, as `nir_lower_alu_width`
/// leaves the vector, and NIR's rules on one value then apply per lane: a
/// product by `-1.0` is an fneg (deqp_dg_global_cond2's `-b.x - 0.5`,
/// `FADD.f32 r0, r0^.neg, 0x38000000.neg.h1`), a product by a zero of
/// either sign is 0.0 before any constant fold (`fmul(nsz)` of
/// nir_opt_algebraic.py:277-278: random.conditionals.fragment.36's
/// `-0.75 * float(0)`, `MOV.i32 r0, 0x0`, not -0.0). The lanes are roots
/// of the highp island ([`Fs::hp32`]): the sum that reads them is the fp32
/// arm's, fused at the late fusion (`FMA.f32`), and the colour's store or
/// its own local narrows each lane (`FADD.f32 rN.h0, rN^, 0x0.neg`).
///
/// Taken only where every operand lane is a constant, a varying's lane as
/// loaded or such a lane already built, and the result reaches the colour
/// alone ([`to_colour`]) or is a cube look-up's direction alone
/// ([`to_cube`], where a negated varying lane is an operand too, negated
/// at fp32 on the load's word): an fp16 operand (Mesa widens it, and folds some
/// lanes back to fp16: random.swizzle.fragment.8,
/// scalar_conversion.fragment.56) or a mediump reader of the result
/// (scalar_conversion.fragment.11) is a form no reference here draws.
#[allow(clippy::too_many_arguments)]
pub(super) fn int_high(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    vals: &[[Val; 4]],
    at: usize,
    w: usize,
    prec: FsPrecision,
) -> Result<Option<[Val; 4]>, MaliError> {
    if prec.highp || m.prec_of(ir::ValueId(at as u32)) != ir::Prec::High {
        return Ok(None);
    }
    if !(0..2).any(|k| int_leaf(m, s[k].val)) {
        return Ok(None);
    }
    let raw = |f: &Fs<'_>, v: Val| f.varying_lane(v) && f.alu_of(v).is_none();
    let cube = to_cube(f, m, at);
    let operand = |f: &Fs<'_>, v: Val| {
        matches!(v, Val::Const(_))
            || raw(f, v)
            || f.int_island(v, 0)
            || (cube && matches!(f.alu_of(v), Some((Alu::Fneg, [x, ..])) if raw(f, x)))
    };
    let lanes = (0..w).take_while(|&i| (0..2).all(|k| lane(vals, s[k], i) != Val::Undef)).count();
    if lanes == 0 || !(0..lanes).all(|i| (0..2).all(|k| operand(f, lane(vals, s[k], i)))) {
        return Ok(None);
    }
    /* a lane that is not a constant's: the operation is built, not folded */
    if (0..lanes).all(|i| (0..2).all(|k| matches!(lane(vals, s[k], i), Val::Const(_)))) {
        return Ok(None);
    }
    if !(cube || to_colour(f, m, at, 0)) {
        return Ok(None);
    }
    let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
    let zero = |v: Val| matches!(v, Val::Const(0 | F32_NEG_ZERO));
    let mut out = [Val::Undef; 4];
    for (i, o) in out.iter_mut().enumerate().take(lanes) {
        let (mut x, mut y) = (lane(vals, s[0], i), lane(vals, s[1], i));
        /* a negated varying lane of a cube direction: the negation of the
         * load's fp32 word, not a widening of the fp16 negation */
        for v in [&mut x, &mut y] {
            if let Some((Alu::Fneg, [r, ..])) = f.alu_of(*v).filter(|_| cube) {
                *v = f.op32(Alu::Fneg, [r, Val::Undef, Val::Undef], at)?;
                if let Val::Lane(n, _) = *v {
                    f.int_hi[n as usize / 64] |= 1 << (n % 64);
                }
            }
        }
        *o = if op == Alu::Fmul && (zero(x) || zero(y)) { Val::Const(0) } else { f.op32(op, [x, y, Val::Undef], at)? };
        if let Val::Lane(n, _) = *o {
            if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(op), bits: 32, .. } if float32_op(op)) {
                f.int_hi[n as usize / 64] |= 1 << (n % 64);
            }
        }
    }
    Ok(Some(out))
}

impl Fs<'_> {
    /// `v` is a lane [`int_high`] built, or fp32 float arithmetic on one:
    /// the integer's highp tree, narrowed where a mediump variable or the
    /// colour takes it.
    pub(super) fn int_island(&self, v: Val, depth: u8) -> bool {
        let Val::Lane(n, _) = v else { return false };
        if self.int_hi[n as usize / 64] >> (n % 64) & 1 != 0 {
            return true;
        }
        let nd = self.nir.nodes[n as usize];
        let Kind::Alu(op) = nd.kind else { return false };
        !self.prec.highp
            && nd.bits == 32
            && depth < 24
            && float32_op(op)
            && nd.src[..op.arity()].iter().any(|&s| self.int_island(s, depth + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaderc::online::{arena::Arena, lower::compile_to_ir, sema::Stage};

    /// [`int_leaf`] as a walk of every path.
    fn by_paths(m: &Module<'_>, v: ir::ValueId, depth: usize) -> bool {
        if depth > LEAF_STEPS {
            return false;
        }
        match m.def(v) {
            Some(ir::Op::Alu(AluOp::I2f | AluOp::U2f, _)) => true,
            Some(ir::Op::Alu(a, s)) => (0..ir_arity(*a)).any(|k| by_paths(m, s[k].val, depth + 1)),
            Some(ir::Op::LoadLocal { local, index: None, .. }) => m.instrs.iter().any(|op| match *op {
                ir::Op::StoreLocal { local: l, index: None, src, .. } if l == *local => by_paths(m, src.val, depth + 1),
                _ => false,
            }),
            _ => false,
        }
    }

    /// A loop keeps `r` and `s` in locals: two sums that read each other,
    /// `n` terms each, an int's float in one of them at `int`.
    fn source(n: usize, int: Option<usize>) -> String {
        let mut b = String::new();
        for i in 0..n {
            let x = if int == Some(i) { "float(k)" } else { "a.x" };
            b += &format!("r = r * 0.5 + {x}; s = s + r * a.y;\n");
        }
        format!(
            "precision mediump float; varying vec4 a; uniform int k; uniform float t;\n\
             void main() {{ float r = a.z; float s = a.w; for (int i = 0; i < 3; i++) {{ if (a.x > t) {{ {b} }} }}\n\
             gl_FragColor = vec4(r, s, r * s, 1.0); }}"
        )
    }

    #[test]
    fn the_steps_find_what_the_paths_find() {
        let (mut yes, mut no) = (0, 0);
        for n in 1..=2 {
            for int in [None, Some(0), Some(n - 1)] {
                let mut buf = vec![0u8; 8 << 20];
                let a = Arena::new(&mut buf);
                let src = source(n, int);
                let l = compile_to_ir(&a, Stage::Fragment, &src).unwrap_or_else(|e| panic!("{}", e.msg));
                for v in 0..l.module.instrs.len() as u32 {
                    let got = int_leaf(&l.module, ir::ValueId(v));
                    assert_eq!(got, by_paths(&l.module, ir::ValueId(v), 0), "n {n} int {int:?} value {v}");
                    *(if got { &mut yes } else { &mut no }) += 1;
                }
            }
        }
        assert!(yes > 20 && no > 20, "{yes} {no}");
    }

    /// Forty stores that each load the local again: the paths are forty to
    /// the eighth.
    #[test]
    fn a_local_stored_often_is_asked_once() {
        let mut buf = vec![0u8; 8 << 20];
        let a = Arena::new(&mut buf);
        let src = source(40, None);
        let l = compile_to_ir(&a, Stage::Fragment, &src).unwrap_or_else(|e| panic!("{}", e.msg));
        let loads = |op: &&ir::Op| matches!(op, ir::Op::LoadLocal { .. });
        assert!(l.module.instrs.iter().filter(loads).count() > 40);
        assert!((0..l.module.instrs.len() as u32).all(|v| !int_leaf(&l.module, ir::ValueId(v))));
    }
}
