// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `invariant gl_Position` across two programs on the Mali's shader NIR
//! path (feature `mali-shader-nir`, issue #11251): the dEQP-GLES2 cases
//! `functional.shaders.invariance.{lowp,mediump}.common_subexpression_{0,3}`
//! (es2fShaderInvarianceTests.cpp). Each draws with two vertex shaders that
//! compute `gl_Position` alike; the first also writes `v_unrelated` from a
//! shared subexpression, the second writes it 0. GLSL ES 1.00 (4.6.1) wants
//! the invariant output identical in both.
//!
//! Each case's first or second program was refused by the new path and so
//! compiled by the old walks, whose arithmetic of these mediump and lowp
//! trees is 32-bit, while the other was the new path's, 16-bit as Mesa's
//! `lower_precision` makes it: the NanoPC-T6 slice
//! tools/cts/log/2026-12-20-t6-gles2-b6411377-snir found the variance.
//! The refusals were the operation of two scalar constants GLSL's
//! `reassociate_constant` makes of a vector one (`update_type`,
//! common_subexpression_0's first shader: `1.08 * a.zyzy` meets
//! `* 1.0e-4`; mali/glsl.rs, the shader NIR entry) and a grafted local
//! read in a later grafted local's right-hand side (common_subexpression_3's
//! second shader: `x` into `g = x * (a + b + c)`, `g` into `gl_Position`;
//! snir/from_ir/glsl_ir.rs `grafts`). Both programs of each case are now
//! the new path's and their position programs are word for word one.
//! Mesa 26.2.1's drm-shim draw of all eight programs (and of the four
//! highp ones) gave the same words as ours, measured out of the tree with
//! tools/mali/deqp_ref.sh.
//!
//! The six reference pairs of [`REFRACT`] write `gl_Position` (and, in two
//! of them, the varying) from `refract(used1, used0, distance(used0,
//! used1))` under `invariant gl_Position`; the old walks refuse them. GLSL
//! makes the inner call a statement of its own, `distance_retval`, before
//! the statement that reads it (ast_function.cpp `generate_call`), and
//! refract reads `eta` four times, so do_tree_grafting leaves it there:
//! distance's words come before refract's `n_dot_i`. The path made the
//! inner call where the body first read `eta`, after `n_dot_i`
//! (nir/from_ir/call.rs `Tx::retval_args` now makes it first). Each pair's
//! words and facts are Mesa 26.2.1's (`tools/mali/testdata/<name>.expect.json`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_invariance
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The fragment shader of every BasicInvarianceTest.
const FS: &str = "uniform mediump vec4 u_color;\n\
                  varying mediump vec4 v_unrelated;\n\
                  void main ()\n\
                  {\n\
                      mediump float blue = dot(v_unrelated, vec4(1.0, 1.0, 1.0, 1.0));\n\
                      gl_FragColor = vec4(u_color.r, u_color.g, blue, u_color.a);\n\
                  }\n";

const HEAD: &str = "attribute ${IN_PREC} vec4 a_input;\n\
                    varying mediump vec4 v_unrelated;\n\
                    invariant gl_Position;\n\
                    void main ()\n\
                    {\n";

/// common_subexpression_0's two bodies.
const CS0: [&str; 2] = [
    "    v_unrelated = a_input.xzxz + (${HIGH_VALUE}*a_input.x*a_input.xxxx + ${HIGH_VALUE}*a_input.y*a_input.yyyy) \
     * (1.08 * a_input.zyzy * a_input.xzxz) * ${HIGH_VALUE_INV} * (a_input.z * a_input.zzxz - a_input.z * \
     a_input.zzxz) + (${HIGH_VALUE}*a_input.x*a_input.xxxx + ${HIGH_VALUE}*a_input.y*a_input.yyyy) / \
     ${HIGH_VALUE};\n\
         gl_Position = a_input + (${HIGH_VALUE}*a_input.x*a_input.xxxx + ${HIGH_VALUE}*a_input.y*a_input.yyyy) * \
     ${HIGH_VALUE_INV};\n}\n",
    "    v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);\n\
         gl_Position = a_input + (${HIGH_VALUE}*a_input.x*a_input.xxxx + ${HIGH_VALUE}*a_input.y*a_input.yyyy) * \
     ${HIGH_VALUE_INV};\n}\n",
];

/// common_subexpression_3's two bodies.
const CS3: [&str; 2] = [
    "    ${IN_PREC} float x = a_input.x * 0.2;\n\
         ${IN_PREC} vec4 a = a_input.xxyx * 0.7;\n\
         ${IN_PREC} vec4 b = a_input.yxyz * 0.7;\n\
         ${IN_PREC} vec4 c = a_input.zxyx * 0.5;\n\
         ${IN_PREC} vec4 f = x*a + x*b + x*c;\n\
         v_unrelated = f;\n\
         ${IN_PREC} vec4 g = x * (a + b + c);\n\
         gl_Position = a_input + g;\n}\n",
    "    ${IN_PREC} float x = a_input.x * 0.2;\n\
         ${IN_PREC} vec4 a = a_input.xxyx * 0.7;\n\
         ${IN_PREC} vec4 b = a_input.yxyz * 0.7;\n\
         ${IN_PREC} vec4 c = a_input.zxyx * 0.5;\n\
         v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);\n\
         ${IN_PREC} vec4 g = x * (a + b + c);\n\
         gl_Position = a_input + g;\n}\n",
];

/// A vertex shader of the case at `prec`, with the case's values
/// (es2fShaderInvarianceTests.cpp `precisions[]`).
fn source(prec: &str, body: &str) -> String {
    let (high, high_inv) = match prec {
        "lowp" => ("0.9", "1.1"),
        "mediump" => ("1.0e4", "1.0e-4"),
        _ => unreachable!("{prec}"),
    };
    format!("{HEAD}{body}")
        .replace("${IN_PREC}", prec)
        .replace("${HIGH_VALUE_INV}", high_inv)
        .replace("${HIGH_VALUE}", high)
}

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// One stage through `SHC_ONLINE.compile`.
fn compile(stage: u32, src: &str) -> ShcShader {
    let z = format!("{src}\0");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", text(&log));
    sh
}

/// The program of `vs_src` and [`FS`] through glLinkProgram's two steps:
/// its program key (0: the old path's) and the position program's words,
/// the zero padding left out.
fn position_of(vs_src: &str) -> (u64, Vec<u64>) {
    let _one = serial();
    let (vs, mut fs) = (compile(SHC_STAGE_VERTEX, vs_src), compile(SHC_STAGE_FRAGMENT, FS));
    let z = format!("{vs_src}\0");
    let mut log = [0 as c_char; 1024];
    let mut out = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: a NUL-terminated source, no map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr().cast(), core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), log.len()) };
    assert!(rc == 0 || rc == 1, "{}", text(&log));
    let vs = if rc == 0 {
        release(&vs);
        out
    } else {
        vs
    };
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", text(&log));
    let (vp, fp) = (MaliShader::of(&vs).expect("a record").program, MaliShader::of(&fs).expect("a record").program);
    let st = mali_ref::stage_of(&vs);
    release(&vs);
    release(&fs);
    assert_eq!(vp, fp, "one program");
    /* the position program: the words before the varying program, all of
     * them when the shader has none (a constant varying) */
    let end = st.secondary.map_or(st.code.len(), |s| s.0 as usize / 8);
    let mut words = st.code[..end].to_vec();
    while words.last() == Some(&0) {
        words.pop();
    }
    (vp, words)
}

/// Both programs of the case are the new path's and give one position
/// program.
fn invariant(case: &str, prec: &str, bodies: [&str; 2]) {
    let [(p0, w0), (p1, w1)] = bodies.map(|b| position_of(&source(prec, b)));
    assert_ne!(p0, 0, "{prec}.{case}: the first program is the new path's");
    assert_ne!(p1, 0, "{prec}.{case}: the second program is the new path's");
    if let Some(d) = mali_ref::word_diff(&format!("{prec}.{case} gl_Position"), &w0, &w1) {
        panic!("{d}");
    }
}

#[test]
fn lowp_common_subexpression_0() {
    invariant("common_subexpression_0", "lowp", CS0);
}

#[test]
fn mediump_common_subexpression_0() {
    invariant("common_subexpression_0", "mediump", CS0);
}

#[test]
fn lowp_common_subexpression_3() {
    invariant("common_subexpression_3", "lowp", CS3);
}

#[test]
fn mediump_common_subexpression_3() {
    invariant("common_subexpression_3", "mediump", CS3);
}

/// The reference pairs whose `invariant gl_Position` (and varying) reads
/// `refract(.., .., distance(..))`.
const REFRACT: &[&str] = &[
    /* the position program differed */
    "deqp_cfinv_i1_5",
    "deqp_cfinv_i1_6",
    "deqp_fmares_k7_inv_lowp_lowp",
    "deqp_fmares_k7_inv_mediump_mediump",
    /* the varying program differed */
    "deqp_fmares_k7_inv_highp_lowp",
    "deqp_fmavs_inv_hp_sub_lowp",
];

#[test]
fn refract_of_a_distance_gives_mesas_words() {
    let _one = serial();
    for name in REFRACT {
        mali_ref::assert_matches(name);
    }
}
