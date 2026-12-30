// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): `textureGrad` on 2D, 2D array, 3D and cube samplers
//! (`select/tex_grad.rs`, docs/notes/gc-texgrad.md).
//!
//! dEQP-GLES3 `shaders.texture_functions.texturegrad.*`
//! (es3fShaderTextureFunctionTests.cpp) was refused at compile on the GC7000
//! (cause gc-texfunc-grad, fixed by dddba8a04 and 18192c5fc). The gradient
//! family now
//! lowers a 2D or 2D array `textureGrad` as Mesa's `nir_lower_tex`
//! `lower_gradient` does: the level `log2(max(|dPdx * size|, |dPdy * size|))`
//! from the base level's size (three lanes on a 3D sampler), then the
//! explicit-level look-up `textureLod` selects (`texldl`, the level in SRC1).
//! A cube's gradients are first projected onto the major-axis face, as
//! `lower_gradient_cube_map` does.
//!
//! This file holds: the dEQP-shaped fragment and vertex shaders of the 2D,
//! 2D array, 3D and cube forms (float, `isampler`, `usampler`) compile; each
//! is one `texldl` with a `log` before it and no gradient instruction (a 3D
//! one after a `dp3`, a cube one after the face reorder's `select` and an
//! `rcp`); the dEQP programs compile and link through the GL core on the
//! Vivante back end; and, for 3D and cube, the level the compiled vertex
//! shader hands `texldl` is run in the GC host interpreter (`tests/common`)
//! and compared with the level worked out independently (ES 3.00's rho for
//! 3D; the face coordinate's derivative, taken numerically, for a cube).
//!
//! Not held: the picture. The host's stand-in OSAL (as in tests/es3_shadow_gc.rs)
//! takes the command stream but nothing executes the texture engine on the
//! host, so what the GC7000UL samples at that level is seen on the board only
//! (the texturegrad cases on the X2).
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texgrad_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::{release_shader, ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

mod common;

/// The compiler keeps its output in one arena that every compile resets:
/// one compile, and the reads of its result, at a time.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static COMPILING: Mutex<()> = Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// Compile one stage through `SHC_ONLINE`, the path glCompileShader takes:
/// the shader, or the compile log. The caller holds [`one_at_a_time`].
fn try_compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let text = CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect());
    }
    Ok(sh)
}

fn decoded(sh: &ShcShader) -> Vec<Instr> {
    sh.usc_words().chunks(4).map(|c| decode_instr(&c.try_into().unwrap()).expect("decodes")).collect()
}

/// A dEQP-shaped fragment shader (es3fShaderTextureFunctionTests.cpp): `decl`
/// the sampler, `look` the look-up, scaled and biased.
fn frag(sampler: &str, look: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\nuniform highp {sampler} u_sampler;\n\
         in highp vec4 v_texCoord;\nin mediump vec3 v_gradX;\nin mediump vec3 v_gradY;\n\
         uniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\nvoid main()\n{{\n    \
         o_color = vec4({look}) * u_scale + u_bias;\n}}\n"
    )
}

/// The vertex form: the look-up's result is the varying.
fn vert(sampler: &str, look: &str) -> String {
    format!(
        "#version 300 es\nin highp vec4 a_position;\nin highp vec4 a_in0;\nin mediump vec3 a_in1;\n\
         in mediump vec3 a_in2;\nout mediump vec4 v_color;\nuniform highp {sampler} u_sampler;\n\
         uniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\nvoid main()\n{{\n    \
         gl_Position = a_position;\n    v_color = vec4({look}) * u_scale + u_bias;\n}}\n"
    )
}

const LOOK_2D_FS: &str = "textureGrad(u_sampler, v_texCoord.xy, v_gradX.xy, v_gradY.xy)";
const LOOK_ARRAY_FS: &str = "textureGrad(u_sampler, v_texCoord.xyz, v_gradX.xy, v_gradY.xy)";
const LOOK_2D_VS: &str = "textureGrad(u_sampler, a_in0.xy, a_in1.xy, a_in2.xy)";
const LOOK_ARRAY_VS: &str = "textureGrad(u_sampler, a_in0.xyz, a_in1.xy, a_in2.xy)";
/// The 3D and cube forms: a three-lane coordinate and three-lane gradients.
const LOOK_3D_FS: &str = "textureGrad(u_sampler, v_texCoord.xyz, v_gradX, v_gradY)";
const LOOK_3D_VS: &str = "textureGrad(u_sampler, a_in0.xyz, a_in1, a_in2)";

/// Every 2D and 2D array form compiles to one `texldl` on unit 0, after the
/// level's `log`, with no gradient instruction.
#[test]
fn texture_grad_on_2d_and_2d_array_is_one_texldl_at_the_gradient_level() {
    let _g = one_at_a_time();
    forget_compiled();
    let mut cases = Vec::new();
    for prefix in ["", "i", "u"] {
        let s2 = format!("{prefix}sampler2D");
        let sa = format!("{prefix}sampler2DArray");
        cases.push((format!("{s2} fragment"), SHC_STAGE_FRAGMENT, frag(&s2, LOOK_2D_FS)));
        cases.push((format!("{sa} fragment"), SHC_STAGE_FRAGMENT, frag(&sa, LOOK_ARRAY_FS)));
        cases.push((format!("{s2} vertex"), SHC_STAGE_VERTEX, vert(&s2, LOOK_2D_VS)));
        cases.push((format!("{sa} vertex"), SHC_STAGE_VERTEX, vert(&sa, LOOK_ARRAY_VS)));
    }
    for (name, stage, src) in &cases {
        let sh = try_compile(*stage, src).unwrap_or_else(|log| panic!("{name}: does not compile: {log}\n{src}"));
        let code = decoded(&sh);
        let names: Vec<&str> = code.iter().map(|i| i.op().name).collect();
        let tex: Vec<usize> = (0..code.len()).filter(|&i| names[i].starts_with("tex")).collect();
        assert_eq!(tex.len(), 1, "{name}: one look-up: {names:?}");
        let at = tex[0];
        assert_eq!(names[at], "texldl", "{name}: the explicit-level look-up: {names:?}");
        assert_eq!(code[at].get("TEX_ID"), Some(0), "{name}: the sampler's unit");
        assert!(!names.contains(&"texldd"), "{name}: no gradient instruction: {names:?}");
        let log = names[..at].iter().rposition(|n| *n == "log").unwrap_or_else(|| panic!("{name}: no log: {names:?}"));
        assert!(names[..log].contains(&"dp2"), "{name}: the squared lengths before the log: {names:?}");
        release_shader(&sh);
    }
}

/// The level reaches `texldl` in SRC1 from a temporary, not the immediate
/// or the coordinate's register.
#[test]
fn the_level_is_a_computed_temporary_in_src1() {
    let _g = one_at_a_time();
    forget_compiled();
    let sh = try_compile(SHC_STAGE_FRAGMENT, &frag("sampler2D", LOOK_2D_FS)).expect("compiles");
    let code = decoded(&sh);
    let t = code.iter().find(|i| i.op().name == "texldl").expect("texldl");
    let f = |n: &str| t.get(n).unwrap_or_else(|| panic!("texldl has no {n}"));
    const RGROUP_TEMP: u32 = 0;
    assert_eq!(f("SRC1_RGROUP"), RGROUP_TEMP, "the level is computed");
    assert_ne!((f("SRC1_RGROUP"), f("SRC1_REG")), (f("SRC0_RGROUP"), f("SRC0_REG")), "not the coordinate");
    release_shader(&sh);
}

/// The 3D and cube forms, fragment and vertex, float and integer, as dEQP
/// writes them: (name, stage, source, is a cube).
fn cube_and_3d_cases() -> Vec<(String, u32, String, bool)> {
    let mut cases = Vec::new();
    for prefix in ["", "i", "u"] {
        for (shape, cube) in [("sampler3D", false), ("samplerCube", true)] {
            let s = format!("{prefix}{shape}");
            cases.push((format!("{s} fragment"), SHC_STAGE_FRAGMENT, frag(&s, LOOK_3D_FS), cube));
            cases.push((format!("{s} vertex"), SHC_STAGE_VERTEX, vert(&s, LOOK_3D_VS), cube));
        }
    }
    cases
}

/// A 3D `textureGrad` is one `texldl` after the three-lane squared lengths
/// (`dp3`) and the level's `log`; a cube one is one `texldl` after the
/// major-axis reorder (`select`), the face coordinate's `rcp`, the projected
/// gradients' `dp2` and the `log`. No gradient instruction in either.
#[test]
fn texture_grad_on_3d_and_cube_is_one_texldl_at_the_gradient_level() {
    let _g = one_at_a_time();
    forget_compiled();
    for (name, stage, src, cube) in cube_and_3d_cases() {
        let sh = try_compile(stage, &src).unwrap_or_else(|log| panic!("{name}: does not compile: {log}\n{src}"));
        let code = decoded(&sh);
        let names: Vec<&str> = code.iter().map(|i| i.op().name).collect();
        let tex: Vec<usize> = (0..code.len()).filter(|&i| names[i].starts_with("tex")).collect();
        assert_eq!(tex.len(), 1, "{name}: one look-up: {names:?}");
        let at = tex[0];
        assert_eq!(names[at], "texldl", "{name}: the explicit-level look-up: {names:?}");
        assert_eq!(code[at].get("TEX_ID"), Some(0), "{name}: the sampler's unit");
        assert!(!names.contains(&"texldd"), "{name}: no gradient instruction: {names:?}");
        let log = names[..at].iter().rposition(|n| *n == "log").unwrap_or_else(|| panic!("{name}: no log: {names:?}"));
        let before = &names[..log];
        if cube {
            assert!(before.contains(&"select"), "{name}: the major-axis reorder: {names:?}");
            assert!(before.contains(&"rcp"), "{name}: the face coordinate's 1 / Q.z: {names:?}");
            assert!(before.contains(&"dp2"), "{name}: the face gradients' squared lengths: {names:?}");
        } else {
            assert!(before.contains(&"dp3"), "{name}: the three-lane squared lengths: {names:?}");
            assert!(!before.contains(&"rcp"), "{name}: no face projection on a 3D sampler: {names:?}");
        }
        release_shader(&sh);
    }
}

/// On a cube the level is the face's, `0.5 * log2(...) - 1`: a `mad` with
/// the -1 after the `log` feeds the look-up's SRC1, a computed temporary.
#[test]
fn the_cube_level_is_the_face_level_in_src1() {
    let _g = one_at_a_time();
    forget_compiled();
    let sh = try_compile(SHC_STAGE_FRAGMENT, &frag("samplerCube", LOOK_3D_FS)).expect("compiles");
    let code = decoded(&sh);
    let names: Vec<&str> = code.iter().map(|i| i.op().name).collect();
    let at = names.iter().position(|n| *n == "texldl").expect("texldl");
    let log = names[..at].iter().rposition(|n| *n == "log").expect("log");
    assert!(names[log..at].contains(&"mad"), "the halving and the -1 after the log: {names:?}");
    let t = &code[at];
    let f = |n: &str| t.get(n).unwrap_or_else(|| panic!("texldl has no {n}"));
    const RGROUP_TEMP: u32 = 0;
    assert_eq!(f("SRC1_RGROUP"), RGROUP_TEMP, "the level is computed");
    assert_ne!((f("SRC1_RGROUP"), f("SRC1_REG")), (f("SRC0_RGROUP"), f("SRC0_REG")), "not the coordinate");
    release_shader(&sh);
}

/* ---- the level's value, run in the GC host interpreter (tests/common) ---- */

/// Compile `text` as a vertex shader through selection and allocation (as
/// tests/gc_terrain_values.rs does), set the attributes named in `attrs` and
/// the sampler's base size to `size`, run it up to its `texldl` in the
/// `tests/common` interpreter and read the level that `texldl` takes in SRC1.
fn level_in_src1(text: &str, size: [u32; 3], attrs: &[(&str, [f32; 4])]) -> f32 {
    use yakogl::shaderc::online::arena::Arena;
    use yakogl::shaderc::online::vivante::alloc::{self, Stage};
    use yakogl::shaderc::online::vivante::isa::MAX_FIELDS;
    use yakogl::shaderc::online::{lower, select, sema};
    let _g = one_at_a_time();
    let mut mem = vec![0u8; 8 << 20];
    let a = Arena::new(&mut mem);
    let text = a.alloc_str(text).expect("arena");
    let l = lower::compile_to_ir(&a, sema::Stage::Vertex, text).expect("lowers");
    let sel = select::select(&l.module, &a).expect("selects");
    let mut code = sel.instrs.to_vec();
    let mut back_edges = sel.back_edges.to_vec();
    let dead = alloc::eliminate_dead(&Arena::new(&mut vec![0u8; 1 << 20]), &mut code, &mut back_edges).unwrap();
    code.truncate(code.len() - dead);
    alloc::sink_definitions(&Arena::new(&mut vec![0u8; 1 << 20]), &mut code).unwrap();
    let removed = alloc::coalesce_copies(&Arena::new(&mut vec![0u8; 1 << 20]), &mut code).unwrap();
    code.truncate(code.len() - removed);
    let reserved: Vec<u8> = sel.io_out.iter().map(|io| io.reg).chain(sel.vs_pos_out_reg).collect();
    let writes = |r: u8| code.iter().any(|s| matches!(s.dst, Some(alloc::SelDst::Fixed { reg, .. }) if reg == r));
    let placeable: Vec<u8> = reserved.iter().copied().filter(|r| writes(*r)).collect();
    let fixed: Vec<u8> = reserved.iter().copied().filter(|r| !writes(*r)).collect();
    let mut out = vec![Instr { op: 0, vals: [0; MAX_FIELDS], dont_care: 0 }; code.len()];
    let mut placed = [alloc::NOT_PLACED; alloc::MAX_TEMPS as usize];
    alloc::allocate_and_build_placed(
        &Arena::new(&mut vec![0u8; 1 << 20]),
        &code,
        &mut out,
        Stage::Vertex,
        fixed,
        sel.io_in.iter().map(|io| io.reg),
        &placeable,
        &mut placed,
    )
    .expect("allocates");
    let mut uniforms = vec![[0u32; 4]; sel.consts.len().div_ceil(4).max(1)];
    for (i, c) in sel.consts.iter().enumerate() {
        uniforms[i / 4][i % 4] = match c.contents {
            yakogl::shaderc::SHC_VIV_CONST_LITERAL => c.data,
            yakogl::shaderc::SHC_VIV_CONST_TEXTURE_WIDTH => size[0],
            yakogl::shaderc::SHC_VIV_CONST_TEXTURE_HEIGHT => size[1],
            yakogl::shaderc::SHC_VIV_CONST_TEXTURE_DEPTH => size[2],
            /* u_scale and u_bias: after the look-up, not run. */
            _ => 0,
        };
    }
    let mut init = vec![[0u32; 4]; 128];
    for io in sel.io_in {
        if let Some((_, v)) = attrs.iter().find(|(n, _)| *n == io.name) {
            init[io.reg as usize] = v.map(f32::to_bits);
        }
    }
    let at = out.iter().position(|i| i.op().name == "texldl").expect("a texldl");
    let s1 = out[at].src(1).expect("texldl has SRC1");
    assert_eq!(s1.group, 0, "the level is a temporary");
    match common::run_mem(&out[..at], &init, &uniforms, &[]) {
        common::Run::Done { regs, .. } => f32::from_bits(regs[s1.reg as usize][usize::from(s1.swizzle[0] & 3)]),
        common::Run::Unsupported(why) => panic!("the interpreter cannot run it: {why}"),
    }
}

/// ES 3.00's level for a 3D sampler (section 3.8.10, rho the larger length):
/// `log2(max(|dPdx * size|, |dPdy * size|))`.
fn expected_3d(size: [u32; 3], dx: [f64; 3], dy: [f64; 3]) -> f64 {
    let len = |d: [f64; 3]| (0..3).map(|i| (d[i] * f64::from(size[i])).powi(2)).sum::<f64>().sqrt();
    len(dx).max(len(dy)).log2()
}

/// A cube's level from first principles, not from Mesa's algebra: the face
/// coordinate (the two minor axes over the major one, in [-1, 1]) is
/// differentiated numerically along each gradient, scaled by half the face
/// size, and the larger length's log2 taken.
fn expected_cube(face: u32, p: [f64; 3], dx: [f64; 3], dy: [f64; 3]) -> f64 {
    let major = (0..3).fold(2, |m, i| if p[i].abs() > p[m].abs() { i } else { m });
    let uv = |q: [f64; 3]| {
        let minor: Vec<usize> = (0..3).filter(|i| *i != major).collect();
        [q[minor[0]] / q[major], q[minor[1]] / q[major]]
    };
    const EPS: f64 = 1e-6;
    let d = |g: [f64; 3]| {
        let (a, b) = (uv(p), uv(core::array::from_fn(|i| p[i] + EPS * g[i])));
        (((b[0] - a[0]) / EPS).powi(2) + ((b[1] - a[1]) / EPS).powi(2)).sqrt() * f64::from(face) / 2.0
    };
    d(dx).max(d(dy)).log2()
}

const CUBE_VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec4 a_in0;\nin highp vec3 a_in1;\n\
                       in highp vec3 a_in2;\nout mediump vec4 v_color;\nuniform highp samplerCube u_sampler;\n\
                       void main()\n{\n    gl_Position = a_position;\n    \
                       v_color = textureGrad(u_sampler, a_in0.xyz, a_in1, a_in2);\n}\n";
const VOL_VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec4 a_in0;\nin highp vec3 a_in1;\n\
                      in highp vec3 a_in2;\nout mediump vec4 v_color;\nuniform highp sampler3D u_sampler;\n\
                      void main()\n{\n    gl_Position = a_position;\n    \
                      v_color = textureGrad(u_sampler, a_in0.xyz, a_in1, a_in2);\n}\n";

fn v4(v: [f64; 3]) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, 1.0]
}

/// The cube's level, run: every major axis and sign, gradients along and
/// across the face, against the face-coordinate derivative taken
/// numerically. A wrong face, a wrong minor pair or a missing `- 1` is off
/// by a level or more.
#[test]
fn the_cube_level_is_the_face_coordinate_s_level_when_run() {
    let cases: [([f64; 3], [f64; 3], [f64; 3]); 8] = [
        ([0.2, -0.3, 0.9], [0.01, 0.0, 0.0], [0.0, 0.02, 0.0]),
        ([0.2, -0.3, -0.9], [0.0, 0.0, 0.05], [0.004, 0.003, 0.0]),
        ([0.95, 0.1, -0.4], [0.0, 0.01, 0.0], [0.003, 0.0, 0.03]),
        ([-0.7, 0.25, 0.3], [0.02, 0.01, -0.01], [0.0, -0.005, 0.0]),
        ([0.1, 0.8, 0.5], [0.03, 0.0, 0.0], [0.0, 0.0, 0.002]),
        ([-0.4, -1.2, 0.6], [0.0, 0.1, 0.0], [0.01, 0.0, -0.02]),
        ([0.5, 0.5, 0.6], [0.001, 0.001, 0.0], [0.0, 0.0, 0.0005]),
        ([3.0, -1.0, 2.0], [0.0, 0.06, 0.03], [0.0, 0.01, 0.09]),
    ];
    for face in [16u32, 64, 256] {
        for (p, dx, dy) in cases {
            let got = level_in_src1(
                CUBE_VS,
                [face, face, 1],
                &[("a_in0", v4(p)), ("a_in1", v4(dx)), ("a_in2", v4(dy)), ("a_position", [0.0; 4])],
            );
            let want = expected_cube(face, p, dx, dy);
            assert!(
                (f64::from(got) - want).abs() < 1e-3,
                "face {face}, P {p:?}, dPdx {dx:?}, dPdy {dy:?}: level {got}, expected {want}"
            );
        }
    }
}

/// The 3D level, run: the depth counts, and a gradient along z alone picks
/// the level the depth gives it.
#[test]
fn the_3d_level_uses_all_three_lanes_when_run() {
    let size = [32u32, 16, 8];
    let cases: [([f64; 3], [f64; 3]); 4] = [
        ([0.1, 0.0, 0.0], [0.0, 0.1, 0.0]),
        ([0.0, 0.0, 0.5], [0.0, 0.0, 0.0]),
        ([0.01, 0.02, 0.25], [0.03, -0.01, 0.0]),
        ([-0.004, 0.0, 0.001], [0.0, 0.002, -0.003]),
    ];
    for (dx, dy) in cases {
        let got = level_in_src1(
            VOL_VS,
            size,
            &[("a_in0", [0.5, 0.5, 0.5, 1.0]), ("a_in1", v4(dx)), ("a_in2", v4(dy)), ("a_position", [0.0; 4])],
        );
        let want = expected_3d(size, dx, dy);
        assert!((f64::from(got) - want).abs() < 1e-3, "dPdx {dx:?}, dPdy {dy:?}: level {got}, expected {want}");
    }
}

/* ---- through the GL core, on the Vivante back end (tests/es3_shadow_gc.rs) -- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

/// The stand-in OSAL of tests/es3_shadow_gc.rs: nothing is drawn here.
static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = one_at_a_time();
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/// Compile both stages and link them through the GL API. `Err` is the
/// compile or link log.
fn links(vs: &str, fs: &str) -> Result<(), String> {
    let (vs, fs) = (CString::new(vs).unwrap(), CString::new(fs).unwrap());
    // SAFETY: plain GL calls; NUL-terminated sources, log buffers of the size announced.
    unsafe {
        let mk = |ty: GLenum, t: &CString| {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [t.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            let mut buf = [0 as c_char; 1024];
            let mut len: GLsizei = 0;
            glGetShaderInfoLog(s, buf.len() as GLsizei, &mut len, buf.as_mut_ptr());
            (s, ok == 1, CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
        };
        let (v, vok, vlog) = mk(GL_VERTEX_SHADER, &vs);
        let (f, fok, flog) = mk(GL_FRAGMENT_SHADER, &fs);
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut buf = [0 as c_char; 1024];
        let mut len: GLsizei = 0;
        glGetProgramInfoLog(p, buf.len() as GLsizei, &mut len, buf.as_mut_ptr());
        let plog = CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
        let sampler = glGetUniformLocation(p, c"u_sampler".as_ptr());
        glDeleteShader(v);
        glDeleteShader(f);
        glDeleteProgram(p);
        while glGetError() != GL_NO_ERROR {}
        if !vok {
            return Err(format!("vertex compile: {vlog}"));
        }
        if !fok {
            return Err(format!("fragment compile: {flog}"));
        }
        if ok != 1 {
            return Err(format!("link: {plog}"));
        }
        assert!(sampler >= 0, "u_sampler is an active uniform of the linked program");
        Ok(())
    }
}

/// The vertex stage dEQP pairs with a fragment `textureGrad` case: it passes
/// the coordinate and the gradients on as varyings.
const PASS_VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec4 a_in0;\nin mediump vec3 a_in1;\n\
                       in mediump vec3 a_in2;\nout highp vec4 v_texCoord;\nout mediump vec3 v_gradX;\n\
                       out mediump vec3 v_gradY;\nvoid main()\n{\n    gl_Position = a_position;\n    \
                       v_texCoord = a_in0;\n    v_gradX = a_in1;\n    v_gradY = a_in2;\n}\n";

/// The fragment stage dEQP pairs with a vertex case.
const PASS_FS: &str = "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\nin mediump vec4 v_color;\n\
                       void main()\n{\n    o_color = v_color;\n}\n";

/// The 2D, 2D array, 3D and cube programs, fragment and vertex, compile and
/// link through the GL core on the Vivante back end.
#[test]
fn the_deqp_texturegrad_programs_compile_and_link_through_the_gl_core() {
    on_gc7000(|| {
        for prefix in ["", "i", "u"] {
            for (sampler, fs_look, vs_look) in [
                ("sampler2D", LOOK_2D_FS, LOOK_2D_VS),
                ("sampler2DArray", LOOK_ARRAY_FS, LOOK_ARRAY_VS),
                ("sampler3D", LOOK_3D_FS, LOOK_3D_VS),
                ("samplerCube", LOOK_3D_FS, LOOK_3D_VS),
            ] {
                let sampler = format!("{prefix}{sampler}");
                if let Err(log) = links(PASS_VS, &frag(&sampler, fs_look)) {
                    panic!("{sampler} fragment does not link: {log}");
                }
                if let Err(log) = links(&vert(&sampler, vs_look), PASS_FS) {
                    panic!("{sampler} vertex does not link: {log}");
                }
            }
        }
    });
}
