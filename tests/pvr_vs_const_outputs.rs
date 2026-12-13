// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A PowerVR vertex shader's constant outputs are written by repeat-1
//! `uvsw.write` groups. The hardware does not honour a repeat above 1 whose
//! source is a special register (a constant): the second component of
//! `out vec2 v = vec2(1.0, 2.0)` came out wrong (docs/notes/pvr-centroid-scalar.md,
//! the seven AM62P `qualification_order` centroid scalar cases).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_vs_const_outputs
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use core::ffi::c_char;
use std::sync::Mutex;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::srcs;
use yakogl::shaderc::{ShcShader, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// Every `uvsw.write` of the vertex program: (source bank, source index, repeat, imm_addr).
fn writes(src: &str) -> Vec<(u32, u32, u32, u32)> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let text = format!("{src}\0");
    let compile = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc =
        unsafe { compile(SHC_STAGE_VERTEX, text.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the vertex shader compiles");
    // SAFETY: the record's code is `usc_dw` dwords.
    let code = unsafe { core::slice::from_raw_parts(out.usc, out.usc_dw as usize) };
    let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut found = Vec::new();
    let mut off = 0usize;
    while off < image.len() {
        let g = decode_group(&image, off).expect("decodes");
        for (_, ph, r) in g.instrs() {
            let Some(op) = ops_for(r, ph).next() else { continue };
            if op.name == "uvsw.write" {
                let lower = g.lower.as_ref().expect("a source section");
                let s = srcs(lower)[0].expect("a source");
                found.push((s.bank, s.index, g.hdr.get("rpt").unwrap_or(1), r.get("imm_addr").unwrap()));
            }
        }
        off += g.total;
    }
    found
}

const SPECIAL: u32 = 0;

fn check(src: &str) {
    let w = writes(src);
    assert!(!w.is_empty());
    for (bank, idx, rpt, addr) in &w {
        assert!(
            !(*bank == SPECIAL && *rpt > 1),
            "uvsw.write at dword {addr} repeats {rpt}x over special register {idx}: {w:?}"
        );
    }
}

#[test]
fn constant_vec2_output_is_not_written_by_a_repeat_over_special() {
    check(
        "#version 300 es\nout vec2 v;\nvoid main() { v = vec2(1.0, 2.0); gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n",
    );
}

#[test]
fn constant_vec4_output_is_not_written_by_a_repeat_over_special() {
    check(
        "#version 300 es\nout vec4 v;\nvoid main() { v = vec4(1.0, 2.0, 4.0, 8.0); gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n",
    );
}

#[test]
fn constant_scalar_outputs_are_not_written_by_a_repeat_over_special() {
    check(
        "#version 300 es\nout float a;\nout float b;\nvoid main() { a = 1.0; b = 2.0; gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n",
    );
}
