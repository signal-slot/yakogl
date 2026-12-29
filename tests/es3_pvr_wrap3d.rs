// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR keeps a 3D texture's wrap modes in the default configuration
//! (docs/notes/pvr-3d-native.md, AM62P pixel-case row PS1): with nothing
//! set -- `pvr_native_3d` as it boots, no `pvr_set_native_3d` call, no
//! `YAKOGL_PVR_NATIVE_3D` -- a program that samples a sampler3D takes the
//! native-3D path (the record's `native_cube` bit 2, the draw binds the
//! twiddled copy, IMAGE_WORD0.textype 3D), and GL_TEXTURE_WRAP_S, _T and _R
//! with REPEAT and MIRRORED_REPEAT reach SAMPLER_WORD0's addrmode_u [41:43],
//! addrmode_v [44:46] and addrmode_w [56:58] as Mesa writes them (REPEAT 0,
//! MIRRORED_REPEAT FLIP 1).
//!
//! The AM62P board run at 0b9d63dda showed the dEQP-GLES3 3D wrap/filter
//! cases Pass with native 3D on and Fail with it off: the grid of slices
//! clamps all three axes (inv-ps1). The off arm here pins that difference
//! in words: the grid's addrmode_w is CLAMP_TO_EDGE whatever WRAP_R says.
//!
//! The program is compiled by the online PowerVR compiler from GLSL, the
//! draw goes through the GL core to a stand-in back end, and the stand-in
//! packs each bind with the PowerVR's own descriptor builder
//! (`pvr::backend::texture_descriptor`). The host OSAL renders nothing:
//! these are the words, not pictures.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_wrap3d
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{
    self, GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXTYPE_3D, GLES_TEXTYPE_3D_TWIDDLED,
    GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_REPEAT,
};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::native_vol::twiddle_extent;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::pvr::backend::texture_descriptor;
use yakogl::shaderc::{native_3d_enabled, pvr_set_native_3d, PVR_NATIVE_3D_DEFAULT};

/* ---- a GL context on the host and a stand-in back end that keeps each
 * draw's fragment texture binds, their descriptors and the fragment
 * record's native_cube ---- */

/// A fragment texture bind's (type_, wrap_s, wrap_t, wrap_r) and its
/// descriptor words.
type Bound = ((u8, u8, u8, u8), Vec<u32>);

/// What the tests read of one draw.
#[derive(Clone, Debug)]
struct Seen {
    /// The fragment record's `native_cube` (bit 2: native 3D).
    native: u8,
    /// Each fragment texture bind.
    binds: Vec<Bound>,
}

static LAST: Mutex<Option<Seen>> = Mutex::new(None);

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
/// The descriptor is packed inside the draw, as the PowerVR packs it: the
/// native volume's descriptor reads the view its copy recorded for this draw.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    assert!(!d.vs.is_null() && !d.fs.is_null(), "the draw carries both stages' records");
    let binds = d.textures[..d.num_textures as usize]
        .iter()
        .map(|t: &GlesTextureBind| ((t.type_, t.wrap_s, t.wrap_t, t.wrap_r), texture_descriptor(t).to_vec()))
        .collect();
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Seen { native: (*d.fs).native_cube, binds });
    0
}

/* Both tables are built from zero with the fields this file uses set, so a
 * field another change adds needs no edit here (CLAUDE.md, "Two green pull
 * requests, red main"). */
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
    b.name = c"pvr-wrap3d".as_ptr() as *const c_char;
    b.init = Some(b_init);
    b.draw = Some(b_draw);
    b.flush = Some(b_ok);
    b.finish = Some(b_ok);
    b.heap_base = Some(b_heap_base);
    b.max_instance_divisor = 1;
    b
};

/// One context for the whole file; the tests take turns on it. The switch is
/// process-wide, so the lock also serialises its settings.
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

/// dEQP's 3D filtering shape: a fragment stage that samples `sampler3D s`
/// (unit 0) at a coordinate outside [0, 1] on every axis, where the wrap
/// mode decides the texel. Compiled with the switch as it is now.
fn volume_program() -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 a_pos;\nvoid main()\n{\n    gl_Position = a_pos;\n}\n";
    const FS: &str = "#version 300 es\nprecision highp float;\nprecision highp sampler3D;\nuniform sampler3D s;\n\
                      uniform vec3 c;\nlayout(location=0) out vec4 o;\nvoid main()\n{\n    o = texture(s, c);\n}\n";
    let vs = shader(GL_VERTEX_SHADER, VS);
    let fs = shader(GL_FRAGMENT_SHADER, FS);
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

/// A 16x8x4 RGBA8 volume with its whole chain, LINEAR_MIPMAP_LINEAR, bound
/// to GL_TEXTURE_3D of unit 0.
fn volume() -> GLuint {
    const W: u32 = 16;
    const H: u32 = 8;
    const D: u32 = 4;
    const CHAIN: u32 = 5;
    let mut name = 0;
    // SAFETY: room for one name; each level's pixels hold its texels.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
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
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    name
}

fn wraps(s: GLenum, t: GLenum, r: GLenum) {
    // SAFETY: plain GL calls on the bound volume.
    unsafe {
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_WRAP_S, s as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_WRAP_T, t as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_WRAP_R, r as GLint);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

/// One triangle with `p` and the bound volume on unit 0.
fn draw(p: GLuint) -> Seen {
    static POS: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0];
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    // SAFETY: plain GL calls on a linked program of this context; every
    // pointer stays alive through the draw.
    unsafe {
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glUniform3f(glGetUniformLocation(p, c"c".as_ptr()), -0.75, 1.5, 2.25);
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
    let seen = LAST.lock().unwrap_or_else(|e| e.into_inner()).take().expect("the draw reached the back end");
    assert_eq!(seen.binds.len(), 1, "the draw carries its one texture");
    seen
}

fn done(p: GLuint, tex: GLuint) {
    // SAFETY: names this test made.
    unsafe {
        glBindTexture(GL_TEXTURE_3D, 0);
        glDeleteTextures(1, &tex);
        glDeleteProgram(p);
        while glGetError() != GL_NO_ERROR {}
    }
}

/* ---- the words ----------------------------------------------------------- */

/// texstate.xml's TEXTYPE and ADDRMODE values (Mesa 26.2.1).
const TEXTYPE_3D: u64 = 2;
const ADDRMODE_REPEAT: u64 = 0;
const ADDRMODE_FLIP: u64 = 1;
const ADDRMODE_CLAMP_TO_EDGE: u64 = 2;

fn word(w: &[u32], at: usize) -> u64 {
    w[at] as u64 | (w[at + 1] as u64) << 32
}

/// IMAGE_WORD0.textype [0:2].
fn textype(w: &[u32]) -> u64 {
    word(w, 0) & 7
}

/// SAMPLER_WORD0's (addrmode_u [41:43], addrmode_v [44:46], addrmode_w
/// [56:58]).
fn addrmodes(w: &[u32]) -> (u64, u64, u64) {
    let s = word(w, 8);
    ((s >> 41) & 7, (s >> 44) & 7, (s >> 56) & 7)
}

/// The GL wrap, the bind's value and the sampler's address mode.
const REPEAT: (GLenum, u8, u64) = (GL_REPEAT, GLES_WRAP_REPEAT, ADDRMODE_REPEAT);
const MIRROR: (GLenum, u8, u64) = (GL_MIRRORED_REPEAT, GLES_WRAP_MIRRORED_REPEAT, ADDRMODE_FLIP);

/// The S, T, R combinations: all REPEAT, all MIRRORED_REPEAT (dEQP's
/// `mirrored_repeat` 3D cases), and the two mixes, so every axis is seen
/// with each mode while the others hold the other one.
const COMBOS: [[(GLenum, u8, u64); 3]; 4] =
    [[REPEAT, REPEAT, REPEAT], [MIRROR, MIRROR, MIRROR], [MIRROR, REPEAT, MIRROR], [REPEAT, MIRROR, REPEAT]];

/// In the default configuration a sampler3D samples the TPU's own 3D
/// texture, and REPEAT and MIRRORED_REPEAT on S, T and R are the sampler's
/// three address modes: REPEAT 0, FLIP 1, addrmode_w at bit 56.
#[test]
fn at_the_default_wrap_s_t_and_r_reach_the_native_3d_sampler() {
    assert!(
        std::env::var_os("YAKOGL_PVR_NATIVE_3D").is_none(),
        "run without YAKOGL_PVR_NATIVE_3D: this test pins the default"
    );
    let _g = context();
    assert_eq!(PVR_NATIVE_3D_DEFAULT, 1, "pvr_native_3d boots on");
    assert!(native_3d_enabled(), "nothing has set the switch: it stands at its default, on");
    let p = volume_program();
    let tex = volume();
    for [s, t, r] in COMBOS {
        wraps(s.0, t.0, r.0);
        let seen = draw(p);
        let ((ty, ws, wt, wr), w) = &seen.binds[0];
        let at = format!("S {:#x} T {:#x} R {:#x}", s.0, t.0, r.0);
        assert_eq!(seen.native & 4, 4, "{at}: the record says native 3D (native_cube bit 2)");
        assert_eq!(*ty, GLES_TEXTYPE_3D_TWIDDLED, "{at}: the twiddled copy, not the grid of slices");
        assert_eq!((*ws, *wt, *wr), (s.1, t.1, r.1), "{at}: the bind's wrap_s, wrap_t, wrap_r");
        assert_eq!(textype(w), TEXTYPE_3D, "{at}: IMAGE_WORD0.textype 3D");
        assert_eq!(addrmodes(w), (s.2, t.2, r.2), "{at}: addrmode_u, addrmode_v, addrmode_w");
    }
    done(p, tex);
}

/// The off arm the board failed with (`pvr_set_native_3d(0)`): the grid of
/// slices, whose third address mode is CLAMP_TO_EDGE whatever WRAP_R says,
/// and a record without bit 2. Back at the default afterwards, a program
/// compiled again takes the native path.
#[test]
fn off_the_grid_clamps_r_and_the_default_restores_it() {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            pvr_set_native_3d(PVR_NATIVE_3D_DEFAULT);
        }
    }
    let _g = context();
    let tex = volume();
    {
        let _back = Back;
        pvr_set_native_3d(0);
        let p = volume_program();
        for [s, t, r] in COMBOS {
            wraps(s.0, t.0, r.0);
            let seen = draw(p);
            let ((ty, _, _, wr), w) = &seen.binds[0];
            let at = format!("off, S {:#x} T {:#x} R {:#x}", s.0, t.0, r.0);
            assert_eq!(seen.native & 4, 0, "{at}: no native 3D in the record");
            assert_eq!((*ty, *wr), (GLES_TEXTYPE_3D, r.1), "{at}: the grid, WRAP_R handed over");
            assert_ne!(textype(w), TEXTYPE_3D, "{at}: not the TPU's 3D texture");
            assert_eq!(addrmodes(w).2, ADDRMODE_CLAMP_TO_EDGE, "{at}: R is clamped");
        }
        // SAFETY: a program this test made.
        unsafe { glDeleteProgram(p) };
    }
    let p = volume_program();
    wraps(GL_MIRRORED_REPEAT, GL_MIRRORED_REPEAT, GL_MIRRORED_REPEAT);
    let seen = draw(p);
    assert_eq!(seen.native & 4, 4, "back at the default: native 3D");
    assert_eq!(addrmodes(&seen.binds[0].1), (ADDRMODE_FLIP, ADDRMODE_FLIP, ADDRMODE_FLIP));
    done(p, tex);
}
