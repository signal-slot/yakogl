// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A draw that knows its discards from its uniforms draws the picture the
//! shader draws (issue #31633).
//!
//! The front end's plan (`shaderc::online::kill_guard`) lets a draw take a
//! fragment shader without its discards where none can be reached, and
//! leave the draw out where every fragment is discarded. This test draws
//! the picture both ways on the host and compares them bit for bit:
//!
//! - the reference: the shader as the application wrote it, run by the
//!   front end's reference evaluator (`eval.rs`) in every pixel of a small
//!   target, a discarded fragment leaving the cleared colour;
//! - the draw: what the plan says for the uniform values. "No kill" runs
//!   the module the compile of that variant makes (`dead_branch::fold`
//!   under a key with `LodKey::no_kill`, the hook every back end's compile
//!   passes through); "nothing" leaves the cleared target; "the program"
//!   is the reference itself.
//!
//! So with the condition false the picture must be the reference's with no
//! fragment discarded, and with it true (and nothing else deciding) the
//! reference's own picture must be the cleared target. The shaders are
//! gl_test 265 `ptcost`'s (driver/tools/pvrlab/gl_test_ptcost.inc), read
//! out of the case's file, and two more with the trivial shader's body: a
//! discard only the uniform decides, and one a varying decides.
//!
//! No GPU and no back end is in this test: what the PowerVR does with the
//! plan is tests/pvr_passtype_discard.rs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test discard_by_uniform_picture
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::eval::{self, Inputs};
use yakogl::shaderc::online::ir::{IoSlot, Module, Op};
use yakogl::shaderc::online::kill_guard::{Fate, KillGuards};
use yakogl::shaderc::online::{dead_branch, lower, sema};
use yakogl::shaderc::{set_compile_lod_key, LodKey};

/// The target: every pixel one fragment.
const SIZE: (u32, u32) = (16, 12);
/// The cleared colour, which a discarded fragment leaves.
const CLEARED: [u32; 4] = [0x3f00_0000, 0x3e80_0000, 0x3e00_0000, 0x3f80_0000];

/// A C string literal of gl_test_ptcost.inc, its pieces joined and `\n`
/// unescaped.
fn ptc_source(name: &str) -> String {
    let inc = include_str!("../driver/tools/pvrlab/gl_test_ptcost.inc");
    let decl = format!("static const char {name}[] =");
    let start = inc.find(&decl).unwrap_or_else(|| panic!("{name} in gl_test_ptcost.inc")) + decl.len();
    let body = &inc[start..start + inc[start..].find("\";").expect("the declaration ends") + 1];
    body.split('"').skip(1).step_by(2).collect::<String>().replace("\\n", "\n")
}

/// The trivial shader with the statement `kill` between its head and tail.
fn triv_with(kill: &str) -> String {
    ptc_source("ptc_fs_triv_head") + kill + &ptc_source("ptc_fs_triv_tail")
}

/// The value of one lane of a varying in one pixel: a fixed scatter over
/// [0, 1], so a per-fragment test passes in some pixels and fails in others.
fn varying_lane(x: u32, y: u32, slot: u32, lane: u32) -> f32 {
    let h = x.wrapping_mul(2_654_435_761).wrapping_add(y.wrapping_mul(40_503))
        ^ slot.wrapping_mul(0x9e37_79b9).wrapping_add(lane.wrapping_mul(0x85eb_ca6b));
    ((h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d) >> 8) as f32 / (1u32 << 24) as f32
}

/// The picture `m` draws with these uniforms: each pixel's colour, or the
/// cleared one where the fragment is discarded; how many were discarded.
fn picture(m: &Module<'_>, uniforms: &[u32]) -> (Vec<[u32; 4]>, usize) {
    let mut px = Vec::new();
    let mut discarded = 0;
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            let io: Vec<(IoSlot, [u32; 4])> = m
                .inputs
                .iter()
                .map(|d| {
                    let s = d.slot();
                    (s, core::array::from_fn(|l| varying_lane(x, y, u32::from(d.location), l as u32).to_bits()))
                })
                .collect();
            let o = eval::run(m, &Inputs { io: &io, uniforms }).unwrap_or_else(|e| panic!("pixel ({x},{y}): {e}"));
            if o.discarded {
                discarded += 1;
                px.push(CLEARED);
            } else {
                px.push(o.output(IoSlot::FragColor(0)).expect("the fragment's colour"));
            }
        }
    }
    (px, discarded)
}

/// The case's uniform values (gl_test_ptcost.inc `case_ptcost`), `u_kill`
/// as given: the stage's uniform array.
fn uniforms(m: &Module<'_>, kill: f32) -> Vec<u32> {
    let mut u = vec![0u32; usize::from(m.uniform_dwords)];
    let mut set = |name: &str, v: &[f32]| {
        if let Some(d) = m.uniforms.iter().find(|d| d.name == name) {
            for (k, f) in v.iter().enumerate() {
                u[usize::from(d.dword_off) + k] = f.to_bits();
            }
        }
    };
    set("u_kill", &[kill]);
    set("u_mode", &[2.0]);
    set("u_opacity", &[0.8]);
    set("u_blur", &[0.5]);
    set("u_tint", &[0.9, 0.6, 0.3, 1.0]);
    set("u_dash", &[0.125, 0.75]);
    set("u_fade", &[0.7]);
    u
}

/// The fates `src` meets over `kills`, each draw's picture compared with
/// the reference's as the module documentation says.
fn fates(src: &str, kills: &[f32]) -> Vec<Fate> {
    /* the compile's key is one for the process: the tests take turns */
    static KEY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = KEY.lock().unwrap_or_else(|e| e.into_inner());
    let mut buf = vec![0u8; 8 << 20];
    let a = Arena::new(&mut buf);
    let lower = || {
        lower::compile_to_ir(&a, sema::Stage::Fragment, src).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.msg))
    };
    /* the shader as every compile has it, and its plan */
    let reference = dead_branch::fold(&a, lower()).expect("scratch").module;
    let plan = KillGuards::of(&a, &reference).expect("scratch");
    /* the shader as the variant's compile has it */
    let old = set_compile_lod_key(LodKey::NONE.with_no_kill());
    let bare = dead_branch::fold(&a, lower());
    set_compile_lod_key(old);
    let bare = bare.expect("scratch").module;
    assert!(!bare.uses_discard && !bare.instrs.iter().any(|op| matches!(op, Op::Discard)), "{src}");

    kills
        .iter()
        .map(|&kill| {
            let u = uniforms(&reference, kill);
            let (want, discarded) = picture(&reference, &u);
            let fate = plan.map_or(Fate::Program, |p| p.decide(|d| u.get(usize::from(d)).copied()));
            match fate {
                Fate::NoKill => {
                    assert_eq!(discarded, 0, "u_kill {kill}: a fragment is discarded\n{src}");
                    let (got, _) = picture(&bare, &u);
                    assert_eq!(got, want, "u_kill {kill}: the picture without the discards\n{src}");
                }
                Fate::Nothing => {
                    assert_eq!(discarded, want.len(), "u_kill {kill}: a fragment is not discarded\n{src}");
                    assert!(want.iter().all(|p| *p == CLEARED));
                }
                Fate::Program => {}
            }
            fate
        })
        .collect()
}

const KILLS: [f32; 6] = [0.0, 0.25, 0.5, 0.500_000_1, 0.75, 1.5];

/// gl_test 265's two shaders: the discard cannot be reached up to 0.5, and
/// past it a varying decides, so the program's own shader draws.
#[test]
fn the_case_s_shaders_draw_the_same_picture_without_their_discard() {
    use Fate::{NoKill, Program};
    let kill = ptc_source("ptc_fs_kill");
    for (head, tail) in [("ptc_fs_head", "ptc_fs_tail"), ("ptc_fs_triv_head", "ptc_fs_triv_tail")] {
        let src = ptc_source(head) + &kill + &ptc_source(tail);
        assert_eq!(fates(&src, &KILLS), [NoKill, NoKill, NoKill, Program, Program, Program], "{head}");
    }
}

/// A discard only the uniform decides: none of the fragments up to 0.5,
/// all of them past it.
#[test]
fn a_uniform_only_discard_is_all_or_nothing() {
    use Fate::{NoKill, Nothing};
    let src = triv_with("    if (u_kill > 0.5) discard;\n");
    assert_eq!(fates(&src, &KILLS), [NoKill, NoKill, NoKill, Nothing, Nothing, Nothing]);
}

/// A discard a varying decides has no plan: the program's own shader at
/// every value, and its picture does have discarded fragments beside kept
/// ones (so the kill it keeps is a real one).
#[test]
fn a_per_fragment_discard_keeps_the_program() {
    let src = triv_with("    if (a < u_kill) discard;\n");
    assert_eq!(fates(&src, &KILLS), [Fate::Program; 6]);
    let mut buf = vec![0u8; 8 << 20];
    let a = Arena::new(&mut buf);
    let l = lower::compile_to_ir(&a, sema::Stage::Fragment, &src).unwrap_or_else(|e| panic!("{}", e.msg));
    let (px, discarded) = picture(&l.module, &uniforms(&l.module, 0.5));
    assert!(discarded != 0 && discarded != px.len(), "{discarded} of {}", px.len());
}
