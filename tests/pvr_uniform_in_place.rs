// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR compiler reads a uniform where it is in `fmad` slots 0 and 2
//! and `fmul` slot 0, the forms gl_test case 270 passed on the AM62P
//! (tools/cts/log/2026-12-31-am62p-gltest-b4639cc2), and through a temporary
//! everywhere else (`powervr/prepare.rs`, `uniform_in_place`).
//!
//! * `the_compiler_emits_the_words_the_board_ran`: each form of the case, its
//!   uniforms handed to the compiler as operands, comes out as the `direct`
//!   program in gl_test.c, word for word (the words
//!   tests/pvr_uniform_in_place_words.rs pins); past sh255 no register is
//!   named directly.
//! * `in_place_and_copied_compute_the_same_bits`: each form against the same
//!   program with a move in front of every uniform, both run on the byte
//!   model (tests/usc_exec) over zeros of both signs, infinities, a NaN and
//!   ordinary values.
//! * the others compile GLSL and count which groups read the shared file. A
//!   uniform's value is checked against the same shader reading it from a
//!   varying.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_uniform_in_place
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ir::AluOp;
use yakogl::shaderc::online::powervr::alloc::{allocate, Boundary};
use yakogl::shaderc::online::powervr::assemble::build_fragment_shader_packed;
use yakogl::shaderc::online::powervr::chain::{compile_fragment_for, LIMITS};
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::fragment::{IterMode, Iterated};
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::srcs;
use yakogl::shaderc::online::powervr::prepare::{index_high_shared, prepare_counted, share_common};
use yakogl::shaderc::online::powervr::sel::{Bank, Mods, OpType, SelDst, SelGroup, SelOp, SelSrc, VReg};
use yakogl::shaderc::online::powervr::select::Selected;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key_rt, SHC_BLEND_KEY_REPLACE, SHC_RT_F32};

mod usc_exec;

/* ---- the forms of case 270 ------------------------------------------------ */

const GL_TEST_C: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/driver/tools/pvrlab/gl_test.c");

/// gl_test.c's operand numbers below zero (the varying's two components, the
/// value of the step before) and its modifier bits.
const X: i32 = -1;
const Y: i32 = -2;
const NEG_A: i32 = 1;
const ABS_A: i32 = 2;
const NEG_C: i32 = 4;
const IS_MUL: i32 = 8;

const FORMS: [&str; 10] =
    ["fmad_s0", "fmad_s2", "fmad_s0s2", "fmad_same", "fmul_s0", "neg", "abs", "negabs", "long", "high"];

/// The numbers in gl_test.c's array `name`.
fn numbers(c: &str, decl: &str) -> Vec<i64> {
    let from = c.find(decl).unwrap_or_else(|| panic!("{decl} in gl_test.c")) + decl.len();
    let body = &c[from..from + c[from..].find("};").expect("the array ends")];
    body.split(|x: char| !(x.is_ascii_alphanumeric() || x == '-'))
        .filter(|w| !w.is_empty())
        .map(|w| match w.strip_prefix("0x") {
            Some(h) => i64::from_str_radix(h, 16).expect("a hex word"),
            None => w.parse().expect("a number"),
        })
        .collect()
}

/// A form's steps, `{ a, b, c, mods }` each.
fn steps(c: &str, form: &str) -> Vec<[i32; 4]> {
    let n = numbers(c, &format!("static const struct uip_step uip_{form}_steps[] = {{"));
    n.as_chunks::<4>().0.iter().map(|s| s.map(|x| x as i32)).collect()
}

fn fixed(bank: Bank, reg: u16, mods: Mods) -> SelSrc {
    SelSrc::Fixed { bank, reg, mods }
}

/// How a form's uniforms reach the compiler.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Uniforms {
    /// As operands, in the case's slots.
    Operands,
    /// As operands, a uniform factor second.
    Swapped,
    /// Each moved into a value of its own first.
    Moved,
}

/// The form as selection would hand it over: `v_uv` in temporaries 0 and 1,
/// each step's value in 2.
fn selected(steps: &[[i32; 4]], how: Uniforms) -> Vec<SelGroup> {
    let mut out = Vec::new();
    for &[a, b, c, bits] in steps {
        let uniform = a >= 0;
        let mut operand = |v: i32, mods: Mods| match v {
            X => fixed(Bank::Temp, 0, mods),
            Y => fixed(Bank::Temp, 1, mods),
            v if v < 0 => fixed(Bank::Temp, 2, mods),
            k if how != Uniforms::Moved => fixed(Bank::Shared, k as u16, mods),
            k => {
                let v = VReg(out.len() as u32);
                out.push(SelGroup {
                    op: SelOp::Copy,
                    ty: OpType::F32,
                    dst: Some(SelDst::Virtual(v)),
                    srcs: [Some(fixed(Bank::Shared, k as u16, Mods::default())), None, None],
                });
                SelSrc::Virtual { v, mods }
            }
        };
        let a = operand(a, Mods { neg: bits & NEG_A != 0, abs: bits & ABS_A != 0, flr: false });
        let b = operand(b, Mods::default());
        let c = (bits & IS_MUL == 0).then(|| operand(c, Mods { neg: bits & NEG_C != 0, ..Mods::default() }));
        out.push(SelGroup {
            op: SelOp::Alu(if c.is_some() { AluOp::Ffma } else { AluOp::Fmul }),
            ty: OpType::F32,
            dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: 2 }),
            srcs: if how == Uniforms::Swapped && uniform { [Some(b), Some(a), c] } else { [Some(a), Some(b), c] },
        });
    }
    out
}

/// `groups` through the compiler's passes, in the case's frame: `v_uv`
/// iterated, the last value's bits written to pixel output 0.
fn program(groups: &[SelGroup]) -> Vec<u32> {
    let mut scratch = vec![0u8; 1 << 20];
    let a = Arena::new(&mut scratch);
    let vregs = groups.len() as u32;
    let sel = Selected { groups, vregs, outputs: &[], inputs: &[], discard: None, alpha_to_one: None };
    let sel = prepare_counted(&sel, &a).expect("prepares").0;
    let sel = index_high_shared(&share_common(&sel, &a).expect("shares"), &a).expect("indexes");
    let pinned = (0..3).map(|r| (Bank::Temp, r));
    let al = allocate(sel.groups, LIMITS, pinned, Boundary::NONE, &a).expect("allocates");
    let uv = Iterated { dest: 0, coff: 4, woff: 0, count: 2, mode: IterMode::Perspective };
    let mut buf = vec![0u8; 16 << 10];
    let (len, _) = build_fragment_shader_packed(&[uv], al.groups, &[(Bank::Temp, 2)], None, al.temps, &mut buf)
        .expect("every group has an encoding");
    buf[..len].as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn the_compiler_emits_the_words_the_board_ran() {
    let c = std::fs::read_to_string(GL_TEST_C).expect("gl_test.c");
    for form in FORMS {
        let ran: Vec<u32> =
            numbers(&c, &format!("static const uint32_t uip_{form}_direct[] = {{")).iter().map(|w| *w as u32).collect();
        for how in [Uniforms::Operands, Uniforms::Swapped] {
            let ours = program(&selected(&steps(&c, form), how));
            if form == "high" {
                let reads = reads(&bytes(&ours));
                assert!(reads.iter().all(|r| r.op == "mbyp"), "past sh255 through idx0: {reads:?}");
                assert_ne!(ours, ran, "{form} {how:?}");
            } else {
                assert_eq!(ours, ran, "{form} {how:?}: not the program the board ran");
            }
        }
    }
}

#[test]
fn in_place_and_copied_compute_the_same_bits() {
    let c = std::fs::read_to_string(GL_TEST_C).expect("gl_test.c");
    let values = [0.0f32, -0.0, 1.0, -1.5, 0.3, -2.75, 1e-38, f32::MAX, f32::INFINITY, f32::NEG_INFINITY, f32::NAN];
    for form in FORMS {
        let steps = steps(&c, form);
        let copied = bytes(&program(&selected(&steps, Uniforms::Moved)));
        let moves = reads(&copied);
        assert!(!moves.is_empty() && moves.iter().all(|r| r.op == "mbyp"), "{form}: {moves:?}");
        for how in [Uniforms::Operands, Uniforms::Swapped] {
            let ours = bytes(&program(&selected(&steps, how)));
            for run in 0..values.len() * values.len() {
                let pick = |k: usize| values[k % values.len()].to_bits();
                let mut inp = usc_exec::sentinel_inputs(1.0);
                inp.shared = (0..512).map(|k| pick(run * 7 + k * 3 + k / 11)).collect();
                inp.coeff[4] = pick(run);
                inp.coeff[8] = pick(run / values.len());
                let [a, b] = [&copied, &ours].map(|p| {
                    let out = usc_exec::run_binary(p, &inp, true).unwrap_or_else(|e| panic!("{form}: {e}"));
                    f32::from_bits(out[&0])
                });
                /* which NaN an operation returns is not defined */
                let same = a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan());
                assert!(same, "{form} {how:?} run {run}: copied {a}, in place {b}");
            }
        }
    }
}

/* ---- whole shaders --------------------------------------------------------- */

/// An R32F target: the pixel is the 32 bits of the colour's red.
const R32F: u32 = SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(SHC_RT_F32);

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn compile(src: &str) -> Vec<u8> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let rec =
            compile_fragment_for(&l.module, &l.reflection, a, R32F).unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        bytes(unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) })
    })
    .unwrap()
}

/// `o = e` over the varying `v`, and the uniforms `u` (sh0..sh3, or behind
/// `pad` dwords) and `w`.
fn shader(pad: u32, e: &str) -> String {
    let pad = if pad > 0 { format!("uniform vec4 pad[{}];\n", pad / 4) } else { String::new() };
    let keep = if pad.is_empty() { "" } else { " + pad[0].x" };
    format!(
        "#version 300 es\nprecision highp float;\nin vec4 v;\n{pad}uniform vec4 u;\nuniform vec4 w;\n\
         layout(location = 0) out vec4 o;\nvoid main() {{ o = vec4({e}{keep}); }}\n"
    )
}

/// One read of a uniform: the operation, its slot, and the register's file.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Read {
    op: &'static str,
    slot: usize,
    idx0: bool,
}

/// Every read of the shared file in `image`, direct or through idx0.
fn reads(image: &[u8]) -> Vec<Read> {
    let mut out = Vec::new();
    for_each_group(image, |_, g| {
        let op = g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next()).map(|o| o.name).next().unwrap_or("?");
        for (slot, s) in g.lower.as_ref().map(srcs).unwrap_or_default().iter().enumerate() {
            let Some(s) = s.filter(|s| s.bank == Bank::Shared.hw() || s.bank == Bank::Idx0.hw()) else { continue };
            out.push(Read { op, slot, idx0: s.bank == Bank::Idx0.hw() });
        }
        Ok(())
    })
    .expect("our own bytes decode");
    out
}

fn read(op: &'static str, slot: usize) -> Read {
    Read { op, slot, idx0: false }
}

#[test]
fn a_uniform_in_a_confirmed_slot_is_read_with_no_copy() {
    for (e, want) in [
        ("u.x * v.x + v.y", vec![read("fmad", 0)]),
        ("v.x * u.x + v.y", vec![read("fmad", 0)]),
        ("v.x * v.y + u.x", vec![read("fmad", 2)]),
        ("v.x * v.y - u.x", vec![read("fmad", 2)]),
        ("u.x * v.x + u.y", vec![read("fmad", 0), read("fmad", 2)]),
        ("u.x * v.x + u.x", vec![read("fmad", 0), read("fmad", 2)]),
        ("-u.x * v.x - u.y", vec![read("fmad", 0), read("fmad", 2)]),
        ("abs(u.x) * v.x + v.y", vec![read("fmad", 0)]),
        ("-abs(u.x) * v.x - u.y", vec![read("fmad", 0), read("fmad", 2)]),
        ("u.x * v.x", vec![read("fmul", 0)]),
        ("v.x * u.x", vec![read("fmul", 0)]),
        ("u.x * -v.x", vec![read("fmul", 0)]),
        ("-abs(u.x) * v.x", vec![read("fmul", 0)]),
    ] {
        let image = compile(&shader(0, e));
        assert_eq!(reads(&image), want, "{e}");
        /* the same expression of a varying, which takes no copy either */
        let varying = compile(&shader(0, &e.replace("u.x", "v.z").replace("u.y", "v.w")));
        for run in 0..64u32 {
            let mut inp = usc_exec::Inputs::new(run);
            inp.coeff[0] = 1.0f32.to_bits();
            (inp.shared[0], inp.shared[1]) = (inp.coeff[12], inp.coeff[16]);
            let [a, b] = [&image, &varying].map(|p| usc_exec::run_binary(p, &inp, true).expect("runs")[&0]);
            assert_eq!(a, b, "{e}: uniform {a:08x}, varying {b:08x}");
        }
    }
}

#[test]
fn anywhere_else_a_uniform_goes_through_a_temporary() {
    let copy = read("mbyp", 0);
    for (e, want) in [
        /* a sum is no `fmad` and no `fmul` */
        ("u.x + v.x", vec![copy]),
        /* slot 1, when slot 0 has a uniform already */
        ("u.x * w.x", vec![copy, read("fmul", 0)]),
        /* an abs in slot 2, a floor in slot 0 */
        ("v.x * v.y + abs(u.x)", vec![copy]),
        ("floor(u.x) * v.x", vec![copy]),
    ] {
        assert_eq!(reads(&compile(&shader(0, e))), want, "{e}");
    }
    /* sh252..sh255 in place, sh256.. through idx0 */
    for (pad, e, idx0) in [(252, "u.w * v.x", false), (252, "w.x * v.x", true), (256, "u.x * v.x + v.y", true)] {
        let got = reads(&compile(&shader(pad, e)));
        let far = got.iter().filter(|r| r.idx0).count();
        assert_eq!(far, usize::from(idx0), "{e} behind {pad}: {got:?}");
        assert!(got.iter().all(|r| !r.idx0 || r.op == "mbyp"), "{e} behind {pad}: {got:?}");
        assert_eq!(got.iter().all(|r| r.op != "mbyp"), !idx0, "{e} behind {pad}: {got:?}");
    }
}

/// A uniform with several readers costs at most the one copy it did, however
/// many there are and whatever reads it.
#[test]
fn several_readers_never_cost_more_than_one_copy() {
    for n in 1..=12 {
        for last in ["", " + u.x"] {
            let e = (0..n).fold("v.x".to_string(), |e, _| format!("(({e}) * u.x + v.y)")) + last;
            let (uniform, varying) = (compile(&shader(0, &e)), compile(&shader(0, &e.replace("u.x", "v.z"))));
            let copies = reads(&uniform).iter().filter(|r| r.op == "mbyp").count();
            assert!(copies <= 1, "{n} readers{last}: {copies} copies");
            let groups = |p: &[u8]| for_each_group(p, |_, _| Ok(())).expect("decodes");
            assert!(groups(&uniform) <= groups(&varying) + copies, "{n} readers{last}");
            assert!(uniform.len() <= varying.len() + 16, "{n} readers{last}: {} bytes", uniform.len());
        }
    }
}
