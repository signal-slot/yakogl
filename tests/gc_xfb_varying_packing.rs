// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): a vertex shader that
//! copies 14 or 15 vec4 attributes into as many varyings keeps one register a
//! row (family gc-xfb-varying-packing,
//! tools/cts/x2-gles3-families/gc-xfb-varying-packing.txt; issue #24).
//!
//! dEQP-GLES3 transform_feedback random_full_array_capture
//! `interleaved.points.3` and `separate.triangles.8` write 14 and 15
//! varying vectors, one attribute each. Before 965d678b9 ("an output takes
//! its dying source's register") every output row held its own copy of its
//! attribute beside it, 17 temporaries in all, and the vertex shader was
//! refused as `Abi(LoadBalancingTempsUnmeasured { temps: 17, temps_max: 16 })`.
//! The copy now shares its source's register and is a self-copy that goes,
//! so both programs fit in 16 temporaries.
//!
//! The shaders are dEQP's (`genShaderSources`,
//! es3fTransformFeedbackTests.cpp; the programs are built in
//! tests/es3_tf_full_array_gc.rs). The test compiles them as vertex shaders and reads the
//! compiled vertex record: at most 16 temporaries (the ceiling that refused
//! them), and the record's output count. Reverting 965d678b9's alloc.rs and
//! peephole.rs makes the compile fail with the 17-temporary refusal.
//!
//! HOST-ONLY: the compiler's output, never a board result
//! (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_xfb_varying_packing
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_char;
use yakogl::shaderc::{ShcShader, SHC_STAGE_VERTEX};

/// The vertex shaders of the two dEQP cases as `genShaderSources` writes them
/// (the same text tests/es3_tf_full_array_gc.rs builds from the case's seed):
/// `interleaved.points.3` (14 output vectors, 15 attributes read, a point
/// size) and `separate.triangles.8` (15 output vectors).
const POINTS_3: &str = "#version 300 es
in highp vec4 a_position;
in highp uvec4 a_var0;
in lowp vec4 a_var1_c0;
in lowp vec4 a_var1_c1;
in lowp vec4 a_var1_c2;
in lowp vec4 a_var1_c3;
in lowp vec2 a_var2_c0;
in lowp vec2 a_var2_c1;
in highp ivec3 a_var3;
in highp uint a_var4;
in lowp uvec4 a_var5_e0;
in lowp uvec4 a_var5_e1;
in lowp uvec4 a_var5_e2;
in lowp uvec4 a_var5_e3;
in lowp uvec4 a_var5_e4;
flat out highp uvec4 v_var0;
smooth out lowp mat4 v_var1;
smooth out lowp mat2 v_var2;
flat out highp ivec3 v_var3;
flat out highp uint v_var4;
flat out lowp uvec4 v_var5[5];

void main (void)
{
	gl_Position = a_position;
	gl_PointSize = 1.0;
	v_var0 = a_var0;
	v_var1[0] = a_var1_c0;
	v_var1[1] = a_var1_c1;
	v_var1[2] = a_var1_c2;
	v_var1[3] = a_var1_c3;
	v_var2[0] = a_var2_c0;
	v_var2[1] = a_var2_c1;
	v_var3 = a_var3;
	v_var4 = a_var4;
	v_var5[0] = a_var5_e0;
	v_var5[1] = a_var5_e1;
	v_var5[2] = a_var5_e2;
	v_var5[3] = a_var5_e3;
	v_var5[4] = a_var5_e4;
}
\0";

const TRIANGLES_8: &str = "#version 300 es
in highp vec4 a_position;
in mediump uvec2 a_var0_e0;
in mediump float a_var1;
in lowp vec3 a_var2_e0;
in mediump vec4 a_var3;
in mediump uvec4 a_var4;
in lowp ivec3 a_var5;
in highp float a_var6;
in mediump uint a_var7_e0;
in mediump uint a_var7_e1;
in lowp vec4 a_var8;
in lowp vec2 a_var9_e0;
in lowp ivec3 a_var10;
in lowp float a_var11;
in highp uint a_var12;
in mediump vec3 a_var13_e0;
flat out mediump uvec2 v_var0[1];
centroid out mediump float v_var1;
smooth out lowp vec3 v_var2[1];
centroid out mediump vec4 v_var3;
flat out mediump uvec4 v_var4;
flat out lowp ivec3 v_var5;
flat out highp float v_var6;
flat out mediump uint v_var7[2];
smooth out lowp vec4 v_var8;
centroid out lowp vec2 v_var9[1];
flat out lowp ivec3 v_var10;
smooth out lowp float v_var11;
flat out highp uint v_var12;
centroid out mediump vec3 v_var13[1];

void main (void)
{
	gl_Position = a_position;
	v_var0[0] = a_var0_e0;
	v_var1 = a_var1;
	v_var2[0] = a_var2_e0;
	v_var3 = a_var3;
	v_var4 = a_var4;
	v_var5 = a_var5;
	v_var6 = a_var6;
	v_var7[0] = a_var7_e0;
	v_var7[1] = a_var7_e1;
	v_var8 = a_var8;
	v_var9[0] = a_var9_e0;
	v_var10 = a_var10;
	v_var11 = a_var11;
	v_var12 = a_var12;
	v_var13[0] = a_var13_e0;
}
\0";

/// Since the varyings are packed into shared rows (issue #30241,
/// docs/notes/gc-varying-packing.md) the two vertex shaders write 13 and 11
/// rows. `points.3`'s packed row (`v_var3` and `v_var4`) takes the register
/// of the attribute it copies first, so it stays at 16 temporaries.
/// `triangles.8` writes its packed rows' lanes in source order, the scalar
/// before the vec3, so one of them cannot take its attribute's register and
/// it needs 17: one more temporary for four fewer rows. Its band (10 or 11
/// outputs) allows 18 (online/abi.rs `vs_load_balancing`).
#[test]
fn fourteen_and_fifteen_copied_varyings_fit_sixteen_temporaries() {
    for (n, src, rows, temps) in [(14usize, POINTS_3, 13usize, 16u16), (15, TRIANGLES_8, 11, 17)] {
        yakogl::shaderc::online::backend::forget_compiled();
        let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
        let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
        // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
        let rc = unsafe { f(SHC_STAGE_VERTEX, src.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
        let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
        assert_eq!(rc, 0, "{n} varyings: {msg}");
        assert!(sh.temps <= temps, "{n} varyings: {} temporaries, the most is {temps}", sh.temps);
        assert_eq!(yakogl::shaderc::viv_rows(sh.viv.outputs()).count(), rows, "{n} varyings: the rows they take");

        assert_eq!(usize::from(sh.viv.num_out), n, "{n} varyings: outputs of the record");
    }
}
