// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D (Raspberry Pi 4): glReadPixels RGBA_INTEGER of a wide R/RG integer
//! texture, the cases tests/es3_v3d_readpixels_int_rg.rs lacks (gap G2 of
//! docs/notes/v3d-format-matrix.md, plan #383). That file reads attachment 0
//! at even widths; this one holds, for all twelve formats (R8I .. RG32UI):
//!
//! 1. a texture at attachment 1 beside an RGBA8 texture at attachment 0:
//!    after glReadBuffer(GL_COLOR_ATTACHMENT1) and a clear of draw buffer 1,
//!    the read gives the cleared R (and G) and 0, 0, 1 in the absent
//!    channels; GL_IMPLEMENTATION_COLOR_READ_FORMAT / _TYPE follow the read
//!    buffer (RGBA_INTEGER with INT / UNSIGNED_INT at 1, RGBA with
//!    UNSIGNED_BYTE at 0);
//! 2. the same at attachment 3 with GL_NONE gaps in the draw buffers, the
//!    RGBA8 target at attachment 0, and a read from the RGBA8 attachment
//!    afterwards, which still reads as RGBA8 (an integer read is refused);
//! 3. an odd width (5x5), where the row pitch is padded to a pair: a uniform
//!    clear reads back whole, and sub-rectangles off the origin see the same
//!    value. (Level 1 of an odd-sized chain is not held: its row pitch comes
//!    from the texture's chain, which the stand-in cannot know.)
//!
//! What it cannot see: the GPU. The back end is a stand-in whose clear
//! stores the values it was handed; nothing is drawn, so no shader is
//! compiled. Nothing here is verified on hardware.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_v3d_readpixels_int_rg2
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
use yakogl::gl::consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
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

/// One clear as the back end was handed it.
#[derive(Clone, Debug)]
struct Seen {
    /// The integer target: (gpu, w, h, format).
    target: (u64, u32, u32, u8),
    /// `state::refusal` / `state::unsupported`.
    refused: Option<&'static str>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// Records each clear of an integer target and stores the low bits of the
/// four raw values in target 0's layout, little endian, rows tightly packed
/// (the stand-in's own layout: the GL core reads back what it was told).
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if !d.do_clear {
        return 0;
    }
    // the integer target, wherever it sits among the targets
    let Some(t) = d.targets.iter().find(|t| t.gpu != 0 && backend::gles_surf_int_layout(t.format).is_some()) else {
        return 0;
    };
    let l = backend::gles_surf_int_layout(t.format).unwrap();
    SEEN.lock().unwrap().push(Seen {
        target: (t.gpu, t.w, t.h, t.format),
        refused: state::refusal(d).or_else(|| state::unsupported(d)),
    });
    let bpp = backend::gles_surf_bytes_per_pixel(t.format) as usize;
    let v = d.clear_rgba.map(f32::to_bits);
    let step = l.bits as usize / 8;
    let mut px = vec![0u8; bpp];
    for ch in 0..l.channels as usize {
        px[ch * step..ch * step + step].copy_from_slice(&v[ch].to_le_bytes()[..step]);
    }
    let base = t.gpu as *mut u8;
    // rows at the core's pair-padded pitch, so an odd width reads as it is stored
    let pitch = (t.w as usize + 1) & !1;
    for y in 0..t.h as usize {
        for x in 0..pitch {
            core::ptr::copy_nonoverlapping(px.as_ptr(), base.add((y * pitch + x) * bpp), bpp);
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
    name: c"es3-v3d-readpixels-int-rg".as_ptr() as *const c_char,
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
    fn read_type(&self) -> GLenum {
        if self.signed {
            GL_INT
        } else {
            GL_UNSIGNED_INT
        }
    }
    /// The format's bits per channel.
    fn bits(&self) -> u32 {
        backend::gles_surf_int_layout(self.surf).unwrap().bits as u32
    }
    /// The four values the clear is given: a negative R for a signed format,
    /// an R with the top bit of the channel set for an unsigned one, so a
    /// read-back that extends the wrong way shows.
    fn clear_values(&self) -> [u32; 4] {
        if self.signed {
            [-5i32 as u32, 6, 7, 8]
        } else {
            [(1u32 << (self.bits() - 1)) + 5, 6, 7, 8]
        }
    }
    /// `v` as GL_RGBA_INTEGER reads it from this format: the format's
    /// channels, then 0, 0, 1 for the absent ones (ES 3.0 4.3.2).
    fn as_read(&self, v: [u32; 4]) -> [u32; 4] {
        if self.channels == 1 {
            [v[0], 0, 0, 1]
        } else {
            [v[0], v[1], 0, 1]
        }
    }
}

/* ---- the cleared values as GL_RGBA_INTEGER reads them ---------------------- */

fn wanted(r: &Row) -> [u32; 4] {
    let v = r.clear_values();
    r.as_read(if r.signed { v } else { [v[0] & (u32::MAX >> (32 - r.bits())), v[1], v[2], v[3]] })
}

fn read_pair() -> (GLenum, GLenum) {
    let (mut fmt, mut ty): (GLint, GLint) = (0, 0);
    // SAFETY: one GLint each.
    unsafe {
        glGetIntegerv(GL_IMPLEMENTATION_COLOR_READ_FORMAT, &mut fmt);
        glGetIntegerv(GL_IMPLEMENTATION_COLOR_READ_TYPE, &mut ty);
    }
    (fmt as GLenum, ty as GLenum)
}

/// glClearBuffer{i,ui}v of draw buffer `buf` with [`Row::clear_values`].
fn clear_buf(r: &Row, buf: GLint, what: &str) {
    let v = r.clear_values();
    // SAFETY: four values.
    unsafe {
        if r.signed {
            glClearBufferiv(GL_COLOR, buf, v.as_ptr() as *const GLint);
        } else {
            glClearBufferuiv(GL_COLOR, buf, v.as_ptr());
        }
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {what}: the clear", r.name);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    let s = s.into_iter().last().unwrap_or_else(|| panic!("{} {what}: the back end saw no clear", r.name));
    assert_eq!(s.refused, None, "{} {what}", r.name);
    let l = backend::gles_surf_int_layout(s.target.3).unwrap();
    assert_eq!(l.channels, 4, "{} {what}: the wide store, {}", r.name, gles_surf_name(s.target.3));
}

/// A `w` x `h` read at (0, 0) as GL_RGBA_INTEGER with the format's type,
/// into 0xa5a5a5a5 words.
fn read(r: &Row, x: GLint, y: GLint, w: GLsizei, h: GLsizei, what: &str) -> Vec<[u32; 4]> {
    let mut px = vec![[0xa5a5_a5a5u32; 4]; (w * h) as usize];
    // SAFETY: room for w x h pixels of four 32-bit values.
    unsafe { glReadPixels(x, y, w, h, GL_RGBA_INTEGER, r.read_type(), px.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR, "{} {what}: glReadPixels", r.name);
    px
}

/// RGBA8 at attachment 0 and the format at attachment `att`, the draw
/// buffers GL_NONE except `att`; the names to delete.
fn beside_rgba8(r: &Row, att: u32) -> (GLuint, [GLuint; 2]) {
    let (mut fb, mut tex) = (0, [0; 2]);
    let mut bufs = [GL_NONE; 4];
    bufs[att as usize] = GL_COLOR_ATTACHMENT0 + att;
    // SAFETY: room for the names; the draw buffer list has four entries.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenTextures(2, tex.as_mut_ptr());
        glBindTexture(GL_TEXTURE_2D, tex[0]);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 8, 8);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex[0], 0);
        glBindTexture(GL_TEXTURE_2D, tex[1]);
        glTexStorage2D(GL_TEXTURE_2D, 1, r.ifmt, 8, 8);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + att, GL_TEXTURE_2D, tex[1], 0);
        glDrawBuffers(4, bufs.as_ptr());
    }
    assert_eq!(err(), GL_NO_ERROR, "{} att {att}: setup", r.name);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} att {att}", r.name);
    (fb, tex)
}

fn read_from_attachment(att: u32) {
    let _g = context();
    for r in &ROWS {
        let what = format!("attachment {att}");
        let (fb, tex) = beside_rgba8(r, att);
        clear_buf(r, att as GLint, &what);
        // SAFETY: plain GL call.
        unsafe { glReadBuffer(GL_COLOR_ATTACHMENT0 + att) };
        assert_eq!(read_pair(), (GL_RGBA_INTEGER, r.read_type()), "{} {what}: the read pair", r.name);
        for (n, p) in read(r, 0, 0, 8, 8, &what).iter().enumerate() {
            assert_eq!(*p, wanted(r), "{} {what}: pixel {n}", r.name);
        }
        // the RGBA8 attachment still reads as RGBA8
        // SAFETY: plain GL call.
        unsafe { glReadBuffer(GL_COLOR_ATTACHMENT0) };
        assert_eq!(read_pair(), (GL_RGBA, GL_UNSIGNED_BYTE), "{} {what}: the RGBA8 read pair", r.name);
        let mut px = [0xa5u8; 4];
        // SAFETY: one RGBA8 pixel.
        unsafe { glReadPixels(0, 0, 1, 1, GL_RGBA_INTEGER, r.read_type(), px.as_mut_ptr() as *mut c_void) };
        assert_eq!(err(), GL_INVALID_OPERATION, "{} {what}: an integer read of RGBA8", r.name);
        assert_eq!(px, [0xa5; 4], "{} {what}: nothing written", r.name);
        // SAFETY: names made above.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fb);
            glDeleteTextures(2, tex.as_ptr());
        }
    }
}

#[test]
fn read_buffer_1_beside_rgba8_reads_the_wide_store_with_0_0_1() {
    read_from_attachment(1);
}

#[test]
fn read_buffer_3_beside_rgba8_with_none_gaps_reads_the_wide_store_with_0_0_1() {
    read_from_attachment(3);
}

/* ---- odd widths ------------------------------------------------------------- */

fn odd_width() {
    let _g = context();
    for r in &ROWS {
        let what = "5x5";
        let (mut fb, mut tex) = (0, 0);
        let (size, levels, level) = (5, 1, 0);
        // SAFETY: room for one name each.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexStorage2D(GL_TEXTURE_2D, levels, r.ifmt, size, size);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level);
        }
        assert_eq!(err(), GL_NO_ERROR, "{} {what}: setup", r.name);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {what}", r.name);
        clear_buf(r, 0, what);
        for (x, y, w, h) in [(0, 0, 5, 5), (1, 2, 4, 3), (4, 4, 1, 1)] {
            for (n, p) in read(r, x, y, w, h, what).iter().enumerate() {
                assert_eq!(*p, wanted(r), "{} {what}: pixel {n} of {w}x{h} at ({x}, {y})", r.name);
            }
        }
        // SAFETY: names made above.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fb);
            glDeleteTextures(1, &tex);
        }
    }
}

#[test]
fn a_5x5_texture_reads_whole_and_off_the_origin() {
    odd_width();
}
