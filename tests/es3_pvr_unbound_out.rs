// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment output with no colour attachment behind it is discarded
//! (ES 3.0 4.2.1, "if a fragment shader writes to an output that has no
//! draw buffer, the value is discarded"), also in a draw whose attachments
//! are of different classes (plan #325 item fix-unbound-out; gl_test 245
//! part 5(a) on the AM62P, board-c7d).
//!
//! The PowerVR online compiler takes such a draw's mixed key
//! (`target_key::shc_blend_key_mixed`, dense: draw buffer `i` at slot `i`,
//! nothing after the last attachment) and packs output location `i` for
//! target `i` (`chain::pack_target_outputs`). It refused a shader with an
//! output at a location past the key's targets; now that output's store is
//! dropped. Checked, for each shader under its key:
//!
//! - it compiles (`compile_fragment_for`), and the record spans the bound
//!   targets' registers alone (`num_outputs`);
//! - run through the host byte model (tests/usc_exec, as
//!   tests/es3_pvr_int_mixed_gl.rs does), it writes the bound targets'
//!   values to their registers and nothing else.
//!
//! The draws: RGBA8 + R32UI with a third `vec4` output at location 2 (the
//! shape of gl_test 245 5(a), one output more than attachments), the same
//! with the unbound output at location 3, R32I + RGBA16F with an unbound
//! `uvec4`; and single-class draws (RGBA8, the plain key, and R32UI, its
//! integer key) with an output past the attachment, which compiled before
//! and still do.
//!
//! HOST-ONLY: the compiler and the byte model; nothing is drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_unbound_out
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use std::sync::Mutex;

use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key_int_rt, ShcIntRt};
use yakogl::target_key::{gles_surf_target_key, shc_blend_key_mixed, shc_mixed_out_layout};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// The fragment program `src` under the variant `key`: the record's
/// `num_outputs` and its USC bytes, or the chain's refusal.
fn compile_for(src: &str, key: u32) -> Result<(u8, Vec<u8>), String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).map_err(|e| format!("chain: {e:?}"))?;
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        Ok((rec.num_outputs, code.iter().flat_map(|w| w.to_le_bytes()).collect()))
    })
    .unwrap()
}

/// Run `image` through the byte model: the output registers written, in
/// order, and each one's value.
fn run(name: &str, image: &[u8]) -> (Vec<u32>, std::collections::BTreeMap<u32, u32>) {
    let inp = usc_exec::sentinel_inputs(1.0e30);
    usc_exec::take_pixout_writes();
    let out = usc_exec::run_binary(image, &inp, true).unwrap_or_else(|e| panic!("{name}: byte model: {e}"));
    (usc_exec::take_pixout_writes(), out)
}

/// `fs` under the mixed key of `surfs` (GLES_SURF_* formats, one per
/// attachment): compiles, spans the layout's registers, and writes exactly
/// `regs`.
fn check_mixed(name: &str, surfs: &[u8], fs: &str, regs: &[(u32, u32)]) {
    let targets: Vec<u32> =
        surfs.iter().map(|&s| gles_surf_target_key(s).unwrap_or_else(|| panic!("{name}: a key"))).collect();
    let key = shc_blend_key_mixed(&targets).unwrap_or_else(|| panic!("{name}: a mixed key"));
    let (_, span) = shc_mixed_out_layout(&targets).expect("a layout");
    let (num_outputs, image) = compile_for(fs, key).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    assert_eq!(num_outputs, span, "{name}: the program spans the bound targets' registers");
    let (order, out) = run(name, &image);
    assert_eq!(order, regs.iter().map(|r| r.0).collect::<Vec<_>>(), "{name}: registers written, in order");
    for (reg, want) in regs {
        assert_eq!(out.get(reg), Some(want), "{name}: register {reg}: {out:x?}");
    }
    assert_eq!(out.len(), regs.len(), "{name}: nothing else written: {out:x?}");
}

use yakogl::backend::{GLES_SURF_R32I, GLES_SURF_R32UI, GLES_SURF_RGBA16F, GLES_SURF_RGBA8888};

/// gl_test 245 5(a)'s shape: two attachments of different classes, a third
/// output with none. RGBA8 at r0, R32UI at r1; location 2's colour is not
/// stored.
#[test]
fn mixed_draw_drops_an_output_past_the_attachments() {
    check_mixed(
        "RGBA8 + R32UI, output 2 unbound",
        &[GLES_SURF_RGBA8888, GLES_SURF_R32UI],
        "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out vec4 o0;
layout(location = 1) out uint o1;
layout(location = 2) out vec4 o2;
void main() {
    o0 = vec4(1.0, 0.0, 1.0, 0.0);
    o1 = 7u;
    o2 = vec4(0.25, 0.5, 0.75, 1.0);
}
",
        &[(0, 0x00ff_00ff), (1, 7)],
    );
}

/// The unbound output at location 3, past a gap (no output at 2).
#[test]
fn mixed_draw_drops_an_output_after_a_gap() {
    check_mixed(
        "RGBA8 + R32UI, output 3 unbound",
        &[GLES_SURF_RGBA8888, GLES_SURF_R32UI],
        "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out vec4 o0;
layout(location = 1) out uint o1;
layout(location = 3) out vec4 o3;
void main() {
    o0 = vec4(0.0, 1.0, 0.0, 1.0);
    o1 = 0x12345678u;
    o3 = vec4(1.0);
}
",
        &[(0, 0xff00_ff00), (1, 0x1234_5678)],
    );
}

/// An integer attachment first and a float one second, the unbound output
/// an integer vector: R32I at r0, RGBA16F's halves at r2-r3 (a two-dword
/// source on an even register).
#[test]
fn mixed_draw_drops_an_unbound_integer_output() {
    check_mixed(
        "R32I + RGBA16F, uvec4 output 2 unbound",
        &[GLES_SURF_R32I, GLES_SURF_RGBA16F],
        "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out int o0;
layout(location = 1) out vec4 o1;
layout(location = 2) out uvec4 o2;
void main() {
    o0 = -5;
    o1 = vec4(0.5, 1.0, 2.0, 0.25);
    o2 = uvec4(9u);
}
",
        &[(0, (-5i32) as u32), (2, 0x3c00_3800), (3, 0x3400_4000)],
    );
}

/// One attachment of one class, the plain RGBA8 key (0), and an output past
/// it: compiled before this change and still compiles; output 0's colour is
/// at r0.
#[test]
fn single_class_draw_with_an_unbound_output_still_compiles() {
    let fs = "#version 300 es
precision highp float;
layout(location = 0) out vec4 o0;
layout(location = 1) out vec4 o1;
void main() {
    o0 = vec4(1.0, 0.0, 1.0, 0.0);
    o1 = vec4(0.0, 1.0, 0.0, 1.0);
}
";
    let (_, image) = compile_for(fs, 0).unwrap_or_else(|e| panic!("RGBA8: refused: {e}"));
    let (order, out) = run("RGBA8", &image);
    assert_eq!(order.first(), Some(&0), "RGBA8: register 0 written first: {order:?}");
    assert_eq!(out.get(&0), Some(&0x00ff_00ff), "RGBA8: register 0: {out:x?}");
}

/// One R32UI attachment under its integer key, and a second `uint` output:
/// the integer key packs consecutive outputs (`pack_int_output`), so the
/// program compiles and output 0's value is at r0.
#[test]
fn single_integer_class_draw_with_an_unbound_output_still_compiles() {
    let key = shc_blend_key_int_rt(ShcIntRt::of_key(gles_surf_target_key(GLES_SURF_R32UI).unwrap()).unwrap());
    let fs = "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out uint o0;
layout(location = 1) out uint o1;
void main() {
    o0 = 42u;
    o1 = 43u;
}
";
    let (_, image) = compile_for(fs, key).unwrap_or_else(|e| panic!("R32UI: refused: {e}"));
    let (_, out) = run("R32UI", &image);
    assert_eq!(out.get(&0), Some(&42), "R32UI: register 0: {out:x?}");
}
