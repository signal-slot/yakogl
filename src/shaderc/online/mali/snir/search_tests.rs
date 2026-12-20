// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! nir_search (search.rs) against Mesa's NIR text.
//!
//! Each case is Mesa 26.2.1's NIR of a committed reference pair
//! (tools/mali/testdata/<pair>.vert/.frag, drawn on the drm-shim with
//! NIR_DEBUG=print_vs or print_fs): the dump before an algebraic pass (the
//! last one before the pass's name, with its `decl_var` lines) and the one
//! after it (the dump that follows the name; none follows when the pass
//! made no progress). A case is cut down to the instructions it is about,
//! as its comment says: whole instructions and the variables nothing reads
//! any more are taken out of both texts, never an instruction a rule of
//! the case reads, and the rest is numbered and padded again as
//! nir_print_shader does. The test reads the "before" text
//! ([`parse::shader`]), checks that the printer gives it back, runs the
//! pass and compares the printer's text with "after", byte for byte.
//!
//! The transforms named are Mesa's, by their index in the pass's list
//! (the comments of rules_opt.rs, rules_late.rs and rules_bifrost.rs).

extern crate std;
use std::string::String;

use super::parse::{self, impl_of, printed};
use super::search::*;
use super::*;
use crate::shaderc::online::arena::Arena;

/// Reads `before` as a shader of `stage`, checks the printer gives it
/// back, runs `pass` and returns its progress and the printer's text.
fn run(stage: Stage, before: &'static str, pass: fn(&mut Shader) -> Result<bool, SearchError>) -> (bool, String) {
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, stage, before);
    assert_eq!(printed(&mut sh), impl_of(before), "the case does not read back");
    let progress = pass(&mut sh).unwrap();
    (progress, printed(&mut sh))
}

/// uniload_vs_mat4z, nir_opt_algebraic: before (the whole shader).
const ORDER_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000001)
    32     %1 = deref_var &a_position (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000002)
    32     %5 = ishl %0 (0x1), %4 (0x2)
    32     %6 = iadd %3 (0x0), %5
    32     %7 = ishl %6, %4 (0x2)
    32x4   %8 = @load_ubo (%3 (0x0), %7) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32x4   %9 = fmul %2, %8.zzzz
    32    %10 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%10, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// uniload_vs_mat4z, nir_opt_algebraic: after.
const ORDER_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000001)
    32     %1 = deref_var &a_position (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x00000002)
    32     %5 = ishl %0 (0x1), %4 (0x2)
    32     %6 = ishl %5, %4 (0x2)
    32     %7 = load_const (0x00000000)
    32     %8 = iadd %6, %7 (0x0)
    32x4   %9 = @load_ubo (%3 (0x0), %8) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32x4  %10 = fmul %2, %9.zzzz
    32    %11 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%11, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// deqp_constprod_alg_constmat_fs, nir_opt_algebraic: before (the unused built-in uniforms taken out).
const REPVAR_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp float v_coords (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f800000 = 1.000000)
    32x2   %1 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32x2   %2 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32     %3 = deref_var &v_coords (shader_in highp float)
    32     %4 = @load_deref (%3) (access=none)
    32x2   %5 = fmul %1 (0.600000, 0.700000), %4.xx
    32x2   %6 = fmul %2 (-1.000000, 0.400000), %4.xx
    1      %7 = load_const (true)
    32     %8 = bcsel %7 (true), %5.x, %5.y
    32     %9 = bcsel %7 (true), %6.x, %6.y
    32    %10 = fadd %5.y, %6.y
    32    %11 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %12 = vec4 %8, %9, %10, %0 (0x3f800000)
                @store_deref (%11, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// deqp_constprod_alg_constmat_fs, nir_opt_algebraic: after.
const REPVAR_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f800000 = 1.000000)
    32x2   %1 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32x2   %2 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32     %3 = deref_var &v_coords (shader_in highp float)
    32     %4 = @load_deref (%3) (access=none)
    32x2   %5 = fmul %1 (0.600000, 0.700000), %4.xx
    32x2   %6 = fmul %2 (-1.000000, 0.400000), %4.xx
    1      %7 = load_const (true)
    32     %8 = load_const (0x3f8ccccd = 1.100000)
    32     %9 = fmul %4, %8 (1.100000)
    32    %10 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %11 = vec4 %5.x, %6.x, %9, %0 (0x3f800000)
                @store_deref (%10, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// deqp_unitype_vsmat3_highp, nir_opt_algebraic: before (the second of the three matrix columns).
const CONSTCOND_BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000001)
    32    %2 = load_const (0x00000002)
    32    %3 = load_const (0x00000003)
    32    %4 = imul %1 (0x1), %3 (0x3)
    32    %5 = iadd %0 (0x0), %4
    32    %6 = ishl %5, %2 (0x2)
    32x3  %7 = @load_ubo (%0 (0x0), %6) (access=none, align_mul=4, align_offset=0, range_base=0, range=36)
               // succs: b1
    block b1:
}
";
/// deqp_unitype_vsmat3_highp, nir_opt_algebraic: after.
const CONSTCOND_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x00000002 = 0.000000)
    32     %3 = load_const (0x00000003 = 0.000000)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000003 = 0.000000)
    32     %6 = load_const (0x0000000c = 0.000000 = 12)
    32     %7 = load_const (0x0000000c = 0.000000 = 12)
    32     %8 = load_const (0x00000000 = 0.000000)
    32     %9 = load_const (0x0000000c = 12)
    32x3  %10 = @load_ubo (%0 (0x0), %9 (0xc)) (access=none, align_mul=4, align_offset=0, range_base=0, range=36)
                // succs: b1
    block b1:
}
";
/// tri, nir_opt_algebraic: before (block b0 without the IDVS if and its stores).
const RANGE_BEFORE: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x3f800000 = 1.000000)
    32x3   %2 = @load_viewport_scale
    32x3   %3 = @load_viewport_offset
    32     %4 = frcp %1 (1.000000)
    32     %5 = load_const (0x47000000 = 32768.000000)
    32     %6 = load_const (0xc7000000 = -32768.000000)
    32     %7 = fmax %4, %6 (-32768.000000)
    32     %8 = fmin %7, %5 (32768.000000)
    32     %9 = fmul %0 (0.000000), %8
    32    %10 = fmul %9, %2.z
    32    %11 = fadd %10, %3.z
                // succs: b1
    block b1:
}
";
/// tri, nir_opt_algebraic: after.
const RANGE_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x3f800000 = 1.000000)
    32x3   %2 = @load_viewport_scale
    32x3   %3 = @load_viewport_offset
    32     %4 = frcp %1 (1.000000)
    32     %5 = load_const (0x47000000 = 32768.000000)
    32     %6 = load_const (0xc7000000 = -32768.000000 = -956301312 = 3338665984)
    32     %7 = fcanonicalize %4
    32     %8 = fmin %7, %5 (32768.000000)
    32     %9 = load_const (0x00000000 = 0.000000)
    32    %10 = load_const (0x00000000 = 0.000000)
    32    %11 = fcanonicalize %3.z
                // succs: b1
    block b1:
}
";
/// alu_fsat, nir_opt_algebraic: before (two of the four varying lanes, the position taken out).
const CTRL_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp float u_q (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x3f000000 = 0.500000)
    32     %2 = load_const (0x3e800000 = 0.250000)
    32     %3 = deref_var &u_q (uniform highp float)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = fmax %4, %0 (0.000000) // preserve:inf,nan
    32     %6 = fsat %4 // preserve:inf,nan
    32     %7 = fmul %6, %1 (0.500000)
    32     %8 = fadd %7, %2 (0.250000)
    32     %9 = fmul %5, %1 (0.500000)
    32    %10 = ffma_weak %8, %0 (0.000000), %8 // exact, preserve:inf,nan
                @store_output (%10, %0 (0x0)) (base=1, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump no_signed_zero, xfb())  // v
    32    %11 = ffma_weak %9, %0 (0.000000), %9 // exact, preserve:inf,nan
                @store_output (%11, %0 (0x0)) (base=1, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump no_signed_zero, xfb())  // v
                // succs: b1
    block b1:
}
";
/// alu_fsat, nir_opt_algebraic: after.
const CTRL_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x3f000000 = 0.500000)
    32     %2 = load_const (0x3e800000 = 0.250000)
    32     %3 = deref_var &u_q (uniform highp float)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = fmax %4, %0 (0.000000) // preserve:inf,nan
    32     %6 = fsat %4 // preserve:inf,nan
    32     %7 = fmul %6, %1 (0.500000)
    32     %8 = fadd %7, %2 (0.250000)
    32     %9 = fmul %5, %1 (0.500000)
    32    %10 = ffma %8, %0 (0.000000), %8 // exact, preserve:inf,nan
                @store_output (%10, %0 (0x0)) (base=1, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump no_signed_zero, xfb())  // v
    32    %11 = ffma %9, %0 (0.000000), %9 // exact, preserve:inf,nan
                @store_output (%11, %0 (0x0)) (base=1, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump no_signed_zero, xfb())  // v
                // succs: b1
    block b1:
}
";
/// gm2_varylink_const_black, nir_opt_algebraic_late: before (the x lane of the matrix product, without the code after it).
const STAGE_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 vertex (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x3   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // vertex
    32x4   %2 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=64)
    32     %3 = load_const (0x00000010 = 16)
    32x4   %4 = @load_ubo (%0 (0x0), %3 (0x10)) (access=none, align_mul=1073741824, align_offset=16, range_base=0, range=64)
    32     %5 = fmul %4.x, %1.y
    32     %6 = ffma %2.x, %1.x, %5
    32     %7 = load_const (0x00000020 = 32)
    32x4   %8 = @load_ubo (%0 (0x0), %7 (0x20)) (access=none, align_mul=1073741824, align_offset=32, range_base=0, range=64)
    32     %9 = ffma %8.x, %1.z, %6
    32    %10 = load_const (0x00000030 = 48)
    32x4  %11 = @load_ubo (%0 (0x0), %10 (0x30)) (access=none, align_mul=1073741824, align_offset=48, range_base=0, range=64)
    32    %12 = fadd %9, %11.x
                // succs: b1
    block b1:
}
";
/// deqp_constop_ce_asin_fs, nir_opt_algebraic_late: before (the seven unused gl_FragData outputs taken out).
const LATE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp float ref_out0 (0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %2 = fabs %1 // preserve:inf
    32     %3 = load_const (0x3d4ccccd = 0.050000)
    32     %4 = fmul %3 (0.050000), %2
    32     %5 = fadd %4, %3 (0.050000)
    1      %6 = fge %5, %2 // preserve:inf
    16     %7 = b2f16 %6
    16     %8 = load_const (0x3c00 = 1.000000)
    32     %9 = @load_cumulative_coverage_pan
    32    %10 = @atest_pan (%9, %8 (1.000000))
    16x4  %11 = vec4 %7, %7, %7, %8 (0x3c00)
    64    %12 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%10, %12, %11) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
/// deqp_constop_ce_asin_fs, nir_opt_algebraic_late: after.
const LATE_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %2 = fabs %1 // preserve:inf
    32     %3 = load_const (0x3d4ccccd = 0.050000)
    32     %4 = fmul %3 (0.050000), %2
    32     %5 = ffma %3 (0.050000), %2, %3 (0.050000)
    1      %6 = fge %5, %2 // preserve:inf
    16     %7 = b2f16 %6
    16     %8 = load_const (0x3c00 = 1.000000)
    32     %9 = @load_cumulative_coverage_pan
    32    %10 = @atest_pan (%9, %8 (1.000000))
    16x4  %11 = vec4 %7, %7, %7, %8 (0x3c00)
    64    %12 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%10, %12, %11) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
/// fsconv_fold4, bifrost_nir_lower_algebraic_late: before (the seven unused gl_FragData outputs taken out).
const BIFROST_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16x2   %3 = f2f16 %2.xy
    16x2   %4 = f2f16 %2.zw
    16     %5 = mov %4.y
    16x2   %6 = vec2 %3.x, %3.y
    16     %7 = load_const (0x4000 = 2.000000)
    16x2   %8 = fmul %6, %7 (2.000000).xx
    32     %9 = @load_cumulative_coverage_pan
    32    %10 = @atest_pan (%9, %5)
    16x4  %11 = vec4 %8.x, %8.y, %4.x, %4.y
    64    %12 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%10, %12, %11) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
/// fsconv_fold4, bifrost_nir_lower_algebraic_late: after.
const BIFROST_AFTER: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16x2   %3 = f2f16 %2.xy
    16x2   %4 = f2f16 %2.zw
    16     %5 = mov %4.y
    16x2   %6 = vec2 %3.x, %3.y
    16     %7 = load_const (0x4000 = 2.000000 = 16384)
    16x2   %8 = fadd %6, %6
    32     %9 = @load_cumulative_coverage_pan
    32    %10 = @atest_pan (%9, %5)
    16x4  %11 = vec4 %8.x, %8.y, %4.x, %4.y
    64    %12 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%10, %12, %11) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";

/// The worklist pops the last instruction first (nir_search.c:879-889),
/// so the biggest pattern wins: transform 413, `ishl(iadd(a, #b), #c)`
/// at the root `ishl`, replaces it before transform 49, `iadd(a, 0)`,
/// could take its `iadd` away. The `iadd` has its constant first: the
/// commutative order with the sources swapped matches `#b`. The
/// replacement's `ishl(0, 2)` folds at once into a new constant 0
/// (`construct_value`, :437-456). Then the old `iadd`, still on the list
/// though dead, meets transform 49; the new `iadd(.., 0)` is not on the
/// list (no use of it changed state), so it stays.
#[test]
fn the_root_is_replaced_first_a_commutative_match_and_a_fold() {
    let (progress, text) = run(Stage::Vertex, ORDER_BEFORE, nir_opt_algebraic);
    assert!(progress);
    assert_eq!(text, impl_of(ORDER_AFTER));
}

/// Transform 56, `~fadd(fmul(a, b), fmul(a, c))`: the variable `a` is
/// bound by the first `fmul` and must be the same def through the same
/// swizzle in the second (`match_value`, :243-247); here it is `%4.xx`
/// read through `.y` in each, both `fmul`s with `a` second (three
/// commutative expressions: the `fadd` and both `fmul`s, eight orders). The replacement's
/// `fadd(b, c)` of two constants folds to 1.1. The two `bcsel`s on a
/// constant true are transform 1544.
#[test]
fn a_repeated_variable_binds_one_def_and_swizzle() {
    let (progress, text) = run(Stage::Fragment, REPVAR_BEFORE, nir_opt_algebraic);
    assert!(progress);
    assert_eq!(text, impl_of(REPVAR_AFTER));
}

/// A condition on a constant: transform 4, `imul(a, #b(is_pos_power_of_two))`
/// (nir_search_helpers.h:38-66), matches `imul(1, 3)` with `b` = 1, and its
/// `ishl(3, find_lsb(1))` folds to 3. Transforms 346 and 49 then fold the
/// rest of the column's offset.
#[test]
fn a_condition_on_a_constant() {
    let (progress, text) = run(Stage::Vertex, CONSTCOND_BEFORE, nir_opt_algebraic);
    assert!(progress);
    assert_eq!(text, impl_of(CONSTCOND_AFTER));
}

/// A range-analysis condition: transform 607,
/// `fmax(nsz)(a(is_a_number_not_negative), b(is_not_positive))`, holds
/// on `fmax(frcp(1.0), -32768.0)`: the class of `frcp(1.0)` is +1
/// (`frcp_fp_class`, nir_range_analysis.c:602-634). Transforms 84,
/// `fmul(a, 0.0)`, make the constant 0.0 of the replacement; 46 turns
/// `fadd(a, 0.0)` into `fcanonicalize`.
#[test]
fn a_range_analysis_condition() {
    let (progress, text) = run(Stage::Vertex, RANGE_BEFORE, nir_opt_algebraic);
    assert!(progress);
    assert_eq!(text, impl_of(RANGE_AFTER));
}

/// `fp_math_ctrl` carried: transform 244, `ffma_weak@32(contract)`,
/// excludes an exact instruction (`match_expression`, :332-333), so 245,
/// `ffma_weak@32` to `ffma`, takes it, and the `ffma` keeps
/// `exact, preserve:inf,nan` (`construct_value`, :418-423).
#[test]
fn fp_math_ctrl_is_carried_to_the_replacement() {
    let (progress, text) = run(Stage::Vertex, CTRL_BEFORE, nir_opt_algebraic);
    assert!(progress);
    assert_eq!(text, impl_of(CTRL_AFTER));
}

/// A rule disabled by its condition: transform 334 of the late pass,
/// `~fadd(ffma(is_used_once)(a, b, ffma(c, d, fmul(is_used_once)(e, f))), g)`,
/// holds on the fragment stage only (its condition reads `info->stage`),
/// so Mesa leaves this vertex shader's matrix product as it is: no
/// progress, no dump. The same text as a fragment shader is fused (our
/// result; Mesa's is not drawn for it).
#[test]
fn a_rule_of_another_stage_does_not_apply() {
    let (progress, text) = run(Stage::Vertex, STAGE_BEFORE, nir_opt_algebraic_late);
    assert!(!progress);
    assert_eq!(text, impl_of(STAGE_BEFORE));
    /* read as a fragment shader, the attribute prints under another name,
     * so the text is not compared */
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Fragment, STAGE_BEFORE);
    assert_eq!(nir_opt_algebraic_late(&mut sh), Ok(true));
}

/// nir_opt_algebraic_late's transform 192,
/// `fadd@32(contract)(fmul(is_only_used_by_fadd)(a, b), c)` to `ffma`.
#[test]
fn the_late_pass_fuses_a_product_into_an_ffma() {
    let (progress, text) = run(Stage::Fragment, LATE_BEFORE, nir_opt_algebraic_late);
    assert!(progress);
    assert_eq!(text, impl_of(LATE_AFTER));
}

/// bifrost_nir_lower_algebraic_late's transform 0, `fmul(a, 2.0)` to
/// `fadd(a, a)`, on 16-bit values: the constant 2.0 matched through its
/// `.xx` swizzle.
#[test]
fn the_bifrost_pass_doubles_by_an_add() {
    let (progress, text) = run(Stage::Fragment, BIFROST_BEFORE, bifrost_nir_lower_algebraic_late);
    assert!(progress);
    assert_eq!(text, impl_of(BIFROST_AFTER));
}

/// `is_unsigned_multiple_of_*` asks `nir_def_num_lsb_zero`
/// (nir_range_analysis.c:2634): transform 391, `iand(a(is_unsigned_multiple_of_4),
/// -4)` to `a`, fires on `ishl(x, 2)` (two zero bits) and not on an undef
/// (none known) or on `ishl(x, 1)` (one).
#[test]
fn the_multiple_of_condition_counts_the_zero_bits() {
    let fires = |shift: Option<u64>| {
        let mut buf = std::vec![0u8; 1 << 18];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let c = sh.after_impl();
        let mut b = Builder::at(&mut sh, c);
        let mut x = b.undef(1, 32).unwrap();
        if let Some(k) = shift {
            let k = b.imm(32, k).unwrap();
            x = b.alu(NirOp::Ishl, &[x.into(), k.into()]).unwrap();
        }
        let m4 = b.imm(32, (-4i32) as u32 as u64).unwrap();
        b.alu(NirOp::Iand, &[x.into(), m4.into()]).unwrap();
        nir_opt_algebraic(&mut sh).unwrap()
    };
    assert!(fires(Some(2)));
    assert!(!fires(Some(1)));
    assert!(!fires(None));
}

/// An expression condition read from the instruction: transform 1959,
/// `idiv(imul(no_signed_wrap)(a, b), b)` to `a` (nir_opt_algebraic.py:2422,
/// `no_signed_wrap`, nir_search_helpers.h:872-876), fires on an `imul`
/// marked `nsw` and not on a plain one. Built here, not drawn: no
/// reference pair has an `nsw` product under a division.
#[test]
fn no_signed_wrap_reads_the_instruction() {
    for nsw in [false, true] {
        let mut buf = std::vec![0u8; 1 << 18];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let c = sh.after_impl();
        let mut b = Builder::at(&mut sh, c);
        let x = b.undef(1, 32).unwrap();
        let y = b.undef(1, 32).unwrap();
        let m = b.alu(NirOp::Imul, &[x.into(), y.into()]).unwrap();
        let d = b.alu(NirOp::Idiv, &[m.into(), y.into()]).unwrap();
        let user = b.alu(NirOp::Mov, &[d.into()]).unwrap();
        let mi = sh.def_instr(m);
        if let Kind::Alu { nsw: ref mut s, .. } = sh.instr_mut(mi).kind {
            *s = nsw;
        }
        assert_eq!(nir_opt_algebraic(&mut sh), Ok(nsw));
        let read = sh.src_def(sh.instr_src(sh.def_instr(user), 0));
        assert_eq!(read == x, nsw);
    }
}
