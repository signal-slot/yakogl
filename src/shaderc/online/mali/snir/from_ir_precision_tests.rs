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

/// The vertex shader the C2 cases were drawn with.
const VS2: &str = "attribute vec4 p; varying mediump vec4 v; varying mediump vec4 w;
                   void main() { gl_Position = p; v = p; w = p * 2.0; }";

/// The translation of the fragment shader `gl_FragColor = <body>;` of the
/// C2 cases against Mesa's print.
fn check2(body: &str, mesa: &str) {
    let fs = std::format!(
        "precision mediump float; varying vec4 v; varying vec4 w; uniform highp vec4 h;\n         void main() {{ gl_FragColor = {body}; }}"
    );
    match nir_texts(SHC_STAGE_FRAGMENT, &fs, Some(VS2)) {
        Ok((_, ours)) => assert_eq!(normalise(&ours), normalise(mesa), "{ours}"),
        Err(e) => panic!("{fs}: refused: {e:?}"),
    }
}

/// C2: `normalize` of a mediump varying is lowered (`handle_call`): Mesa's body
/// with mediump parameters, each read of `x` an `f2fmp` of the varying's
/// load (the inlined assignment's conversion, grafted to the read).
#[test]
fn a_lowered_normalize_reads_each_parameter_through_f2fmp() {
    check2(
        "normalize(v)",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &v (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16x4   %3 = f2fmp %2
    32     %4 = deref_var &v (shader_in mediump vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    16x4   %6 = f2fmp %5
    32     %7 = deref_var &v (shader_in mediump vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    16x4   %9 = f2fmp %8
    16    %10 = fdot4 %6, %9
    16    %11 = frsq %10
    16x4  %12 = fmul %3, %11.xxxx
    32x4  %13 = f2f32 %12
                @store_deref (%0, %13) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C2: a lowered `clamp(v, 0.0, 1.0)` reads its bounds through `f2fmp` of
/// 32-bit constants, which GLSL's saturate rule does not take: `fmax` and
/// `fmin`.
#[test]
fn a_lowered_clamp_of_0_and_1_is_no_saturate() {
    check2(
        "clamp(v, 0.0, 1.0)",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x00000000 = 0.000000)
                @store_deref (%0, %1 (0.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x3f800000 = 1.000000)
                @store_deref (%2, %3 (1.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    32     %8 = deref_var &const_temp (function_temp float)
    32     %9 = @load_deref (%8) (access=none)
    16    %10 = f2fmp %9
    16x4  %11 = fmax %7, %10.xxxx // preserve:inf,nan
    32    %12 = deref_var &const_temp#0 (function_temp float)
    32    %13 = @load_deref (%12) (access=none)
    16    %14 = f2fmp %13
    16x4  %15 = fmin %11, %14.xxxx // preserve:inf,nan
    32x4  %16 = f2f32 %15
                @store_deref (%4, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C2: the same for `min(max(v, 0.0), 1.0)` written in the source.
#[test]
fn a_lowered_min_of_max_is_no_saturate() {
    check2(
        "min(max(v, 0.0), 1.0)",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x00000000 = 0.000000)
                @store_deref (%0, %1 (0.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x3f800000 = 1.000000)
                @store_deref (%2, %3 (1.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    32     %8 = deref_var &const_temp (function_temp float)
    32     %9 = @load_deref (%8) (access=none)
    16    %10 = f2fmp %9
    16x4  %11 = fmax %7, %10.xxxx // preserve:inf,nan
    32    %12 = deref_var &const_temp#0 (function_temp float)
    32    %13 = @load_deref (%12) (access=none)
    16    %14 = f2fmp %13
    16x4  %15 = fmin %11, %14.xxxx // preserve:inf,nan
    32x4  %16 = f2f32 %15
                @store_deref (%4, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C2: a lowered `smoothstep`: an argument that is a lowered tree's root
/// (`w.x`) is `f2f32` of it then `f2fmp`; the body's `t` is a mediump
/// `f16vec4`, its constants `float16_t`, its clamp `fmax` and `fmin`.
#[test]
fn a_lowered_smoothstep_has_a_16_bit_temporary() {
    check2(
        "smoothstep(w.x, w.y, v)",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x0000 = 0.000000)
                @store_deref (%0, %1 (0.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float16_t)
    16     %3 = load_const (0x3c00 = 1.000000)
                @store_deref (%2, %3 (1.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp float16_t)
    16     %5 = load_const (0x4200 = 3.000000)
                @store_deref (%4, %5 (3.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp float16_t)
    16     %7 = load_const (0x4000 = 2.000000)
                @store_deref (%6, %7 (2.000000)) (wrmask=x, access=none)
    32     %8 = deref_var &compiler_temp (function_temp mediump f16vec4)
    32     %9 = deref_var &v (shader_in mediump vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    16x4  %11 = f2fmp %10
    32    %12 = deref_var &w (shader_in mediump vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    16x4  %14 = f2fmp %13
    16    %15 = mov %14.x
    32    %16 = f2f32 %15
    16    %17 = f2fmp %16
    16x4  %18 = fsub %11, %17.xxxx
    32    %19 = deref_var &w (shader_in mediump vec4)
    32x4  %20 = @load_deref (%19) (access=none)
    16x4  %21 = f2fmp %20
    16    %22 = mov %21.y
    32    %23 = f2f32 %22
    16    %24 = f2fmp %23
    32    %25 = deref_var &w (shader_in mediump vec4)
    32x4  %26 = @load_deref (%25) (access=none)
    16x4  %27 = f2fmp %26
    16    %28 = mov %27.x
    32    %29 = f2f32 %28
    16    %30 = f2fmp %29
    16    %31 = fsub %24, %30
    16x4  %32 = fdiv %18, %31.xxxx
    32    %33 = deref_var &const_temp (function_temp float16_t)
    16    %34 = @load_deref (%33) (access=none)
    16x4  %35 = fmax %32, %34.xxxx // preserve:inf,nan
    32    %36 = deref_var &const_temp#0 (function_temp float16_t)
    16    %37 = @load_deref (%36) (access=none)
    16x4  %38 = fmin %35, %37.xxxx // preserve:inf,nan
                @store_deref (%8, %38) (wrmask=xyzw, access=none)
    32    %39 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %40 = deref_var &compiler_temp (function_temp mediump f16vec4)
    16x4  %41 = @load_deref (%40) (access=none)
    32    %42 = deref_var &compiler_temp (function_temp mediump f16vec4)
    16x4  %43 = @load_deref (%42) (access=none)
    32    %44 = deref_var &const_temp#1 (function_temp float16_t)
    16    %45 = @load_deref (%44) (access=none)
    32    %46 = deref_var &const_temp#2 (function_temp float16_t)
    16    %47 = @load_deref (%46) (access=none)
    32    %48 = deref_var &compiler_temp (function_temp mediump f16vec4)
    16x4  %49 = @load_deref (%48) (access=none)
    16x4  %50 = fmul %47.xxxx, %49
    16x4  %51 = fsub %45.xxxx, %50
    16x4  %52 = fmul %43, %51
    16x4  %53 = fmul %41, %52
    32x4  %54 = f2f32 %53
                @store_deref (%39, %54) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C2: a lowered call's result read through a swizzle by a 32-bit
/// operation: the swizzle at 16 bits, then `f2f32`.
#[test]
fn a_lowered_call_read_by_a_highp_product_is_f2f32_of_its_swizzle() {
    check2(
        "h * sqrt(v * 2.0).x",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &h (uniform highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    32     %8 = deref_var &const_temp (function_temp float16_t)
    16     %9 = @load_deref (%8) (access=none)
    16x4  %10 = fmul %7, %9.xxxx
    32x4  %11 = f2f32 %10
    16x4  %12 = f2fmp %11
    16x4  %13 = fsqrt %12
    16    %14 = mov %13.x
    32    %15 = f2f32 %14
    32x4  %16 = fmul %4, %15.xxxx
                @store_deref (%2, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C2: `pow` with a highp argument stays 32-bit; its lowered argument is
/// the root of its own tree, `f2f32` of it.
#[test]
fn a_call_with_a_highp_argument_takes_a_lowered_argument_through_f2f32() {
    check2(
        "pow(v * 2.0, h)",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    32     %6 = deref_var &const_temp (function_temp float16_t)
    16     %7 = @load_deref (%6) (access=none)
    16x4   %8 = fmul %5, %7.xxxx
    32x4   %9 = f2f32 %8
    32    %10 = deref_var &h (uniform highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32x4  %12 = fpow %9, %11
                @store_deref (%2, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// The translation of the fragment shader `main() { <body> }` of the
/// C3 cases (drawn with [`VS2`]) against Mesa's print.
fn check3(body: &str, mesa: &str) {
    check_fs(
        &std::format!(
            "precision mediump float; varying vec4 v; varying vec4 w; uniform highp vec4 h;\n             void main() {{ {body} }}"
        ),
        mesa,
    );
}

/// The translation of the fragment shader `fs` (drawn with [`VS2`])
/// against Mesa's print.
fn check_fs(fs: &str, mesa: &str) {
    match nir_texts(SHC_STAGE_FRAGMENT, fs, Some(VS2)) {
        Ok((_, ours)) => assert_eq!(normalise(&ours), normalise(mesa), "{ours}"),
        Err(e) => panic!("{fs}: refused: {e:?}"),
    }
}

/// C3: a lowp and a mediump local are `f16vecN` variables of their word,
/// a highp one stays 32-bit; GLSL grafts each (stored once, read once):
/// a tree stored to a 16-bit local loses its `f2f32`, a 16-bit local read
/// whole by a 32-bit reader is `f2f32` of it (`lowerp`, grafted).
#[test]
fn mediump_and_lowp_locals_are_16_bit_variables_of_their_word() {
    check3(
        "lowp vec4 t = v * w; mediump float s = v.x; highp vec4 q = v * 3.0; gl_FragColor = t * h + s + q;",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4200 = 3.000000)
                @store_deref (%0, %1 (3.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    32     %6 = deref_var &w (shader_in mediump vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    16x4   %8 = f2fmp %7
    16x4   %9 = fmul %5, %8
    32x4  %10 = f2f32 %9
    32    %11 = deref_var &h (uniform highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32x4  %13 = fmul %10, %12
    32    %14 = deref_var &v (shader_in mediump vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    16x4  %16 = f2fmp %15
    16    %17 = mov %16.x
    32    %18 = f2f32 %17
    32x4  %19 = fadd %13, %18.xxxx
    32    %20 = deref_var &v (shader_in mediump vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    16x4  %22 = f2fmp %21
    32    %23 = deref_var &const_temp (function_temp float16_t)
    16    %24 = @load_deref (%23) (access=none)
    16x4  %25 = fmul %22, %24.xxxx
    32x4  %26 = f2f32 %25
    32x4  %27 = fadd %19, %26
                @store_deref (%2, %27) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C3: a 16-bit local not grafted (stored twice): a read through a
/// swizzle by a 32-bit reader is the swizzle at 16 bits then `f2f32` (the
/// swizzle is the lowered tree), a highp constructor's temporary stays
/// 32-bit.
#[test]
fn a_16_bit_local_read_through_a_swizzle_by_a_32_bit_reader() {
    check3(
        "vec4 t = v * w; t.xy = t.yx * 2.0; gl_FragColor = vec4(t.zw, h.x * t.x, 1.0) + h * t.y;",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x3f800000 = 1.000000)
                @store_deref (%2, %3 (1.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &t (function_temp mediump f16vec4)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    32     %8 = deref_var &w (shader_in mediump vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    16x4  %10 = f2fmp %9
    16x4  %11 = fmul %7, %10
                @store_deref (%4, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &t (function_temp mediump f16vec4)
    32    %13 = deref_var &t (function_temp mediump f16vec4)
    16x4  %14 = @load_deref (%13) (access=none)
    16x2  %15 = mov %14.yx
    32    %16 = deref_var &const_temp (function_temp float16_t)
    16    %17 = @load_deref (%16) (access=none)
    16x2  %18 = fmul %15, %17.xx
    16x4  %19 = mov %18.xyxx
    16x2  %20 = mov %19.xy
    16x4  %21 = mov %20.xyxx
                @store_deref (%12, %21) (wrmask=xy, access=none)
    32    %22 = deref_var &vec_ctor (function_temp highp vec4)
    32    %23 = deref_var &const_temp#0 (function_temp float)
    32    %24 = @load_deref (%23) (access=none)
    32x4  %25 = mov %24.xxxx
                @store_deref (%22, %25) (wrmask=w, access=none)
    32    %26 = deref_var &vec_ctor (function_temp highp vec4)
    32    %27 = deref_var &t (function_temp mediump f16vec4)
    16x4  %28 = @load_deref (%27) (access=none)
    16x2  %29 = mov %28.zw
    32x2  %30 = f2f32 %29
    32x4  %31 = mov %30.xyxx
                @store_deref (%26, %31) (wrmask=xy, access=none)
    32    %32 = deref_var &vec_ctor (function_temp highp vec4)
    32    %33 = deref_var &h (uniform highp vec4)
    32x4  %34 = @load_deref (%33) (access=none)
    32    %35 = mov %34.x
    32    %36 = deref_var &t (function_temp mediump f16vec4)
    16x4  %37 = @load_deref (%36) (access=none)
    16    %38 = mov %37.x
    32    %39 = f2f32 %38
    32    %40 = fmul %35, %39
    32x4  %41 = mov %40.xxxx
                @store_deref (%32, %41) (wrmask=z, access=none)
    32    %42 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %43 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %44 = @load_deref (%43) (access=none)
    32    %45 = deref_var &h (uniform highp vec4)
    32x4  %46 = @load_deref (%45) (access=none)
    32    %47 = deref_var &t (function_temp mediump f16vec4)
    16x4  %48 = @load_deref (%47) (access=none)
    16    %49 = mov %48.y
    32    %50 = f2f32 %49
    32x4  %51 = fmul %46, %50.xxxx
    32x4  %52 = fadd %44, %51
                @store_deref (%42, %52) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C3: a mediump local's constant initializer is its fp16 value
/// (`glsl_16bit_consts`, lower_precision.cpp:1040-1046).
#[test]
fn a_16_bit_local_s_constant_initializer_is_fp16() {
    check3(
        "vec4 t = vec4(0.5, 0.25, 1.0, 2.0); t += v; gl_FragColor = t * h.x;",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &t (function_temp mediump f16vec4)
    16x4   %1 = load_const (0x3800, 0x3400, 0x3c00, 0x4000) = (0.500000, 0.250000, 1.000000, 2.000000)
                @store_deref (%0, %1 (0.500000, 0.250000, 1.000000, 2.000000)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &const_temp (function_temp vec4)
    32x4   %3 = load_const (0x3f000000, 0x3e800000, 0x3f800000, 0x40000000) = (0.500000, 0.250000, 1.000000, 2.000000)
                @store_deref (%2, %3 (0.500000, 0.250000, 1.000000, 2.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &t (function_temp mediump f16vec4)
    32     %5 = deref_var &const_temp (function_temp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
                @store_deref (%4, %7) (wrmask=xyzw, access=none)
    32     %8 = deref_var &t (function_temp mediump f16vec4)
    32     %9 = deref_var &t (function_temp mediump f16vec4)
    16x4  %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &v (shader_in mediump vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    16x4  %13 = f2fmp %12
    16x4  %14 = fadd %10, %13
                @store_deref (%8, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %16 = deref_var &t (function_temp mediump f16vec4)
    16x4  %17 = @load_deref (%16) (access=none)
    32x4  %18 = f2f32 %17
    32    %19 = deref_var &h (uniform highp vec4)
    32x4  %20 = @load_deref (%19) (access=none)
    32    %21 = mov %20.x
    32x4  %22 = fmul %18, %21.xxxx
                @store_deref (%15, %22) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C4: a mediump and a lowp uniform are 16-bit variables of their word
/// (`fp16_const_buffers`, lower_precision.cpp:1022-1031): read in a tree
/// as they are, read whole by a 32-bit reader through `f2f32` of the load,
/// read through a swizzle by one the swizzle at 16 bits then `f2f32`.
#[test]
fn mediump_and_lowp_uniforms_are_16_bit_variables_of_their_word() {
    check_fs(
        "precision mediump float; varying vec4 v; varying vec4 w; uniform highp vec4 h;
         uniform vec4 u; uniform lowp vec2 k; uniform float f;
         void main() { gl_FragColor = (v * u + k.xyxy) * h + h * u.x + h * f; }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &v (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16x4   %3 = f2fmp %2
    32     %4 = deref_var &u (uniform mediump f16vec4)
    16x4   %5 = @load_deref (%4) (access=none)
    16x4   %6 = fmul %3, %5
    32     %7 = deref_var &k (uniform lowp f16vec2)
    16x2   %8 = @load_deref (%7) (access=none)
    16x4   %9 = mov %8.xyxy
    16x4  %10 = fadd %6, %9
    32x4  %11 = f2f32 %10
    32    %12 = deref_var &h (uniform highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32x4  %14 = fmul %11, %13
    32    %15 = deref_var &h (uniform highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    32    %17 = deref_var &u (uniform mediump f16vec4)
    16x4  %18 = @load_deref (%17) (access=none)
    16    %19 = mov %18.x
    32    %20 = f2f32 %19
    32x4  %21 = fmul %16, %20.xxxx
    32x4  %22 = fadd %14, %21
    32    %23 = deref_var &h (uniform highp vec4)
    32x4  %24 = @load_deref (%23) (access=none)
    32    %25 = deref_var &f (uniform mediump float16_t)
    16    %26 = @load_deref (%25) (access=none)
    32    %27 = f2f32 %26
    32x4  %28 = fmul %24, %27.xxxx
    32x4  %29 = fadd %22, %28
                @store_deref (%0, %29) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// C4: a mediump uniform in a vertex shader (drawn with a highp
/// `gl_FragColor = vec4(1.0)` fragment shader).
#[test]
fn a_mediump_uniform_of_a_vertex_shader_is_16_bit() {
    let vs = "attribute vec4 a; uniform mediump vec4 u; void main() { gl_Position = a * u; }";
    let fs = "precision highp float; void main() { gl_FragColor = vec4(1.0); }";
    match nir_texts(crate::shaderc::SHC_STAGE_VERTEX, vs, Some(fs)) {
        Ok((_, ours)) => assert_eq!(
            normalise(&ours),
            normalise(
                "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform mediump f16vec4)
    16x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = f2f32 %4
    32x4  %6 = fmul %2, %5
               @store_deref (%0, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}"
            ),
            "{ours}"
        ),
        Err(e) => panic!("{vs}: refused: {e:?}"),
    }
}

/// A lowered call reads a 16-bit variable read whole as it is (a bare
/// dereference is no tree, lower_precision.cpp:835-843), and one read
/// through a swizzle as a tree's root: the swizzle at 16 bits, `f2f32`,
/// then the parameter's `f2fmp`.
#[test]
fn a_lowered_call_reads_a_16_bit_variable_whole_as_it_is() {
    check3(
        "vec4 t = v * w; gl_FragColor = sqrt(t) + cos(t.yx).xyxy;",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &t (function_temp mediump f16vec4)
    32     %1 = deref_var &v (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16x4   %3 = f2fmp %2
    32     %4 = deref_var &w (shader_in mediump vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    16x4   %6 = f2fmp %5
    16x4   %7 = fmul %3, %6
                @store_deref (%0, %7) (wrmask=xyzw, access=none)
    32     %8 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %9 = deref_var &t (function_temp mediump f16vec4)
    16x4  %10 = @load_deref (%9) (access=none)
    16x4  %11 = fsqrt %10
    32    %12 = deref_var &t (function_temp mediump f16vec4)
    16x4  %13 = @load_deref (%12) (access=none)
    16x2  %14 = mov %13.yx
    32x2  %15 = f2f32 %14
    16x2  %16 = f2fmp %15
    16x2  %17 = fcos %16
    16x4  %18 = mov %17.xyxy
    16x4  %19 = fadd %11, %18
    32x4  %20 = f2f32 %19
                @store_deref (%8, %20) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// A look-up of a lowp sampler (the default of both stages) is 16-bit
/// (lower_precision.cpp:384-394): `float16` its `dest_type`, read in a
/// tree as it is, through a swizzle at 16 bits; each argument a tree of
/// its own read at 32 bits (`f2f32` of a lowered root); a highp sampler's
/// look-up stays `float32`. The print's `deref_texture_src` is removed
/// and the look-up's first two sources rewritten as
/// `gl_nir_inline_functions` does (from_ir_tex_tests.rs's head).
#[test]
fn a_look_up_of_a_lowp_sampler_is_16_bit() {
    check_fs(
        "precision mediump float; varying vec4 v; varying vec4 w; uniform sampler2D s; uniform highp sampler2D hs;
         void main() { gl_FragColor = texture2D(s, v.xy) * w + texture2D(s, w.zw * 2.0).x * v + texture2D(hs, v.xy); }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &s (uniform lowp sampler2D)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    16x2   %8 = mov %7.xy
    32x2   %9 = f2f32 %8
    16x4  %10 = (float16)tex %3 (texture_deref), %3 (sampler_deref), %9 (coord), 2D
    32    %11 = deref_var &w (shader_in mediump vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    16x4  %13 = f2fmp %12
    16x4  %14 = fmul %10, %13
    32    %15 = deref_var &s (uniform lowp sampler2D)
    32    %17 = deref_var &w (shader_in mediump vec4)
    32x4  %18 = @load_deref (%17) (access=none)
    16x4  %19 = f2fmp %18
    16x2  %20 = mov %19.zw
    32    %21 = deref_var &const_temp (function_temp float16_t)
    16    %22 = @load_deref (%21) (access=none)
    16x2  %23 = fmul %20, %22.xx
    32x2  %24 = f2f32 %23
    16x4  %25 = (float16)tex %15 (texture_deref), %15 (sampler_deref), %24 (coord), 2D
    16    %26 = mov %25.x
    32    %27 = deref_var &v (shader_in mediump vec4)
    32x4  %28 = @load_deref (%27) (access=none)
    16x4  %29 = f2fmp %28
    16x4  %30 = fmul %26.xxxx, %29
    16x4  %31 = fadd %14, %30
    32x4  %32 = f2f32 %31
    32    %33 = deref_var &hs (uniform highp sampler2D)
    32    %35 = deref_var &v (shader_in mediump vec4)
    32x4  %36 = @load_deref (%35) (access=none)
    16x4  %37 = f2fmp %36
    16x2  %38 = mov %37.xy
    32x2  %39 = f2f32 %38
    32x4  %40 = (float32)tex %33 (texture_deref), %33 (sampler_deref), %39 (coord), 2D
    32x4  %41 = fadd %32, %40
                @store_deref (%2, %41) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// A lowered projective look-up reads `P` through its parameter, mediump
/// in the lowered body: `P.xy` and `P`'s last lane are trees of their own
/// (`f2fmp` of a 32-bit argument, or `f2f32` then `f2fmp` of a lowered
/// one, the swizzle at 16 bits, then `f2f32`), each of its own copy of P.
#[test]
fn a_lowered_projective_look_up_reads_p_through_its_parameter() {
    check_fs(
        "precision mediump float; varying vec4 v; varying vec4 w; uniform sampler2D s;
         void main() { gl_FragColor = texture2DProj(s, v) + texture2DProj(s, w * 2.0); }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp float16_t)
    16     %3 = load_const (0x4000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &s (uniform lowp sampler2D)
    32     %7 = deref_var &v (shader_in mediump vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    16x4   %9 = f2fmp %8
    16x2  %10 = mov %9.xy
    32x2  %11 = f2f32 %10
    32    %12 = deref_var &v (shader_in mediump vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    16x4  %14 = f2fmp %13
    16    %15 = mov %14.w
    32    %16 = f2f32 %15
    16x4  %17 = (float16)tex %5 (texture_deref), %5 (sampler_deref), %11 (coord), %16 (projector), 2D
    32    %18 = deref_var &s (uniform lowp sampler2D)
    32    %20 = deref_var &w (shader_in mediump vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    16x4  %22 = f2fmp %21
    32    %23 = deref_var &const_temp (function_temp float16_t)
    16    %24 = @load_deref (%23) (access=none)
    16x4  %25 = fmul %22, %24.xxxx
    32x4  %26 = f2f32 %25
    16x4  %27 = f2fmp %26
    16x2  %28 = mov %27.xy
    32x2  %29 = f2f32 %28
    32    %30 = deref_var &w (shader_in mediump vec4)
    32x4  %31 = @load_deref (%30) (access=none)
    16x4  %32 = f2fmp %31
    32    %33 = deref_var &const_temp#1 (function_temp float16_t)
    16    %34 = @load_deref (%33) (access=none)
    16x4  %35 = fmul %32, %34.xxxx
    32x4  %36 = f2f32 %35
    16x4  %37 = f2fmp %36
    16    %38 = mov %37.w
    32    %39 = f2f32 %38
    16x4  %40 = (float16)tex %18 (texture_deref), %18 (sampler_deref), %29 (coord), %39 (projector), 2D
    16x4  %41 = fadd %17, %40
    32x4  %42 = f2f32 %41
                @store_deref (%4, %42) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}

/// A compare of mediump values is a 16-bit compare (lower_precision.cpp
/// :156-169: a bool expression is lowered), its operands' tree at 16 bits
/// and its bool no `f2f32`; `float(b)` in a lowered tree is `b2f16`
/// (:801-803), `bool(x)` of a lowered tree `fneu` of a 16-bit zero
/// (`f162b`, :804-806) and `float()` of that bool outside any tree
/// `b2f32`.
#[test]
fn a_mediump_compare_is_16_bit_and_float_of_it_b2f16() {
    check_fs(
        "precision mediump float; varying vec4 v; uniform vec4 u; uniform vec4 c;
         void main() { gl_FragColor = vec4(float(u.x > c.y * 2.0) + float(u.z > 0.5), float(bool(c.w * 3.0)), 0.0, 1.0) * v; }",
        "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%0, %1 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float16_t)
    16     %3 = load_const (0x4000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp float16_t)
    16     %5 = load_const (0x3800 = 0.500000)
                @store_deref (%4, %5 (0.500000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp float16_t)
    16     %7 = load_const (0x4200 = 3.000000)
                @store_deref (%6, %7 (3.000000)) (wrmask=x, access=none)
    32     %8 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32     %9 = deref_var &const_temp (function_temp vec2)
    32x2  %10 = @load_deref (%9) (access=none)
    16x2  %11 = f2fmp %10
    16x4  %12 = mov %11.xxxy
                @store_deref (%8, %12) (wrmask=zw, access=none)
    32    %13 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %14 = deref_var &c (uniform mediump f16vec4)
    16x4  %15 = @load_deref (%14) (access=none)
    16    %16 = mov %15.y
    32    %17 = deref_var &const_temp#0 (function_temp float16_t)
    16    %18 = @load_deref (%17) (access=none)
    16    %19 = fmul %16, %18
    32    %20 = deref_var &u (uniform mediump f16vec4)
    16x4  %21 = @load_deref (%20) (access=none)
    16    %22 = mov %21.x
    1     %23 = flt %19, %22 // preserve:inf
    16    %24 = b2f16 %23
    32    %25 = deref_var &const_temp#1 (function_temp float16_t)
    16    %26 = @load_deref (%25) (access=none)
    32    %27 = deref_var &u (uniform mediump f16vec4)
    16x4  %28 = @load_deref (%27) (access=none)
    16    %29 = mov %28.z
    1     %30 = flt %26, %29 // preserve:inf
    16    %31 = b2f16 %30
    16    %32 = fadd %24, %31
    16x4  %33 = mov %32.xxxx
                @store_deref (%13, %33) (wrmask=x, access=none)
    32    %34 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %35 = deref_var &c (uniform mediump f16vec4)
    16x4  %36 = @load_deref (%35) (access=none)
    16    %37 = mov %36.w
    32    %38 = deref_var &const_temp#2 (function_temp float16_t)
    16    %39 = @load_deref (%38) (access=none)
    16    %40 = fmul %37, %39
    16    %41 = load_const (0x0000 = 0.000000)
    1     %42 = fneu %40, %41 (0.000000)
    16    %43 = b2f16 %42
    16x4  %44 = mov %43.xxxx
                @store_deref (%34, %44) (wrmask=y, access=none)
    32    %45 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %46 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %47 = @load_deref (%46) (access=none)
    32    %48 = deref_var &v (shader_in mediump vec4)
    32x4  %49 = @load_deref (%48) (access=none)
    16x4  %50 = f2fmp %49
    16x4  %51 = fmul %47, %50
    32x4  %52 = f2f32 %51
                @store_deref (%45, %52) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}",
    );
}
