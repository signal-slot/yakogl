// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A constant float `if`-condition folds before the Mali link (issue
//! #11309; dEQP-GLES2 shaders.random.conditionals.fragment.37 and .75).
//!
//! Both fragment shaders hold an `if` whose condition is a constant of fp32
//! sums and products: .75's `const bool i = float(-1.25) * float(-1.75) <=
//! float(-1) - float(-3) + 0.001` (false), .37's `bool(int(e))` of a `const
//! bool e` comparing `4.75 - float(-2.75)` lanes (false). GLSL's front end
//! folds them, so Mesa's link sees no `if` and kills the varyings only its
//! side reads. cfdead.rs took the condition for a value while
//! `nir::ir_const_lane` folded no float arithmetic: the `if` stayed, its
//! `gl_FragColor` store kept those varyings read, the relinked vertex
//! shader stored them, and the link refused with "a varying at different
//! offsets".
//!
//! Each pair goes through `mali_ref::route` (glCompileShader of each stage,
//! `compile_vs_linked`, `link`), then is built again here to read the
//! records: the link returns 0, the vertex record's generic slots are the
//! varyings Mesa's program keeps, and each varying the fragment record
//! reads sits at the offset of the vertex slot of the same name. A program
//! the shader NIR path compiled (feature `mali-shader-nir`, a record with
//! a `program` key) numbers its slots by its own packed layout: both
//! records carry the same key and the pair is Mesa's to the byte.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_link_const_float_cond
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use core::ffi::c_char;
use std::sync::Mutex;
use yakogl::shaderc::online::mali::{MaliShader, Section};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const LOG: usize = 4096;

/// The compiler's process-wide state takes one pair at a time: held over
/// both `mali_ref::route` (whose own lock ends with it) and [`program`].
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static COMPILING: Mutex<()> = Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

fn log_text(log: &[c_char]) -> String {
    let s: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    s.trim().replace('\n', " / ")
}

fn name(b: &[c_char]) -> String {
    b.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> ShcShader {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    let z = format!("{src}\0");
    let f = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, z.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the shader does not compile: {}\n{src}", log_text(&log));
    out
}

/// The program as the GL core builds it (`mali_ref::route`'s steps): the
/// vertex shader rebuilt for the fragment shader, then the link. Returns
/// the link's rc and log, the program's vertex shader and the fragment
/// shader the link may have replaced.
fn program(vs_src: &str, fs_src: &str) -> (i32, String, ShcShader, ShcShader) {
    yakogl::shaderc::online::backend::forget_compiled();
    let vs = compile(SHC_STAGE_VERTEX, vs_src);
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src);
    let mut log = [0 as c_char; LOG];
    let relink = SHC_ONLINE.compile_vs_linked.expect("the online back end relinks");
    let vs_z = format!("{vs_src}\0");
    let mut out = ShcShader::ZERO;
    // SAFETY: a NUL-terminated source, no map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe {
        relink(vs_z.as_ptr() as *const c_char, core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), log.len())
    };
    let vs = match rc {
        0 => out,
        1 => vs,
        _ => return (rc, log_text(&log), vs, fs),
    };
    let link = SHC_ONLINE.link.expect("the online back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    (rc, log_text(&log), vs, fs)
}

/// Reference `reference` links, its vertex shader's generic slots hold
/// exactly the varyings `kept` (what Mesa's link leaves: the fragment
/// shader's reads once the constant `if` is gone), and each varying the
/// fragment record reads sits at its vertex slot's offset.
fn links_with(reference: &str, kept: &[&str]) {
    let _one = one_at_a_time();
    let r = mali_ref::Reference::load(reference);
    let route = mali_ref::route(&r.vs, &r.fs);
    if let Err(e) = &route.program {
        panic!("{reference}: refused at {:?}: {}", e.step, e.log);
    }
    let (rc, log, vs, fs) = program(&r.vs, &r.fs);
    assert_eq!(rc, 0, "{reference}: the link is refused: {log}");
    let (vr, fr) = (MaliShader::of(&vs).expect("a Mali record"), MaliShader::of(&fs).expect("a Mali record"));
    /* a program of the shader NIR path (feature `mali-shader-nir`): its
     * records name the program's own packed slots (`nir_opt_varyings`:
     * `a` and `m` share one), not the GL locations, and the link pairs the
     * two by `program` (link.rs `pair`); Mesa's set and offsets are in the
     * words, which equal the reference's */
    if vr.program != 0 {
        assert_eq!(vr.program, fr.program, "{reference}: the two records are not one program's");
        let d = mali_ref::outcome(reference).unwrap_or_else(|e| panic!("{reference}: refused: {e}"));
        assert!(d.is_empty(), "{reference}: differs from its reference:\n{}", d.join("\n"));
        return;
    }
    let generic = |m: &MaliShader<'_>, loc: u8| {
        m.varyings.iter().find(|s| s.section == Section::Generic && s.varying == Some(loc) && s.mask != 0).copied()
    };
    let outs = &vs.varyings[..vs.num_varyings as usize];
    let ins = &fs.varyings[..fs.num_varyings as usize];
    let mut stored: Vec<String> =
        outs.iter().filter(|o| generic(vr, o.location).is_some()).map(|o| name(&o.name)).collect();
    stored.sort_unstable();
    let mut want: Vec<String> = kept.iter().map(|s| s.to_string()).collect();
    want.sort_unstable();
    assert_eq!(stored, want, "{reference}: the vertex shader's generic slots are not Mesa's set");
    for v in ins {
        let n = name(&v.name);
        let Some(b) = generic(fr, v.location) else { continue };
        let o = outs.iter().find(|o| name(&o.name) == n).unwrap_or_else(|| panic!("{reference}: {n} not written"));
        let a = generic(vr, o.location).unwrap_or_else(|| panic!("{reference}: {n}: no vertex slot"));
        assert_eq!(b.offset, a.offset, "{reference}: {n}: fragment offset vs vertex offset");
    }
}

/// conditionals.fragment.37: `if (bool(int(e)))` folds false; the last
/// `gl_FragColor` reads `c` alone (Mesa's one `LD_VAR_BUF_IMM` lane).
#[test]
fn cond37_links_at_mesa_offsets() {
    links_with("deqp_intrnd_bool_varying_lane_fs", &["c"]);
}

/// conditionals.fragment.75: `if (i)` folds false; the colour reads `m`
/// and `a` (Mesa's one two-lane `LD_VAR_BUF_IMM`).
#[test]
fn cond75_links_at_mesa_offsets() {
    links_with("deqp_varyres_rnd_cond75", &["a", "m"]);
}
