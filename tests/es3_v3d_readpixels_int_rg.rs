// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D (Raspberry Pi 4): glReadPixels of an R or RG integer texture (gap G2 of
//! docs/notes/v3d-format-matrix.md, plan #383). The twelve formats (R8I ..
//! RG32UI) are kept and drawn as their store's wide surface (R8I in RGBA8I,
//! RG32UI in RGBA32UI; `WIDE_INT_RT`, src/gl/framebuffer.rs), and a read-back
//! gives 0, 0, 1 in the channels the format lacks, whatever the store holds
//! there (ES 3.0 4.3.2; 48ed224f's design).
//!
//! Held, for each of the twelve formats at attachment 0 as a TEXTURE_2D, as
//! layer 1 of a TEXTURE_2D_ARRAY and as level 1 of a TEXTURE_2D:
//!
//! 1. after glClearBuffer{i,ui}v, glReadPixels(GL_RGBA_INTEGER, GL_INT or
//!    GL_UNSIGNED_INT) gives the cleared R (and G), sign-extended or not as
//!    the format says, and 0, 0, 1 in the absent channels;
//! 2. GL_IMPLEMENTATION_COLOR_READ_FORMAT / _TYPE are GL_RGBA_INTEGER and
//!    GL_INT (signed) or GL_UNSIGNED_INT (unsigned);
//! 3. a read with another format or type (the other signedness, GL_RGBA with
//!    GL_UNSIGNED_BYTE or GL_FLOAT, GL_RED_INTEGER, GL_RG_INTEGER, a narrower
//!    integer type) is GL_INVALID_OPERATION and writes nothing;
//! 4. a sub-rectangle at a non-zero offset reads the right texels of the wide
//!    store: the store is filled with a value per texel and channel at the
//!    wide surface's texel size (hidden channels included, which must still
//!    read 0, 0, 1), through the address the back end was handed, and each
//!    pixel read is compared with its own position's value;
//! 5. the same through the GL: texels uploaded with glTexSubImage2D / 3D in
//!    the format's own layout read back at a non-zero offset.
//!
//! What it cannot see: the GPU. The back end is a stand-in whose clear stores
//! the values it was handed, rows tightly packed; nothing is drawn, so no
//! shader is compiled. (4) uses the even widths 8 and 4, where the stand-in's
//! tight rows and the core's pair-padded pitch are the same. Nothing here is
//! verified on hardware.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_v3d_readpixels_int_rg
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
    /// Target 0: (gpu, w, h, format).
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
    let t = &d.targets[0];
    let Some(l) = backend::gles_surf_int_layout(t.format) else { return 0 };
    if !d.do_clear || t.gpu == 0 {
        return 0;
    }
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

/* ---- attachments, a clear, a read-back ----------------------------------- */

/// What carries the format at attachment 0.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Texture2d,
    /// Layer 1 of a 3-layer TEXTURE_2D_ARRAY.
    ArrayLayer,
    /// Level 1 of a 3-level, 8x8 TEXTURE_2D.
    Level1,
}

const KINDS: [Kind; 3] = [Kind::Texture2d, Kind::ArrayLayer, Kind::Level1];

/// A bound framebuffer with the format at attachment 0; dropped, it unbinds
/// and deletes it and its texture.
struct Fbo {
    fb: GLuint,
    tex: GLuint,
    /// Width and height of the attached level.
    w: GLsizei,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteTextures(1, &self.tex);
        }
    }
}

fn fbo(r: &Row, kind: Kind) -> Fbo {
    let (mut fb, mut tex) = (0, 0);
    let mut w = 8;
    // SAFETY: room for one name each; the layer and level named are there.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenTextures(1, &mut tex);
        match kind {
            Kind::Texture2d | Kind::Level1 => {
                let (levels, level) = if matches!(kind, Kind::Level1) { (3, 1) } else { (1, 0) };
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexStorage2D(GL_TEXTURE_2D, levels, r.ifmt, 8, 8);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level);
                w = 8 >> level;
            }
            Kind::ArrayLayer => {
                glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
                glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, r.ifmt, 8, 8, 3);
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, 1);
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {kind:?}: storage and attach", r.name);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {kind:?}", r.name);
    Fbo { fb, tex, w }
}

/// glClearBuffer{i,ui}v of draw buffer 0 with [`Row::clear_values`]; the
/// clear the back end was handed for it (the last one: a clear is sent at
/// glFinish at the latest).
fn clear(r: &Row, what: &str) -> Seen {
    let v = r.clear_values();
    SEEN.lock().unwrap().clear();
    // SAFETY: four values.
    unsafe {
        if r.signed {
            glClearBufferiv(GL_COLOR, 0, v.as_ptr() as *const GLint);
        } else {
            glClearBufferuiv(GL_COLOR, 0, v.as_ptr());
        }
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {what}: the clear", r.name);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    let s = s.into_iter().last().unwrap_or_else(|| panic!("{} {what}: the back end saw no clear", r.name));
    assert_eq!(s.refused, None, "{} {what}", r.name);
    s
}

/// glReadPixels of `w` x `h` at (`x`, `y`) as GL_RGBA_INTEGER with the
/// format's type, into a buffer of 0xa5a5a5a5 words.
fn read(r: &Row, x: GLint, y: GLint, w: GLsizei, h: GLsizei, what: &str) -> Vec<[u32; 4]> {
    let mut px = vec![[0xa5a5_a5a5u32; 4]; (w * h) as usize];
    // SAFETY: room for w x h pixels of four 32-bit values.
    unsafe { glReadPixels(x, y, w, h, GL_RGBA_INTEGER, r.read_type(), px.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR, "{} {what}: glReadPixels", r.name);
    px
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

/// The value the pattern of [`fill_store`] holds in channel `ch` of texel
/// (`x`, `y`), as GL_RGBA_INTEGER reads a channel of that width: negative in
/// R for a signed format, all within 7 bits otherwise.
fn pattern(r: &Row, x: u32, y: u32, ch: u32) -> u32 {
    let v = 1 + x + 8 * y + 16 * ch;
    if r.signed && ch == 0 {
        (v as i32).wrapping_neg() as u32
    } else {
        v
    }
}

/// Fill the whole store the back end was handed (`s.target`) with
/// [`pattern`], all four channels of the wide surface, at the surface's texel
/// size, rows tightly packed.
fn fill_store(r: &Row, s: &Seen) {
    let (gpu, w, h, format) = s.target;
    let l = backend::gles_surf_int_layout(format).unwrap();
    let bpp = backend::gles_surf_bytes_per_pixel(format) as usize;
    let step = l.bits as usize / 8;
    assert_eq!(bpp, step * 4, "{}: four channels to a texel", r.name);
    for y in 0..h {
        for x in 0..w {
            for ch in 0..4u32 {
                let v = pattern(r, x, y, ch).to_le_bytes();
                // SAFETY: the stand-in's GPU address is the store's CPU
                // address (m_gpu_alloc); texel (x, y) of a w x h surface of
                // bpp bytes lies inside the attached level or layer.
                unsafe {
                    let p = (gpu as *mut u8).add((y * w + x) as usize * bpp + ch as usize * step);
                    core::ptr::copy_nonoverlapping(v.as_ptr(), p, step);
                }
            }
        }
    }
}

/// The clear's target is the wide store of `r`: four channels of the
/// format's width and signedness, at the attached level's size.
fn expect_wide_target(r: &Row, s: &Seen, w: GLsizei, what: &str) {
    let (gpu, tw, th, format) = s.target;
    assert_ne!(gpu, 0, "{} {what}: the store", r.name);
    assert_eq!((tw, th), (w as u32, w as u32), "{} {what}: the level's size", r.name);
    let l = backend::gles_surf_int_layout(format).unwrap();
    let want = backend::gles_surf_int_layout(r.surf).unwrap();
    assert_eq!(
        (l.bits, l.signed, l.channels),
        (want.bits, want.signed, 4),
        "{} {what}: the wide store, {}",
        r.name,
        gles_surf_name(format)
    );
}

/* ---- (1) the cleared values read back, absent channels 0, 0, 1 ------------- */

fn clear_reads_back(kind: Kind) {
    let _g = context();
    for r in &ROWS {
        let what = format!("{kind:?}");
        let f = fbo(r, kind);
        let s = clear(r, &what);
        expect_wide_target(r, &s, f.w, &what);
        let want = r.as_read(if r.signed {
            r.clear_values()
        } else {
            // an unsigned channel is zero-extended
            let v = r.clear_values();
            [v[0] & (u32::MAX >> (32 - r.bits())), v[1], v[2], v[3]]
        });
        let px = read(r, 0, 0, f.w, f.w, &what);
        for (n, p) in px.iter().enumerate() {
            assert_eq!(*p, want, "{} {what}: pixel {n}", r.name);
        }
    }
}

#[test]
fn texture_2d_clear_reads_back_with_0_0_1_in_the_absent_channels() {
    clear_reads_back(Kind::Texture2d);
}

#[test]
fn texture_2d_array_layer_clear_reads_back_with_0_0_1_in_the_absent_channels() {
    clear_reads_back(Kind::ArrayLayer);
}

#[test]
fn texture_2d_level_1_clear_reads_back_with_0_0_1_in_the_absent_channels() {
    clear_reads_back(Kind::Level1);
}

/// A layer's clear and read-back are that layer's: layers 0 and 2 of the
/// array, cleared to other values through their own attachment first, still
/// hold them after layer 1 was cleared and read.
#[test]
fn texture_2d_array_layer_read_is_that_layer() {
    let _g = context();
    for r in &ROWS {
        let f = fbo(r, Kind::ArrayLayer);
        let other: [u32; 4] = [9, 10, 11, 12];
        for layer in [0, 2] {
            // SAFETY: the layer is there; four values.
            unsafe {
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, f.tex, 0, layer);
                if r.signed {
                    glClearBufferiv(GL_COLOR, 0, other.as_ptr() as *const GLint);
                } else {
                    glClearBufferuiv(GL_COLOR, 0, other.as_ptr());
                }
                glFinish();
            }
        }
        // SAFETY: the layer is there.
        unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, f.tex, 0, 1) };
        let s1 = clear(r, "layer 1");
        fill_store(r, &s1);
        for layer in [0, 2] {
            // SAFETY: the layer is there.
            unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, f.tex, 0, layer) };
            let px = read(r, 0, 0, 8, 8, "another layer");
            for (n, p) in px.iter().enumerate() {
                assert_eq!(*p, r.as_read(other), "{} layer {layer}: pixel {n}", r.name);
            }
        }
    }
}

/* ---- (2) the implementation's read pair ------------------------------------ */

#[test]
fn implementation_color_read_pair_is_rgba_integer_with_the_formats_signedness() {
    let _g = context();
    for r in &ROWS {
        for kind in KINDS {
            let f = fbo(r, kind);
            let pair = read_pair();
            assert_eq!(err(), GL_NO_ERROR, "{} {kind:?}: the queries", r.name);
            assert_eq!(pair, (GL_RGBA_INTEGER, r.read_type()), "{} {kind:?}", r.name);
            // and the pair it names reads the cleared values
            clear(r, "read pair");
            let mut px = [0xa5a5_a5a5u32; 4];
            // SAFETY: one pixel of four 32-bit values.
            unsafe { glReadPixels(f.w - 1, f.w - 1, 1, 1, pair.0, pair.1, px.as_mut_ptr() as *mut c_void) };
            assert_eq!(err(), GL_NO_ERROR, "{} {kind:?}: glReadPixels with the pair", r.name);
            assert_eq!((px[2], px[3]), (0, 1), "{} {kind:?}: absent B and A", r.name);
            assert_eq!(px[1], if r.channels == 1 { 0 } else { 6 }, "{} {kind:?}: G", r.name);
        }
    }
}

/* ---- (3) another format or type is GL_INVALID_OPERATION -------------------- */

#[test]
fn a_read_with_another_format_or_type_is_invalid_operation_and_writes_nothing() {
    let _g = context();
    for r in &ROWS {
        for kind in KINDS {
            let _f = fbo(r, kind);
            clear(r, "wrong pair");
            let other_sign = if r.signed { GL_UNSIGNED_INT } else { GL_INT };
            let narrow = if r.signed { GL_BYTE } else { GL_UNSIGNED_BYTE };
            let pairs = [
                (GL_RGBA_INTEGER, other_sign),
                (GL_RGBA_INTEGER, narrow),
                (GL_RGBA_INTEGER, if r.signed { GL_SHORT } else { GL_UNSIGNED_SHORT }),
                (GL_RGBA, GL_UNSIGNED_BYTE),
                (GL_RGBA, GL_FLOAT),
                (GL_RGBA, r.read_type()),
                (GL_RED_INTEGER, r.read_type()),
                (GL_RG_INTEGER, r.read_type()),
                (GL_RGB_INTEGER, r.read_type()),
            ];
            for (fmt, ty) in pairs {
                let mut px = [0xa5a5_a5a5u32; 16];
                // SAFETY: room for 2 x 2 pixels of four 32-bit values, the
                // most any pair here would write.
                unsafe { glReadPixels(0, 0, 2, 2, fmt, ty, px.as_mut_ptr() as *mut c_void) };
                assert_eq!(err(), GL_INVALID_OPERATION, "{} {kind:?}: {fmt:#x}/{ty:#x}", r.name);
                assert_eq!(px, [0xa5a5_a5a5u32; 16], "{} {kind:?}: {fmt:#x}/{ty:#x} wrote", r.name);
            }
            // the right pair still reads after the refused ones
            let px = read(r, 0, 0, 1, 1, "after the refused pairs");
            assert_eq!((px[0][2], px[0][3]), (0, 1), "{} {kind:?}", r.name);
        }
    }
}

/* ---- (4) a sub-rectangle at a non-zero offset ------------------------------ */

/// The store holds [`pattern`] in all four channels; every rectangle read
/// gives each pixel its own position's R (and G), and 0, 0, 1 for the absent
/// channels although the store holds other values there.
fn sub_rectangles_read(kind: Kind) {
    let _g = context();
    for r in &ROWS {
        let what = format!("{kind:?}");
        let f = fbo(r, kind);
        let s = clear(r, &what);
        expect_wide_target(r, &s, f.w, &what);
        fill_store(r, &s);
        let w = f.w;
        // (x, y, width, height): the whole level, an inner rectangle, one
        // pixel at the far corner, one row and one column off the origin
        let rects = [
            (0, 0, w, w),
            (w / 4 + 1, w / 4, w / 2, w / 2 - 1),
            (w - 1, w - 1, 1, 1),
            (1, w - 2, w - 1, 1),
            (w - 3, 1, 1, w - 1),
        ];
        for (x, y, rw, rh) in rects {
            let px = read(r, x, y, rw, rh, &what);
            for j in 0..rh {
                for i in 0..rw {
                    let (tx, ty) = ((x + i) as u32, (y + j) as u32);
                    let want = r.as_read([pattern(r, tx, ty, 0), pattern(r, tx, ty, 1), 0, 0]);
                    assert_eq!(
                        px[(j * rw + i) as usize],
                        want,
                        "{} {what}: texel ({tx}, {ty}) of the {rw}x{rh} read at ({x}, {y})",
                        r.name
                    );
                }
            }
        }
        // a read that passes the right and top edges: the pixels inside are
        // the texels', those outside are left as they were
        let px = read(r, w - 2, w - 1, 3, 2, &what);
        for i in 0..2 {
            let (tx, ty) = ((w - 2 + i) as u32, (w - 1) as u32);
            let want = r.as_read([pattern(r, tx, ty, 0), pattern(r, tx, ty, 1), 0, 0]);
            assert_eq!(px[i as usize], want, "{} {what}: texel ({tx}, {ty}) of the clipped read", r.name);
        }
        for n in [2, 3, 4, 5] {
            assert_eq!(px[n], [0xa5a5_a5a5; 4], "{} {what}: pixel {n} outside the level", r.name);
        }
    }
}

#[test]
fn texture_2d_sub_rectangle_reads_the_wide_stores_texels() {
    sub_rectangles_read(Kind::Texture2d);
}

#[test]
fn texture_2d_array_layer_sub_rectangle_reads_the_wide_stores_texels() {
    sub_rectangles_read(Kind::ArrayLayer);
}

#[test]
fn texture_2d_level_1_sub_rectangle_reads_the_wide_stores_texels() {
    sub_rectangles_read(Kind::Level1);
}

/* ---- (5) the same through an upload ---------------------------------------- */

/// Upload distinct texels with glTexSubImage2D / 3D in the format's own
/// layout, then read a rectangle at a non-zero offset: the upload's widening
/// into the store and the read's row stride and texel size must agree.
#[test]
fn an_uploaded_sub_rectangle_reads_the_right_texels() {
    let _g = context();
    for r in &ROWS {
        // TEXTURE_2D, layer 1 of an array, level 1 (4x4)
        for kind in KINDS {
            let f = fbo(r, kind);
            let w = f.w as usize;
            let level = if matches!(kind, Kind::Level1) { 1 } else { 0 };
            let tex = f.tex;
            let ch = r.channels as usize;
            // texel (x, y) = [10 + y * w + x, 20 + y * w + x]: fits R8 signed
            let val = |x: usize, y: usize, c: usize| if c == 0 { 10 } else { 20 } + (y * w + x) as u32;
            // the upload's type matches the format's width (ES 3.0 table 3.2)
            let bits = r.bits() as usize;
            let upload_ty = match (bits, r.signed) {
                (8, true) => GL_BYTE,
                (8, false) => GL_UNSIGNED_BYTE,
                (16, true) => GL_SHORT,
                (16, false) => GL_UNSIGNED_SHORT,
                (_, true) => GL_INT,
                (_, false) => GL_UNSIGNED_INT,
            };
            let mut src = vec![0u8; w * w * ch * bits / 8];
            for y in 0..w {
                for x in 0..w {
                    for c in 0..ch {
                        let o = ((y * w + x) * ch + c) * bits / 8;
                        src[o..o + bits / 8].copy_from_slice(&val(x, y, c).to_le_bytes()[..bits / 8]);
                    }
                }
            }
            // SAFETY: src holds w x w texels of ch values of `bits` bits.
            unsafe {
                let fmt = if ch == 1 { GL_RED_INTEGER } else { GL_RG_INTEGER };
                glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
                if matches!(kind, Kind::ArrayLayer) {
                    glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
                    glTexSubImage3D(
                        GL_TEXTURE_2D_ARRAY,
                        0,
                        0,
                        0,
                        1,
                        w as GLsizei,
                        w as GLsizei,
                        1,
                        fmt,
                        upload_ty,
                        src.as_ptr() as *const c_void,
                    );
                } else {
                    glBindTexture(GL_TEXTURE_2D, tex);
                    glTexSubImage2D(
                        GL_TEXTURE_2D,
                        level,
                        0,
                        0,
                        w as GLsizei,
                        w as GLsizei,
                        fmt,
                        upload_ty,
                        src.as_ptr() as *const c_void,
                    );
                }
            }
            assert_eq!(err(), GL_NO_ERROR, "{} {kind:?}: upload", r.name);
            let (rx, ry, rw, rh) = (w / 4, w / 2 + 1, w / 2, 2usize.min(w - (w / 2 + 1)));
            let mut px = vec![0xdead_beefu32; rw * rh * 4];
            // SAFETY: room for rw x rh pixels of four 32-bit values.
            unsafe {
                glReadPixels(
                    rx as GLint,
                    ry as GLint,
                    rw as GLsizei,
                    rh as GLsizei,
                    GL_RGBA_INTEGER,
                    r.read_type(),
                    px.as_mut_ptr() as *mut c_void,
                );
            }
            assert_eq!(err(), GL_NO_ERROR, "{} {kind:?}: read", r.name);
            for j in 0..rh {
                for i in 0..rw {
                    let want = [val(rx + i, ry + j, 0), if ch == 2 { val(rx + i, ry + j, 1) } else { 0 }, 0, 1];
                    assert_eq!(
                        &px[(j * rw + i) * 4..][..4],
                        want,
                        "{} {kind:?}: texel ({}, {})",
                        r.name,
                        rx + i,
                        ry + j
                    );
                }
            }
        }
    }
}
