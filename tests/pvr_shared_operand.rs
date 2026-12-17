// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A uniform read in place by the PowerVR's arithmetic (issue #29205).
//!
//! Mesa's pco reads a shared register (a uniform) directly from source slots
//! `s0`, `s2` and `s3` (`ref_src_map_valid`) and moves it into a temporary
//! only for another slot. `prepare::SHARED_SLOTS` is that table. Before, our
//! compiler moved every uniform an arithmetic operation read, and CSE kept
//! the moved value for its later readers: on Mapbox's line vertex shader
//! those temporaries were 20 of the 63 at its peak.
//!
//! Three things are checked here:
//!
//! - the table is the encoder's: a source section holds a shared register
//!   in exactly the slots the table names;
//! - every operation kind the builder emits takes a uniform in each operand
//!   the rule allows, and the group names it in an allowed slot; in an
//!   operand the rule does not allow, the builder refuses it;
//! - a shader whose arithmetic reads uniforms in every allowed slot computes,
//!   on the byte model, what the GLSL says, and its groups read the uniforms
//!   in place.
//!
//! Whether the silicon reads a uniform in these slots as the encoding says
//! is gl_test case 253 (`sharedsrc`), on the board. HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_shared_operand
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

mod usc_exec;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, CStr, CString};
use yakogl::shaderc::online::ir::AluOp;
use yakogl::shaderc::online::powervr::assemble::build_group;
use yakogl::shaderc::online::powervr::decode::{decode_group, for_each_group, Group};
use yakogl::shaderc::online::powervr::encode::encode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::legalise::choose_src_variant;
use yakogl::shaderc::online::powervr::operands::{srcs, Operand};
use yakogl::shaderc::online::powervr::prepare::{template_shared_ok, SHARED_SLOTS};
use yakogl::shaderc::online::powervr::sel::{
    Bank, FloatTest, MachineOp, Mods, OpType, SelDst, SelGroup, SelOp, SelSrc, Trig,
};
use yakogl::shaderc::online::powervr::shapes::{template_for, Arg};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_VERTEX};

const SHARED: u32 = 4;
const UNIFORM_REG: u16 = 37;

/// The table is what the encoder can hold: for each true slot, some source
/// variant has a bank field wide enough for the shared file exactly when the
/// table says the slot may name one.
#[test]
fn the_shared_slots_are_the_encoders() {
    for (slot, allowed) in SHARED_SLOTS.iter().enumerate() {
        let mut ops = [None; 6];
        ops[slot] = Some(Operand { bank: SHARED, index: 255 });
        assert_eq!(choose_src_variant(&ops, 0).is_ok(), *allowed, "slot s{slot}");
    }
}

/// The single-operation groups: their operand `i` is their slot `s<i>`.
const SINGLE: &[AluOp] = &[
    AluOp::Fadd,
    AluOp::Fmul,
    AluOp::Ffma,
    AluOp::Frcp,
    AluOp::Frsq,
    AluOp::Fexp2,
    AluOp::Flog2,
    AluOp::Fddx,
    AluOp::Fddy,
];

/// Every operation the builder makes from a template.
fn template_ops() -> Vec<SelOp> {
    use AluOp::*;
    let alu = [
        Fmin, Fmax, Bcsel, Flt, Fle, Feq, Fne, Ilt, Ile, Ieq, Ine, Iadd, Imul, I2f, F2i, Ineg, Fsign, Ior, Iand, Ixor,
        Inot, Ult, Ule, Imin, Imax, Umin, Umax, Ushr, U2f, F2u, Ishl, Ishr, Fceil,
    ];
    let machine = [
        MachineOp::Ubfe,
        MachineOp::PckCov,
        MachineOp::FredA(Trig::Sin),
        MachineOp::FredA(Trig::Cos),
        MachineOp::FredB(Trig::Sin),
        MachineOp::FredB(Trig::Cos),
        MachineOp::Fsinc(Trig::Sin),
        MachineOp::PselTrig,
        MachineOp::AlphaTst,
        MachineOp::Scmp(FloatTest::Lt),
        MachineOp::Scmp(FloatTest::Ge),
        MachineOp::Scmp(FloatTest::Eq),
        MachineOp::Scmp(FloatTest::Ne),
        MachineOp::LoopTest,
        MachineOp::Ushr,
        MachineOp::Tstz,
        MachineOp::Iabs,
        MachineOp::Fsat,
        MachineOp::U2f,
        MachineOp::F2u,
        MachineOp::Uge,
        MachineOp::UmulHi,
    ];
    let mut v: Vec<SelOp> = alu.into_iter().map(SelOp::Alu).collect();
    v.extend(machine.into_iter().map(SelOp::Machine));
    for op in &v {
        assert!(template_for(*op).is_some(), "{op:?} has no template");
    }
    v
}

fn encode(g: &Group) -> Vec<u8> {
    let mut out = vec![0u8; g.total];
    assert_eq!(encode_group(g, &mut out, 0), Ok(g.total));
    out
}

/// `op` with operand `uniform` a shared register and the others temporaries.
fn group(op: SelOp, uniform: usize) -> SelGroup {
    let n = op.arity();
    let mut s = [None; 3];
    for (i, x) in s.iter_mut().enumerate().take(n) {
        let (bank, reg) = if i == uniform { (Bank::Shared, UNIFORM_REG) } else { (Bank::Temp, 2 + i as u16) };
        *x = Some(SelSrc::Fixed { bank, reg, mods: Mods::default() });
    }
    let writes = match op {
        SelOp::Alu(_) => true,
        other => template_for(other).is_some_and(|t| t.dst),
    };
    SelGroup { op, ty: OpType::F32, dst: writes.then_some(SelDst::Fixed { bank: Bank::Temp, reg: 9 }), srcs: s }
}

/// Where the encoded group names the uniform: the true slots holding it.
fn uniform_slots(g: &SelGroup) -> Result<BTreeSet<usize>, String> {
    let built = build_group(g).map_err(|e| format!("{e:?}"))?;
    let bytes = encode(&built);
    let back = decode_group(&bytes, 0).map_err(|e| format!("{e:?}"))?;
    let mut at = BTreeSet::new();
    for r in [back.lower, back.upper].iter().flatten() {
        for (slot, o) in srcs(r).iter().enumerate() {
            if *o == Some(Operand { bank: SHARED, index: UNIFORM_REG as u32 }) {
                at.insert(slot);
            }
        }
    }
    Ok(at)
}

/// Each operation kind with a uniform in each of its operands: where the
/// rule allows it the group builds and names the uniform only in allowed
/// slots; where it does not, the builder refuses it. Revert check: a table
/// with `s1` allowed fails here (the builder refuses `fadd`'s second
/// operand).
#[test]
fn every_operation_reads_a_uniform_where_mesa_does() {
    let mut allowed = 0;
    let mut refused = 0;
    let mut kinds: Vec<(SelOp, bool)> = SINGLE.iter().map(|a| (SelOp::Alu(*a), true)).collect();
    kinds.extend(template_ops().into_iter().map(|o| (o, false)));
    for (op, single) in kinds {
        for i in 0..op.arity() {
            /* an operand the template never names (`inot`'s second) */
            if !single && !template_for(op).unwrap().slots.contains(&Some(Arg::Op(i))) {
                continue;
            }
            let ok = if single { SHARED_SLOTS[i] } else { template_shared_ok(template_for(op).unwrap(), i) };
            let got = uniform_slots(&group(op, i));
            if ok {
                let at = got.unwrap_or_else(|e| panic!("{op:?} operand {i}: {e}"));
                assert!(!at.is_empty(), "{op:?} operand {i}: the uniform is in no slot");
                assert!(at.iter().all(|s| SHARED_SLOTS[*s]), "{op:?} operand {i}: in slots {at:?}");
                allowed += 1;
            } else {
                assert!(got.is_err(), "{op:?} operand {i}: built with a uniform in a slot Mesa moves it from");
                refused += 1;
            }
        }
    }
    /* how many of each: a template edit that moves an operand shows here */
    assert_eq!((allowed, refused), (91, 17));
}

/// Vertex shader: uniforms read by arithmetic in each slot that allows it.
/// `u_*` are default uniforms, all in shared registers.
const VS: &str = "#version 300 es
precision highp float;
precision highp int;
uniform vec4 u_a;
uniform vec4 u_b;
uniform ivec4 u_i;
in vec4 a_x;
in ivec4 a_n;
out vec4 v_add;
out vec4 v_mad;
out vec4 v_fn;
out vec4 v_sel;
out vec4 v_int;
void main() {
    v_add = vec4(u_a.x + a_x.x, a_x.y + u_a.y, u_a.z * a_x.z, a_x.w * u_a.w);
    v_mad = vec4(u_a.x * a_x.x + a_x.y, a_x.x * u_a.y + a_x.z, a_x.y * a_x.z + u_a.z, u_a.x * u_a.y + a_x.w);
    v_fn = vec4(1.0 / u_b.x, inversesqrt(u_b.y), exp2(u_b.z), log2(u_b.w));
    v_sel = vec4(min(u_a.x, a_x.x), max(a_x.y, u_a.y), a_x.z < u_a.z ? u_b.x : u_b.y, float(a_x.w >= u_a.w));
    v_int = vec4(float(u_i.x + a_n.x), float(a_n.y * u_i.y), float((u_i.z & a_n.z) | (a_n.w ^ u_i.w)),
                 float(a_n.x < u_i.x ? u_i.y : a_n.y));
    gl_Position = vec4(a_x.xy * u_b.xy, 0.0, 1.0);
}
";

fn compile(src: &str) -> ShcShader {
    let text = CString::new(src).unwrap();
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    // SAFETY: the online back end's entry; valid source, output and log.
    let rc =
        unsafe { SHC_ONLINE.compile.unwrap()(SHC_STAGE_VERTEX, text.as_ptr(), &mut out, log.as_mut_ptr(), log.len()) };
    // SAFETY: the log is NUL-terminated by the entry.
    assert_eq!(rc, 0, "{:?}", unsafe { CStr::from_ptr(log.as_ptr()) });
    out
}

fn image(sh: &ShcShader) -> Vec<u8> {
    sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn name(n: &[c_char]) -> String {
    n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// The operations of groups that read a shared register other than a move.
fn in_place_readers(sh: &ShcShader) -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    for_each_group(&image(sh), |_, g| {
        let reads = [g.lower, g.upper]
            .iter()
            .flatten()
            .any(|r| srcs(r).iter().flatten().any(|o| o.bank == SHARED));
        if reads {
            for (_, phase, r) in g.instrs() {
                if let Some(o) = ops_for(r, phase).next() {
                    if o.name != "mbyp" {
                        found.insert(o.name);
                    }
                }
            }
        }
        Ok(())
    })
    .unwrap();
    found
}

fn f(v: f32) -> u32 {
    v.to_bits()
}

/// One vertex of [`VS`] on the byte model: its outputs by name.
fn run(sh: &ShcShader, u: &BTreeMap<&str, [u32; 4]>, x: [f32; 4], n: [i32; 4]) -> BTreeMap<String, [u32; 4]> {
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    // SAFETY: the record's rows live as long as the compile's keep.
    let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
    for row in rows {
        let v = u[name(&row.name).as_str()];
        inp.shared[row.dword_off as usize..row.dword_off as usize + 4].copy_from_slice(&v);
    }
    for a in &sh.attribs[..sh.num_attribs as usize] {
        let r = a.vi_reg as usize;
        let v: [u32; 4] = match name(&a.name).as_str() {
            "a_x" => x.map(f),
            "a_n" => n.map(|k| k as u32),
            other => panic!("an attribute this test does not feed: {other}"),
        };
        inp.vtxin[r..r + 4].copy_from_slice(&v);
    }
    let out = usc_exec::run_binary(&image(sh), &inp, true).expect("the model runs it");
    let mut by_name = BTreeMap::new();
    for v in &sh.varyings[..sh.num_varyings as usize] {
        let o = v.vtxout_off as u32;
        by_name.insert(name(&v.name), core::array::from_fn(|c| out.get(&(o + c as u32)).copied().unwrap_or(0)));
    }
    by_name.insert("gl_Position".into(), core::array::from_fn(|c| out.get(&(c as u32)).copied().unwrap_or(0)));
    by_name
}

/// [`VS`] on the byte model, for inputs whose results are exact in f32
/// (so a fused and an unfused multiply-add agree): every output is what
/// the GLSL says, and the uniforms are read in place by `fadd`, `fmul`,
/// `fmad`, `frcp`, `frsq`, `fexp`, `flog` and the template groups (`tst`
/// and `movc` of min, max, the select and the compares, the integer
/// pipeline). Revert check: the old rule (no slot reads a uniform) leaves
/// only `mbyp` reading one, and the set below fails.
#[test]
fn a_shader_reading_uniforms_in_place_computes_what_the_glsl_says() {
    let sh = compile(VS);
    let readers = in_place_readers(&sh);
    for op in ["fadd", "fmul", "fmad", "frcp", "frsq", "fexp", "flog", "tst", "movc"] {
        assert!(readers.contains(op), "{op} reads no uniform in place; readers {readers:?}");
    }
    let ua = [1.5f32, -2.0, 0.25, 3.0];
    let ub = [4.0f32, 16.0, 3.0, 8.0];
    let ui = [7i32, -3, 0x0f0f, 0x00ff];
    let u = BTreeMap::from([("u_a", ua.map(f)), ("u_b", ub.map(f)), ("u_i", ui.map(|k| k as u32))]);
    let xs = [[2.0f32, -0.5, 6.0, 3.0], [-1.0, 2.0, 0.0, 2.5], [1.5, -2.0, 0.25, 3.0]];
    let ns = [[1i32, 2, 0x3c3c, 0x5a5a], [9, -4, -1, 0], [-20, 5, 0x00f0, 0x0f00]];
    for x in xs {
        for n in ns {
            let got = run(&sh, &u, x, n);
            let want: BTreeMap<String, [u32; 4]> = BTreeMap::from([
                ("v_add".into(), [ua[0] + x[0], x[1] + ua[1], ua[2] * x[2], x[3] * ua[3]].map(f)),
                (
                    "v_mad".into(),
                    [ua[0] * x[0] + x[1], x[0] * ua[1] + x[2], x[1] * x[2] + ua[2], ua[0] * ua[1] + x[3]].map(f),
                ),
                ("v_fn".into(), [0.25f32, 0.25, 8.0, 3.0].map(f)),
                (
                    "v_sel".into(),
                    [
                        ua[0].min(x[0]),
                        x[1].max(ua[1]),
                        if x[2] < ua[2] { ub[0] } else { ub[1] },
                        if x[3] >= ua[3] { 1.0 } else { 0.0 },
                    ]
                    .map(f),
                ),
                (
                    "v_int".into(),
                    [
                        (ui[0] + n[0]) as f32,
                        (n[1] * ui[1]) as f32,
                        ((ui[2] & n[2]) | (n[3] ^ ui[3])) as f32,
                        (if n[0] < ui[0] { ui[1] } else { n[1] }) as f32,
                    ]
                    .map(f),
                ),
                ("gl_Position".into(), [x[0] * ub[0], x[1] * ub[1], 0.0, 1.0].map(f)),
            ]);
            for (k, w) in want {
                assert_eq!(got[&k], w, "{k}, a_x {x:?}, a_n {n:?}");
            }
        }
    }
}
