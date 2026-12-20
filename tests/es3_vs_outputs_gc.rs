// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL vertex shaders with 4..16 outputs compile and link.
//!
//! Bands 4..9 and 12|13 also have ceilings measured on the board with ladder
//! arms (issues #29830 and #30197); the last two tests compile those arms.
//!
//! dEQP-GLES3 `transform_feedback.array.*.{mat3,mat4}*` and
//! `random_full_array_capture.*` (rule files
//! tools/cts/x2-gles3-families/gc-xfb-varying-packing.txt and
//! gc-vs-outputs-14.txt) declare 14 or 15 vertex outputs. The online
//! compiler refused them before any link as
//! `Abi(LoadBalancingTempsUnmeasured { temps: 17, temps_max: 16 })`: the
//! band ceiling for output counts no shipped blob had was a flat 16, fewer
//! registers than such a shader needs just to hold its outputs. The
//! ceiling of those bands now counts the output registers
//! (docs/notes/gc-vs-load-balancing.md); the load-balancing word itself is
//! Mesa etnaviv's, from the output count alone.
//!
//! What no host test can see: whether the draw is right on the silicon.
//! That is the board's (the X2 rerun of the transform_feedback images).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_vs_outputs_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use std::ffi::{c_char, CString};
use std::sync::Mutex;

use yakogl::shaderc::online::backend::{forget_compiled, release, SHC_ONLINE};
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

fn log_text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let text = CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(format!("rc {rc}: {}", log_text(&log)));
    }
    Ok(sh)
}

/// Compile both stages and link them; the vertex record on success.
fn build(vs: &str, fs: &str) -> Result<(u8, u16, u32), String> {
    let _serial = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    forget_compiled();
    let v = compile(SHC_STAGE_VERTEX, vs)?;
    let mut f = compile(SHC_STAGE_FRAGMENT, fs)?;
    let mut log = [0 as c_char; 512];
    let link = SHC_ONLINE.link.expect("the online back end links");
    // SAFETY: two distinct valid shaders and a log of the announced size.
    let rc = unsafe { link(&v, &mut f, log.as_mut_ptr(), log.len()) };
    let got = (v.viv.num_out, v.temps, v.viv.vs_load_balancing);
    release(&v);
    release(&f);
    if rc != 0 {
        return Err(format!("link rc {rc}: {}", log_text(&log)));
    }
    Ok(got)
}

/// `n` vec4 varyings, each a different function of the attributes, all read
/// by the fragment shader.
fn vec4_pair(n: usize) -> (String, String) {
    let mut vs = String::from("#version 300 es\nin highp vec4 a_pos;\nin highp vec4 a_in;\n");
    let mut fs = String::from("#version 300 es\nprecision highp float;\nout vec4 o;\n");
    for k in 0..n {
        vs += &format!("out highp vec4 v{k};\n");
        fs += &format!("in highp vec4 v{k};\n");
    }
    vs += "void main() {\n    gl_Position = a_pos;\n    gl_PointSize = 1.0;\n";
    fs += "void main() {\n    vec4 r = vec4(0.0);\n";
    for k in 0..n {
        vs += &format!("    v{k} = a_in * {}.5 + a_pos.wzyx;\n", k + 1);
        fs += &format!("    r += v{k};\n");
    }
    vs += "}\n";
    fs += "    o = r;\n}\n";
    (vs, fs)
}

/// dEQP `transform_feedback.array.*.highp_mat4`'s shape: a mat4 array of
/// `n` and `extra` vec4s beside it, each element from the inputs, every
/// index a constant.
fn mat4_array_pair(n: usize, extra: usize) -> (String, String) {
    let mut vs = format!(
        "#version 300 es\nin highp vec4 a_position;\nin highp vec4 a_in0;\nin highp vec4 a_in1;\n\
         out highp mat4 v_varA[{n}];\n"
    );
    let mut fs = format!("#version 300 es\nprecision highp float;\nin highp mat4 v_varA[{n}];\nout vec4 o;\n");
    for k in 0..extra {
        vs += &format!("out highp vec4 v_varB{k};\n");
        fs += &format!("in highp vec4 v_varB{k};\n");
    }
    vs += "void main() {\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
    fs += "void main() {\n    vec4 r = vec4(0.0);\n";
    for i in 0..n {
        vs += &format!("    v_varA[{i}] = mat4(a_in0 * {}.0, a_in1, a_in0.wzyx, a_in1 + a_in0);\n", i + 1);
        fs += &format!("    r += v_varA[{i}][0] + v_varA[{i}][1] + v_varA[{i}][2] + v_varA[{i}][3];\n");
    }
    for k in 0..extra {
        vs += &format!("    v_varB{k} = a_in1 * {}.5;\n", k + 2);
        fs += &format!("    r += v_varB{k};\n");
    }
    vs += "}\n";
    fs += "    o = r;\n}\n";
    (vs, fs)
}

/// Mesa etnaviv's load-balancing word for `num_out` varyings on this part
/// (vertex output buffer 1024, vertex cache 16, two shader cores):
/// etnaviv_compiler_nir.c, as docs/notes/gc-vs-load-balancing.md derives it.
fn mesa_word(num_out: u32) -> u32 {
    let half_out = num_out / 2 + 1;
    let b = (20480 / (1024 - 2 * half_out * 16)).div_ceil(10);
    let a = (b + 256 / (2 * half_out)) / 2;
    a.min(255) | (b.min(255) << 8) | (0x3f << 16) | (0x0f << 24)
}

#[test]
fn ten_to_fifteen_vec4_outputs_compile_and_link() {
    for n in 10..=15usize {
        let (vs, fs) = vec4_pair(n);
        let (num_out, temps, word) = build(&vs, &fs).unwrap_or_else(|e| panic!("{n} outputs: {e}"));
        assert!(num_out as usize >= n, "{n} outputs: the record has {num_out}");
        assert!(temps as usize > n, "{n} outputs need at least {} registers, the record says {temps}", n + 1);
        assert_eq!(word, mesa_word(num_out as u32), "{n} outputs: {word:#010x}");
    }
}

/// Sixteen vec4 outputs compile: what refuses them is the link, as GL ES
/// 3.0 says (`GL_MAX_VARYING_VECTORS` 15), no longer the code generator.
#[test]
fn sixteen_vec4_outputs_compile_and_the_link_refuses_them_by_the_varying_budget() {
    let (vs, fs) = vec4_pair(16);
    let e = build(&vs, &fs).expect_err("16 vec4 varyings exceed GL_MAX_VARYING_VECTORS");
    assert!(e.starts_with("link rc -22:") && e.contains("GL_MAX_VARYING_VECTORS"), "{e}");
}

/// 14 and 15 outputs, as the two rule files' cases declare them: a mat4[3]
/// with two and three vec4s beside it.
#[test]
fn fourteen_and_fifteen_outputs_of_the_deqp_mat4_array_shape_compile_and_link() {
    for (extra, outputs) in [(2usize, 14u8), (3, 15)] {
        let (vs, fs) = mat4_array_pair(3, extra);
        let (num_out, _temps, word) = build(&vs, &fs).unwrap_or_else(|e| panic!("{outputs} outputs: {e}"));
        assert_eq!(num_out, outputs, "mat4[3] and {extra} vec4");
        assert_eq!(word, mesa_word(num_out as u32));
    }
}

/// The values the formula gives for the bands no shipped blob had, written
/// out so a change to the constants shows here.
#[test]
fn the_words_for_ten_to_sixteen_outputs() {
    let want: [(u32, u32); 4] = [(10, 0x0f3f_030c), (12, 0x0f3f_030a), (14, 0x0f3f_0309), (16, 0x0f3f_0308)];
    for (num_out, word) in want {
        assert_eq!(mesa_word(num_out), word, "{num_out}: {:#010x}", mesa_word(num_out));
        assert_eq!(mesa_word(num_out + 1), word, "{} shares the band", num_out + 1);
    }
}

/// The ladder arm of issues #29830 and #30197: tests/ladder_rederive.rs's
/// shape (a chain of `k` values consumed in reverse, all live at once) with
/// `n` vec4 varyings. The X2 board ran this vertex shader with n 13 and k
/// 17..26 (#29830), and with n 5, 7, 8 and 9 and k 16..25 (#30197).
fn ladder_arm_pair(n: usize, k: usize) -> (String, String) {
    let mut vs = String::from("attribute vec4 a_position;\n");
    let mut fs = String::from("precision highp float;\n");
    for j in 0..n {
        vs += &format!("varying vec4 v{j};\n");
        fs += &format!("varying vec4 v{j};\n");
    }
    vs += "void main() {\n  vec4 p = a_position;\n  vec4 t0 = p * 1.000 + vec4(0.125);\n";
    for i in 1..k {
        let c = 1.0 + (i as f32) * 0.01;
        let d = 0.125 + (i as f32) * 0.007;
        vs += &format!("  vec4 t{i} = p * {c:.3} + t{prev} * {d:.3};\n", prev = i - 1);
    }
    vs += &format!("  vec4 s = t{};\n", k - 1);
    for i in (0..k - 1).rev() {
        vs += &format!("  s = s - t{i};\n");
    }
    vs += "  gl_Position = a_position;\n";
    fs += "void main() {\n  vec4 r = vec4(0.0);\n";
    for j in 0..n {
        vs += &format!("  v{j} = (s * {}.0);\n", j + 1);
        fs += &format!("  r += v{j};\n");
    }
    vs += "}\n";
    fs += "  gl_FragColor = r;\n}\n";
    (vs, fs)
}

/// A 13-output vertex shader above the old band ceiling of 18 compiles and
/// links. Issue #29830: the map's line program (13 outputs, temps 23) was
/// refused as `LoadBalancingTempsUnmeasured { num_out: 13, temps: 23,
/// temps_max: 18 }`. The board drew band 12|13 up to temps 27
/// (docs/notes/gc-vs-load-balancing.md section 5), and these are the arm
/// sources at 23 and 27.
#[test]
fn thirteen_outputs_at_the_pressure_the_board_drew_compile_and_link() {
    for k in [22usize, 26] {
        let (vs, fs) = ladder_arm_pair(13, k);
        let (num_out, temps, word) = build(&vs, &fs).unwrap_or_else(|e| panic!("k {k}: {e}"));
        assert_eq!(num_out, 13);
        assert_eq!(word, mesa_word(13));
        /* The test is about the ceiling, so the arm must land above the old
         * 18 and at most at the measured 27. If the allocator gets better
         * and this falls to 18 or below, raise k: the board's arms were
         * named by the temps they had, not by k. */
        assert!((19..=27).contains(&temps), "k {k}: temps {temps}");
    }
}

/// Vertex shaders with 4..9 outputs above their bands' old ceilings compile
/// and link. Issue #30197: a map's symbol program (8 outputs, temps 20) was
/// refused as `LoadBalancingTempsUnmeasured { num_out: 8, temps: 20,
/// temps_max: 16 }`; band 8 had no ceiling of its own and took the default.
/// The board drew bands 4|5, 6|7, 8 and 9 up to temps 26
/// (docs/notes/gc-vs-load-balancing.md section 6): these are the arm sources
/// at 26 for each band's count that ran, and the 8-output arm at 20, the
/// symbol program's count.
#[test]
fn four_to_nine_outputs_at_the_pressure_the_board_drew_compile_and_link() {
    /* (outputs, k, the band's old ceiling) */
    for (n, k, old) in [(5usize, 25usize, 16u16), (7, 25, 16), (8, 25, 16), (9, 25, 18), (8, 19, 16)] {
        let (vs, fs) = ladder_arm_pair(n, k);
        let (num_out, temps, word) = build(&vs, &fs).unwrap_or_else(|e| panic!("{n} outputs, k {k}: {e}"));
        assert_eq!(num_out as usize, n);
        assert_eq!(word, mesa_word(n as u32));
        /* The test is about the ceiling, so the arm must land above the
         * band's old one and at most at the measured 26. If the allocator
         * gets better and this falls, raise k: the board's arms were named
         * by the temps they had (k + 1), not by k. */
        assert!(temps > old && temps <= 26, "{n} outputs, k {k}: temps {temps}");
    }
    /* The symbol program's count itself: 8 outputs at temps 20. */
    let (vs, fs) = ladder_arm_pair(8, 19);
    let (_, temps, _) = build(&vs, &fs).unwrap_or_else(|e| panic!("8 outputs, k 19: {e}"));
    assert_eq!(temps, 20, "the 8-output arm at k 19 is the temps-20 shader this test is about");
}
