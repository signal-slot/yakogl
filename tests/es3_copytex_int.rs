// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glCopyTexImage2D, glCopyTexSubImage2D and glCopyTexSubImage3D from an
//! integer colour buffer (ES 3.0.6 3.8.5, tables 3.15 and 3.16; issue #24).
//!
//! The rules, over every pair of a colour-renderable integer format (the
//! buffer) and an integer format (the image): the copy is taken when both
//! have the same signedness, the buffer has every channel the image has and
//! those channels have the same size; anything else is
//! GL_INVALID_OPERATION and leaves the image as it was. So is an integer
//! buffer with a normalised or float image, and the reverse.
//!
//! The values: each format's whole range (its least and greatest value,
//! negative ones, ones past a byte), from a texture and from a renderbuffer,
//! into a 2D image, a 2D array layer and a 3D slice, with the texels around a
//! sub-image kept; a rectangle partly outside the framebuffer; a row longer
//! than the copy's chunk; the attachment glReadBuffer names.
//!
//! On the GC7000UL the real back end runs, so the images are in its tiled
//! storage (128-bit texels in two planes); on the V3D a stand-in does, with
//! the R and RG formats widened to four channels by the GL core. Every byte
//! here is moved by the CPU: nothing is drawn, no board is measured.
//!
//! Not on a Mali build: without a probed GPU it samples no integer class, so
//! the uploads themselves are refused there.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_copytex_int
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_copytex_int
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "gpu-mali"), not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend;
#[cfg(not(feature = "gpu-vivante"))]
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host ---------------------------------------------- */

static NEXT_GPU: AtomicU64 = AtomicU64::new(0x1000);
static FENCE: AtomicI64 = AtomicI64::new(0);

unsafe extern "C" fn m_gpu_alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
    let gpu = heap + NEXT_GPU.fetch_add((size as u64).next_multiple_of(4096), Ordering::Relaxed);
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu: p, gpu, phys: gpu, size, impl_: p } };
    0
}
unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: a live descriptor; a freed one is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_submit(_kick: *const c_void, _len: usize) -> i64 {
    FENCE.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCE.load(Ordering::Relaxed)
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
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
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

#[cfg(not(feature = "gpu-vivante"))]
unsafe extern "C" fn b_ok() -> i32 {
    0
}
#[cfg(not(feature = "gpu-vivante"))]
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
#[cfg(not(feature = "gpu-vivante"))]
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
    0
}

/// The V3D has no frame to draw here: a back end that does nothing.
#[cfg(not(feature = "gpu-vivante"))]
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-copytex-int".as_ptr() as *const core::ffi::c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_ok),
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
    // SAFETY: the tables are statics; the lock serialises the tests.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            #[cfg(feature = "gpu-vivante")]
            {
                backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
                assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
            }
            #[cfg(not(feature = "gpu-vivante"))]
            {
                backend::g_backend = &BACKEND;
            }
            assert!(!yakogl::gl::context::gl_context_create(16, 16).is_null());
        });
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/* ---- the formats -------------------------------------------------------- */

#[derive(Clone, Copy)]
struct Fmt {
    name: &'static str,
    internal: GLenum,
    comps: usize,
    /// Bits of a channel; 10 is RGB10_A2UI (its alpha has 2).
    bits: u32,
    signed: bool,
}

const fn f(name: &'static str, internal: GLenum, comps: usize, bits: u32, signed: bool) -> Fmt {
    Fmt { name, internal, comps, bits, signed }
}

/// Every integer format of ES 3.0 table 3.2; the three-channel ones are not
/// colour-renderable (table 3.13).
const FORMATS: [Fmt; 25] = [
    f("RGB10_A2UI", GL_RGB10_A2UI, 4, 10, false),
    f("R8UI", GL_R8UI, 1, 8, false),
    f("R8I", GL_R8I, 1, 8, true),
    f("R16UI", GL_R16UI, 1, 16, false),
    f("R16I", GL_R16I, 1, 16, true),
    f("R32UI", GL_R32UI, 1, 32, false),
    f("R32I", GL_R32I, 1, 32, true),
    f("RG8UI", GL_RG8UI, 2, 8, false),
    f("RG8I", GL_RG8I, 2, 8, true),
    f("RG16UI", GL_RG16UI, 2, 16, false),
    f("RG16I", GL_RG16I, 2, 16, true),
    f("RG32UI", GL_RG32UI, 2, 32, false),
    f("RG32I", GL_RG32I, 2, 32, true),
    f("RGB8UI", GL_RGB8UI, 3, 8, false),
    f("RGB8I", GL_RGB8I, 3, 8, true),
    f("RGB16UI", GL_RGB16UI, 3, 16, false),
    f("RGB16I", GL_RGB16I, 3, 16, true),
    f("RGB32UI", GL_RGB32UI, 3, 32, false),
    f("RGB32I", GL_RGB32I, 3, 32, true),
    f("RGBA8UI", GL_RGBA8UI, 4, 8, false),
    f("RGBA8I", GL_RGBA8I, 4, 8, true),
    f("RGBA16UI", GL_RGBA16UI, 4, 16, false),
    f("RGBA16I", GL_RGBA16I, 4, 16, true),
    f("RGBA32UI", GL_RGBA32UI, 4, 32, false),
    f("RGBA32I", GL_RGBA32I, 4, 32, true),
];

fn named(name: &str) -> Fmt {
    *FORMATS.iter().find(|f| f.name == name).expect("a format of the table")
}

/// A pixel as glReadPixels hands it out: 32-bit patterns, signed channels
/// sign-extended, absent ones 0, 0, 1.
type Px = [u32; 4];

impl Fmt {
    fn renderable(&self) -> bool {
        self.comps != 3
    }
    fn transfer(&self) -> (GLenum, GLenum) {
        let base = [GL_RED_INTEGER, GL_RG_INTEGER, GL_RGB_INTEGER, GL_RGBA_INTEGER][self.comps - 1];
        let type_ = match (self.bits, self.signed) {
            (10, _) => GL_UNSIGNED_INT_2_10_10_10_REV,
            (8, false) => GL_UNSIGNED_BYTE,
            (8, true) => GL_BYTE,
            (16, false) => GL_UNSIGNED_SHORT,
            (16, true) => GL_SHORT,
            (_, false) => GL_UNSIGNED_INT,
            (_, true) => GL_INT,
        };
        (base, type_)
    }
    /// Channel `ch` of pixel (x, y) of image `salt`: the format's greatest
    /// value at (0, 0), its least at (1, 0), values over its whole range
    /// elsewhere.
    fn channel(&self, salt: u32, x: u32, y: u32, ch: usize) -> u32 {
        let bits = if self.bits == 10 && ch == 3 { 2 } else { self.bits };
        let mask = u32::MAX >> (32 - bits);
        let least = if self.signed { 1 << (bits - 1) } else { 0 };
        let raw = match (x, y) {
            (0, 0) => least ^ mask,
            (1, 0) => least,
            _ => {
                let n = (x | y << 12 | salt << 20).wrapping_mul(4).wrapping_add(ch as u32 + 1);
                n.wrapping_mul(0x9e37_79b1) >> (32 - bits)
            }
        } & mask;
        if self.signed {
            ((raw << (32 - bits)) as i32 >> (32 - bits)) as u32
        } else {
            raw
        }
    }
    fn pixel(&self, salt: u32, x: u32, y: u32) -> Px {
        self.keep(core::array::from_fn(|ch| self.channel(salt, x, y, ch)))
    }
    /// `v` with the channels this format lacks at 0, 0, 1.
    fn keep(&self, v: Px) -> Px {
        core::array::from_fn(|ch| if ch < self.comps { v[ch] } else { u32::from(ch == 3) })
    }
    fn client(&self, v: &[Px]) -> Vec<u8> {
        v.iter()
            .flat_map(|p| {
                if self.bits == 10 {
                    return (p[0] | p[1] << 10 | p[2] << 20 | p[3] << 30).to_ne_bytes().to_vec();
                }
                p[..self.comps].iter().flat_map(|c| c.to_le_bytes()[..self.bits as usize / 8].to_vec()).collect()
            })
            .collect()
    }
    fn image(&self, salt: u32, w: u32, h: u32) -> Vec<Px> {
        (0..h).flat_map(|y| (0..w).map(move |x| self.pixel(salt, x, y))).collect()
    }
}

/// ES 3.0.6 3.8.5 for two sized integer formats.
fn allowed(src: Fmt, dst: Fmt) -> bool {
    src.signed == dst.signed && dst.comps <= src.comps && src.bits == dst.bits
}

/* ---- textures and framebuffers ------------------------------------------ */

/// Names made by a test, deleted when it is done with them.
#[derive(Default)]
struct Names {
    tex: Vec<GLuint>,
    fbs: Vec<GLuint>,
    rbs: Vec<GLuint>,
}

impl Drop for Names {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(self.fbs.len() as GLsizei, self.fbs.as_ptr());
            glDeleteTextures(self.tex.len() as GLsizei, self.tex.as_ptr());
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
        }
    }
}

/// Where a copy goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Api {
    Image2d,
    Sub2d,
    /// glCopyTexSubImage3D into layer 1 of a 2D array.
    SubArray,
    /// glCopyTexSubImage3D into slice 1 of a 3D texture.
    SubVolume,
}

const APIS: [Api; 4] = [Api::Image2d, Api::Sub2d, Api::SubArray, Api::SubVolume];

impl Api {
    fn target(self) -> GLenum {
        match self {
            Api::Image2d | Api::Sub2d => GL_TEXTURE_2D,
            Api::SubArray => GL_TEXTURE_2D_ARRAY,
            Api::SubVolume => GL_TEXTURE_3D,
        }
    }
}

impl Names {
    fn framebuffer(&mut self) -> GLuint {
        let mut fb = 0;
        // SAFETY: room for one name.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
        }
        self.fbs.push(fb);
        fb
    }

    /// A `w` x `h` texture of `api`'s target (two layers of it, both the same
    /// image), bound.
    fn texture(&mut self, api: Api, fmt: Fmt, px: &[Px], w: u32, h: u32) -> GLuint {
        let ((base, type_), mut t) = (fmt.transfer(), 0);
        let (wi, hi, internal, target) = (w as GLsizei, h as GLsizei, fmt.internal as GLint, api.target());
        let one = fmt.client(px);
        let two = [one.clone(), one].concat();
        // SAFETY: one name; `two` holds two images of w x h texels.
        unsafe {
            glGenTextures(1, &mut t);
            glBindTexture(target, t);
            if target == GL_TEXTURE_2D {
                glTexImage2D(target, 0, internal, wi, hi, 0, base, type_, two.as_ptr().cast());
            } else {
                glTexImage3D(target, 0, internal, wi, hi, 2, 0, base, type_, two.as_ptr().cast());
            }
        }
        self.tex.push(t);
        assert_eq!(err(), GL_NO_ERROR, "{}: the upload", fmt.name);
        t
    }

    /// A framebuffer, left bound, whose colour buffer is a `w` x `h` texture
    /// of `fmt` holding image `SRC`.
    fn source(&mut self, fmt: Fmt, w: u32, h: u32) -> GLuint {
        let t = self.texture(Api::Sub2d, fmt, &fmt.image(SRC, w, h), w, h);
        let fb = self.framebuffer();
        attach(Api::Sub2d, t);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}: the source", fmt.name);
        fb
    }

    /// The image the copy wrote: layer 1 of `t`, through a framebuffer.
    fn read(&mut self, api: Api, fmt: Fmt, t: GLuint, w: u32, h: u32) -> Vec<Px> {
        let mut out = vec![[0u32; 4]; (w * h) as usize];
        self.framebuffer();
        attach(api, t);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}: the destination", fmt.name);
        let type_ = if fmt.signed { GL_INT } else { GL_UNSIGNED_INT };
        // SAFETY: room for w x h pixels of four 32-bit values.
        unsafe { glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA_INTEGER, type_, out.as_mut_ptr().cast()) };
        assert_eq!(err(), GL_NO_ERROR, "{}: the read-back", fmt.name);
        out
    }
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

fn attach(api: Api, t: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        if api.target() == GL_TEXTURE_2D {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        } else {
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 0, 1);
        }
    }
}

/// Image numbers of [`Fmt::channel`]: the framebuffer's, and what the
/// destination held before.
const SRC: u32 = 1;
const OLD: u32 = 2;
/// The framebuffer, and the destination of a sub-image copy.
const W: u32 = 9;
const H: u32 = 7;

/// A copy's rectangle: framebuffer (x, y), destination (dx, dy), size.
#[derive(Clone, Copy)]
struct Rect {
    x: i32,
    y: i32,
    dx: u32,
    dy: u32,
    w: u32,
    h: u32,
}

const WHOLE: Rect = Rect { x: 0, y: 0, dx: 0, dy: 0, w: W, h: H };
const INNER: Rect = Rect { x: 0, y: 0, dx: 3, dy: 1, w: 5, h: 4 };

/// Copy `r` of the bound framebuffer into the bound texture; the GL error.
fn copy(api: Api, internal: GLenum, r: Rect) -> GLenum {
    let (x, y, dx, dy) = (r.x, r.y, r.dx as GLint, r.dy as GLint);
    let (w, h) = (r.w as GLsizei, r.h as GLsizei);
    // SAFETY: plain GL calls.
    unsafe {
        match api {
            Api::Image2d => glCopyTexImage2D(GL_TEXTURE_2D, 0, internal, x, y, w, h, 0),
            Api::Sub2d => glCopyTexSubImage2D(GL_TEXTURE_2D, 0, dx, dy, x, y, w, h),
            _ => glCopyTexSubImage3D(api.target(), 0, dx, dy, 1, x, y, w, h),
        }
    }
    err()
}

/// What a `W` x `H` `dst` image of `OLD` holds after `r` of the `src`
/// framebuffer (`W` x `H`, image `SRC`) was copied into it. Pixels outside
/// the framebuffer are undefined in GL; this library writes zeros there.
fn expected(src: Fmt, dst: Fmt, r: Rect) -> Vec<Px> {
    let mut px = dst.image(OLD, W, H);
    for j in 0..r.h {
        for i in 0..r.w {
            let (x, y) = (r.x + i as i32, r.y + j as i32);
            let inside = (0..W as i32).contains(&x) && (0..H as i32).contains(&y);
            let v = if inside { src.pixel(SRC, x as u32, y as u32) } else { [0; 4] };
            px[((r.dy + j) * W + r.dx + i) as usize] = dst.keep(v);
        }
    }
    px
}

/// Copy `r` from the bound `src` framebuffer into a fresh `dst` texture and
/// check every texel of it. glCopyTexImage2D takes a whole-image `r`.
fn check_copy(n: &mut Names, src: Fmt, dst: Fmt, api: Api, r: Rect) {
    let what = format!("{} -> {} by {api:?}", src.name, dst.name);
    let t = n.texture(api, dst, &dst.image(OLD, W, H), W, H);
    assert_eq!(copy(api, dst.internal, r), GL_NO_ERROR, "{what}");
    compare(&n.read(api, dst, t, W, H), &expected(src, dst, r), &what);
}

fn compare(got: &[Px], want: &[Px], what: &str) {
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert_eq!(g, w, "{what}: pixel {i}");
    }
}

/* ---- the values --------------------------------------------------------- */

/// Every format the copy takes, from a texture, by every call.
#[test]
fn every_allowed_copy_keeps_every_value() {
    let _g = context();
    for src in FORMATS.iter().filter(|s| s.renderable()) {
        for dst in FORMATS.iter().filter(|d| d.renderable() && allowed(*src, **d)) {
            for api in APIS {
                let mut n = Names::default();
                n.source(*src, W, H);
                check_copy(&mut n, *src, *dst, api, if api == Api::Image2d { WHOLE } else { INNER });
            }
        }
    }
}

/// From a renderbuffer (filled from a texture by a blit).
#[test]
fn a_renderbuffer_is_copied_as_a_texture_is() {
    let _g = context();
    for src in FORMATS.iter().filter(|s| s.renderable()) {
        let mut n = Names::default();
        let from = n.source(*src, W, H);
        let fb = n.framebuffer();
        let (mut rb, wi, hi) = (0, W as GLint, H as GLint);
        // SAFETY: one name; plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            n.rbs.push(rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, src.internal, wi, hi);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            glBindFramebuffer(GL_READ_FRAMEBUFFER, from);
            glBlitFramebuffer(0, 0, wi, hi, 0, 0, wi, hi, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
        }
        assert_eq!(err(), GL_NO_ERROR, "{}: the renderbuffer", src.name);
        check_copy(&mut n, *src, *src, Api::Image2d, WHOLE);
        // SAFETY: plain GL call.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
        check_copy(&mut n, *src, *src, Api::Sub2d, INNER);
    }
}

/// A rectangle that leaves the framebuffer on each side: what lies inside is
/// copied to its own place.
#[test]
fn a_rectangle_partly_outside_the_framebuffer_copies_its_inside() {
    let _g = context();
    for name in ["R8I", "R8UI", "RGB10_A2UI", "RG16I", "RGBA16UI", "R32UI", "RG32I", "RGBA32I"] {
        let fmt = named(name);
        for (x, y) in [(-2, -3), (5, 4), (-3, 2), (2, -1)] {
            for api in APIS {
                let mut n = Names::default();
                n.source(fmt, W, H);
                check_copy(&mut n, fmt, fmt, api, Rect { x, y, ..WHOLE });
            }
        }
    }
}

/// A row of more pixels than the copy moves at a time.
#[test]
fn a_long_row_is_copied_whole() {
    let _g = context();
    for name in ["R16I", "RGBA8UI", "RGBA32I"] {
        let (fmt, w, h) = (named(name), 1100, 2);
        let mut n = Names::default();
        n.source(fmt, w, h);
        let t = n.texture(Api::Image2d, fmt, &fmt.image(OLD, w, h), w, h);
        assert_eq!(copy(Api::Image2d, fmt.internal, Rect { w, h, ..WHOLE }), GL_NO_ERROR, "{name}");
        compare(&n.read(Api::Image2d, fmt, t, w, h), &fmt.image(SRC, w, h), name);
    }
}

/// The attachment glReadBuffer names is the source, of its own format.
#[test]
fn the_read_buffer_attachment_is_the_source() {
    let _g = context();
    let (first, second) = (named("RGBA8UI"), named("RGBA16I"));
    let mut n = Names::default();
    let t1 = n.texture(Api::Sub2d, second, &second.image(SRC, W, H), W, H);
    let fb = n.source(first, W, H);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0);
        glReadBuffer(GL_COLOR_ATTACHMENT1);
    }
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    check_copy(&mut n, second, second, Api::Sub2d, INNER);
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
    n.texture(Api::Sub2d, first, &first.image(OLD, W, H), W, H);
    assert_eq!(copy(Api::Sub2d, first.internal, INNER), GL_INVALID_OPERATION, "attachment 0's format");
}

/* ---- the rules ---------------------------------------------------------- */

/// Every pair of formats by every call: taken or GL_INVALID_OPERATION as
/// 3.8.5 says, and a refused copy changes nothing.
#[test]
fn signedness_channels_and_sizes_decide() {
    let _g = context();
    let (mut taken, mut refused) = (0, 0);
    for src in FORMATS.iter().filter(|s| s.renderable()) {
        for dst in FORMATS {
            for api in APIS {
                let what = format!("{} -> {} by {api:?}", src.name, dst.name);
                let mut n = Names::default();
                n.source(*src, W, H);
                let t = n.texture(api, dst, &dst.image(OLD, W, H), W, H);
                let e = copy(api, dst.internal, if api == Api::Image2d { WHOLE } else { INNER });
                if allowed(*src, dst) {
                    assert_eq!(e, GL_NO_ERROR, "{what}");
                    taken += 1;
                    continue;
                }
                assert_eq!(e, GL_INVALID_OPERATION, "{what}");
                refused += 1;
                if dst.renderable() {
                    compare(&n.read(api, dst, t, W, H), &dst.image(OLD, W, H), &what);
                }
            }
        }
    }
    assert!(taken > 0 && refused > 0);
}

/// The three-channel formats are no framebuffer's, so their texels are read
/// out of the texture's memory: a 4x4 image is its first 16 texels both in
/// rows and in a 4x4 tile. Held as four channels, the fourth is 1.
#[test]
fn a_three_channel_image_drops_alpha() {
    let _g = context();
    for (src, dst) in [("RGBA8UI", "RGB8UI"), ("RGBA8I", "RGB8I"), ("RGBA16UI", "RGB16UI"), ("RGBA16I", "RGB16I")] {
        let (src, dst) = (named(src), named(dst));
        let mut n = Names::default();
        n.source(src, 4, 4);
        let t = n.texture(Api::Sub2d, dst, &dst.image(OLD, 4, 4), 4, 4);
        let r = Rect { w: 4, h: 4, ..WHOLE };
        assert_eq!(copy(Api::Sub2d, dst.internal, r), GL_NO_ERROR, "{}", dst.name);
        let c = yakogl::gl::context::current().expect("a current context");
        let slot = yakogl::gl::names::slot_of(c, yakogl::gl::names::Kind::Texture, t).expect("a texture name");
        let mem = c.objs_ref().textures[slot as usize].mem;
        let four = Fmt { comps: 4, ..dst };
        let want: Vec<Px> = (0..16).map(|i| dst.keep(src.pixel(SRC, i % 4, i / 4))).collect();
        let want = four.client(&want);
        // SAFETY: the allocation holds the image's 16 texels.
        let got = unsafe { core::slice::from_raw_parts(mem.cpu as *const u8, want.len()) };
        assert_eq!(got, want, "{}", dst.name);
    }
}

/// An integer buffer into an image that is not integer, and the reverse.
#[test]
fn integer_and_other_formats_do_not_mix() {
    let _g = context();
    let other = [
        ("RGBA8", GL_RGBA8),
        ("RGB8", GL_RGB8),
        ("R8", GL_R8),
        ("SRGB8_ALPHA8", GL_SRGB8_ALPHA8),
        ("RGB10_A2", GL_RGB10_A2),
        ("RGBA8_SNORM", GL_RGBA8_SNORM),
        ("RGBA16F", GL_RGBA16F),
        ("R32F", GL_R32F),
    ];
    for src in FORMATS.iter().filter(|s| s.renderable()) {
        let mut n = Names::default();
        n.source(*src, W, H);
        for (name, internal) in other {
            for (target, api) in [(GL_TEXTURE_2D, Api::Sub2d), (GL_TEXTURE_2D_ARRAY, Api::SubArray)] {
                let mut t = 0;
                // SAFETY: one name; plain GL calls.
                unsafe {
                    glGenTextures(1, &mut t);
                    n.tex.push(t);
                    glBindTexture(target, t);
                    if target == GL_TEXTURE_2D {
                        glTexStorage2D(target, 1, internal, W as GLsizei, H as GLsizei);
                    } else {
                        glTexStorage3D(target, 1, internal, W as GLsizei, H as GLsizei, 2);
                    }
                }
                assert_eq!(err(), GL_NO_ERROR, "{name}: the storage");
                assert_eq!(copy(api, internal, INNER), GL_INVALID_OPERATION, "{} -> {name} by {api:?}", src.name);
            }
            // SAFETY: plain GL call.
            unsafe { glBindTexture(GL_TEXTURE_2D, 0) };
            assert_eq!(copy(Api::Image2d, internal, WHOLE), GL_INVALID_OPERATION, "{} -> {name}", src.name);
        }
        for internal in [GL_RGBA, GL_RGB, GL_LUMINANCE, GL_ALPHA] {
            assert_eq!(copy(Api::Image2d, internal, WHOLE), GL_INVALID_OPERATION, "{} -> 0x{internal:x}", src.name);
        }
    }

    let mut n = Names::default();
    let fb = n.framebuffer();
    let (mut t, px) = (0, vec![0x40u8; (W * H * 4) as usize]);
    // SAFETY: one name; `px` holds the image.
    unsafe {
        glGenTextures(1, &mut t);
        n.tex.push(t);
        glBindTexture(GL_TEXTURE_2D, t);
        let (w, h) = (W as GLsizei, H as GLsizei);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
    }
    attach(Api::Sub2d, t);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    for dst in FORMATS {
        for api in APIS {
            let t = n.texture(api, dst, &dst.image(OLD, W, H), W, H);
            let r = if api == Api::Image2d { WHOLE } else { INNER };
            assert_eq!(copy(api, dst.internal, r), GL_INVALID_OPERATION, "RGBA8 -> {} by {api:?}", dst.name);
            if dst.renderable() {
                compare(&n.read(api, dst, t, W, H), &dst.image(OLD, W, H), dst.name);
                // SAFETY: plain GL call.
                unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
            }
        }
    }
}

/// A framebuffer without an image has no format to compare: the error is
/// its incompleteness.
#[test]
fn an_incomplete_framebuffer_is_named_first() {
    let _g = context();
    let mut n = Names::default();
    let fmt = named("RGBA16I");
    n.framebuffer();
    for api in APIS {
        n.texture(api, fmt, &fmt.image(OLD, W, H), W, H);
        let r = if api == Api::Image2d { WHOLE } else { INNER };
        assert_eq!(copy(api, fmt.internal, r), GL_INVALID_FRAMEBUFFER_OPERATION, "{api:?}");
    }
}
