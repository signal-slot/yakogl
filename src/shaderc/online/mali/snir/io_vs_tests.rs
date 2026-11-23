// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex IO passes against Mesa's NIR before and after each pass.
//!
//! Each case is a NIR Mesa 26.2.1 printed for a committed reference pair
//! (tools/mali/testdata/<pair>.vert and .frag), drawn on the drm-shim with
//! NIR_DEBUG=print_vs (tools/mali/drm_shim_ref.sh run ... --uniform-values):
//! the dump before the pass is read by [`parse`], the pass runs, and the
//! printer must give the dump after the pass byte for byte. Where a case
//! is cut down (instructions of a pass outside this step, or an intrinsic
//! the generated table does not have), the test says which lines went; the
//! rest is renumbered and spaced as `nir_print_shader` does.

extern crate std;
use std::string::String;
use std::vec;

use super::parse;
use super::print;
use super::*;
use crate::shaderc::online::arena::Arena;

/// The printed impl of `sh`, numbered as `nir_print_shader` numbers it.
fn printed(sh: &mut Shader) -> String {
    sh.index_ssa_defs();
    let mut out = String::new();
    print::function_impl(sh, "main", &mut out).unwrap();
    out
}

/// The `impl main { ... }` part of a dump, as the printer writes it.
fn impl_of(dump: &str) -> String {
    let at = dump.find("impl main {").unwrap();
    let mut s = String::from("\n");
    s.push_str(&dump[at..]);
    s.push('\n');
    s
}

/// The parser and the printer agree on a dump with an `if`, a function
/// temporary and every intrinsic form of the vertex passes: the
/// uniload_vs_mat4col pair after pan_nir_lower_vs_outputs, without the
/// three dead lines pan_nir_lower_noperspective_vs left (`mov`, `frcp`,
/// `@load_noperspective_varyings_pan`, not in the generated table).
#[test]
fn a_dump_reads_back_as_printed() {
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, MAT4COL_VS_OUTPUTS);
    assert_eq!(printed(&mut sh), impl_of(MAT4COL_VS_OUTPUTS));
}

const MAT4COL_VS_OUTPUTS: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    block b0:   // preds:
    32     %0 = deref_var &a_position (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000020 = 32)
    32x4   %5 = @load_ubo (%3 (0x0), %4 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %6 = fmul %5.x, %2.x
    32     %7 = fmul %5.y, %2.x
    32     %8 = fmul %5.z, %2.x
    32     %9 = fmul %5.w, %2.x
    32x4  %10 = @load_ubo (%3 (0x0), %3 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %11 = fadd %6, %10.x
    32    %12 = fadd %7, %10.x
    32    %13 = fadd %8, %10.x
    32    %14 = fadd %9, %10.x
    32    %15 = deref_var &gl_Position (shader_out highp vec4)
    32    %16 = load_const (0x00000000 = 0.000000)
    32x4  %17 = vec4 %11, %12, %13, %14
    32x3  %18 = @load_viewport_scale
    32x3  %19 = @load_viewport_offset
    32    %20 = mov %17.w
    32    %21 = frcp %20
    32    %22 = load_const (0x47000000 = 32768.000000)
    32    %23 = load_const (0xc7000000 = -32768.000000)
    32    %24 = fmax %21, %23 (-32768.000000)
    32    %25 = fmin %24, %22 (32768.000000)
    32x3  %26 = mov %17.xyz
    32x3  %27 = fmul %26, %25.xxx
    32x3  %28 = fmul %27, %18
    32x3  %29 = fadd %28, %19
    32    %30 = mov %29.z
    32    %31 = mov %29.y
    32    %32 = mov %29.x
    32x4  %33 = vec4 %32, %31, %30, %25
    32    %34 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%34, %33) (wrmask=xyzw, access=none)
    32    %35 = @load_shader_output_pan
    32    %36 = load_const (0x00000001)
    32    %37 = iand %35, %36 (0x1)
    32    %38 = load_const (0x00000000)
    1     %39 = ine %37, %38 (0x0)
                // succs: b1 b2
    if %39 {
        block b1:   // preds: b0
        32    %40 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %41 = @load_deref (%40) (access=none)
        32    %42 = @load_idvs_output_buf_index_pan
        32    %43 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %44 = @lea_buf_pan (%43 (0x3d000000), %42)
        64    %45 = pack_64_2x32 %44
        64    %46 = load_const (0x0000000000000000)
        64    %47 = iadd %45, %46 (0x0)
                    @store_global (%41, %47) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
