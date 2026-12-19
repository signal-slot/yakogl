// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vivante-st compile never reads the constant (uniform) file through
//! the address register: no source operand of group `u` carries a relative
//! addressing mode (`u[base][a0.x]`).
//!
//! The STM32MP257F's GCNANOULTRA31 sets the hwdb bit
//! `gcFEATURE_BIT_SH_NO_INDEX_CONST_ON_A0` (`no_index_const_on_a0`,
//! `src/core/gpu/vivante/profile.rs`; clear on the i.MX8MP): by its name the
//! part cannot index constants through a0. dEQP-GLES2 indexes uniform arrays
//! at run time (`shaders.indexing.uniform_array.*dynamic*`), so a compile
//! that lowered those reads to `mov v, u[base][a.x]` would be a deterministic
//! DK-only cause rather than the per-boot lane-z one. This file pins that it
//! is not one: the run-time-indexed read is a `load` from the stage's uniform
//! block in memory (`SHC_VIV_CONST_UBO_ADDR`, as Mesa's etnaviv ships it,
//! `ir::Op::LoadUniformIdx` in `src/shaderc/online/select.rs`), and every
//! constant-file read is direct. A temporary array or matrix indexed at run
//! time may still use a0 on the temporary file; that is outside the bit.
//!
//! The shader texts are dEQP-GLES2's, as VK-GL-CTS generates them
//! (`modules/gles2/functional/es2fShaderIndexingTests.cpp`,
//! `createUniformArrayCase` and `createMatrixSubscriptCase`;
//! `es2fShaderMatrixTests.cpp`, `ShaderMatrixCase::init`), specialised by
//! hand for one case each. All of these cases pass in the DK's slices of
//! 2026-12-12/13/15 except `matrix.mul.dynamic_highp_mat4_vec4_fragment`,
//! which reads no uniform at all.
//!
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "vivante-st", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::build::{RGROUP_UNIFORM_0, RGROUP_UNIFORM_1};
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// `uniform_array.vec4_dynamic_read_vertex`.
const UA_VEC4_DYNAMIC_VS: &str = "attribute highp vec4 a_position;\n\
    attribute highp vec4 a_coords;\n\
    varying mediump vec4 v_color;\n\
    uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
    uniform mediump vec4 u_arr[4];\n\
    \n\
    void main()\n\
    {\n\
    \x20   gl_Position = a_position;\n\
    \x20   mediump vec4 res = vec4(0.0);\n\
    \x20   res += u_arr[ui_zero];\n\
    \x20   res += u_arr[ui_one];\n\
    \x20   res += u_arr[ui_two];\n\
    \x20   res += u_arr[ui_three];\n\
    \x20   v_color = vec4(res);\n\
    }\n";

/// `uniform_array.vec4_dynamic_read_fragment`.
const UA_VEC4_DYNAMIC_FS: &str = "varying mediump vec4 v_coords;\n\
    uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
    uniform mediump vec4 u_arr[4];\n\
    \n\
    void main()\n\
    {\n\
    \x20   mediump vec4 res = vec4(0.0);\n\
    \x20   res += u_arr[ui_zero];\n\
    \x20   res += u_arr[ui_one];\n\
    \x20   res += u_arr[ui_two];\n\
    \x20   res += u_arr[ui_three];\n\
    \x20   gl_FragColor = vec4(res);\n\
    }\n";

/// `uniform_array.float_dynamic_read_fragment`.
const UA_FLOAT_DYNAMIC_FS: &str = "varying mediump vec4 v_coords;\n\
    uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
    uniform mediump float u_arr[4];\n\
    \n\
    void main()\n\
    {\n\
    \x20   mediump float res = float(0.0);\n\
    \x20   res += u_arr[ui_zero];\n\
    \x20   res += u_arr[ui_one];\n\
    \x20   res += u_arr[ui_two];\n\
    \x20   res += u_arr[ui_three];\n\
    \x20   gl_FragColor = vec4(res, 0.0, 0.0, 1.0);\n\
    }\n";

/// `uniform_array.vec3_dynamic_loop_read_vertex`.
const UA_VEC3_DYNAMIC_LOOP_VS: &str = "attribute highp vec4 a_position;\n\
    attribute highp vec4 a_coords;\n\
    varying mediump vec4 v_color;\n\
    uniform mediump int ui_four;\n\
    uniform mediump vec3 u_arr[4];\n\
    \n\
    void main()\n\
    {\n\
    \x20   gl_Position = a_position;\n\
    \x20   mediump vec3 res = vec3(0.0);\n\
    \x20   for (int i = 0; i < ui_four; i++)\n\
    \x20       res += u_arr[i];\n\
    \x20   v_color = vec4(res, 1.0);\n\
    }\n";

/// `uniform_array.vec2_static_loop_read_fragment`.
const UA_VEC2_STATIC_LOOP_FS: &str = "varying mediump vec4 v_coords;\n\
    uniform mediump vec2 u_arr[4];\n\
    \n\
    void main()\n\
    {\n\
    \x20   mediump vec2 res = vec2(0.0);\n\
    \x20   for (int i = 0; i < 4; i++)\n\
    \x20       res += u_arr[i];\n\
    \x20   gl_FragColor = vec4(res, 0.0, 1.0);\n\
    }\n";

/// `matrix_subscript.mat4_dynamic_write_dynamic_read_vertex`: a temporary
/// matrix, indexed at run time by uniforms.
const MS_MAT4_DYNAMIC_VS: &str = "attribute highp vec4 a_position;\n\
    attribute highp vec4 a_coords;\n\
    varying mediump vec4 v_color;\n\
    uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
    \n\
    void main()\n\
    {\n\
    \x20   gl_Position = a_position;\n\
    \x20   mediump vec4 coords = a_coords;\n\
    \x20   mediump mat4 tmp;\n\
    \x20   tmp[ui_zero]  = vec4(coords);\n\
    \x20   tmp[ui_one]   = vec4(coords.yzwx) * 0.5;\n\
    \x20   tmp[ui_two]   = vec4(coords.zwxy) * 0.25;\n\
    \x20   tmp[ui_three] = vec4(coords.wxyz) * 0.125;\n\
    \x20   mediump vec4 res = vec4(0.0);\n\
    \x20   res += tmp[ui_zero];\n\
    \x20   res += tmp[ui_one];\n\
    \x20   res += tmp[ui_two];\n\
    \x20   res += tmp[ui_three];\n\
    \x20   v_color = vec4(res);\n\
    }\n";

/// `matrix.mul.uniform_highp_mat4_vec4_vertex`.
const MUL_UNIFORM_MAT4_VEC4_VS: &str = "attribute highp vec4 a_position;\n\
    varying mediump vec4 v_color;\n\
    uniform highp mat4 u_in0;\n\
    const highp vec4 in1 = vec4(-0.5, 0.25, 1.0, 0.5);\n\
    \n\
    void main (void)\n\
    {\n\
    \x20   gl_Position = a_position;\n\
    \x20   highp vec4 res = u_in0 * in1;\n\
    \x20   v_color = vec4(res.x, res.y, res.z+res.w, 1.0);\n\
    }\n";

/// `matrix.mul.dynamic_highp_mat4_mat4_fragment`: the second matrix a uniform.
const MUL_DYNAMIC_MAT4_MAT4_FS: &str = "varying highp mat4 v_mat4;\n\
    uniform highp mat4 u_in1;\n\
    \n\
    void main (void)\n\
    {\n\
    \x20   highp mat4 res = v_mat4 * u_in1;\n\
    \x20   gl_FragColor = vec4(res[0].xyz+res[1].yzw+res[2].zwx+res[3].wxy, 1.0);\n\
    }\n";

/// What a compile's code says about the constant file.
struct Reads {
    ops: Vec<String>,
    /// Every uniform-file source as (instruction, slot, register, addressing mode).
    uniform: Vec<(usize, usize, u16, u8)>,
}

fn compile(stage: u32, src: &str) -> Reads {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}\n{src}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec();
    let (mut ops, mut uniform) = (Vec::new(), Vec::new());
    decode::for_each_instr(&words, |i, ins| {
        ops.push(ins.op().name.to_string());
        for n in 0..3 {
            let Some(s) = ins.src(n) else { continue };
            if s.group == RGROUP_UNIFORM_0 || s.group == RGROUP_UNIFORM_1 {
                uniform.push((i, n, s.reg, s.amode));
            }
        }
        Ok(())
    })
    .expect("the code decodes");
    Reads { ops, uniform }
}

/// One test, the compiles in a fixed order: the compile cache is
/// single-threaded by contract, so the shaders do not run as parallel tests.
#[test]
fn no_vivante_st_compile_reads_the_constant_file_through_a0() {
    let cases: &[(&str, u32, &str, bool)] = &[
        ("uniform_array.vec4_dynamic_read_vertex", SHC_STAGE_VERTEX, UA_VEC4_DYNAMIC_VS, true),
        ("uniform_array.vec4_dynamic_read_fragment", SHC_STAGE_FRAGMENT, UA_VEC4_DYNAMIC_FS, true),
        ("uniform_array.float_dynamic_read_fragment", SHC_STAGE_FRAGMENT, UA_FLOAT_DYNAMIC_FS, true),
        ("uniform_array.vec3_dynamic_loop_read_vertex", SHC_STAGE_VERTEX, UA_VEC3_DYNAMIC_LOOP_VS, true),
        ("uniform_array.vec2_static_loop_read_fragment", SHC_STAGE_FRAGMENT, UA_VEC2_STATIC_LOOP_FS, false),
        ("matrix_subscript.mat4_dynamic_write_dynamic_read_vertex", SHC_STAGE_VERTEX, MS_MAT4_DYNAMIC_VS, false),
        ("matrix.mul.uniform_highp_mat4_vec4_vertex", SHC_STAGE_VERTEX, MUL_UNIFORM_MAT4_VEC4_VS, false),
        ("matrix.mul.dynamic_highp_mat4_mat4_fragment", SHC_STAGE_FRAGMENT, MUL_DYNAMIC_MAT4_MAT4_FS, false),
    ];
    for &(name, stage, src, run_time_index) in cases {
        let r = compile(stage, src);
        /* the shader reads the constant file at all, so the check below is not empty */
        assert!(!r.uniform.is_empty(), "{name}: no uniform-file source in {:?}", r.ops);
        /* every constant-file read is direct: addressing mode 0, never a0.x..a0.w */
        let relative: Vec<_> = r.uniform.iter().filter(|u| u.3 != 0).collect();
        assert!(
            relative.is_empty(),
            "{name}: constant-file sources read through a0 (instr, slot, reg, amode): {relative:?} in {:?}",
            r.ops
        );
        /* a run-time index into a uniform array is a load from the uniform block in memory */
        if run_time_index {
            assert!(r.ops.iter().any(|o| o == "load"), "{name}: no `load` in {:?}", r.ops);
        }
    }
}
