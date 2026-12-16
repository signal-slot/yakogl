// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D (Raspberry Pi 4): glInvalidateFramebuffer and glInvalidateSubFramebuffer
//! on attached R or RG integer textures (gap G2 of
//! docs/notes/v3d-format-matrix.md, plan #383; dEQP-GLES3 fbo.invalidate.*).
//! The twelve formats (R8I .. RG32UI) are drawn as their store's wide surface
//! with the format's channels as the write mask. An invalidate is a hint here:
//! it does not change any later clear, draw or read-back.
//!
//! Held, each looping over the twelve formats:
//!
//! (a) attachment 0 of a 2D texture: a whole invalidate, a sub-rectangle one
//!     (a partly outside rectangle too), one of the absent
//!     GL_COLOR_ATTACHMENT1 and a refused GL_COLOR each leave no error, the
//!     framebuffer complete, and the next draw on the same target (store,
//!     level size, the four-channel surface of the format's type and width)
//!     with the format's channels as the mask; a clear after an invalidate
//!     reads back as the format's channels then 0, 0, 1, before and after the
//!     draw that follows it;
//! (b) the same for a 2D-array layer at level 1 and for level 1 of a 2D
//!     texture;
//! (c) the texture at attachment 1 beside an RGBA8 at attachment 0: both, and
//!     either alone, invalidate without error; and at attachment 0 beside an
//!     RGBA8 renderbuffer at attachment 1, drawn into both, the per-target
//!     masks survive each invalidate (RT 0 the format's channels, RT 1 all
//!     four; tests/es3_v3d_int_rg_mrt_mask.rs);
//! (d) a bad attachment is GL_INVALID_ENUM; GL_COLOR_ATTACHMENTn past
//!     GL_MAX_COLOR_ATTACHMENTS is GL_INVALID_OPERATION (what the GL core
//!     answers, as dEQP negative_api.buffer.invalidate_framebuffer expects);
//!     a bad target GL_INVALID_ENUM, a negative count or rectangle side
//!     GL_INVALID_VALUE (ES 3.0 4.5.1), whole and sub, and none of them moves
//!     the wide target.
//!
//! The load/no-load flag: `GlesDraw` has no field for an invalidation, so no
//! case here checks it. What a load-dropping back end would owe is pinned and
//! `#[ignore]`d in tests/es3_invalidate_v3d.rs
//! (`an_invalidated_colour_is_not_loaded_by_the_next_job`, plan #186); a wide
//! integer attachment owes the same, for the same cause.
//!
//! What it cannot see: the GPU. The back end is a stand-in that records each
//! draw and stores a clear; a draw's output is not rasterized. Nothing here is
//! verified on hardware.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_v3d_int_rg_invalidate
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::v3d::state;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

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

/// What the back end was handed by one call, and what the V3D made of it.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `targets[..num_targets]`: (gpu, w, h, format).
    targets: Vec<(u64, u32, u32, u8)>,
    color_mask: u8,
    /// The job state's (colormask, rt_colormask_own, rt_colormask) of a
    /// draw the V3D takes.
    job: Option<(u32, bool, u32)>,
    /// `state::refusal` / `state::unsupported`, or the job builder's reason.
    refused: Option<&'static str>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// Records each draw; a clear of an integer target stores the low bits of
/// the four raw values in the target's layout, little endian, rows tightly
/// packed (the stand-in's own layout: the GL core reads back what it was told).
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    let refused = state::refusal(d).or_else(|| state::unsupported(d)).or_else(|| {
        if d.index_count != 0 {
            state::job_state(d).err()
        } else {
            None
        }
    });
    let job = (d.index_count != 0)
        .then(|| state::job_state(d).ok())
        .flatten()
        .map(|st| (st.colormask, st.rt_colormask_own, st.rt_colormask));
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        targets: d.targets[..n].iter().map(|t| (t.gpu, t.w, t.h, t.format)).collect(),
        color_mask: d.color_mask,
        job,
        refused,
    });
    let t = &d.targets[0];
    let Some(l) = backend::gles_surf_int_layout(t.format) else { return 0 };
    if !d.do_clear || t.gpu == 0 {
        return 0;
    }
    let bpp = backend::gles_surf_bytes_per_pixel(t.format) as usize;
    let v = d.clear_rgba.map(f32::to_bits);
    let step = l.bits as usize / 8;
    let mut px = vec![0u8; bpp];
    for ch in 0..l.channels as usize {
        px[ch * step..ch * step + step].copy_from_slice(&v[ch].to_le_bytes()[..step]);
    }
    let base = t.gpu as *mut u8;
    for y in 0..t.h as usize {
        for x in 0..t.w as usize {
            core::ptr::copy_nonoverlapping(px.as_ptr(), base.add((y * t.w as usize + x) * bpp), bpp);
        }
    }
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-v3d-int-rg-invalidate".as_ptr() as *const c_char,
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glColorMask(1, 1, 1, 1);
        glDisable(GL_BLEND);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/* ---- the twelve formats -------------------------------------------------- */

/// One of the twelve R and RG integer formats.
#[derive(Clone, Copy)]
struct Row {
    name: &'static str,
    ifmt: GLenum,
    channels: u8,
    signed: bool,
    /// The format's own surface (the renderbuffer's).
    surf: u8,
}

const fn row(name: &'static str, ifmt: GLenum, channels: u8, signed: bool, surf: u8) -> Row {
    Row { name, ifmt, channels, signed, surf }
}

const ROWS: [Row; 12] = [
    row("R8I", GL_R8I, 1, true, GLES_SURF_R8I),
    row("R8UI", GL_R8UI, 1, false, GLES_SURF_R8UI),
    row("RG8I", GL_RG8I, 2, true, GLES_SURF_RG8I),
    row("RG8UI", GL_RG8UI, 2, false, GLES_SURF_RG8UI),
    row("R16I", GL_R16I, 1, true, GLES_SURF_R16I),
    row("R16UI", GL_R16UI, 1, false, GLES_SURF_R16UI),
    row("RG16I", GL_RG16I, 2, true, GLES_SURF_RG16I),
    row("RG16UI", GL_RG16UI, 2, false, GLES_SURF_RG16UI),
    row("R32I", GL_R32I, 1, true, GLES_SURF_R32I),
    row("R32UI", GL_R32UI, 1, false, GLES_SURF_R32UI),
    row("RG32I", GL_RG32I, 2, true, GLES_SURF_RG32I),
    row("RG32UI", GL_RG32UI, 2, false, GLES_SURF_RG32UI),
];

impl Row {
    fn ty(&self) -> &'static str {
        if self.signed {
            "ivec4"
        } else {
            "uvec4"
        }
    }
}

/* ---- attachments, a program, a draw, a clear, a read-back ----------------- */

/// A bound framebuffer with the format at attachment 0, and whatever else
/// was attached; dropped, it unbinds and deletes them.
struct Fbo {
    fb: GLuint,
    tex: Vec<GLuint>,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteTextures(self.tex.len() as GLsizei, self.tex.as_ptr());
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok != 1 {
            let mut log = vec![0u8; 1024];
            let mut n: GLsizei = 0;
            glGetShaderInfoLog(s, 1024, &mut n, log.as_mut_ptr() as *mut c_char);
            panic!("{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n as usize]));
        }
        s
    }
}

/// Make `fs` (with the trivial vertex shader) current.
fn program(fs: &str) {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
        // the shaders and the program made before are not needed: the tests
        // make hundreds of programs, and a context holds a bounded number
        glDeleteShader(v);
        glDeleteShader(f);
        let old = PROG.swap(p, Ordering::Relaxed);
        if old != 0 {
            glDeleteProgram(old);
        }
    }
}

static PROG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// One output of `ty` at location 0 writing a known value.
fn program_one(r: &Row) {
    let val = if r.signed { "ivec4(1, -2, 3, -4)" } else { "uvec4(1u, 2u, 3u, 4u)" };
    program(&format!(
        "#version 300 es\nprecision highp int;\nlayout(location = 0) out highp {} o0;\n\
         void main() {{ o0 = {val}; }}\n",
        r.ty()
    ));
}

/// Draw one triangle; what the back end was handed (None: no draw reached it)
/// and the GL error the call left.
fn draw() -> (Option<Seen>, GLenum) {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    SEEN.lock().unwrap().clear();
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    let e = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    (s.into_iter().rev().find(|s| s.draws), e)
}

impl Row {
    /// The read-back of a clear of 5, 6, 7, 8: the format's channels, then
    /// 0, 0, 1 for the absent ones (ES 3.0 4.3.2).
    fn expected(&self) -> [u32; 4] {
        if self.channels == 1 {
            [5, 0, 0, 1]
        } else {
            [5, 6, 0, 1]
        }
    }
}

/// Attach level `level` (layer `layer` of a 2D array when `array`) of a new
/// texture of the row's format at `point`, `w` x `w` at level 0.
fn attach(fbo: &mut Fbo, r: &Row, point: GLenum, array: bool, level: GLint, layer: GLint, w: GLsizei) {
    let mut name = 0;
    // SAFETY: one name; the texture is immutable storage of 2 levels.
    unsafe {
        glGenTextures(1, &mut name);
        if array {
            glBindTexture(GL_TEXTURE_2D_ARRAY, name);
            glTexStorage3D(GL_TEXTURE_2D_ARRAY, 2, r.ifmt, w, w, 3);
            glFramebufferTextureLayer(GL_FRAMEBUFFER, point, name, level, layer);
        } else {
            glBindTexture(GL_TEXTURE_2D, name);
            glTexStorage2D(GL_TEXTURE_2D, 2, r.ifmt, w, w);
            glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, name, level);
        }
    }
    fbo.tex.push(name);
    assert_eq!(err(), GL_NO_ERROR, "{}: attach at {point:#x}", r.name);
}

fn new_fbo() -> Fbo {
    let mut fb = 0;
    // SAFETY: one name.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    Fbo { fb, tex: vec![], rbs: vec![] }
}

fn invalidate(list: &[GLenum]) -> GLenum {
    inv(GL_FRAMEBUFFER, list)
}

/// glInvalidateFramebuffer and the GL error it left.
fn inv(target: GLenum, list: &[GLenum]) -> GLenum {
    // SAFETY: `list` is readable for its length.
    unsafe { glInvalidateFramebuffer(target, list.len() as GLsizei, list.as_ptr()) };
    err()
}

/// glInvalidateSubFramebuffer and the GL error it left.
fn inv_sub(target: GLenum, list: &[GLenum], x: GLint, y: GLint, w: GLsizei, h: GLsizei) -> GLenum {
    // SAFETY: `list` is readable for its length.
    unsafe { glInvalidateSubFramebuffer(target, list.len() as GLsizei, list.as_ptr(), x, y, w, h) };
    err()
}

/// glClearBuffer{i,ui}v of draw buffer 0 with 5, 6, 7, 8.
fn clear(r: &Row, what: &str) {
    let v: [GLint; 4] = [5, 6, 7, 8];
    // SAFETY: four values.
    unsafe {
        if r.signed {
            glClearBufferiv(GL_COLOR, 0, v.as_ptr());
        } else {
            glClearBufferuiv(GL_COLOR, 0, v.as_ptr() as *const GLuint);
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {what}: clear", r.name);
}

/// The `w` x `w` read-back must be [`Row::expected`].
fn read_back(r: &Row, w: GLsizei, what: &str) {
    let mut px = vec![0u32; (w * w * 4) as usize];
    // SAFETY: room for w x w pixels of four values.
    unsafe {
        glReadPixels(
            0,
            0,
            w,
            w,
            GL_RGBA_INTEGER,
            if r.signed { GL_INT } else { GL_UNSIGNED_INT },
            px.as_mut_ptr() as *mut c_void,
        );
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {what}: read back", r.name);
    for (n, p) in px.chunks(4).enumerate() {
        assert_eq!(p, r.expected(), "{} {what}: pixel {n}", r.name);
    }
}

/// A draw takes the wide surface of the store (the format's type and width,
/// four channels) at the `w` x `w` level, with the format's channels as the
/// mask, and the V3D's job state takes it with that mask (one target: the
/// single colour-mask state, `rt_masks` in src/v3d/state.rs). Returns the
/// target (store, size, surface) so the draws before and after a call compare.
fn draw_wide(r: &Row, w: GLsizei, what: &str) -> (u64, u32, u32, u8) {
    program_one(r);
    let (seen, e) = draw();
    assert_eq!(e, GL_NO_ERROR, "{} {what}: the draw", r.name);
    let s = seen.unwrap_or_else(|| panic!("{} {what}: the back end saw no draw", r.name));
    assert_eq!(s.refused, None, "{} {what}", r.name);
    assert_eq!(s.targets.len(), 1, "{} {what}: one target", r.name);
    let t = s.targets[0];
    assert_ne!(t.0, 0, "{} {what}: the store", r.name);
    assert_eq!((t.1, t.2), (w as u32, w as u32), "{} {what}: the level's size", r.name);
    let l = backend::gles_surf_int_layout(t.3).unwrap_or_else(|| panic!("{} {what}: not an integer surface", r.name));
    let own = backend::gles_surf_int_layout(r.surf).unwrap();
    assert_eq!(
        (l.bits, l.signed, l.channels),
        (own.bits, own.signed, 4),
        "{} {what}: the wide store, {}",
        r.name,
        gles_surf_name(t.3)
    );
    let mask = (1u8 << r.channels) - 1;
    assert_eq!(s.color_mask, mask, "{} {what}: the format's channels", r.name);
    assert_eq!(s.job, Some((u32::from(mask), false, 0)), "{} {what}: the job's colour mask", r.name);
    t
}

/* ---- (a), (b) -------------------------------------------------------------- */

fn one_attachment(array: bool, level: GLint, layer: GLint, w: GLsizei, what: &str) {
    for r in &ROWS {
        let _g = context();
        let mut fbo = new_fbo();
        attach(&mut fbo, r, GL_COLOR_ATTACHMENT0, array, level, layer, 8);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {what}", r.name);
        let before = draw_wide(r, w, &format!("{what}, before any call"));
        let same = |after: &str| {
            assert_eq!(
                draw_wide(r, w, &format!("{what}, {after}")),
                before,
                "{} {what}: {after}: the target moved",
                r.name
            );
        };

        /* the whole attachment */
        assert_eq!(invalidate(&[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR, "{} {what}: invalidate", r.name);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {what}: after the invalidate", r.name);
        same("after the invalidate");

        /* a sub-rectangle; a partly outside one is legal too (ES 3.0 4.5.1) */
        let a0 = [GL_COLOR_ATTACHMENT0];
        assert_eq!(inv_sub(GL_FRAMEBUFFER, &a0, 1, 1, 3, 2), GL_NO_ERROR, "{} {what}: sub", r.name);
        assert_eq!(inv_sub(GL_FRAMEBUFFER, &a0, -4, -4, 100, 100), GL_NO_ERROR, "{} {what}: sub past", r.name);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {what}: after the sub", r.name);
        same("after the sub-rectangle");

        /* an attachment that is not there: a legal point, no error */
        let a1 = [GL_COLOR_ATTACHMENT1];
        assert_eq!(invalidate(&a1), GL_NO_ERROR, "{} {what}: attachment 1, not attached", r.name);
        assert_eq!(inv_sub(GL_FRAMEBUFFER, &a1, 0, 0, 2, 2), GL_NO_ERROR, "{} {what}: sub of attachment 1", r.name);
        same("after the absent attachment");

        /* an enum a framebuffer object does not take as an attachment */
        assert_eq!(invalidate(&[GL_COLOR]), GL_INVALID_ENUM, "{} {what}: GL_COLOR", r.name);
        assert_eq!(
            inv_sub(GL_FRAMEBUFFER, &[GL_COLOR], 0, 0, 2, 2),
            GL_INVALID_ENUM,
            "{} {what}: sub GL_COLOR",
            r.name
        );
        same("after the refused enum");

        /* an invalidate, a clear, a draw: the clear keeps its narrowed values
         * (tests/es3_v3d_int_rg_clear.rs) and the draw leaves them */
        assert_eq!(invalidate(&a0), GL_NO_ERROR, "{} {what}: invalidate before the clear", r.name);
        clear(r, what);
        read_back(r, w, &format!("{what}, clear after an invalidate"));
        same("the draw after that clear");
        read_back(r, w, &format!("{what}, after the draw after the clear"));
    }
}

#[test]
fn invalidate_attachment0_of_a_2d_texture() {
    one_attachment(false, 0, 0, 8, "2D level 0");
}

#[test]
fn invalidate_a_2d_array_layer_at_level_1() {
    one_attachment(true, 1, 2, 4, "array layer 2 level 1");
}

#[test]
fn invalidate_level_1_of_a_2d_texture() {
    one_attachment(false, 1, 0, 4, "2D level 1");
}

/* ---- (c) beside an RGBA8 ----------------------------------------------------- */

#[test]
fn invalidate_beside_an_rgba8_attachment() {
    for r in &ROWS {
        let _g = context();
        let mut fbo = new_fbo();
        let mut rgba = 0;
        // SAFETY: one name; an 8x8 RGBA8 texture.
        unsafe {
            glGenTextures(1, &mut rgba);
            glBindTexture(GL_TEXTURE_2D, rgba);
            glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 8, 8);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, rgba, 0);
        }
        fbo.tex.push(rgba);
        attach(&mut fbo, r, GL_COLOR_ATTACHMENT1, false, 0, 0, 8);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}", r.name);
        for list in [
            &[GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1][..],
            &[GL_COLOR_ATTACHMENT1][..],
            &[GL_COLOR_ATTACHMENT0][..],
        ] {
            assert_eq!(invalidate(list), GL_NO_ERROR, "{}: {list:x?}", r.name);
            assert_eq!(inv_sub(GL_FRAMEBUFFER, list, 1, 1, 3, 3), GL_NO_ERROR, "{}: sub {list:x?}", r.name);
            assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}: {list:x?}", r.name);
        }
    }
}

/// The format at attachment 0 and an RGBA8 renderbuffer at attachment 1,
/// drawn into both: after each invalidate the draw keeps the wide store and
/// the per-target masks.
#[test]
fn invalidate_keeps_the_per_target_masks_of_a_draw_into_two() {
    for r in &ROWS {
        let _g = context();
        let mut fbo = new_fbo();
        attach(&mut fbo, r, GL_COLOR_ATTACHMENT0, false, 0, 0, 8);
        let mut rb = 0;
        // SAFETY: one name; two draw buffers listed.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 8, 8);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_RENDERBUFFER, rb);
            let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
            glDrawBuffers(2, bufs.as_ptr());
        }
        fbo.rbs.push(rb);
        assert_eq!(err(), GL_NO_ERROR, "{}: the second attachment", r.name);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}: two attachments", r.name);

        let val = if r.signed { "ivec4(1, -2, 3, -4)" } else { "uvec4(1u, 2u, 3u, 4u)" };
        program(&format!(
            "#version 300 es\nprecision highp float;\nprecision highp int;\n\
             layout(location = 0) out highp {} o0;\nlayout(location = 1) out highp vec4 o1;\n\
             void main() {{ o0 = {val}; o1 = vec4(0.25, 0.5, 0.75, 1.0); }}\n",
            r.ty()
        ));
        const CASES: [(&str, &[GLenum]); 3] = [
            ("attachment 0", &[GL_COLOR_ATTACHMENT0]),
            ("attachment 1", &[GL_COLOR_ATTACHMENT1]),
            ("both", &[GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1]),
        ];
        let mask = (1u8 << r.channels) - 1;
        let own = backend::gles_surf_int_layout(r.surf).unwrap();
        for (name, list) in CASES {
            assert_eq!(invalidate(list), GL_NO_ERROR, "{}: invalidate {name}", r.name);
            assert_eq!(inv_sub(GL_FRAMEBUFFER, list, 1, 1, 3, 3), GL_NO_ERROR, "{}: sub {name}", r.name);
            let (seen, e) = draw();
            assert_eq!(e, GL_NO_ERROR, "{}: the draw after invalidating {name}", r.name);
            let s = seen.unwrap_or_else(|| panic!("{}: no draw after invalidating {name}", r.name));
            assert_eq!(s.refused, None, "{}: {name}", r.name);
            assert_eq!(s.targets.len(), 2, "{}: {name}: two targets", r.name);
            let l = backend::gles_surf_int_layout(s.targets[0].3)
                .unwrap_or_else(|| panic!("{}: {name}: not an integer surface", r.name));
            assert_eq!((l.bits, l.signed, l.channels), (own.bits, own.signed, 4), "{}: {name}: the wide store", r.name);
            assert_eq!(s.color_mask, mask, "{}: {name}: RT 0 the format's channels", r.name);
            assert_eq!(s.job, Some((u32::from(mask), true, 0xf)), "{}: {name}: RT 1 all four", r.name);
        }
    }
}

/* ---- (d) invalid enums and values ---------------------------------------------- */

#[test]
fn invalidate_bad_attachments() {
    for r in &ROWS {
        let _g = context();
        let mut max: GLint = 0;
        // SAFETY: one value.
        unsafe { glGetIntegerv(GL_MAX_COLOR_ATTACHMENTS, &mut max) };
        assert!(max >= 4, "GL_MAX_COLOR_ATTACHMENTS {max}");
        let mut fbo = new_fbo();
        attach(&mut fbo, r, GL_COLOR_ATTACHMENT0, false, 0, 0, 8);
        assert_eq!(invalidate(&[GL_BACK]), GL_INVALID_ENUM, "{}: GL_BACK", r.name);
        assert_eq!(invalidate(&[GL_COLOR]), GL_INVALID_ENUM, "{}: GL_COLOR on an FBO", r.name);
        assert_eq!(
            invalidate(&[GL_COLOR_ATTACHMENT0 + max as GLenum]),
            GL_INVALID_OPERATION,
            "{}: past GL_MAX_COLOR_ATTACHMENTS ({max})",
            r.name
        );
        // the error did not disturb the attachment
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}", r.name);
    }
}

/// The argument errors, whole and sub: a target that is not a framebuffer
/// target GL_INVALID_ENUM; a negative count and a negative rectangle side
/// GL_INVALID_VALUE; an enum that is no attachment point GL_INVALID_ENUM;
/// GL_COLOR_ATTACHMENTm at GL_MAX_COLOR_ATTACHMENTS GL_INVALID_OPERATION, the
/// point below it no error. None of them moves the wide target.
#[test]
fn invalidate_argument_errors_leave_the_wide_target() {
    for r in [ROWS[0], ROWS[11]] {
        let _g = context();
        let mut fbo = new_fbo();
        attach(&mut fbo, &r, GL_COLOR_ATTACHMENT0, false, 0, 0, 8);
        let before = draw_wide(&r, 8, "before the bad calls");
        let a0 = [GL_COLOR_ATTACHMENT0];
        for t in [GL_RENDERBUFFER, GL_TEXTURE_2D, 0, GL_COLOR_ATTACHMENT0] {
            assert_eq!(inv(t, &a0), GL_INVALID_ENUM, "{}: target {t:#x}", r.name);
            assert_eq!(inv_sub(t, &a0, 0, 0, 2, 2), GL_INVALID_ENUM, "{}: sub target {t:#x}", r.name);
        }
        // SAFETY: one readable enum; a negative count never reads the list.
        unsafe { glInvalidateFramebuffer(GL_FRAMEBUFFER, -1, a0.as_ptr()) };
        assert_eq!(err(), GL_INVALID_VALUE, "{}: numAttachments = -1", r.name);
        // SAFETY: as above.
        unsafe { glInvalidateSubFramebuffer(GL_FRAMEBUFFER, -1, a0.as_ptr(), 0, 0, 2, 2) };
        assert_eq!(err(), GL_INVALID_VALUE, "{}: sub numAttachments = -1", r.name);
        assert_eq!(inv_sub(GL_FRAMEBUFFER, &a0, 0, 0, -1, 2), GL_INVALID_VALUE, "{}: width = -1", r.name);
        assert_eq!(inv_sub(GL_FRAMEBUFFER, &a0, 0, 0, 2, -1), GL_INVALID_VALUE, "{}: height = -1", r.name);
        for a in [GL_COLOR, GL_DEPTH, GL_STENCIL, GL_NONE, GL_TEXTURE_2D, GL_DEPTH_COMPONENT24] {
            assert_eq!(inv(GL_FRAMEBUFFER, &[a]), GL_INVALID_ENUM, "{}: attachment {a:#x}", r.name);
            assert_eq!(inv_sub(GL_FRAMEBUFFER, &[a], 0, 0, 2, 2), GL_INVALID_ENUM, "{}: sub attachment {a:#x}", r.name);
        }
        let mut max: GLint = 0;
        // SAFETY: one value.
        unsafe { glGetIntegerv(GL_MAX_COLOR_ATTACHMENTS, &mut max) };
        let past = GL_COLOR_ATTACHMENT0 + max as GLenum;
        assert_eq!(inv(GL_FRAMEBUFFER, &[past]), GL_INVALID_OPERATION, "{}: m = max", r.name);
        assert_eq!(inv_sub(GL_FRAMEBUFFER, &[past], 0, 0, 2, 2), GL_INVALID_OPERATION, "{}: sub m = max", r.name);
        assert_eq!(inv(GL_FRAMEBUFFER, &[past - 1]), GL_NO_ERROR, "{}: the last point, not attached", r.name);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}", r.name);
        assert_eq!(draw_wide(&r, 8, "after the bad calls"), before, "{}: a bad call moved the target", r.name);
    }
}
