// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D (Raspberry Pi 4): glInvalidateFramebuffer and glInvalidateSubFramebuffer
//! on wide R and RG integer texture attachments (gap G2 of
//! docs/notes/v3d-format-matrix.md; dEQP-GLES3 fbo.invalidate.*, plan #383).
//!
//! The twelve formats (R8I .. RG32UI) as textures are drawn as the wide
//! four-channel surface of their store with the format's channels as the
//! write mask (tests/es3_v3d_fbo_int_rg.rs). An invalidate only says the
//! named contents may be dropped; the attachment, its wide target and the
//! mask must come through unchanged. Held, for each of the twelve as a
//! TEXTURE_2D at GL_COLOR_ATTACHMENT0, and for R8UI and RG32I also at a
//! TEXTURE_2D_ARRAY layer and at level 1:
//!
//! - glInvalidateFramebuffer(GL_FRAMEBUFFER, {COLOR_ATTACHMENT0}): no GL
//!   error, the framebuffer is still complete, and the next draw is handed
//!   the same target (the same store, the same level size, the four-channel
//!   integer surface of the format's type and width) with the same channel
//!   mask;
//! - glInvalidateSubFramebuffer with a sub-rectangle: no error, the target
//!   and the mask unchanged (the rectangle itself changes nothing, and a
//!   partly outside one is legal);
//! - an attachment that is not there (GL_COLOR_ATTACHMENT1 of a framebuffer
//!   with only attachment 0 attached): no error, whole and sub (ES 3.0
//!   4.5.1: the point is legal, the contents it would name do not exist);
//! - an enum a framebuffer object does not take as an attachment (GL_COLOR,
//!   GL_DEPTH, GL_STENCIL, GL_NONE, GL_TEXTURE_2D): GL_INVALID_ENUM, whole
//!   and sub; GL_COLOR_ATTACHMENTm at or past GL_MAX_COLOR_ATTACHMENTS:
//!   GL_INVALID_OPERATION, the point below it no error;
//! - a target that is not a framebuffer target: GL_INVALID_ENUM; a negative
//!   count, and a negative width or height of the rectangle: GL_INVALID_VALUE
//!   (ES 3.0 4.5.1, dEQP-GLES3 negative_api.buffer.invalidate_*);
//! - a clear after an invalidate, then a draw, then a read-back: the clear
//!   keeps its narrowed values (the format's channels, and 0, 0, 1 for the
//!   absent ones, tests/es3_v3d_int_rg_clear.rs) and the draw after it keeps
//!   the wide target and the mask, leaving them in the store.
//!
//! The load/no-load flag: `GlesDraw` has no field for an invalidation and
//! this harness's view of a draw (`targets`, `color_mask`, `state::job_state`)
//! has none either, so no case here checks it. What a load-dropping back end
//! would owe is pinned and `#[ignore]`d in tests/es3_invalidate_v3d.rs
//! (`an_invalidated_colour_is_not_loaded_by_the_next_job`, plan #186); a wide
//! integer attachment owes the same, and its cause is that one.
//!
//! What it cannot see: the GPU. The back end here is the stand-in of
//! tests/es3_v3d_fbo_int_rg.rs: it records each draw and stores a clear in
//! the target's memory; a draw's shader output is not rasterized. Nothing
//! here is verified on hardware.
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

/// R8UI and RG32I: the two of the twelve the layer and level cases take.
const NARROW_ROWS: [Row; 2] = [ROWS[1], ROWS[10]];

impl Row {
    fn ty(&self) -> &'static str {
        if self.signed {
            "ivec4"
        } else {
            "uvec4"
        }
    }
    /// The read-back of a clear of 5, 6, 7, 8: the format's channels, then
    /// 0, 0, 1 for the absent ones (ES 3.0 4.3.2; the narrowed clear of
    /// tests/es3_v3d_int_rg_clear.rs puts the same 0, 0, 1 in the store).
    fn expected(&self) -> [u32; 4] {
        if self.channels == 1 {
            [5, 0, 0, 1]
        } else {
            [5, 6, 0, 1]
        }
    }
    /// The channels (bit 0 R .. bit 3 A) of the format.
    fn own_mask(&self) -> u8 {
        (1u8 << self.channels) - 1
    }
}

/* ---- attachments, a program, a draw, a clear, a read-back ----------------- */

/// What carries the format at attachment 0.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Texture2d,
    /// Layer 1 of a 3-layer TEXTURE_2D_ARRAY.
    ArrayLayer,
    /// Level 1 of a 3-level, 8x8 TEXTURE_2D.
    Level1,
}

/// A bound framebuffer with the format at attachment 0, and whatever else
/// was attached; dropped, it unbinds and deletes them.
struct Fbo {
    fb: GLuint,
    tex: Vec<GLuint>,
    rbs: Vec<GLuint>,
    /// Width of the attached level (the read-back's size).
    w: GLsizei,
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

fn fbo(r: &Row, kind: Kind) -> Fbo {
    let (mut fb, mut name) = (0, 0);
    let mut f = Fbo { fb: 0, tex: vec![], rbs: vec![], w: 8 };
    // SAFETY: room for one name each; the layer and level named are there.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        f.fb = fb;
        match kind {
            Kind::Texture2d | Kind::Level1 => {
                let (levels, level) = if matches!(kind, Kind::Level1) { (3, 1) } else { (1, 0) };
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                glTexStorage2D(GL_TEXTURE_2D, levels, r.ifmt, 8, 8);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, level);
                f.tex.push(name);
                f.w = 8 >> level;
            }
            Kind::ArrayLayer => {
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D_ARRAY, name);
                glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, r.ifmt, 8, 8, 3);
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, 0, 1);
                f.tex.push(name);
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {kind:?}: storage and attach", r.name);
    f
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
        assert_eq!(ok, 1, "{text:?} did not compile");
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
    }
}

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

/// glClearBuffer{i,ui}v of attachment 0 with 5, 6, 7, 8.
fn clear_attachment(r: &Row) {
    let v: [GLint; 4] = [5, 6, 7, 8];
    // SAFETY: four values.
    unsafe {
        if r.signed {
            glClearBufferiv(GL_COLOR, 0, v.as_ptr());
        } else {
            glClearBufferuiv(GL_COLOR, 0, v.as_ptr() as *const GLuint);
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{}: glClearBuffer", r.name);
}

/// glReadPixels of the `w` x `w` attachment as GL_RGBA_INTEGER: each pixel
/// must be [`Row::expected`].
fn read_back(r: &Row, w: GLsizei, what: &str) {
    let mut px = vec![0u32; (w * w * 4) as usize];
    // SAFETY: room for w x w pixels of four 32-bit values.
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

/* ---- one draw, checked as the wide target --------------------------------- */

/// Everything a draw owes after any invalidate: it is taken (not refused)
/// on the wide four-channel surface of the store, of the format's channel
/// type and width, at the level's size, with the format's channels as the
/// write mask; the job state carries the same mask. Returns the target
/// (store, size, surface) so the draws before and after a call compare.
fn draw_wide(r: &Row, f: &Fbo, what: &str) -> (u64, u32, u32, u8) {
    program_one(r);
    let (seen, e) = draw();
    assert_eq!(e, GL_NO_ERROR, "{} {what}: the draw", r.name);
    let s = seen.unwrap_or_else(|| panic!("{} {what}: the back end saw no draw", r.name));
    assert_eq!(s.refused, None, "{} {what}", r.name);
    assert_eq!(s.targets.len(), 1, "{} {what}: one target", r.name);
    let t = s.targets[0];
    assert_ne!(t.0, 0, "{} {what}: the store", r.name);
    assert_eq!((t.1, t.2), (f.w as u32, f.w as u32), "{} {what}: the level's size", r.name);
    let l = backend::gles_surf_int_layout(t.3).unwrap_or_else(|| panic!("{} {what}: not an integer surface", r.name));
    let want = backend::gles_surf_int_layout(r.surf).unwrap();
    assert_eq!((l.bits, l.signed), (want.bits, want.signed), "{} {what}: the store's type", r.name);
    assert_eq!(l.channels, 4, "{} {what}: the wide surface of the store, {}", r.name, gles_surf_name(t.3));
    assert_eq!(s.color_mask, r.own_mask(), "{} {what}: only the format's channels are written", r.name);
    /* the V3D takes the draw with that mask; one target keeps the single
     * colour-mask state (`rt_masks`, src/v3d/state.rs) */
    assert_eq!(s.job, Some((u32::from(r.own_mask()), false, 0)), "{} {what}: the job's colour mask", r.name);
    t
}

/* ---- the invalidates ------------------------------------------------------ */

/// glInvalidateFramebuffer and the GL error it left.
fn inv(target: GLenum, atts: &[GLenum]) -> GLenum {
    // SAFETY: the slice is live for the call.
    unsafe { glInvalidateFramebuffer(target, atts.len() as GLsizei, atts.as_ptr()) };
    err()
}

/// glInvalidateSubFramebuffer and the GL error it left.
fn inv_sub(target: GLenum, atts: &[GLenum], x: GLint, y: GLint, w: GLsizei, h: GLsizei) -> GLenum {
    // SAFETY: the slice is live for the call.
    unsafe { glInvalidateSubFramebuffer(target, atts.len() as GLsizei, atts.as_ptr(), x, y, w, h) };
    err()
}

/// Every invalidate of attachment 0 of an integer texture, each followed by
/// the draw check above, and last a clear after an invalidate with the draw
/// that follows it.
fn check_invalidates(r: &Row, kind: Kind) {
    let what = format!("{kind:?}");
    let f = fbo(r, kind);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {what}", r.name);
    let before = draw_wide(r, &f, &format!("{what}, before any call"));

    /* the whole attachment */
    assert_eq!(inv(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR, "{} {what}: invalidate", r.name);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {what}: still complete", r.name);
    assert_eq!(
        draw_wide(r, &f, &format!("{what}, after the invalidate")),
        before,
        "{} {what}: the target moved",
        r.name
    );

    /* a sub-rectangle; a partly outside one is legal too (ES 3.0 4.5.1) */
    assert_eq!(inv_sub(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0], 1, 1, 3, 2), GL_NO_ERROR, "{} {what}: sub", r.name);
    assert_eq!(
        inv_sub(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0], -4, -4, 100, 100),
        GL_NO_ERROR,
        "{} {what}: sub past the level",
        r.name
    );
    assert_eq!(
        draw_wide(r, &f, &format!("{what}, after the sub-rectangle")),
        before,
        "{} {what}: the target moved",
        r.name
    );

    /* an attachment that is not there: the point is legal, no error (ES 3.0
     * 4.5.1); it must not disturb the attachment that is */
    assert_eq!(
        inv(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0 + 1]),
        GL_NO_ERROR,
        "{} {what}: attachment 1, not attached",
        r.name
    );
    assert_eq!(
        inv_sub(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0 + 1], 0, 0, 2, 2),
        GL_NO_ERROR,
        "{} {what}: attachment 1 sub, not attached",
        r.name
    );
    assert_eq!(
        draw_wide(r, &f, &format!("{what}, after the absent attachment")),
        before,
        "{} {what}: the target moved",
        r.name
    );

    /* an enum a framebuffer object does not take as an attachment */
    assert_eq!(inv(GL_FRAMEBUFFER, &[GL_COLOR]), GL_INVALID_ENUM, "{} {what}: GL_COLOR on an fbo", r.name);
    assert_eq!(
        inv_sub(GL_FRAMEBUFFER, &[GL_COLOR], 0, 0, 2, 2),
        GL_INVALID_ENUM,
        "{} {what}: GL_COLOR sub on an fbo",
        r.name
    );
    assert_eq!(
        draw_wide(r, &f, &format!("{what}, after the refused enum")),
        before,
        "{} {what}: the target moved",
        r.name
    );

    /* an invalidate, then a clear, then a draw: the clear keeps the narrowed
     * values in the store (tests/es3_v3d_int_rg_clear.rs) and the draw after
     * it leaves them there */
    assert_eq!(
        inv(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0]),
        GL_NO_ERROR,
        "{} {what}: invalidate before the clear",
        r.name
    );
    clear_attachment(r);
    read_back(r, f.w, &format!("{what}, clear after an invalidate"));
    assert_eq!(
        draw_wide(r, &f, &format!("{what}, the draw after that clear")),
        before,
        "{} {what}: the target moved",
        r.name
    );
    read_back(r, f.w, &format!("{what}, after the draw after the clear"));
}

/// Each of the twelve as a TEXTURE_2D at GL_COLOR_ATTACHMENT0: the invalidates
/// keep the wide target and the mask (fbo.invalidate.color0.*).
#[test]
fn invalidate_of_a_wide_integer_texture_2d_keeps_the_wide_target() {
    let _g = context();
    for r in ROWS {
        check_invalidates(&r, Kind::Texture2d);
    }
}

/// Layer 1 of a TEXTURE_2D_ARRAY (R8UI and RG32I).
#[test]
fn invalidate_of_an_array_layer_keeps_the_wide_target() {
    let _g = context();
    for r in NARROW_ROWS {
        check_invalidates(&r, Kind::ArrayLayer);
    }
}

/// Level 1 of a mipmapped TEXTURE_2D (R8UI and RG32I).
#[test]
fn invalidate_of_level_1_keeps_the_wide_target() {
    let _g = context();
    for r in NARROW_ROWS {
        check_invalidates(&r, Kind::Level1);
    }
}

/// The argument errors with an integer texture attached: a target that is not
/// a framebuffer target GL_INVALID_ENUM; a negative count and a negative
/// rectangle side GL_INVALID_VALUE; an enum that is no attachment point
/// GL_INVALID_ENUM; GL_COLOR_ATTACHMENTm at or past GL_MAX_COLOR_ATTACHMENTS
/// GL_INVALID_OPERATION, the point below it a no-error. None of them leaves
/// anything behind: the wide draw follows unchanged.
#[test]
fn invalidate_argument_errors_leave_the_wide_target_behind() {
    let _g = context();
    let r = ROWS[0];
    let f = fbo(&r, Kind::Texture2d);
    let before = draw_wide(&r, &f, "before the bad calls");

    for t in [GL_RENDERBUFFER, GL_TEXTURE_2D, 0, GL_COLOR_ATTACHMENT0] {
        assert_eq!(inv(t, &[GL_COLOR_ATTACHMENT0]), GL_INVALID_ENUM, "target {t:#x}");
        assert_eq!(inv_sub(t, &[GL_COLOR_ATTACHMENT0], 0, 0, 2, 2), GL_INVALID_ENUM, "sub target {t:#x}");
    }
    /* the count and the rectangle: a negative count never reads the list */
    // SAFETY: one readable enum.
    unsafe {
        glInvalidateFramebuffer(GL_FRAMEBUFFER, -1, [GL_COLOR_ATTACHMENT0].as_ptr());
    }
    assert_eq!(err(), GL_INVALID_VALUE, "numAttachments = -1");
    // SAFETY: as above.
    unsafe {
        glInvalidateSubFramebuffer(GL_FRAMEBUFFER, -1, [GL_COLOR_ATTACHMENT0].as_ptr(), 0, 0, 2, 2);
    }
    assert_eq!(err(), GL_INVALID_VALUE, "sub numAttachments = -1");
    assert_eq!(inv_sub(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0], 0, 0, -1, 2), GL_INVALID_VALUE, "width = -1");
    assert_eq!(inv_sub(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0], 0, 0, 2, -1), GL_INVALID_VALUE, "height = -1");
    /* names a framebuffer object does not take as attachments */
    for a in [GL_COLOR, GL_DEPTH, GL_STENCIL, GL_NONE, GL_TEXTURE_2D, GL_DEPTH_COMPONENT24] {
        assert_eq!(inv(GL_FRAMEBUFFER, &[a]), GL_INVALID_ENUM, "attachment {a:#x}");
        assert_eq!(inv_sub(GL_FRAMEBUFFER, &[a], 0, 0, 2, 2), GL_INVALID_ENUM, "sub attachment {a:#x}");
    }
    /* GL_COLOR_ATTACHMENTm at or past GL_MAX_COLOR_ATTACHMENTS (dEQP
     * negative_api.buffer.invalidate_framebuffer); this rig names four */
    let mut max: GLint = 0;
    // SAFETY: room for one value.
    unsafe { glGetIntegerv(GL_MAX_COLOR_ATTACHMENTS, &mut max) };
    assert!(max >= 1, "GL_MAX_COLOR_ATTACHMENTS");
    let past = GL_COLOR_ATTACHMENT0 + max as GLenum;
    assert_eq!(inv(GL_FRAMEBUFFER, &[past]), GL_INVALID_OPERATION, "m = GL_MAX_COLOR_ATTACHMENTS");
    assert_eq!(inv_sub(GL_FRAMEBUFFER, &[past], 0, 0, 2, 2), GL_INVALID_OPERATION, "sub m");
    assert_eq!(inv(GL_FRAMEBUFFER, &[past - 1]), GL_NO_ERROR, "the last point, not attached");

    assert_eq!(draw_wide(&r, &f, "after the bad calls"), before, "a bad call left the target behind");
}

/// Every attachment of a framebuffer that takes the format at attachment 0
/// and an RGBA8 renderbuffer at attachment 1: invalidating one or both raises
/// nothing, and the draw into both keeps its per-target masks (RT 0 the
/// format's channels, RT 1 all four; tests/es3_v3d_int_rg_mrt_mask.rs).
#[test]
fn invalidate_beside_another_attachment_keeps_the_per_target_masks() {
    let _g = context();
    for r in [ROWS[0], ROWS[11]] {
        let mut f = fbo(&r, Kind::Texture2d);
        let mut rb = 0;
        // SAFETY: room for one name; two draw buffers listed.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 8, 8);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + 1, GL_RENDERBUFFER, rb);
            let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1];
            glDrawBuffers(2, bufs.as_ptr());
        }
        assert_eq!(err(), GL_NO_ERROR, "{}: the second attachment", r.name);
        f.rbs.push(rb);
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
            ("attachment 1", &[GL_COLOR_ATTACHMENT0 + 1]),
            ("both", &[GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1]),
        ];
        for (name, atts) in CASES {
            assert_eq!(inv(GL_FRAMEBUFFER, atts), GL_NO_ERROR, "{}: invalidate {name}", r.name);
            assert_eq!(inv_sub(GL_FRAMEBUFFER, atts, 1, 1, 3, 3), GL_NO_ERROR, "{}: sub {name}", r.name);
            let (seen, e) = draw();
            assert_eq!(e, GL_NO_ERROR, "{}: the draw after invalidating {name}", r.name);
            let s = seen.unwrap_or_else(|| panic!("{}: the back end saw no draw after invalidating {name}", r.name));
            assert_eq!(s.refused, None, "{}: {name}", r.name);
            assert_eq!(s.targets.len(), 2, "{}: {name}: two targets", r.name);
            let t = s.targets[0];
            let l = backend::gles_surf_int_layout(t.3)
                .unwrap_or_else(|| panic!("{}: {name}: not an integer surface", r.name));
            let want = backend::gles_surf_int_layout(r.surf).unwrap();
            assert_eq!(
                (l.channels, l.bits, l.signed),
                (4, want.bits, want.signed),
                "{}: {name}: the wide store",
                r.name
            );
            let m = u32::from(r.own_mask());
            assert_eq!(s.color_mask, r.own_mask(), "{}: {name}: RT 0 the format's channels", r.name);
            assert_eq!(s.job, Some((m, true, 0xf)), "{}: {name}: RT 1 all four", r.name);
        }
    }
}
