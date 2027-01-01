// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Scalars a PowerVR fragment program repeats for each component are
//! computed once (`powervr/scalar_share.rs`, issue #1199).
//!
//! `refract` copies its `k`, square root and `k < 0` test across the lanes,
//! and `v.xyz / v.w` its reciprocal; each was computed once a component when
//! a varying was at the start of it. glmark2 refract's main fragment program
//! went from 167 groups to 140 with the merge, 31 temporaries in both. Its
//! text is GPL-3.0 and not in the tree: the shader here has the same calls.
//!
//! Operations are counted in the decoded bytes. Values: every program runs
//! on the byte model (tests/usc_exec) and in the IR interpreter at the same
//! inputs, and `refract` also against the formula written out with one
//! scalar for each term, bit for bit on an R32F target. What may be merged
//! is asked of `share_scalars` with programs written by hand. HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_scalar_share
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ir::{AluOp, IoSlot};
use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::scalar_share::share_scalars;
use yakogl::shaderc::online::powervr::sel::{
    Bank, MachineOp, Mods, OpType, PredArm, SelDst, SelGroup, SelOp, SelSrc, SmpLod, VReg,
};
use yakogl::shaderc::online::powervr::select::Selected;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key_rt, SHC_BLEND_KEY_REPLACE, SHC_RT_F32};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

const RGBA8: u32 = 0;
/// An R32F target: the pixel is the 32 bits of the colour's red.
const R32F: u32 = SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(SHC_RT_F32);

/// A program over the varyings `v` and `w`.
struct Program {
    image: Vec<u8>,
    groups: usize,
    temps: u16,
}

impl Program {
    /// How many groups have an operation called `name`.
    fn count(&self, name: &str) -> usize {
        let mut n = 0;
        for_each_group(&self.image, |_, g| {
            n += usize::from(g.instrs().any(|(_, phase, r)| ops_for(r, phase).any(|o| o.name == name)));
            Ok(())
        })
        .expect("our own bytes decode");
        n
    }

    /// The first pixel output dword.
    fn pixel(&self, p: &[f32; 8]) -> u32 {
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        inp.coeff[0] = 1.0f32.to_bits();
        for (c, x) in p.iter().enumerate() {
            inp.coeff[4 + 4 * c] = x.to_bits();
        }
        let out = usc_exec::run_binary(&self.image, &inp, true).unwrap_or_else(|e| panic!("byte model: {e}"));
        *out.get(&0).expect("pixel output 0")
    }
}

/// `body` compiled for the target `key`. Every program reads all of `v` and
/// `w`, so they sit in the same coefficients in each. For RGBA8 it also runs
/// at every point, against the IR interpreter.
fn compile(body: &str, key: u32) -> Program {
    let src = format!(
        "#version 300 es\nprecision highp float;\nin vec4 v;\nin vec4 w;\n\
         layout(location = 0) out vec4 o;\nvoid main() {{ {body} }}\n"
    );
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(&src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let rec =
            compile_fragment_for(&l.module, &l.reflection, a, key).unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let groups = for_each_group(&image, |_, _| Ok(())).expect("our own bytes decode");
        let p = Program { image, groups, temps: rec.temps as u16 };
        for pt in points().iter().filter(|_| key == RGBA8) {
            let ir_in = usc_exec::ir::IrInputs {
                input: &|slot, lane| {
                    let IoSlot::Varying(loc) = slot else { panic!("input {slot:?}") };
                    pt[4 * usize::from(loc) + lane as usize].to_bits()
                },
                uniform: &|_| panic!("no uniform"),
                marker: &|_| panic!("no sampler"),
            };
            let want = usc_exec::ir::run_ir(&l.module, &ir_in).unwrap_or_else(|e| panic!("the IR: {e}\n{src}"));
            let (_, lanes) = want.outputs.iter().find(|(s, _)| *s == IoSlot::FragColor(0)).expect("a colour");
            let px = lanes.iter().rev().fold(0, |px, x| {
                let x = f32::from_bits(x.expect("stored").0);
                px << 8 | (x.clamp(0.0, 1.0) * 255.0).round() as u32
            });
            assert_eq!(p.pixel(pt), px, "the pixel at {pt:?}\n{src}");
        }
        p
    })
    .unwrap()
}

/// `v` then `w`: values of both signs, none zero, up to 1.5.
fn points() -> Vec<[f32; 8]> {
    (0..64i32)
        .map(|k| std::array::from_fn(|c| ((k * (7 + 4 * c as i32) + 3 * c as i32) % 47 - 23) as f32 / 16.0 + 0.01))
        .collect()
}

const ETA: f32 = 1.25;

/// `k` of `refract(v.xyz, w.xyz, ETA)`.
fn k_of(p: &[f32; 8]) -> f32 {
    let d = p[0] * p[4] + p[1] * p[5] + p[2] * p[6];
    1.0 - ETA * ETA * (1.0 - d * d)
}

/// The formula with each scalar term computed once, in the built-in's order.
const BY_HAND: &str = "float d = dot(w.xyz, v.xyz); float k = 1.0 - 1.25 * 1.25 * (1.0 - d * d); \
                       float s = 1.25 * d + sqrt(k); vec3 r = k < 0.0 ? vec3(0.0) : 1.25 * v.xyz - s * w.xyz;";

#[test]
fn a_refract_call_takes_one_square_root_and_one_test() {
    let call = "vec3 r = refract(v.xyz, w.xyz, 1.25);";
    let out = "o = vec4(r * 0.5 + 0.5, v.w * w.w);";
    let none = compile(&format!("vec3 r = v.xyz * w.xyz; {out}"), RGBA8);
    let one = compile(&format!("{call} {out}"), RGBA8);
    let hand = compile(&format!("{BY_HAND} {out}"), RGBA8);
    assert_eq!((none.count("frsq"), one.count("frsq"), hand.count("frsq")), (0, 1, 1));
    /* one component of the result has the one `k < 0`; each further one only
     * its select */
    let red = compile("vec3 r = refract(v.xyz, w.xyz, 1.25); o = vec4(r.x * 0.5 + 0.5, v.w * w.w, 0.0, 1.0);", RGBA8);
    assert_eq!(one.count("tst") - red.count("tst"), one.count("movc") - red.count("movc"));
    assert_eq!(one.count("movc") - red.count("movc"), 2);
    assert!(one.groups <= hand.groups, "{} groups, {} by hand", one.groups, hand.groups);

    /* the second call starts from the first's result, as glmark2's does */
    let two = compile(&format!("{call} r = refract(r + v.xyz, normalize(w.xyz), 0.8); {out}"), RGBA8);
    assert_eq!(two.count("frsq"), 3, "two square roots and the normalize");
}

#[test]
fn refract_has_the_same_bits_as_its_formula() {
    let (neg, pos) = points().iter().partition::<Vec<[f32; 8]>, _>(|p| k_of(p) < 0.0);
    assert!(neg.len() > 9 && pos.len() > 9, "{} points with k < 0, {} without", neg.len(), pos.len());
    for c in ["x", "y", "z"] {
        let out = format!("o = vec4(r.{c}, v.w, w.w, 1.0);");
        let call = compile(&format!("vec3 r = refract(v.xyz, w.xyz, 1.25); {out}"), R32F);
        let hand = compile(&format!("{BY_HAND} {out}"), R32F);
        for p in neg.iter().chain(&pos) {
            assert_eq!(call.pixel(p), hand.pixel(p), "r.{c} at {p:?}, k = {}", k_of(p));
            if k_of(p) < 0.0 {
                assert_eq!(call.pixel(p), 0, "total internal reflection at {p:?}");
            }
        }
    }
}

#[test]
fn a_division_by_one_component_takes_one_reciprocal() {
    let p = compile("vec3 q = v.xyz / v.w; o = vec4(q * w.xyz, w.w);", RGBA8);
    assert_eq!(p.count("frcp"), 1);
    let p = compile("vec3 q = v.xyz / v.w + w.xyz / w.w; o = vec4(q, 1.0);", RGBA8);
    assert_eq!(p.count("frcp"), 2);
}

/// The divisor changes between two divisions, always, in an arm, in a loop.
#[test]
fn an_overwritten_source_is_read_again() {
    for (change, most) in
        [("f += w.y;", 2), ("if (w.x > 0.0) f = w.y;", 2), ("for (int i = 0; i < int(w.w * 3.0); i++) f *= w.y;", 2)]
    {
        let body = format!("float f = v.w; vec3 a = v.xyz / f; {change} vec3 b = v.xyz / f; o = vec4(a * b, w.z);");
        let p = compile(&body, RGBA8);
        assert_eq!(p.count("frcp"), most, "{body}");
    }
}

/// A merged value is held until its last reader. Where that takes a register
/// more, the program keeps the operation repeated.
#[test]
fn a_merge_that_costs_a_register_is_not_made() {
    /* `v.x * w.x` at the start and at the end, and every register in use in
     * between */
    let body = |last: &str| {
        format!(
            "float a = sin(v.x * w.x); vec4 p = v * w.wzyx + a; vec4 q = p.yzwx * p; \
             vec4 r = q * p.zwxy + p; p = q * r.wzyx + r; o = vec4(dot(p, r) * ({last}));"
        )
    };
    let (again, other) = (compile(&body("v.x * w.x"), RGBA8), compile(&body("v.x * w.y"), RGBA8));
    assert!(again.temps <= other.temps, "{} temporaries, {} with nothing to merge", again.temps, other.temps);
    assert!(again.groups <= other.groups);
}

/* Programs as the chain hands them to the pass. */

fn virt(v: u32) -> Option<SelSrc> {
    Some(SelSrc::Virtual { v: VReg(v), mods: Mods::default() })
}

fn fixed(bank: Bank, reg: u16) -> Option<SelSrc> {
    Some(SelSrc::Fixed { bank, reg, mods: Mods::default() })
}

fn group(op: SelOp, dst: Option<u32>, srcs: [Option<SelSrc>; 3]) -> SelGroup {
    SelGroup { op, ty: OpType::F32, dst: dst.map(|d| SelDst::Virtual(VReg(d))), srcs }
}

/// `dst = a * b`.
fn mul(dst: u32, a: Option<SelSrc>, b: Option<SelSrc>) -> SelGroup {
    group(SelOp::Alu(AluOp::Fmul), Some(dst), [a, b, None])
}

/// `v = <shared 9>`.
fn write(v: u32) -> SelGroup {
    group(SelOp::Copy, Some(v), [fixed(Bank::Shared, 9), None, None])
}

fn mark(op: SelOp) -> SelGroup {
    group(op, None, [None; 3])
}

/// How many groups the pass removes, and what the output reads after it.
fn merged(groups: &[SelGroup], out: u32) -> (u32, Option<SelSrc>) {
    let outputs = [(IoSlot::FragColor(0), [virt(out), None, None, None])];
    let sel = Selected { groups, vregs: 64, outputs: &outputs, inputs: &[], discard: None, alpha_to_one: None };
    let mut buf = vec![0u8; 64 << 10];
    let arena = Arena::new(&mut buf);
    let (p, n) = share_scalars(&sel, &arena).expect("merges");
    assert_eq!(p.groups.len() + n as usize, groups.len());
    (n, p.outputs[0].1[0])
}

const V: Option<SelSrc> =
    Some(SelSrc::Fixed { bank: Bank::Temp, reg: 1, mods: Mods { neg: false, abs: false, flr: false } });

#[test]
fn equal_operations_on_a_varying_are_merged_down_the_chain() {
    let g = [mul(10, V, V), mul(11, V, V), mul(12, virt(10), V), mul(13, virt(11), V)];
    assert_eq!(merged(&g, 13), (2, virt(12)));
}

#[test]
fn another_operation_type_modifier_or_source_is_not_merged() {
    let neg = Some(SelSrc::Fixed { bank: Bank::Temp, reg: 1, mods: Mods { neg: true, ..Mods::default() } });
    for other in [
        mul(11, V, neg),
        mul(11, V, fixed(Bank::Temp, 2)),
        group(SelOp::Alu(AluOp::Fadd), Some(11), [V, V, None]),
        SelGroup { ty: OpType::U32, ..mul(11, V, V) },
    ] {
        assert_eq!(merged(&[mul(10, V, V), other], 11), (0, virt(11)), "{other:?}");
    }
}

#[test]
fn a_source_written_in_between_keeps_both() {
    /* value 1 is a local's home, written twice */
    let sq = |d| mul(d, virt(1), virt(1));
    assert_eq!(merged(&[write(1), write(1), sq(10), sq(11)], 11), (1, virt(10)), "written only before");
    assert_eq!(merged(&[write(1), sq(10), write(1), sq(11)], 11), (0, virt(11)));
    /* after the second, a third may read what the second did */
    assert_eq!(merged(&[write(1), sq(10), write(1), sq(11), sq(12)], 12), (1, virt(11)));
    /* a fixed temporary some group writes */
    let w = SelGroup { dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: 1 }), ..write(0) };
    assert_eq!(merged(&[mul(10, V, V), w, mul(11, V, V)], 11), (0, virt(11)));
    /* the destination has a second writer: a home, not a name */
    assert_eq!(merged(&[mul(10, V, V), mul(11, V, V), write(11)], 11), (0, virt(11)));
}

#[test]
fn an_arm_or_a_loop_offers_nothing_past_its_end() {
    use PredArm::{Else, End, Then};
    let pred = |a| mark(SelOp::Pred(a));
    let (top, back) = (mark(SelOp::LoopBegin), mark(SelOp::LoopEnd));
    let sq = |d| mul(d, V, V);
    assert_eq!(merged(&[pred(Then), sq(10), pred(Else), sq(11), pred(End), sq(12)], 12), (0, virt(12)));
    assert_eq!(merged(&[sq(10), pred(Then), sq(11), pred(Else), sq(12), pred(End), sq(13)], 13), (3, virt(10)));
    assert_eq!(merged(&[top, sq(10), back, sq(11)], 11), (0, virt(11)));
    assert_eq!(merged(&[sq(10), top, sq(11), back], 11), (1, virt(10)));
    /* the loop writes the source after the read: the next pass differs */
    let home = |d| mul(d, virt(1), virt(1));
    assert_eq!(merged(&[write(1), home(10), top, home(11), write(1), back], 11), (0, virt(11)));
    /* in one pass, before that write */
    assert_eq!(merged(&[write(1), top, home(10), home(11), write(1), back], 11), (1, virt(10)));
    /* the second value is read by the next pass before it is made again */
    let carried = mul(20, virt(11), virt(11));
    assert_eq!(merged(&[top, home(10), carried, home(11), back], 11), (0, virt(11)));
}

#[test]
fn look_ups_derivatives_and_predicates_are_not_merged() {
    let smp = SelOp::Sample {
        binding: 0,
        proj: false,
        lod: SmpLod::Implicit,
        fetch: false,
        offset: None,
        cube: false,
        layer: false,
        gather: false,
        ms: false,
    };
    for op in [
        smp,
        SelOp::Alu(AluOp::Fddx),
        SelOp::Alu(AluOp::Fddy),
        SelOp::Machine(MachineOp::PckCov),
        SelOp::Machine(MachineOp::SavMsk),
        SelOp::Machine(MachineOp::PselOne),
        SelOp::Ld { burst: 1 },
    ] {
        let of = |d| group(op, Some(d), [V, None, None]);
        assert_eq!(merged(&[of(10), of(20)], 20), (0, virt(20)), "{op:?}");
    }
    /* a word of a sample's data block stays in its run */
    let word = |d| group(SelOp::Copy, Some(d), [V, None, None]);
    let fetch = group(smp, Some(30), [fixed(Bank::Shared, 0), virt(10), fixed(Bank::Shared, 8)]);
    assert_eq!(merged(&[word(10), word(11), fetch, word(20)], 20), (0, virt(20)));
}
