// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 16-bit values of mediump and lowp (M3b, from_ir/precision.rs),
//! against Mesa 26.2.1's own prints: the program drawn on the drm-shim
//! with `NIR_DEBUG=print_fs` (tools/mali/drm_shim_ref.sh), the last dump
//! of the stage before its first `nir_lower_vars_to_ssa`
//! (from_ir_tests.rs's head). Each fragment case was drawn with
//! [`VS`].

extern crate std;

use super::from_ir_tests::{nir_texts, normalise};
use crate::shaderc::SHC_STAGE_FRAGMENT;

/// The vertex shader every case here was drawn with.
const VS: &str = "attribute vec4 p; varying mediump vec4 v; void main() { gl_Position = p; v = p; }";

/// The translation of the fragment shader `fs` against Mesa's print.
fn check(fs: &str, mesa: &str) {
    match nir_texts(SHC_STAGE_FRAGMENT, fs, Some(VS)) {
        Ok((_, ours)) => assert_eq!(normalise(&ours), normalise(mesa), "{ours}"),
        Err(e) => panic!("{fs}: refused: {e:?}"),
    }
}

/// C1, constants and arithmetic: a tree of mediump operations is 16-bit;
/// each read of the varying is `f2fmp` of its load, before its swizzle;
/// each constant a `float16_t` `const_temp` (`vec4(0.5)` is folded by
/// ast_to_hir, an `f16vec4`); the root is `f2f32` of the tree before the
/// store to gl_FragColor.
#[test]
fn a_mediump_tree_is_16_bit_with_conversions_at_its_edges() {
    check(
        "precision mediump float; varying vec4 v;
         void main() { gl_FragColor = v * 2.0 + vec4(0.5) * v.x; }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp f16vec4)
    16x4   %3 = load_const (0x3800, 0x3800, 0x3800, 0x3800) = (0.500000, 0.500000, 0.500000, 0.500000)
                @store_deref (%2, %3 (0.500000, 0.500000, 0.500000, 0.500000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    32     %8 = deref_var &const_temp (function_temp float16_t)
    16     %9 = @load_deref (%8) (access=none)
    16x4  %10 = fmul %7, %9.xxxx
    32    %11 = deref_var &const_temp#0 (function_temp f16vec4)
    16x4  %12 = @load_deref (%11) (access=none)
    32    %13 = deref_var &v (shader_in mediump vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    16x4  %15 = f2fmp %14
    16    %16 = mov %15.x
    16x4  %17 = fmul %12, %16.xxxx
    16x4  %18 = fadd %10, %17
    32x4  %19 = f2f32 %18
                @store_deref (%4, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C1: a highp operand makes its reader 32-bit, so each mediump operand
/// below it is the root of a tree of its own: `f2f32` right after it (and
/// after a scalar root's own `mov`s), before the next operand.
#[test]
fn a_highp_reader_takes_each_mediump_operand_through_f2f32() {
    check(
        "precision mediump float; varying vec4 v; uniform highp vec4 h;
         void main() { gl_FragColor = (v * 2.0) * h + (v.x * 3.0 + v.y); }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float16_t)
    16     %3 = load_const (0x4200 = 3.000000)
                @store_deref (%2, %3 (3.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    32     %8 = deref_var &const_temp (function_temp float16_t)
    16     %9 = @load_deref (%8) (access=none)
    16x4  %10 = fmul %7, %9.xxxx
    32x4  %11 = f2f32 %10
    32    %12 = deref_var &h (uniform highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32x4  %14 = fmul %11, %13
    32    %15 = deref_var &v (shader_in mediump vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    16x4  %17 = f2fmp %16
    16    %18 = mov %17.x
    32    %19 = deref_var &const_temp#0 (function_temp float16_t)
    16    %20 = @load_deref (%19) (access=none)
    16    %21 = fmul %18, %20
    32    %22 = deref_var &v (shader_in mediump vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    16x4  %24 = f2fmp %23
    16    %25 = mov %24.y
    16    %26 = fadd %21, %25
    32    %27 = f2f32 %26
    32x4  %28 = fadd %14, %27.xxxx
                @store_deref (%4, %28) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}
