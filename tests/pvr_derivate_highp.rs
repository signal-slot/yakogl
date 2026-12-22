// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (TI AM62P, BXS-4-64): the cause of the pvr-derivate-texture-highp
//! family, dEQP-GLES3 `shaders.derivate.{dfdx,dfdy,fwidth}.texture.*.*_highp`
//! (tools/cts/am62p-gles3-families/pvr-derivate-texture-highp.txt, issue
//! #313).
//!
//! dEQP's `TextureDerivateCase` samples a GL_RGBA32F texture at highp (a
//! GL_RGBA16F one at lowp and mediump) holding a gradient across the
//! viewport, one texel per pixel, NEAREST, and checks dFdx / dFdy / fwidth
//! of the sampled value against the f32 step between neighbouring texels.
//! The highp values lie between -97 and 76, inside the half range, so a
//! texture held as halves draws a picture but quantises every step (fp16
//! spacing is 1/16 between 64 and 128): the highp cases fail with no
//! message while the mediump ones pass. Until ecd9743e ("gl: GL_RGBA32F is
//! sampled as full 32-bit floats on the PowerVR, not stored as halves",
//! src/gl/texture.rs `rgba32f_own_class`) the GL core held GL_RGBA32F as
//! halves on the PowerVR; the AM62P slice that fails these cases,
//! 2026-12-08-am62p-gles3-637c0dd5-rows11-19, was built at 637c0dd5, which
//! is not a descendant of ecd9743e.
//!
//! tests/es3_rgba32f_pvr.rs pins the class with values beyond the half
//! maximum (1e5), where halves become infinity. Pinned here is the shape
//! of the derivate cases: dEQP's own fragment shader (the derivative of the
//! sampled value, scaled and biased) links on the PowerVR online compiler,
//! the draw binds dEQP's highp gradient as `GLES_TEXFMT_RGBA32F` with every
//! texel bit-exact, and the same gradient held as halves would move the
//! steps the derivatives read past dEQP's highp threshold (so the check
//! tells the two apart; it fails with ecd9743e's opt-in taken out). The
//! mediump control stays GL_RGBA16F. Not pinned: the TPU's picture and the
//! `fdsx` / `fdsy` results on the board, which are the AM62P rerun's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_derivate_highp
//! ```
//! Under `report-es2`, or without `shaderc-online`, the file is empty.
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::HashMap;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and a recording back end ---- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// The first binding of every draw since the last take, with the bytes of
/// its level 0 (read from the memory the OSAL handed the GL core: its GPU
/// address is the host pointer).
struct Seen(GlesTextureBind, Vec<u8>);
// SAFETY: the bind's pointers are never dereferenced by the test.
unsafe impl Send for Seen {}
static DRAWS: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a live job.
    let d = unsafe { &*d };
    let b = d.textures[0];
    /* every byte of the bound storage, wherever the layout puts the texels */
    // SAFETY: base_gpu is the address m_gpu_alloc gave (a leaked host
    // allocation of at least `bytes` bytes).
    let level = unsafe { core::slice::from_raw_parts(b.base_gpu as *const u8, b.bytes as usize) }.to_vec();
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).push(Seen(b, level));
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// A recording stand-in. The storage class the GL core picks does not depend
/// on the layout answers; the sampled classes are the PowerVR's (`gpu-powervr`).
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"pvr-derivate-highp".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/// dEQP's viewport (`VIEWPORT_WIDTH` x `VIEWPORT_HEIGHT`, the default
/// surface being larger): the texture is one texel per pixel of it.
const W: u32 = 167;
const H: u32 = 103;

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(W, H).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        glActiveTexture(GL_TEXTURE0);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
    }
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "compile: {text}");
        s
    }
}

/* ---- dEQP's TextureDerivateCase (es3fShaderDerivateTests.cpp) ---- */

/// `TextureDerivateCase::init`'s highp and mediump value ranges.
const HIGHP: ([f32; 4], [f32; 4]) = ([-97.0, 0.2, 71.0, 74.0], [-13.2, -77.0, 44.0, 76.0]);
const MEDIUMP: ([f32; 4], [f32; 4]) = ([-37.0, 47.0, -7.0, 0.0], [-1.0, 12.0, 7.0, 19.0]);

/// Texel (x, y) of dEQP's gradient over `range`, computed as dEQP computes it in f32.
fn deqp_texel(range: ([f32; 4], [f32; 4]), x: u32, y: u32) -> [f32; 4] {
    let (min, max) = range;
    let xf = (x as f32 + 0.5) / W as f32;
    let yf = (y as f32 + 0.5) / H as f32;
    let s = [xf + yf / 2.0, yf + xf / 2.0, (xf + yf) / 2.0, 1.0 - (xf + yf) / 2.0];
    core::array::from_fn(|c| min[c] + (max[c] - min[c]) * s[c])
}

/// The nearest half-float value of `v` (round to nearest even), as f32.
fn as_half(v: f32) -> f32 {
    let b = v.to_bits();
    let exp = ((b >> 23) & 0xff) as i32 - 127;
    if v == 0.0 || !(-14..16).contains(&exp) {
        return v; /* not reached by the gradient's range */
    }
    let drop = 13;
    let half = 1u32 << (drop - 1);
    let rem = b & ((1 << drop) - 1);
    let mut kept = b >> drop;
    if rem > half || (rem == half && kept & 1 == 1) {
        kept += 1;
    }
    f32::from_bits(kept << drop)
}

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec4 a_coord;\nout highp vec2 v_coord;\n\
                  void main (void)\n{\n    gl_Position = a_position;\n    v_coord = a_coord.xy;\n}\n";

/// dEQP's fragment template specialised for `func` of `datatype` at `prec`
/// (a default surface: no packing to uint).
fn deqp_fs(func: &str, datatype: &str, prec: &str) -> String {
    let swizzle = if datatype == "vec2" { ".xy" } else { ".x" };
    let cast = if datatype == "vec2" { "vec4(res, 0.0, 1.0)" } else { "vec4(res, 0.0, 0.0, 1.0)" };
    format!(
        "#version 300 es\nin highp vec2 v_coord;\nlayout(location = 0) out {prec} vec4 o_color;\n\
         uniform {prec} sampler2D u_sampler;\nuniform {prec} {datatype} u_scale;\nuniform {prec} {datatype} u_bias;\n\
         void main (void)\n{{\n    {prec} vec4 tex = texture(u_sampler, v_coord);\n\
         \x20   {prec} {datatype} res = {func}(tex{swizzle}) * u_scale + u_bias;\n    o_color = {cast};\n}}\n"
    )
}

/// dEQP's gradient over `range` uploaded as `internalformat`, NEAREST.
fn deqp_texture(internalformat: GLenum, range: ([f32; 4], [f32; 4])) -> GLuint {
    let texels: Vec<f32> = (0..H).flat_map(|y| (0..W).flat_map(move |x| deqp_texel(range, x, y))).collect();
    let mut tex = 0;
    let (w, h) = (W as GLsizei, H as GLsizei);
    // SAFETY: plain GL calls; `texels` holds W x H RGBA floats.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        let data = texels.as_ptr() as *const c_void;
        glTexImage2D(GL_TEXTURE_2D, 0, internalformat as GLint, w, h, 0, GL_RGBA, GL_FLOAT, data);
        for p in [GL_TEXTURE_MIN_FILTER, GL_TEXTURE_MAG_FILTER] {
            glTexParameteri(GL_TEXTURE_2D, p, GL_NEAREST as GLint);
        }
        for p in [GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T] {
            glTexParameteri(GL_TEXTURE_2D, p, GL_CLAMP_TO_EDGE as GLint);
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexImage2D({internalformat:#x})");
    tex
}

/// dEQP's draw of `fs` over the texture: one quad covering the viewport.
fn draw(fs: &str, internalformat: GLenum, range: ([f32; 4], [f32; 4])) -> Seen {
    let t = deqp_texture(internalformat, range);
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, fs));
    const POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    const COORD: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0];
    // SAFETY: plain GL calls; POS and COORD are statics.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glBindAttribLocation(p, 1, c"a_coord".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link: {fs}");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"u_sampler".as_ptr()), 0);
        let scale = glGetUniformLocation(p, c"u_scale".as_ptr());
        if fs.contains("vec2 u_scale") {
            glUniform2f(scale, 1.0, 1.0);
        } else {
            glUniform1f(scale, 1.0);
        }
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glEnableVertexAttribArray(0);
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, COORD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glDisableVertexAttribArray(1);
        glUseProgram(0);
        glDeleteProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        glDeleteTextures(1, &t);
    }
    assert_eq!(err(), GL_NO_ERROR, "the draw of {fs}");
    let d = core::mem::take(&mut *DRAWS.lock().unwrap_or_else(|e| e.into_inner()));
    assert_eq!(d.len(), 1, "one draw");
    d.into_iter().next().unwrap()
}

/// The bound level's RGBA32F texels, counted by their bits (the layout is
/// the back end's; the test asks only what the texels hold).
fn stored_texels(level: &[u8]) -> HashMap<[u32; 4], usize> {
    let mut m = HashMap::new();
    let (texels, _) = level.as_chunks::<16>();
    for t in texels {
        let k: [u32; 4] = core::array::from_fn(|i| u32::from_ne_bytes(t[i * 4..i * 4 + 4].try_into().unwrap()));
        *m.entry(k).or_insert(0) += 1;
    }
    m
}

/// Every case of the family (dfdx, dfdy and fwidth of float and vec2 at
/// highp; the basic, msaa4 and hint cases share the texture and the
/// shader): the program links, and the draw binds dEQP's gradient in the
/// 128-bit class with every texel as uploaded.
#[test]
fn deqp_highp_texture_is_sampled_as_full_floats() {
    let _g = context();
    for func in ["dFdx", "dFdy", "fwidth"] {
        for datatype in ["float", "vec2"] {
            let Seen(b, level) = draw(&deqp_fs(func, datatype, "highp"), GL_RGBA32F, HIGHP);
            let what = format!("{func}({datatype}) highp");
            assert_eq!(b.format, GLES_TEXFMT_RGBA32F, "{what}: bound class");
            assert_eq!((b.width, b.height), (W, H), "{what}: the level's size");
            let mut have = stored_texels(&level);
            for y in 0..H {
                for x in 0..W {
                    let want = deqp_texel(HIGHP, x, y).map(f32::to_bits);
                    let n = have.get_mut(&want).filter(|n| **n > 0);
                    let n = n.unwrap_or_else(|| panic!("{what}: texel ({x}, {y}) {want:x?} not stored bit-exact"));
                    *n -= 1;
                }
            }
        }
    }
}

/// The unbiased exponent of `v`.
fn exponent(v: f32) -> i32 {
    ((v.to_bits() >> 23) & 0xff) as i32 - 127
}

/// dEQP's `getDerivateThreshold` at highp for component `c` of an expected
/// derivative `deriv` (its `computeFloatingPointError` of the accurate bits
/// left after the value range's exponent and `INTERPOLATION_LOST_BITS`, 3).
fn deqp_highp_threshold(c: usize, deriv: f32) -> f32 {
    let (min, max) = HIGHP;
    let value_exp = exponent(min[c]).max(exponent(max[c]));
    let lost = (value_exp - value_exp.min(exponent(deriv))).max(0);
    let accurate = (23 - lost - 3).max(0);
    let garbage = 23 - accurate;
    let e = exponent(deriv).max(-3);
    ((1u32 << garbage) - 1) as f32 * 2f32.powi(e - 23)
}

/// The steps dFdx and dFdy read between neighbouring texels of the highp
/// gradient leave dEQP's highp threshold once the texels are halves, and
/// the f32 texels give the steps exactly: the check above tells the code of
/// the slices' build (halves) from the fixed one.
#[test]
fn halves_would_leave_the_highp_threshold() {
    let mut beyond = 0;
    for y in 0..H - 1 {
        for x in 0..W - 1 {
            let t = deqp_texel(HIGHP, x, y);
            for n in [deqp_texel(HIGHP, x + 1, y), deqp_texel(HIGHP, x, y + 1)] {
                /* float and vec2 read .x and .xy */
                for c in 0..2 {
                    let step = n[c] - t[c];
                    let half_step = as_half(n[c]) - as_half(t[c]);
                    if (half_step - step).abs() > deqp_highp_threshold(c, step) {
                        beyond += 1;
                    }
                }
            }
        }
    }
    assert!(beyond > 0, "halves keep every step of the highp gradient within dEQP's threshold");
}

/// The mediump control: dEQP's GL_RGBA16F texture stays halves.
#[test]
fn deqp_mediump_texture_stays_halves() {
    let _g = context();
    let Seen(b, _) = draw(&deqp_fs("dFdx", "float", "mediump"), GL_RGBA16F, MEDIUMP);
    assert_eq!(b.format, GLES_TEXFMT_RGBA16F);
}
