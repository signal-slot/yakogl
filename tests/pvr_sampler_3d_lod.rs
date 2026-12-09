// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A sampler object's GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD on the
//! PowerVR's native 3D texture (`pvr_native_3d`, `gl::native_vol`; family
//! pvr-sampler-3d-lod, dEQP-GLES3 samplers.{single,multi}_tex_3d.diff_{min,
//! max}_lod). ES 3.0.6 3.8.2: a sampler object bound to a unit replaces the
//! texture's sampler state, its LOD range among it. The GL core puts the
//! effective range on the bind (`gl::draw`, `set_lod_range`), and the native
//! 3D descriptor used to replace it with the range its copy's view recorded
//! (`native_vol::View`, the texture's own), so a sampler object's MIN_LOD and
//! MAX_LOD never reached SAMPLER_WORD0 while the 2D and cube binds took them.
//!
//! A volume with five levels is drawn through the GL core with the online
//! PowerVR compiler to a stand-in back end, which packs each bind with the
//! PowerVR's own descriptor builder (`pvr::backend::texture_descriptor`, what
//! `pvr_backend_draw` packs). The fields read are texstate.xml's (Mesa
//! 26.2.1): SAMPLER_WORD0 minlod [13:22] and maxlod [23:32] in u4.6 (64 per
//! level), clamped to the levels the copy holds. The host OSAL renders
//! nothing: these are the words, not pictures.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_sampler_3d_lod
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online every-declared
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXTYPE_3D_TWIDDLED};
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
/// descriptor words.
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
        .map(|t: &GlesTextureBind| (t.unit, t.type_, texture_descriptor(t).to_vec()))
        .collect();
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = binds;
    0
}

/* The two tables are built from zero (every hook absent, every flag clear)
 * with the fields this file uses set, rather than written out in full: a
 * field another change adds to YakoglBackend or OsalOps then needs no edit
 * here (CLAUDE.md, "Two green pull requests, red main"). */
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
    b.name = c"pvr-sampler-3d-lod".as_ptr() as *const c_char;
    b.init = Some(b_init);
    b.draw = Some(b_draw);
    b.flush = Some(b_ok);
    b.finish = Some(b_ok);
    b.heap_base = Some(b_heap_base);
    b.max_instance_divisor = 1;
    b
};

/// One context for the whole file, the native 3D switch at its default
/// (on); the tests take turns on it.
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

/// A program that samples `sampler3D s0` (unit 0) and, for `two`, also
/// `sampler3D s1` (unit 1) in its fragment stage: dEQP's single_tex_3d and
/// multi_tex_3d shapes.
fn volume_program(two: bool) -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 a_pos;\nvoid main()\n{\n    gl_Position = a_pos;\n}\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nprecision highp sampler3D;\nuniform sampler3D s0;\n{}\
         uniform vec3 c;\nlayout(location=0) out vec4 o;\nvoid main()\n{{\n    o = texture(s0, c){};\n}}\n",
        if two { "uniform sampler3D s1;\n" } else { "" },
        if two { " + texture(s1, c)" } else { "" }
    );
    let vs = shader(GL_VERTEX_SHADER, VS);
    let fs = shader(GL_FRAGMENT_SHADER, &fs);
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

/// A 16x8x4 RGBA8 volume, its whole chain (five levels, 16x8x4 .. 1x1x1)
/// stored and uploaded, LINEAR_MIPMAP_LINEAR, bound to GL_TEXTURE_3D of
/// `unit`. Every other parameter is GL's default.
const W: u32 = 16;
const H: u32 = 8;
const D: u32 = 4;
const CHAIN: u32 = 5;

fn volume(unit: u32) -> GLuint {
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

/// GL_TEXTURE_MIN_LOD and MAX_LOD of the volume bound to `unit`.
fn texture_lod(unit: u32, min: f32, max: f32) {
    // SAFETY: plain GL calls on the bound volume.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + unit);
        glTexParameterf(GL_TEXTURE_3D, GL_TEXTURE_MIN_LOD, min);
        glTexParameterf(GL_TEXTURE_3D, GL_TEXTURE_MAX_LOD, max);
        glActiveTexture(GL_TEXTURE0);
    }
}

/// A sampler object with the volume's filters and the given LOD range.
fn sampler(min: f32, max: f32) -> GLuint {
    let mut s = 0;
    // SAFETY: room for one name; plain GL calls on it.
    unsafe {
        glGenSamplers(1, &mut s);
        glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glSamplerParameterf(s, GL_TEXTURE_MIN_LOD, min);
        glSamplerParameterf(s, GL_TEXTURE_MAX_LOD, max);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    s
}

fn bind_sampler(unit: u32, s: GLuint) {
    // SAFETY: plain GL call; `s` is 0 or a sampler of this test.
    unsafe { glBindSampler(unit, s) };
}

/// One triangle with `p`, its samplers on units 0 .. `units`: per unit, the
/// descriptor's SAMPLER_WORD0 (minlod, maxlod) in u4.6, after checking the
/// bind is the native volume.
fn draw(p: GLuint, units: u32) -> Vec<(u64, u64)> {
    static POS: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0];
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clear();
    // SAFETY: plain GL calls on a linked program of this context; every
    // pointer stays alive through the draw.
    unsafe {
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s0".as_ptr()), 0);
        if units > 1 {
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
    let binds = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(binds.len(), units as usize, "the draw reached the back end with its textures");
    (0..units as u8)
        .map(|u| {
            let (_, ty, w) = binds.iter().find(|b| b.0 == u).expect("a bind for each unit");
            assert_eq!(*ty, GLES_TEXTYPE_3D_TWIDDLED, "unit {u}: the native volume, not the grid");
            let s = w[8] as u64 | (w[9] as u64) << 32;
            ((s >> 13) & 0x3ff, (s >> 23) & 0x3ff)
        })
        .collect()
}

fn done(p: GLuint, textures: &[GLuint], samplers: &[GLuint]) {
    // SAFETY: names this test made.
    unsafe {
        for u in 0..2 {
            glBindSampler(u, 0);
            glActiveTexture(GL_TEXTURE0 + u);
            glBindTexture(GL_TEXTURE_3D, 0);
        }
        glActiveTexture(GL_TEXTURE0);
        glDeleteTextures(textures.len() as GLsizei, textures.as_ptr());
        glDeleteSamplers(samplers.len() as GLsizei, samplers.as_ptr());
        glDeleteProgram(p);
        while glGetError() != GL_NO_ERROR {}
    }
}

/* ---- the words ----------------------------------------------------------- */

/// dEQP samplers.single_tex_3d.diff_min_lod and diff_max_lod: the texture
/// keeps one LOD range, a sampler object bound to its unit another; the
/// descriptor has the sampler's while it is bound and the texture's once it
/// is unbound. The whole of the sampler's state replaces the texture's: a
/// sampler at GL's default range gives the whole chain even where the
/// texture narrows it.
#[test]
fn a_bound_sampler_objects_lod_range_reaches_the_native_3d_descriptor() {
    let _g = context();
    let p = volume_program(false);
    let tex = volume(0);
    assert_eq!(draw(p, 1), [(0, 4 * 64)], "GL's defaults: the whole chain");

    texture_lod(0, 1.0, 3.0);
    assert_eq!(draw(p, 1), [(64, 3 * 64)], "the texture's own range");

    let min = sampler(1.5, 1000.0);
    bind_sampler(0, min);
    assert_eq!(draw(p, 1), [(96, 4 * 64)], "diff_min_lod: the sampler's MIN_LOD and MAX_LOD");

    let max = sampler(-1000.0, 2.25);
    bind_sampler(0, max);
    assert_eq!(draw(p, 1), [(0, 144)], "diff_max_lod: the sampler's MIN_LOD and MAX_LOD");

    let both = sampler(0.5, 1.75);
    bind_sampler(0, both);
    assert_eq!(draw(p, 1), [(32, 112)], "both ends the sampler's");

    let dflt = sampler(-1000.0, 1000.0);
    bind_sampler(0, dflt);
    assert_eq!(draw(p, 1), [(0, 4 * 64)], "a sampler at GL's defaults: the whole chain, not the texture's range");

    bind_sampler(0, 0);
    assert_eq!(draw(p, 1), [(64, 3 * 64)], "unbound: the texture's range again");

    done(p, &[tex], &[min, max, both, dflt]);
}

/// The sampler's range is counted from GL_TEXTURE_BASE_LEVEL, as the
/// texture's is: the copy starts at the base level, so base 2 holds three
/// levels (LOD 0 to 2) and the sampler's range is clamped to them.
#[test]
fn the_samplers_range_counts_from_the_base_level() {
    let _g = context();
    let p = volume_program(false);
    let tex = volume(0);
    // SAFETY: plain GL call on the bound volume.
    unsafe { glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_BASE_LEVEL, 2) };
    texture_lod(0, 0.0, 0.0);
    let s = sampler(0.5, 1.75);
    bind_sampler(0, s);
    assert_eq!(draw(p, 1), [(32, 112)]);
    let wide = sampler(1.0, 1000.0);
    bind_sampler(0, wide);
    assert_eq!(draw(p, 1), [(64, 2 * 64)], "MAX_LOD past the copy: its last level");
    bind_sampler(0, 0);
    assert_eq!(draw(p, 1), [(0, 0)], "unbound: the texture's 0 to 0");
    done(p, &[tex], &[s, wide]);
}

/// dEQP samplers.multi_tex_3d.diff_{min,max}_lod: two volumes on two
/// units, each with its own sampler object, in one draw. Each unit's
/// descriptor has its own sampler's range, a unit without a sampler its
/// texture's.
#[test]
fn each_unit_takes_its_own_samplers_range() {
    let _g = context();
    let p = volume_program(true);
    let (t0, t1) = (volume(0), volume(1));
    texture_lod(0, 2.0, 3.0);
    texture_lod(1, 1.0, 2.0);
    assert_eq!(draw(p, 2), [(128, 3 * 64), (64, 2 * 64)], "the textures' own ranges");

    let s0 = sampler(0.25, 1000.0);
    let s1 = sampler(-1000.0, 1.5);
    bind_sampler(0, s0);
    bind_sampler(1, s1);
    assert_eq!(draw(p, 2), [(16, 4 * 64), (0, 96)], "each unit its sampler's range");

    bind_sampler(0, 0);
    assert_eq!(draw(p, 2), [(128, 3 * 64), (0, 96)], "unit 0 unbound: its texture's");
    done(p, &[t0, t1], &[s0, s1]);
}
