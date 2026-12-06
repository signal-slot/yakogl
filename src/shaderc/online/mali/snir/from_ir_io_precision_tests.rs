// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The precision qualifier on the input and output variables (M3a,
//! from_ir/io_precision.rs), against Mesa 26.2.1's own prints: the program
//! drawn on the drm-shim with `NIR_DEBUG=print_vs,print_fs`
//! (tools/mali/drm_shim_ref.sh), the last dump of each stage before its
//! first `nir_lower_vars_to_ssa` (from_ir_tests.rs's head). The `deref_var`
//! lines print the variable's precision, so the normalised impl shows it;
//! the `decl_var` lines of the placed varyings are checked apart.

extern crate std;
use std::string::String;

use super::from_ir_tests::{nir_texts, normalise};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// lowp and mediump attributes and varyings, read and written beside a
/// highp uniform (no value is 16-bit at this point).
const VS: &str = "\
attribute lowp vec4 a;
attribute mediump vec4 b;
attribute vec4 p;
uniform vec4 u;
varying lowp vec4 v;
varying mediump vec4 w;
void main() { gl_Position = p; v = a * u; w = b * u; }";

const FS: &str = "\
precision mediump float;
varying lowp vec4 v;
varying mediump vec4 w;
uniform highp vec4 k;
void main() { gl_FragColor = v * k + w; }";

const VS_MESA: &str = "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &p (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &v (shader_out lowp vec4)
    32     %4 = deref_var &a (shader_in lowp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &u (uniform highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x4   %8 = fmul %5, %7
                @store_deref (%3, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &w (shader_out mediump vec4)
    32    %10 = deref_var &b (shader_in mediump vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = deref_var &u (uniform highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32x4  %14 = fmul %11, %13
                @store_deref (%9, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}";

const FS_MESA: &str = "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v (shader_in lowp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &k (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fmul %2, %4
    32    %6 = deref_var &w (shader_in mediump vec4)
    32x4  %7 = @load_deref (%6) (access=none)
    32x4  %8 = fadd %5, %7
               @store_deref (%0, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}";

fn texts(stage: u32) -> (String, String) {
    let (src, partner) = if stage == SHC_STAGE_VERTEX { (VS, FS) } else { (FS, VS) };
    match nir_texts(stage, src, Some(partner)) {
        Ok(t) => t,
        Err(e) => panic!("{src}: refused: {e:?}"),
    }
}

/// The vertex stage: each variable keeps the word it was declared with,
/// lowp apart from mediump (ast_to_hir.cpp:4222-4225, glsl_to_nir.cpp:468).
#[test]
fn a_lowp_or_mediump_attribute_and_varying_keep_their_word() {
    let (decls, ours) = texts(SHC_STAGE_VERTEX);
    assert_eq!(normalise(&ours), normalise(VS_MESA), "{ours}");
    for want in [" lowp vec4 a ", " mediump vec4 b ", " highp vec4 p ", " lowp vec4 v ", " mediump vec4 w "] {
        assert!(decls.contains(want), "{want}\n{decls}");
    }
}

/// The fragment stage: the inputs' words, and gl_FragColor's own mediump
/// (builtin_variables.cpp:1371-1373).
#[test]
fn a_lowp_or_mediump_input_varying_keeps_its_word() {
    let (decls, ours) = texts(SHC_STAGE_FRAGMENT);
    assert_eq!(normalise(&ours), normalise(FS_MESA), "{ours}");
    for want in [" lowp vec4 v ", " mediump vec4 w ", " mediump vec4 gl_FragColor "] {
        assert!(decls.contains(want), "{want}\n{decls}");
    }
}

/// The default precision in force is the word of a declaration that
/// writes none (select_gles_precision, ast_to_hir.cpp:2764-2800): here
/// `precision lowp float;` before the varying.
#[test]
fn a_varying_without_a_qualifier_takes_the_default_in_force() {
    let fs = "precision lowp float; varying vec4 v; uniform highp vec4 k; void main() { gl_FragColor = v * k; }";
    let vs = "attribute vec4 p; varying lowp vec4 v; void main() { gl_Position = p; v = p; }";
    let (decls, ours) = nir_texts(SHC_STAGE_FRAGMENT, fs, Some(vs)).expect("translated");
    assert!(decls.contains(" lowp vec4 v "), "{decls}");
    assert!(ours.contains("deref_var &v (shader_in lowp vec4)"), "{ours}");
}

/// The refusal a vertex shader meets, by its shape.
fn refusal(src: &str) -> &'static str {
    let fs = "precision mediump float; void main() { gl_FragColor = vec4(1.0); }";
    match nir_texts(SHC_STAGE_VERTEX, src, Some(fs)) {
        Err(super::PassError::Refused { shape, .. }) => shape,
        other => panic!("{src}: not refused: {other:?}"),
    }
}

/// `pow` of a mediump attribute is a 16-bit call in Mesa's print (an
/// `f2fmp` of the argument, pair `gm2_pow2_4`), which the precision table
/// records at 32 bits: the classifier keeps it out.
#[test]
fn pow_of_a_mediump_attribute_is_refused() {
    let vs = "attribute vec4 p; attribute mediump float w; uniform vec3 c; varying vec3 vd;
              void main() { vd = c * pow(w, 2.0); gl_Position = p; }";
    assert!(refusal(vs).starts_with("a pow, asin or acos call"));
}

/// A compare or `bool()` of a mediump attribute is 16-bit in Mesa's print
/// (lower_precision lowers bool expressions: `f2fmp` of the operand, pair
/// `deqp_boolpix_bw_conv_vec2_bvec2_to_bvec4_vs`). As a declaration's
/// initializer the front end records the bool Medium (a 16-bit compare,
/// not built);
/// as a constructor's argument it records High, which the classifier's
/// own guard keeps out.
#[test]
fn a_compare_of_a_mediump_attribute_is_refused() {
    let vs = "precision mediump float; attribute highp vec4 p; attribute vec2 a; varying highp vec4 v;
              void main() { bvec2 b = bvec2(a); gl_Position = p; v = vec4(b, b); }";
    assert_eq!(refusal(vs), "a compare or bool() of a mediump or lowp input (16-bit in Mesa, recorded 32-bit)");
    let vs =
        "precision mediump float; attribute highp vec4 p; attribute vec2 a; attribute highp vec2 h; varying vec4 v;
              void main() { bvec2 b = bvec2(h); bvec4 o = bvec4(a, b); gl_Position = p; v = vec4(o); }";
    assert!(refusal(vs).starts_with("a compare or bool() of a mediump or lowp input"));
}

/// The left side of a comma makes no GLSL IR (pair `vsattr_comma`).
#[test]
fn a_value_nothing_reads_is_refused() {
    let vs = "attribute highp vec4 p; attribute highp vec4 a; attribute highp vec4 b; varying mediump vec4 v;
              void main() { gl_Position = p; v = b * (a.x, 2.0); }";
    assert!(refusal(vs).starts_with("a value nothing reads"));
}

/// A global's initializer of constants, which GLSL folds (pair
/// `deqp_colourpair_rnd_vs_vecop_fs_uniform`).
#[test]
fn a_global_initializer_of_operations_is_refused() {
    let vs = "attribute vec4 p; const float h = (4.0 - 0.5); void main() { gl_Position = p * h; }";
    assert!(refusal(vs).starts_with("a named local stored whole from operations of constants"));
}

/// `mat2 * vec2` is a vec2 product (do_mul_mat_vec), also where the
/// front end fills four lanes of it (pair
/// `deqp_fcr4_vdup_mat2_vec2_uni_hp`, Mesa's `32x2 %14 = fmul %10, %13.xx`).
#[test]
fn a_mat2_product_is_two_wide() {
    let vs = "attribute highp vec4 a_position; varying mediump vec4 v_color; uniform highp mat2 u_in0;
              attribute highp vec2 a_coords;
              void main (void) { gl_Position = a_position; highp vec2 res = u_in0 * a_coords;
              v_color = vec4(res.x, res.y, res.x, 1.0); }";
    let fs = "precision mediump float; varying mediump vec4 v_color; void main() { gl_FragColor = v_color; }";
    let (_, ours) = nir_texts(SHC_STAGE_VERTEX, vs, Some(fs)).expect("translated");
    let fmuls: std::vec::Vec<&str> = ours.lines().filter(|l| l.contains("= fmul")).collect();
    assert_eq!(fmuls.len(), 2, "{ours}");
    assert!(fmuls.iter().all(|l| l.trim_start().starts_with("32x2")), "{ours}");
}
