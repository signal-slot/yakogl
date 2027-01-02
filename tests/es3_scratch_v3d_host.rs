// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The two host dEQP-GLES3 V3D rows refused for want of compiler scratch
//! (RC13, plan #432 item v3d-rc13-scratch): `functional.uniform_api.random.83`
//! and `functional.shaders.metamorphic.synthetic.variant_3` failed
//! glLinkProgram at 26d1c4a2 with
//!
//! ```text
//! online shaderc: the code generator refused this program (vertex + fragment): Program(Select(OutOfScratch))
//! ```
//!
//! at the compiler's default scratch (`store::SCRATCH_BYTES`, 4 MiB, what
//! the host library has; the Pi 4's dEQP images lend 8 MiB). Both now link
//! at the default, on the V3D's online compiler through `SHC_ONLINE` (what
//! glCompileShader and glLinkProgram reach). HOST-ONLY: link outcomes,
//! nothing drawn.
//!
//! What took the scratch was the chain's garbage, not what it keeps
//! (src/shaderc/online/v3d/chain.rs, prepare.rs): every selection level a
//! program did not fit at stayed in the arena, so did every step's
//! register-allocation and list-order tables of each walk
//! (`Arena::keep_only` now keeps the one list a step makes), the
//! coordinate shader was prepared before the vertex shader was built, and
//! the fragment walk's uniformity question left a table per operation each
//! time it was asked. Peaks (the whole link, front end included):
//!
//! | program | before | now |
//! |---|---|---|
//! | `uniform_api.random.83` (vertex shader 8,025 operations at `Remat`) | 7,375,008 | 3,886,984 |
//! | `metamorphic.synthetic.variant_3` (fragment shader 4,262 operations) | 5,807,000 | 4,032,720 |
//!
//! The programs are tests/es3_v3d_out_of_scratch.rs's (dEQP's text as the
//! logs of tools/cts/log/2026-11-pi4-gles3-c/UA1.console.txt and
//! 2026-11-pi4-gles3-b/S16.console.txt give it); this test reads them from
//! that file rather than keeping a second copy, as
//! tests/es3_small_compile_v3d.rs does. The variant_3 text is dEQP-GLES3's
//! (VK-GL-CTS 93bca01, external/graphicsfuzz), Apache-2.0, Copyright
//! Alastair F. Donaldson and Hugues Evrard, Imperial College London, 2017.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_scratch_v3d_host
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table every-declared
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]
use core::ffi::c_char;
use std::sync::Mutex;
use yakogl::shaderc::online::store;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

#[derive(Debug, PartialEq)]
enum Outcome {
    Linked,
    CompileFail(String),
    LinkFail(String),
}

fn text_of(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let text = format!("{src}\0");
    let compile = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, text.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(out)
    } else {
        Err(text_of(&log))
    }
}

/// Lend the compiler a zeroed region of the default size, once: the host
/// library's own region is that size too, so the outcome is the host run's.
fn lend_default() {
    static REGION: Mutex<usize> = Mutex::new(0);
    let mut at = REGION.lock().unwrap_or_else(|e| e.into_inner());
    if *at == 0 {
        *at = Box::leak(vec![0u8; store::SCRATCH_BYTES].into_boxed_slice()).as_mut_ptr() as usize;
    }
    // SAFETY: a leaked region of SCRATCH_BYTES that only the compiler,
    // serialized by COMPILING, ever touches.
    let rc = unsafe { store::shc_online_lend_scratch(*at as *mut u8, store::SCRATCH_BYTES) };
    assert_eq!(rc, 0, "lend the default scratch");
}

/// glCompileShader on both stages, then glLinkProgram, at the default
/// scratch; with the link's scratch peak.
fn build(vs: &str, fs: &str) -> (Outcome, usize) {
    let _one = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    lend_default();
    yakogl::shaderc::online::backend::forget_compiled();
    let vso = match compile(SHC_STAGE_VERTEX, vs) {
        Ok(o) => o,
        Err(m) => return (Outcome::CompileFail(format!("vertex: {m}")), 0),
    };
    let mut fso = match compile(SHC_STAGE_FRAGMENT, fs) {
        Ok(o) => o,
        Err(m) => return (Outcome::CompileFail(format!("fragment: {m}")), 0),
    };
    let link = yakogl::shaderc::online::SHC_ONLINE.link.expect("the V3D back end links");
    let mut log = [0 as c_char; 1024];
    // SAFETY: two distinct compiled shaders and a log of the size announced.
    let rc = unsafe { link(&vso, &mut fso, log.as_mut_ptr(), log.len()) };
    let peak = store::last_scratch_peak();
    if rc == 0 {
        (Outcome::Linked, peak)
    } else {
        (Outcome::LinkFail(text_of(&log)), peak)
    }
}

const OUT_OF_SCRATCH_TEST: &str = include_str!("es3_v3d_out_of_scratch.rs");

/// The raw string constant `name` of tests/es3_v3d_out_of_scratch.rs.
fn held(name: &str) -> &'static str {
    let open = format!("const {name}: &str = r####\"");
    let at = OUT_OF_SCRATCH_TEST.find(&open).unwrap_or_else(|| panic!("es3_v3d_out_of_scratch.rs holds {name}"))
        + open.len();
    let len = OUT_OF_SCRATCH_TEST[at..].find("\"####;").expect("the constant ends");
    &OUT_OF_SCRATCH_TEST[at..at + len]
}

/// The default the host library has, which both programs now fit.
#[test]
fn the_default_scratch_is_4_mib() {
    assert_eq!(store::SCRATCH_BYTES, 4 << 20);
}

/// dEQP-GLES3.functional.uniform_api.random.83 links at the default scratch.
#[test]
#[cfg_attr(feature = "gpu-v3d71", ignore = "V3D 7.1 gap: uniform_api.random.83 does not fit the 4 MiB scratch arena")]
fn uniform_api_random_83_links_at_the_default_scratch() {
    let (o, peak) = build(held("RANDOM_83_VERTEX"), held("RANDOM_83_FRAGMENT"));
    println!("uniform_api.random.83: scratch peak {peak} of {}", store::SCRATCH_BYTES);
    assert_eq!(o, Outcome::Linked);
}

/// dEQP-GLES3.functional.shaders.metamorphic.synthetic.variant_3 links at
/// the default scratch.
#[test]
fn metamorphic_synthetic_variant_3_links_at_the_default_scratch() {
    let (o, peak) = build(held("VERTEX"), held("VARIANT_3"));
    println!("metamorphic.synthetic.variant_3: scratch peak {peak} of {}", store::SCRATCH_BYTES);
    assert_eq!(o, Outcome::Linked);
}
