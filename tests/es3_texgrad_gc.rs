// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): `textureGrad` on every sampler shape
//! (`select/tex_grad.rs`, docs/notes/gc-texgrad.md).
//!
//! dEQP-GLES3 `shaders.texture_functions.texturegrad.*`
//! (es3fShaderTextureFunctionTests.cpp) was refused at compile on the GC7000
//! (tools/cts/x2-gles3-families/gc-texfunc-grad.txt). The gradient family now
//! lowers a 2D or 2D array `textureGrad` as Mesa's `nir_lower_tex`
//! `lower_gradient` does: the level `log2(max(|dPdx * size|, |dPdy * size|))`
//! from the base level's size, then the explicit-level look-up `textureLod`
//! selects (`texldl`, the level in SRC1). Cube and 3D samplers take the
//! gradient instruction as Mesa's etnaviv selects `nir_texop_txd` on a HALTI
//! core: two `add`s and one `texldd` (SRC1 = coord + dPdx, SRC2 = coord +
//! dPdy; tests/es3_texfn_grad_gc.rs pins that operand layout).
//!
//! This file holds: the dEQP-shaped fragment and vertex shaders of the 2D and
//! 2D array forms (float, `isampler`, `usampler`) compile; each is one
//! `texldl` with a `log` before it and no gradient instruction; every cube and
//! 3D dEQP case (fixed and float precision, `isampler`, `usampler`) is one
//! `texldd` whose SRC1 and SRC2 an `add` wrote; the operand forms dEQP does
//! not write (constants, uniforms, negated and absolute gradients, `dFdx` /
//! `dFdy`, two samplers) compile, none of their instructions reading two
//! constant registers, which the GC7000 cannot encode; and the dEQP programs
//! compile and link through the GL core on the Vivante back end.
//!
//! Not held: the picture. The host's stand-in OSAL (as in tests/es3_shadow_gc.rs)
//! takes the command stream but nothing executes the shader on the host, so the
//! mip level the gradient picks is seen on the board only (the X2 rerun of the
//! texturegrad cases).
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
use yakogl::shaderc::online::vivante::listing::body_text;
use yakogl::shaderc::{release_shader, ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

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
/// A cube's or a volume's look-up: three coordinate and gradient lanes.
const LOOK_VOLUME_FS: &str = "textureGrad(u_sampler, v_texCoord.xyz, v_gradX, v_gradY)";
const LOOK_VOLUME_VS: &str = "textureGrad(u_sampler, a_in0.xyz, a_in1, a_in2)";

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

/// The decoded listing, one line per instruction.
fn listing(sh: &ShcShader) -> Vec<String> {
    decoded(sh)
        .iter()
        .map(|i| {
            let mut s = String::new();
            body_text(&mut s, i).expect("text");
            s
        })
        .collect()
}

/// One listing line: the mnemonic and its operands, in display order.
fn parse(line: &str) -> (String, Vec<String>) {
    let line = line.trim();
    let (op, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    (op.to_string(), rest.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
}

/// An operand's register, without modifiers or swizzle: `-t1.zwww` is `t1`.
fn reg(operand: &str) -> &str {
    let r = operand.trim_start_matches(['-', '|']).trim_end_matches('|');
    r.split_once('.').map_or(r, |(r, _)| r)
}

/// Check every `texldd` of `code` and return how many there are: each reads
/// SRC1 and SRC2 from registers an `add` wrote before it. Every instruction
/// reads at most one constant register (`u…`).
fn texldds(name: &str, code: &[String]) -> usize {
    let lines: Vec<(String, Vec<String>)> = code.iter().map(|l| parse(l)).collect();
    for (op, a) in &lines {
        let mut consts: Vec<&str> = a.iter().skip(1).map(|o| reg(o)).filter(|r| r.starts_with('u')).collect();
        consts.dedup();
        assert!(consts.len() <= 1, "{name}: {op} reads two constant registers {consts:?}\n{code:#?}");
    }
    let mut n = 0;
    for (at, (op, a)) in lines.iter().enumerate() {
        if !op.starts_with("texldd") {
            continue;
        }
        n += 1;
        assert_eq!(a.len(), 5, "{name}: texldd dst, tex, src0, src1, src2: {:?}", code[at]);
        for src in &a[3..5] {
            let r = reg(src);
            let (w, _) = lines[..at]
                .iter()
                .rev()
                .find(|(_, d)| d.first().map(|d| reg(d)) == Some(r))
                .unwrap_or_else(|| panic!("{name}: nothing before the texldd writes {r}\n{code:#?}"));
            assert!(w.starts_with("add"), "{name}: the texldd's {r} is an add (coord + d), not {w}\n{code:#?}");
        }
    }
    assert!(!lines.iter().any(|(op, _)| op.starts_with("texldgpcf")), "{name}: no shadow look-up\n{code:#?}");
    n
}

/// Compile `src` and return its listing, or panic with the log.
fn listing_of(name: &str, stage: u32, src: &str) -> Vec<String> {
    let sh = try_compile(stage, src).unwrap_or_else(|log| panic!("{name}: does not compile: {log}\n{src}"));
    let code = listing(&sh);
    release_shader(&sh);
    code
}

/// Every cube and 3D texturegrad shape dEQP writes (`sampler`, `isampler`,
/// `usampler`; fragment and vertex) compiles to one `texldd` and no
/// `texldl`.
#[test]
fn every_deqp_cube_and_3d_case_is_one_texldd() {
    let _g = one_at_a_time();
    forget_compiled();
    for shape in ["samplerCube", "sampler3D"] {
        for prefix in ["", "i", "u"] {
            let sampler = format!("{prefix}{shape}");
            let cases = [
                (format!("{sampler} fragment"), SHC_STAGE_FRAGMENT, frag(&sampler, LOOK_VOLUME_FS)),
                (format!("{sampler} vertex"), SHC_STAGE_VERTEX, vert(&sampler, LOOK_VOLUME_VS)),
            ];
            for (name, stage, src) in &cases {
                let code = listing_of(name, *stage, src);
                assert_eq!(texldds(name, &code), 1, "{name}\n{code:#?}");
                assert!(!code.iter().any(|l| parse(l).0.starts_with("texldl")), "{name}: no explicit level\n{code:#?}");
            }
        }
    }
}

/// GLSL's other cube and 3D operand forms, in both stages where the stage
/// allows them: each compiles to as many `texldd` as it has cube or 3D
/// look-ups, and no instruction reads two constant registers.
#[test]
fn every_cube_and_3d_operand_form_compiles() {
    let _g = one_at_a_time();
    forget_compiled();
    let decl = "precision highp float;\nuniform highp isampler3D t;\nuniform highp usamplerCube q;\n\
                uniform highp samplerCube c;\nuniform highp sampler3D w;\n\
                uniform highp vec4 u_c;\nuniform highp vec4 u_dx;\nuniform highp vec4 u_dy;\nin highp vec4 v;";
    let both = [
        ("uniform 3D, integer", "vec4(textureGrad(t, u_c.xyz, u_dx.xyz, u_dy.xyz))", 1),
        ("constant cube, unsigned", "vec4(textureGrad(q, vec3(1.0, 0.5, -0.5), vec3(0.01), vec3(0.02)))", 1),
        ("constant 3D", "textureGrad(w, vec3(0.5, 0.25, 0.125), vec3(0.1), vec3(0.2))", 1),
        (
            "two samplers",
            "textureGrad(c, u_c.xyz, u_dx.xyz, u_dy.xyz) + textureGrad(w, u_c.xyz, u_dy.xyz, u_dx.xyz)",
            2,
        ),
    ];
    let wrap = |stage: u32, look: &str| {
        let (head, out) = if stage == SHC_STAGE_FRAGMENT {
            ("layout(location = 0) out mediump vec4 o_color;", "o_color")
        } else {
            ("out mediump vec4 v_color;", "v_color")
        };
        format!("#version 300 es\n{head}\n{decl}\nvoid main()\n{{\n    {out} = {look};\n}}\n")
    };
    for (what, look, n) in both {
        for stage in [SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX] {
            let code = listing_of(what, stage, &wrap(stage, look));
            assert_eq!(texldds(what, &code), n, "{what}\n{code:#?}");
        }
    }
    let fragment_only = [
        ("negated and absolute", "textureGrad(c, v.xyz, -v.yzw, abs(v.wzy))", 1),
        ("dFdx and dFdy", "textureGrad(w, v.xyz, dFdx(v.xyz), dFdy(v.xyz))", 1),
        (
            "varying and uniform",
            "textureGrad(c, v.xyz, dFdx(v.xyz), u_dy.xyz) + textureGrad(w, v.xyz, u_dx.xyz, v.yzw)",
            2,
        ),
    ];
    for (what, look, n) in fragment_only {
        let code = listing_of(what, SHC_STAGE_FRAGMENT, &wrap(SHC_STAGE_FRAGMENT, look));
        assert_eq!(texldds(what, &code), n, "{what}\n{code:#?}");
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

/// The programs of every shape, fragment and vertex, compile and link
/// through the GL core on the Vivante back end.
#[test]
fn the_deqp_texturegrad_programs_compile_and_link_through_the_gl_core() {
    on_gc7000(|| {
        for prefix in ["", "i", "u"] {
            for (sampler, fs_look, vs_look) in [
                ("sampler2D", LOOK_2D_FS, LOOK_2D_VS),
                ("sampler2DArray", LOOK_ARRAY_FS, LOOK_ARRAY_VS),
                ("samplerCube", LOOK_VOLUME_FS, LOOK_VOLUME_VS),
                ("sampler3D", LOOK_VOLUME_FS, LOOK_VOLUME_VS),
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
