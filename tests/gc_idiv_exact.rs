// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 online compiler: 32-bit integer division and remainder are exact
//! for every operand (family gc-idiv-float-quotient, issue #24).
//!
//! The signed divide used to be a float quotient, `i2f(|a|) * rcp(i2f(|b|))`
//! with one +-1 correction, exact only below 2^24: dEQP-GLES3's
//! -1116663081 / -9 gave 124073673 for 124073675 on the GC7000UL at
//! 9bc82915. It is now Mesa's `emit_idiv` (nir_lower_idiv.c) over the exact
//! unsigned divide `builtins::udiv` that Udiv, Umod and Imod already used.
//!
//! Two checks, each against Rust's own wrapping `/` and `%`:
//!
//! 1. The whole back end: an IR module of `Idiv`, `Imod`, `Udiv` and `Umod`
//!    on two integer attributes is selected, passed, allocated and encoded as
//!    `glCompileShader` would, and the ENCODED program runs in the
//!    lane-faithful interpreter (`tests/common`), whose `rcp` is the exact
//!    f32 reciprocal. Edge operands (INT_MIN, -1, 1, +-2^24+-1, 0x7fffffff,
//!    the dEQP pair) and fixed-seed random pairs.
//! 2. The lowered sequence alone (`builtins::lower` / `udiv` / `imod`),
//!    emulated from its `SelInstr` list with a reciprocal that is NOT
//!    exact -- low by up to 2^-16 relative -- because the board's `rcp` is
//!    this core's, not IEEE's. The sequence's two refinements absorb that.
//!    One that is HIGH by a whole ulp does not (the case's comment says
//!    why); that limit is Mesa's too.
//!
//! INT_MIN / -1 overflows; GLSL ES 3.00 leaves it undefined. The sequence
//! answers the wrapped INT_MIN (and remainder 0) and, being plain ALU
//! instructions, never traps. A zero divisor is undefined and not checked.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_idiv_exact
//! ```
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

mod common;
use common::{run, Rng, Run};
use std::collections::HashMap;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ir::{self, AluOp, IoSlot, Op, Src, ValueId};
use yakogl::shaderc::online::select;
use yakogl::shaderc::online::vivante::alloc::{self, Cond, OpType, SelDst, SelInstr, SelSrc, Stage, VReg};
use yakogl::shaderc::online::vivante::build;
use yakogl::shaderc::online::vivante::builtins;
use yakogl::shaderc::online::vivante::isa::{Instr, MAX_FIELDS};

const INT_MIN: i32 = i32::MIN;

/// The operand pairs chosen, not drawn: where a float quotient or an
/// estimate-and-refine sequence goes wrong if it is going to.
fn edge_pairs() -> Vec<(i32, i32)> {
    let mut v = vec![
        (-1_116_663_081, -9),
        (1_116_663_081, 9),
        (-1_116_663_081, 9),
        (INT_MIN, -1),
        (INT_MIN, 1),
        (INT_MIN, INT_MIN),
        (INT_MIN, i32::MAX),
        (i32::MAX, INT_MIN),
        (i32::MAX, 1),
        (i32::MAX, -1),
        (i32::MAX, i32::MAX),
        (i32::MAX, 2),
        (i32::MAX, 3),
        (-1, 1),
        (-1, -1),
        (-1, INT_MIN),
        (0, -1),
        (0, i32::MAX),
        (1, -1),
        (1, i32::MAX),
        (INT_MIN, 3),
        (INT_MIN + 1, -3),
        (1_000_000_007, 65_537),
        (-1_000_000_007, -65_536),
        (0x7fff_ffff, 0xb505),
    ];
    for big in [(1 << 24) - 1, 1 << 24, (1 << 24) + 1] {
        for s in [1, -1] {
            let a = big * s;
            v.extend([(a, 1), (a, -1), (a, 3), (a, -7), (a, (1 << 24) - 1), (i32::MAX, a), (INT_MIN, a), (a, a)]);
        }
    }
    v
}

/// Fixed-seed random pairs: half the magnitudes over the full 32 bits, half
/// a dividend near the top over a divisor with few bits, where a float
/// quotient loses the most. Never a zero divisor.
fn random_pairs(n: usize) -> Vec<(i32, i32)> {
    let mut rng = Rng(0x1d1f_00e5_7c0d_e5a1);
    let word = |r: &mut Rng| (r.next() << 16) ^ r.next();
    (0..n)
        .map(|i| {
            let a = word(&mut rng) as i32;
            let mut b = word(&mut rng) as i32;
            if i % 2 == 1 {
                b >>= rng.next() % 31;
            }
            if b == 0 {
                b = -9;
            }
            (a, b)
        })
        .collect()
}

/// What GLSL means, with INT_MIN / -1 as the wrapped value the sequence gives.
fn want(op: AluOp, a: i32, b: i32) -> u32 {
    match op {
        AluOp::Idiv => a.wrapping_div(b) as u32,
        /* Mesa's irem: the sign of the dividend, which is Rust's `%` */
        AluOp::Imod => a.wrapping_rem(b) as u32,
        AluOp::Udiv => (a as u32) / (b as u32),
        AluOp::Umod => (a as u32) % (b as u32),
        other => panic!("{other:?}"),
    }
}

/// A reciprocal as the emulator's `rcp` computes it.
type Rcp = dyn Fn(f32) -> f32;

const OPS: [AluOp; 4] = [AluOp::Idiv, AluOp::Imod, AluOp::Udiv, AluOp::Umod];

/// The compiled program for one operation: a vertex shader whose two
/// attributes are the operands (four pairs, one a lane) and whose varying 0
/// is the result, through selection, the passes, the allocator and the
/// encoder, as `tests/backend_differential.rs` drives them.
struct Program {
    code: Vec<Instr>,
    consts: Vec<[u32; 4]>,
    a_reg: u8,
    b_reg: u8,
    out_reg: u8,
}

fn build_program(op: AluOp) -> Program {
    let v = |i: u32| Src::id(ValueId(i));
    let instrs = [
        Op::LoadInput { slot: IoSlot::Attrib(0), comps: 4 },
        Op::LoadInput { slot: IoSlot::Attrib(1), comps: 4 },
        Op::Alu(op, [v(0), v(1), v(0)]),
        Op::StoreOutput { slot: IoSlot::Varying(0), src: v(2) },
        Op::LoadInput { slot: IoSlot::Attrib(2), comps: 4 },
        Op::StoreOutput { slot: IoSlot::Position, src: v(4) },
    ];
    let nodes: Vec<ir::Node> =
        (0..instrs.len() as u32).map(|i| ir::Node::Instr(ir::InstrId(i))).chain([ir::Node::Return]).collect();
    let decl = |name: &'static str, kind, location| ir::IoDecl {
        name,
        kind,
        location,
        components: 4,
        interp: ir::INTERP_FLAT,
        gl_type: 0,
        invariant: ir::Invariance::No,
        prec: ir::Prec::None,
        precision: ir::GlslPrecision::None,
        array: false,
    };
    let inputs =
        [decl("a", ir::IoKind::Attribute, 0), decl("b", ir::IoKind::Attribute, 1), decl("p", ir::IoKind::Attribute, 2)];
    let outputs = [decl("q", ir::IoKind::Varying, 0), decl("gl_Position", ir::IoKind::Position, 0)];
    let m = ir::Module {
        instrs: &instrs,
        nodes: &nodes,
        body: ir::Range { first: 0, len: nodes.len() as u32 },
        inputs: &inputs,
        outputs: &outputs,
        ..ir::Module::empty(yakogl::shaderc::SHC_STAGE_VERTEX)
    };
    let mut mem = vec![0u8; 4 << 20];
    let a = Arena::new(&mut mem);
    let sel = select::select(&m, &a).unwrap_or_else(|e| panic!("{op:?} selects: {e:?}"));

    let mut code: Vec<SelInstr> = sel.instrs.to_vec();
    let mut back = sel.back_edges.to_vec();
    let dead = alloc::eliminate_dead(&a, &mut code, &mut back).unwrap();
    code.truncate(code.len() - dead);
    alloc::sink_definitions(&a, &mut code).unwrap();
    let removed = alloc::coalesce_copies(&a, &mut code).unwrap();
    code.truncate(code.len() - removed);

    let outputs: Vec<u8> = sel.io_out.iter().map(|io| io.reg).chain(sel.vs_pos_out_reg).collect();
    let writes = |r: u8| code.iter().any(|s| matches!(s.dst, Some(SelDst::Fixed { reg, .. }) if reg == r));
    let placeable: Vec<u8> = outputs.iter().copied().filter(|r| writes(*r)).collect();
    let fixed: Vec<u8> = outputs.iter().copied().filter(|r| !writes(*r)).collect();
    let mut placed = [alloc::NOT_PLACED; alloc::MAX_TEMPS as usize];
    let mut built = vec![Instr { op: 0, vals: [0; MAX_FIELDS], dont_care: 0 }; code.len()];
    let in_regs: Vec<u8> = sel.io_in.iter().map(|io| io.reg).collect();
    alloc::allocate_and_build_placed(
        &a,
        &code,
        &mut built,
        Stage::Vertex,
        fixed,
        in_regs.iter().copied(),
        &placeable,
        &mut placed,
    )
    .unwrap_or_else(|e| panic!("{op:?} allocates: {e:?}"));
    let dropped = alloc::drop_identity_movs(&a, &mut built, &mut back).unwrap();
    built.truncate(built.len() - dropped);
    let place = |r: u8| placed.get(r as usize).copied().filter(|p| *p != alloc::NOT_PLACED).unwrap_or(r);

    let reg_of = |slot: u8| sel.io_in.iter().find(|io| io.slot == slot).map(|io| io.reg).expect("an attribute read");
    let out = sel.io_out.iter().find(|io| io.slot == 0).expect("varying 0 stored");
    let mut consts = vec![[0u32; 4]; 512];
    for (k, c) in sel.consts.iter().enumerate() {
        assert_ne!(
            c.contents,
            yakogl::shaderc::SHC_VIV_CONST_UNIFORM,
            "{op:?}: the program reads no uniform, only literals"
        );
        consts[k / 4][k % 4] = c.data;
    }
    Program { code: built, consts, a_reg: reg_of(0), b_reg: reg_of(1), out_reg: place(out.reg) }
}

/// Run `p` over `pairs`, four a run, and list every lane that differs.
fn run_program(op: AluOp, p: &Program, pairs: &[(i32, i32)]) -> Vec<String> {
    let mut bad = Vec::new();
    for chunk in pairs.chunks(4) {
        let mut regs = vec![[0u32; 4]; 128];
        for (l, (a, b)) in chunk.iter().enumerate() {
            regs[p.a_reg as usize][l] = *a as u32;
            regs[p.b_reg as usize][l] = *b as u32;
        }
        let Run::Done { regs: got, .. } = run(&p.code, &regs, &p.consts) else {
            panic!("{op:?}: the interpreter does not model the program")
        };
        for (l, (a, b)) in chunk.iter().enumerate() {
            let (g, w) = (got[p.out_reg as usize][l], want(op, *a, *b));
            if g != w {
                bad.push(format!("{op:?}({a}, {b}) = {} ({g:#010x}), want {} ({w:#010x})", g as i32, w as i32));
            }
        }
    }
    bad
}

#[test]
fn the_compiled_program_divides_exactly() {
    let mut pairs = edge_pairs();
    pairs.extend(random_pairs(2000));
    let mut bad = Vec::new();
    for op in OPS {
        let p = build_program(op);
        let names: Vec<&str> = p.code.iter().map(|i| i.op().name).collect();
        assert!(!names.iter().any(|n| *n == "idiv0" || *n == "imod" || *n == "imulhi0"), "{op:?}: {names:?}");
        bad.extend(run_program(op, &p, &pairs));
    }
    assert!(bad.is_empty(), "{} lanes differ:\n{}", bad.len(), bad.join("\n"));
}

/// The dEQP pair, named on its own so a failure reads as the family.
#[test]
fn deqp_minus_1116663081_over_minus_9_is_124073675() {
    let p = build_program(AluOp::Idiv);
    let pairs = [(-1_116_663_081, -9), (INT_MIN, -1), (INT_MIN, 1), (-1, INT_MIN)];
    assert!(run_program(AluOp::Idiv, &p, &pairs).is_empty());
    assert_eq!(want(AluOp::Idiv, -1_116_663_081, -9), 124_073_675);
    assert_eq!(want(AluOp::Idiv, INT_MIN, -1) as i32, INT_MIN, "the wrapped value, not a trap");
    let m = build_program(AluOp::Imod);
    assert!(run_program(AluOp::Imod, &m, &[(-1_116_663_081, -9), (INT_MIN, -1)]).is_empty());
}

/// A `SelInstr` list from `builtins`, run lane by lane on virtual registers,
/// with the reciprocal given by the caller. The same instruction semantics
/// as `tests/common` (TYPE 6 reads integers unsigned; an integer source's
/// neg/abs are wrapping integer negate/abs).
fn emulate(
    code: &[SelInstr],
    init: &HashMap<u32, [u32; 4]>,
    k: [u32; 4],
    rcp: &dyn Fn(f32) -> f32,
) -> HashMap<u32, [u32; 4]> {
    let mut v: HashMap<u32, [u32; 4]> = init.clone();
    for ins in code {
        let name = ins.op.op().name;
        let unsigned = ins.ty == OpType::U32;
        let float = ins.ty == OpType::F32;
        let mut srcs: Vec<[u32; 4]> = Vec::new();
        for s in ins.srcs.iter().flatten() {
            let (base, sw, neg, abs) = match *s {
                SelSrc::Virtual { v: r, swizzle, neg, abs } => {
                    (v.get(&r.0).copied().unwrap_or([0; 4]), swizzle, neg, abs)
                }
                SelSrc::Physical(p) if p.is_immediate() => {
                    let pl = p.imm_payload_bits().unwrap();
                    let bits = match (p.amode >> 1) & 3 {
                        0 => pl << 12,
                        1 => (((pl as i32) << 12) >> 12) as u32,
                        2 => pl,
                        t => panic!("immediate type {t}"),
                    };
                    srcs.push([bits; 4]);
                    continue;
                }
                SelSrc::Physical(p) if p.group == build::RGROUP_UNIFORM_0 => (k, p.swizzle, p.neg, p.abs),
                other => panic!("an operand the emulator does not model: {other:?}"),
            };
            let mut x = [0u32; 4];
            for l in 0..4 {
                let mut e = base[(sw[l] & 3) as usize];
                if float {
                    if abs {
                        e &= 0x7fff_ffff;
                    }
                    if neg {
                        e ^= 0x8000_0000;
                    }
                } else {
                    if abs {
                        e = (e as i32).unsigned_abs();
                    }
                    if neg {
                        e = (e as i32).wrapping_neg() as u32;
                    }
                }
                x[l] = e;
            }
            srcs.push(x);
        }
        let (s0, s1, s2) = (srcs[0], srcs.get(1).copied().unwrap_or([0; 4]), srcs.get(2).copied().unwrap_or([0; 4]));
        let f = f32::from_bits;
        let test = |c: Option<Cond>, a: u32, b: u32| -> bool {
            let (ai, bi) = (a as i32, b as i32);
            match c.expect("a condition") {
                Cond::Nz => a != 0,
                Cond::Ge if unsigned => a >= b,
                Cond::Ge => ai >= bi,
                Cond::Lt if unsigned => a < b,
                Cond::Lt => ai < bi,
                other => panic!("{other:?}"),
            }
        };
        let r: [u32; 4] = match name {
            "mov" => s0,
            "iabs" => s0.map(|e| (e as i32).wrapping_abs() as u32),
            "i2f" if unsigned => s0.map(|e| (e as f32).to_bits()),
            "i2f" => s0.map(|e| (e as i32 as f32).to_bits()),
            "f2i" if unsigned => s0.map(|e| f(e) as u32),
            "f2i" => s0.map(|e| f(e) as i32 as u32),
            "rcp" => [rcp(f(s0[0])).to_bits(); 4],
            "mul" => core::array::from_fn(|l| (f(s0[l]) * f(s1[l])).to_bits()),
            "add" if float => core::array::from_fn(|l| (f(s0[l]) + f(s1[l])).to_bits()),
            "add" => core::array::from_fn(|l| s0[l].wrapping_add(s1[l])),
            "imullo0" => [s0[0].wrapping_mul(s1[0]); 4],
            "and" => core::array::from_fn(|l| s0[l] & s1[l]),
            "or" => core::array::from_fn(|l| s0[l] | s1[l]),
            "xor" => core::array::from_fn(|l| s0[l] ^ s1[l]),
            "rshift" if unsigned => core::array::from_fn(|l| s0[l].wrapping_shr(s1[l])),
            "cmp" => core::array::from_fn(|l| if test(ins.cond, s0[l], s1[l]) { s2[l] } else { 0 }),
            "select" => core::array::from_fn(|l| if test(ins.cond, s0[l], s1[l]) { s1[l] } else { s2[l] }),
            other => panic!("an instruction the emulator does not model: {other} ({:?})", ins.ty),
        };
        let (dv, mask) = match ins.dst.expect("every lowered instruction writes") {
            SelDst::Virtual { v, write_mask } => (v.0, write_mask),
            other => panic!("{other:?}"),
        };
        let e = v.entry(dv).or_insert([0; 4]);
        for l in 0..4 {
            if mask & (1 << l) != 0 {
                e[l] = r[l];
            }
        }
    }
    v
}

/// Lower `op` on virtual registers 1 (a) and 2 (b) into register 0, the way
/// selection calls `builtins` (`select.rs` `alu`): `Udiv`, `Umod` and `Imod`
/// with the scale from the constant file, `Idiv` through `lower`.
fn lowered(op: AluOp) -> Vec<SelInstr> {
    let mut code = Vec::new();
    let mut next = 100u32;
    let dst = SelDst::Virtual { v: VReg(0), write_mask: 0xf };
    let srcs = [
        SelSrc::Virtual { v: VReg(1), swizzle: [0, 1, 2, 3], neg: false, abs: false },
        SelSrc::Virtual { v: VReg(2), swizzle: [0, 1, 2, 3], neg: false, abs: false },
    ];
    let k = SelSrc::Physical(build::Src::reg(build::RGROUP_UNIFORM_0, 0));
    let mut out = |i: SelInstr| code.push(i);
    let mut fresh = || {
        next += 1;
        VReg(next)
    };
    match op {
        AluOp::Idiv => builtins::lower(op, OpType::S32, dst, &srcs, &mut out, &mut fresh),
        AluOp::Imod => builtins::imod(dst, &srcs, k, &mut out, &mut fresh),
        _ => builtins::udiv(op == AluOp::Umod, dst, &srcs, k, &mut out, &mut fresh),
    }
    .unwrap_or_else(|e| panic!("{op:?} lowers: {e:?}"));
    code
}

#[test]
fn the_lowered_sequence_is_exact_with_an_inexact_reciprocal() {
    let k = [builtins::UDIV_RCP_SCALE_BITS; 4];
    /* Exact; low by 2^-16, 2^-20 and one ulp. Not high: the Newton step
     * needs the scaled estimate below 2^32 / b (what the scale's 512 below
     * 2^32 buys), so a reciprocal a whole ulp high doubles the quotient --
     * in Udiv, Umod and Imod as in Mesa's emit_udiv, which etnaviv runs on
     * this core. The emulator showed it; the board's rcp has to be within
     * that margin, and its rerun measures it. Low by 2^-12 is past the two
     * refinements (the squared error times 2^32 is 2^8). */
    let low = |e: f32| move |x: f32| (1.0 / x) * (1.0 - e);
    let rcps: [(&str, Box<Rcp>); 4] = [
        ("exact", Box::new(|x: f32| 1.0 / x)),
        ("2^-16 low", Box::new(low(1.0 / 65_536.0))),
        ("2^-20 low", Box::new(low(1.0 / 1_048_576.0))),
        ("1 ulp low", Box::new(|x: f32| f32::from_bits((1.0 / x).to_bits() - 1))),
    ];
    let mut pairs = edge_pairs();
    pairs.extend(random_pairs(400));
    let mut bad = Vec::new();
    for op in OPS {
        let code = lowered(op);
        for (rname, rcp) in &rcps {
            for chunk in pairs.chunks(4) {
                let mut init = HashMap::new();
                let mut a = [0u32; 4];
                let mut b = [1u32; 4];
                for (l, (x, y)) in chunk.iter().enumerate() {
                    a[l] = *x as u32;
                    b[l] = *y as u32;
                }
                init.insert(1, a);
                init.insert(2, b);
                let got = emulate(&code, &init, k, rcp.as_ref())[&0];
                for (l, (x, y)) in chunk.iter().enumerate() {
                    let w = want(op, *x, *y);
                    if got[l] != w {
                        bad.push(format!("{rname}: {op:?}({x}, {y}) = {}, want {}", got[l] as i32, w as i32));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} lanes differ:\n{}", bad.len(), bad.join("\n"));
}
