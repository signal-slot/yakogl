// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A sampler object's GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD reach the
//! PowerVR's native 3D texture look-ups (AM62P family
//! uninvestigated-samplers-3d-lod: dEQP-GLES3 samplers.single_tex_3d and
//! multi_tex_3d, diff_min_lod and diff_max_lod).
//!
//! ES 3.0.6 3.8.2: a sampler object bound to a unit replaces the texture's
//! sampler state, its LOD range among it. The GL core puts the effective
//! range on the bind (`gl::draw`, `GlesTextureBind::set_lod_range`), and the
//! 2D and cube descriptors take it (`pvr::texture::bind_lod`). The native 3D
//! descriptor took the range its copy's view recorded instead
//! (`gl::native_vol::View`, the texture's own), so a sampler object's MIN_LOD
//! and MAX_LOD reached no word of a 3D texture. It now takes the bind's when
//! the draw set it (`pvr::texture::volume_lod`), as Mesa packs a Vulkan
//! sampler's own minLod and maxLod (pvr_arch_sampler.c).
//!
//! A volume with five levels is drawn through the GL core with the online
//! PowerVR compiler to a stand-in back end, which packs each bind with the
//! PowerVR's own descriptor builder (`pvr::backend::texture_descriptor`,
//! what `pvr_backend_draw` packs for the same bind). The fields read are
//! texstate.xml's (Mesa 26.2.1): SAMPLER_WORD0 minlod [13:22], maxlod
//! [23:32] (u4.6, 64 per level) and mipfilter [40]. The host OSAL renders
//! nothing: these are the words, not pictures.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_sampler3d_lod
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{
    self, GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_3D_TWIDDLED,
};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::{glBindSampler, glDeleteSamplers, glGenSamplers, glSamplerParameterf, glSamplerParameteri};
use yakogl::gl::native_vol::twiddle_extent;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::pvr::backend::texture_descriptor;
use yakogl::shaderc::{pvr_set_native_3d, PVR_NATIVE_3D_DEFAULT};

/* ---- a GL context on the host: host memory, and a stand-in back end that
 * keeps each draw's fragment texture binds with the descriptor the PowerVR
 * packs for them ---- */

/// One fragment texture bind of a draw: its unit, its type and its
/// descriptor words (the bind itself holds a pointer, so it cannot wait in
/// a static).
type Bound = (u8, u8, Vec<u32>);

/// The binds of the last draw the back end received.
static LAST: Mutex<Vec<Bound>> = Mutex::new(Vec::new());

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
/// The descriptor is packed here, inside the draw, as the PowerVR packs it:
/// the native volume's descriptor reads the view its copy recorded for this
/// draw (`gl::native_vol::bound_view`).
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let binds = d.textures[..d.num_textures as usize]
        .iter()
        .map(|t| (t.unit, t.type_, texture_descriptor(t).to_vec()))
        .collect();
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = binds;
    0
}

/* The two tables are built from zero (every hook absent, every flag clear)
 * with the fields this file uses set: a field another change adds to
 * YakoglBackend or OsalOps then needs no edit here (CLAUDE.md, "Two green
 * pull requests, red main"). */
static OSAL: OsalOps = {
    // SAFETY: OsalOps is Options of fn pointers, for which all-zero is None.
    let mut o: OsalOps = unsafe { core::mem::zeroed() };
    o.gpu_alloc = Some(m_gpu_alloc);
    o.gpu_free = Some(m_gpu_free);
    o.cache_flush = Some(m_cache);
    o.cache_invd = Some(m_cache);
    o
};

static BACKEND: YakoglBackend = {
    // SAFETY: YakoglBackend is a pointer, Options of fn pointers, bools and
    // integers, for which all-zero is a valid value (null, None, false, 0).
    let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
    b.name = c"pvr-sampler3d-lod".as_ptr() as *const c_char;
    b.init = Some(b_init);
    b.draw = Some(b_draw);
    b.flush = Some(b_ok);
    b.finish = Some(b_ok);
    b.heap_base = Some(b_heap_base);
    b.max_instance_divisor = 1;
    b
};

/// One context for the whole file, with native 3D on; the tests take turns
/// on it.
fn context() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    static ONCE: Once = Once::new();
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics; the lock serialises the GL users.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(64, 64).is_null());
        }
    });
    assert_eq!(PVR_NATIVE_3D_DEFAULT, 1, "native 3D boots on: the path the AM62P runs");
    pvr_set_native_3d(PVR_NATIVE_3D_DEFAULT);
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

/* ---- the GL side -------------------------------------------------------- */

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source and a log buffer.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut log = [0 as c_char; 1024];
        glGetShaderInfoLog(s, 1024, core::ptr::null_mut(), log.as_mut_ptr());
        assert_eq!(ok, 1, "compile: {}", CStr::from_ptr(log.as_ptr()).to_string_lossy());
        s
    }
}

/// A program that samples `sampler3D s0` (unit 0) and, when `two`, also
/// `sampler3D s1` (unit 1) in its fragment stage: dEQP's single_tex_3d and
/// multi_tex_3d shapes.
fn volume_program(two: bool) -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 a_pos;\nvoid main()\n{\n    gl_Position = a_pos;\n}\n";
    let fs = if two {
        "#version 300 es\nprecision highp float;\nprecision highp sampler3D;\nuniform sampler3D s0;\n\
         uniform sampler3D s1;\nuniform vec3 c;\nlayout(location=0) out vec4 o;\nvoid main()\n{\n    \
         o = texture(s0, c) + texture(s1, c.zyx);\n}\n"
    } else {
        "#version 300 es\nprecision highp float;\nprecision highp sampler3D;\nuniform sampler3D s0;\n\
         uniform vec3 c;\nlayout(location=0) out vec4 o;\nvoid main()\n{\n    o = texture(s0, c);\n}\n"
    };
    let vs = shader(GL_VERTEX_SHADER, VS);
    let fs = shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls on handles this test owns.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, vs);
        glAttachShader(p, fs);
        glLinkProgram(p);
        glDeleteShader(vs);
        glDeleteShader(fs);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0 as c_char; 2048];
        glGetProgramInfoLog(p, 2048, core::ptr::null_mut(), log.as_mut_ptr());
        assert_eq!(ok, 1, "link: {}", CStr::from_ptr(log.as_ptr()).to_string_lossy());
        p
    }
}

/// The volume of this file: 16x8x4 RGBA8, its whole chain (five levels,
/// 16x8x4 .. 1x1x1) stored and uploaded, LINEAR_MIPMAP_LINEAR, bound to
/// GL_TEXTURE_3D of texture unit `unit`. Every other parameter is GL's
/// default (MIN_LOD -1000, MAX_LOD 1000).
const W: u32 = 16;
const H: u32 = 8;
const D: u32 = 4;
const CHAIN: u32 = 5;

fn volume(unit: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: room for one name; each level's pixels hold its texels.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + unit);
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_3D, name);
        glTexStorage3D(GL_TEXTURE_3D, CHAIN as GLsizei, GL_RGBA8, W as GLsizei, H as GLsizei, D as GLsizei);
        for l in 0..CHAIN {
            let (lw, lh, ld) = twiddle_extent(W, H, D, l);
            let px = vec![0x40u8 | l as u8; (lw * lh * ld * 4) as usize];
            glTexSubImage3D(
                GL_TEXTURE_3D,
                l as GLint,
                0,
                0,
                0,
                lw as GLsizei,
                lh as GLsizei,
                ld as GLsizei,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
        }
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glActiveTexture(GL_TEXTURE0);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    name
}

/// A sampler object with the volume's filters and MIN_LOD/MAX_LOD
/// `lod` (None: GL's defaults), bound to texture unit `unit`.
fn sampler(unit: GLuint, lod: Option<(GLfloat, GLfloat)>) -> GLuint {
    let mut s = 0;
    // SAFETY: room for one name; plain GL calls on it.
    unsafe {
        glGenSamplers(1, &mut s);
        glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        if let Some((lo, hi)) = lod {
            glSamplerParameterf(s, GL_TEXTURE_MIN_LOD, lo);
            glSamplerParameterf(s, GL_TEXTURE_MAX_LOD, hi);
        }
        glBindSampler(unit, s);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    s
}

fn unbind_sampler(unit: GLuint, s: GLuint) {
    // SAFETY: a name this test made.
    unsafe {
        glBindSampler(unit, 0);
        glDeleteSamplers(1, &s);
    }
}

fn texparamf(unit: GLenum, pname: GLenum, v: GLfloat) {
    // SAFETY: plain GL calls on the volume bound to `unit`.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + unit);
        glTexParameterf(GL_TEXTURE_3D, pname, v);
        glActiveTexture(GL_TEXTURE0);
    }
}

/// One triangle with `p`, `s0` on unit 0 and `s1` on unit 1: the binds the
/// back end received for it, by unit.
fn draw(p: GLuint, two: bool) -> Vec<Bound> {
    static POS: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0];
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clear();
    // SAFETY: plain GL calls on a linked program of this context; every
    // pointer stays alive through the draw.
    unsafe {
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s0".as_ptr()), 0);
        if two {
            glUniform1i(glGetUniformLocation(p, c"s1".as_ptr()), 1);
        }
        glUniform3f(glGetUniformLocation(p, c"c".as_ptr()), 0.25, 0.5, 0.75);
        let loc = glGetAttribLocation(p, c"a_pos".as_ptr());
        assert!(loc >= 0, "a_pos is active");
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(loc as u32, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(loc as u32);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw is accepted");
        glDisableVertexAttribArray(loc as u32);
        glUseProgram(0);
    }
    let mut binds = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    binds.sort_by_key(|b| b.0);
    assert_eq!(binds.len(), if two { 2 } else { 1 }, "the draw reached the back end with its textures");
    for (unit, ty, _) in &binds {
        assert_eq!(*ty, GLES_TEXTYPE_3D_TWIDDLED, "unit {unit}: the native volume, not the grid of slices");
    }
    binds
}

fn done(p: GLuint, texs: &[(GLenum, GLuint)]) {
    // SAFETY: names this test made.
    unsafe {
        for &(unit, tex) in texs {
            glActiveTexture(GL_TEXTURE0 + unit);
            glBindTexture(GL_TEXTURE_3D, 0);
            glDeleteTextures(1, &tex);
        }
        glActiveTexture(GL_TEXTURE0);
        glDeleteProgram(p);
        while glGetError() != GL_NO_ERROR {}
    }
}

/* ---- the words ----------------------------------------------------------- */

/// SAMPLER_WORD0's (minlod, maxlod) in u4.6 and mipfilter.
fn lod(w: &[u32]) -> (u64, u64, u64) {
    let s = w[8] as u64 | (w[9] as u64) << 32;
    ((s >> 13) & 0x3ff, (s >> 23) & 0x3ff, (s >> 40) & 1)
}

/// The whole chain's range: LOD 0 to level 4, LINEAR between levels.
const FULL: (u64, u64, u64) = (0, 4 * 64, 1);

/// dEQP single_tex_3d.diff_min_lod and diff_max_lod: the texture at GL's
/// defaults, a sampler object with MIN_LOD/MAX_LOD on unit 0. The sampler's
/// range is in SAMPLER_WORD0; unbound, the texture's whole chain is again.
#[test]
fn a_bound_samplers_lod_range_reaches_the_volume() {
    let _g = context();
    let p = volume_program(false);
    let tex = volume(0);
    assert_eq!(lod(&draw(p, false)[0].2), FULL, "no sampler: the texture's defaults");

    let s = sampler(0, Some((1.0, 2.5)));
    assert_eq!(lod(&draw(p, false)[0].2), (64, 160, 1), "the sampler's MIN_LOD 1.0 and MAX_LOD 2.5 in u4.6");
    unbind_sampler(0, s);

    let s = sampler(0, Some((-1000.0, 0.5)));
    assert_eq!(lod(&draw(p, false)[0].2), (0, 32, 1), "diff_max_lod: the sampler's MAX_LOD 0.5 alone");
    unbind_sampler(0, s);

    let s = sampler(0, Some((2.25, 1000.0)));
    assert_eq!(lod(&draw(p, false)[0].2), (144, 4 * 64, 1), "diff_min_lod: the sampler's MIN_LOD 2.25 alone");
    unbind_sampler(0, s);

    assert_eq!(lod(&draw(p, false)[0].2), FULL, "the sampler unbound: the texture's range again");
    done(p, &[(0, tex)]);
}

/// A sampler object at GL's default range over a texture whose own range is
/// narrowed: the sampler's state replaces the texture's (ES 3.0.6 3.8.2), so
/// the whole chain is sampled; the texture's range is back once it is
/// unbound.
#[test]
fn a_bound_sampler_replaces_the_textures_lod_range() {
    let _g = context();
    let p = volume_program(false);
    let tex = volume(0);
    texparamf(0, GL_TEXTURE_MIN_LOD, 0.5);
    texparamf(0, GL_TEXTURE_MAX_LOD, 1.75);
    assert_eq!(lod(&draw(p, false)[0].2), (32, 112, 1), "no sampler: the texture's 0.5 to 1.75");

    let s = sampler(0, None);
    assert_eq!(lod(&draw(p, false)[0].2), FULL, "a default sampler: GL's -1000 to 1000, the whole chain");
    unbind_sampler(0, s);

    assert_eq!(lod(&draw(p, false)[0].2), (32, 112, 1), "unbound: the texture's again");
    done(p, &[(0, tex)]);
}

/// dEQP multi_tex_3d: two volumes on units 0 and 1 in one draw, each with a
/// sampler object of its own range. Each descriptor has its own unit's.
#[test]
fn each_unit_takes_its_own_samplers_range() {
    let _g = context();
    let p = volume_program(true);
    let t0 = volume(0);
    let t1 = volume(1);
    let s0 = sampler(0, Some((1.0, 3.0)));
    let s1 = sampler(1, Some((0.25, 0.75)));
    let binds = draw(p, true);
    assert_eq!((binds[0].0, binds[1].0), (0, 1));
    assert_eq!(lod(&binds[0].2), (64, 192, 1), "unit 0: its sampler's 1.0 to 3.0");
    assert_eq!(lod(&binds[1].2), (16, 48, 1), "unit 1: its sampler's 0.25 to 0.75");
    unbind_sampler(0, s0);
    unbind_sampler(1, s1);
    done(p, &[(0, t0), (1, t1)]);
}

/// The descriptor builder alone, on a native volume bind no copy recorded (a
/// hand-built bind): without a LOD range set, the levels' range as before;
/// with one set, that range.
#[test]
fn a_hand_built_volume_bind_takes_its_own_lod_range() {
    let base = GlesTextureBind {
        type_: GLES_TEXTYPE_3D_TWIDDLED,
        format: GLES_TEXFMT_RGBA8,
        base_gpu: 0x7f_0000_0000_0000,
        width: W,
        height: H,
        stride_texels: W,
        layers: D as u16,
        bytes: 4096,
        linear_filter: 1,
        min_linear: 1,
        mip_filter: 2,
        mip_levels: CHAIN as u8,
        ..GlesTextureBind::ZERO
    };
    assert_eq!(lod(&texture_descriptor(&base)), FULL, "no range set: LOD 0 to the last level");
    let mut t = base;
    t.set_lod_range(1.0, 2.0);
    assert_eq!(lod(&texture_descriptor(&t)), (64, 128, 1), "the bind's 1.0 to 2.0");
    let mut t = base;
    t.set_lod_range(-1000.0, 1000.0);
    assert_eq!(lod(&texture_descriptor(&t)), FULL, "GL's defaults set: the levels' range");
}
