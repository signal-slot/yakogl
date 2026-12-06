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

/// A vertex shader's translation (drawn with a mediump `gl_FragColor =
/// vec4(1.0)`) against Mesa's print.
fn check_vs(src: &str, mesa: &str) {
    let fs = "precision mediump float; void main() { gl_FragColor = vec4(1.0); }";
    match nir_texts(SHC_STAGE_VERTEX, src, Some(fs)) {
        Ok((_, ours)) => assert_eq!(normalise(&ours), normalise(mesa), "{ours}"),
        Err(e) => panic!("{src}: refused: {e:?}"),
    }
}

/// `pow` of a mediump attribute is a lowered call in Mesa (`handle_call`,
/// lower_precision.cpp:527-541; pair `gm2_pow2_4`): `fpow` at 16 bits of
/// `f2fmp`s, where the front end's table records the one 32-bit `fpow`
/// the old walk builds; the translation reads Mesa's own classes
/// (`Module::mesa_prec`, from_ir/precision.rs `mesa_classes`).
#[test]
fn pow_of_a_mediump_attribute_is_a_lowered_call() {
    check_vs(
        "attribute vec4 p; attribute mediump float w; uniform vec3 c; varying vec3 vd;
         void main() { vd = c * pow(w, 2.0); gl_Position = p; }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &vd (shader_out highp vec3)
    32     %3 = deref_var &c (uniform highp vec3)
    32x3   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &w (shader_in mediump float)
    32     %6 = @load_deref (%5) (access=none)
    16     %7 = f2fmp %6
    32     %8 = deref_var &const_temp (function_temp float)
    32     %9 = @load_deref (%8) (access=none)
    16    %10 = f2fmp %9
    16    %11 = fpow %7, %10
    32    %12 = f2f32 %11
    32x3  %13 = fmul %4, %12.xxx
                @store_deref (%2, %13) (wrmask=xyz, access=none)
    32    %14 = deref_var &gl_Position (shader_out highp vec4)
    32    %15 = deref_var &p (shader_in highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
                @store_deref (%14, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// A `bool()` of a mediump attribute is lowered (lower_precision.cpp
/// :156-169, :804-806): `fneu` of `f2fmp` of it and a 16-bit zero, as a
/// declaration's initializer and as a constructor's argument (pair
/// `deqp_boolpix_bw_conv_vec2_bvec2_to_bvec4_vs`), where the expression
/// table classes the constructor's argument alone (lower.rs
/// `join_read_to_f2b`).
#[test]
fn bool_of_a_mediump_attribute_is_lowered() {
    check_vs(
        "precision mediump float; attribute highp vec4 p; attribute vec2 a; varying highp vec4 v;
         void main() { bvec2 b = bvec2(a); gl_Position = p; v = vec4(b, b); }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &b (function_temp bvec2)
    32     %1 = deref_var &a (shader_in mediump vec2)
    32x2   %2 = @load_deref (%1) (access=none)
    16x2   %3 = f2fmp %2
    16x2   %4 = load_const (0x0000, 0x0000) = (0.000000, 0.000000)
    1x2    %5 = fneu %3, %4 (0.000000, 0.000000)
                @store_deref (%0, %5) (wrmask=xy, access=none)
    32     %6 = deref_var &gl_Position (shader_out highp vec4)
    32     %7 = deref_var &p (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %10 = deref_var &b (function_temp bvec2)
    1x2   %11 = @load_deref (%10) (access=none)
    32x2  %12 = b2f32 %11
    32x4  %13 = mov %12.xyxx
                @store_deref (%9, %13) (wrmask=xy, access=none)
    32    %14 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %15 = deref_var &b (function_temp bvec2)
    1x2   %16 = @load_deref (%15) (access=none)
    32x2  %17 = b2f32 %16
    32x4  %18 = mov %17.xxxy
                @store_deref (%14, %18) (wrmask=zw, access=none)
    32    %19 = deref_var &v (shader_out highp vec4)
    32    %20 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
                @store_deref (%19, %21) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
    check_vs(
        "precision mediump float; attribute highp vec4 p; attribute vec2 a; attribute highp vec2 h; varying vec4 v;
         void main() { bvec2 b = bvec2(h); bvec4 o = bvec4(a, b); gl_Position = p; v = vec4(o); }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &vec_ctor#0 (function_temp highp bvec4)
    32     %1 = deref_var &a (shader_in mediump vec2)
    32x2   %2 = @load_deref (%1) (access=none)
    16x2   %3 = f2fmp %2
    16x2   %4 = load_const (0x0000, 0x0000) = (0.000000, 0.000000)
    1x2    %5 = fneu %3, %4 (0.000000, 0.000000)
    1x4    %6 = mov %5.xyxx
                @store_deref (%0, %6) (wrmask=xy, access=none)
    32     %7 = deref_var &vec_ctor#0 (function_temp highp bvec4)
    32     %8 = deref_var &h (shader_in highp vec2)
    32x2   %9 = @load_deref (%8) (access=none)
    32x2  %10 = load_const (0x00000000, 0x00000000) = (0.000000, 0.000000)
    1x2   %11 = fneu %9, %10 (0.000000, 0.000000)
    1x4   %12 = mov %11.xxxy
                @store_deref (%7, %12) (wrmask=zw, access=none)
    32    %13 = deref_var &gl_Position (shader_out highp vec4)
    32    %14 = deref_var &p (shader_in highp vec4)
    32x4  %15 = @load_deref (%14) (access=none)
                @store_deref (%13, %15) (wrmask=xyzw, access=none)
    32    %16 = deref_var &v (shader_out mediump vec4)
    32    %17 = deref_var &vec_ctor#0 (function_temp highp bvec4)
    1x4   %18 = @load_deref (%17) (access=none)
    32x4  %19 = b2f32 %18
                @store_deref (%16, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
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
