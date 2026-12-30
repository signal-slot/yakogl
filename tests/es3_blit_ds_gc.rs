// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glBlitFramebuffer between depth/stencil renderbuffers through the GL API
//! over the GC7000UL (Vivante) host back end: the 16 `fbo.blit.depth_stencil`
//! shapes of dEQP-GLES3 (tests/es3_blit_ds_v3d.rs's shapes), item
//! gc-blit-ds-test.
//!
//! A single-sampled depth or stencil renderbuffer of the GC7000 is one owned
//! SUPER_TILED D24S8 resource (`vivante::owned`), so src/gl/blit.rs copies
//! every shape on the CPU through that storage: it untiles the planes the mask
//! names from the source and tiles them into the destination's rectangle,
//! leaving the other plane.
//!
//! Per shape, in a module of its own: `<shape>::reads_back_the_source`
//! checks what a working blit leaves (tests/es3_blit_ds.rs's model): no
//! error, each destination pixel takes the nearest source pixel in the
//! planes the mask names, the others keep what they held.
//!
//! The GPU draws nothing here (every kick is kept, none executed), so the
//! test puts the D24S8 words in both storages itself, as the pixel engine
//! would have: another depth and stencil at every source pixel, the clear's
//! in the destination. That the clear and the draws write that storage is
//! tests/gc_owned_rb_depth.rs's and the board's to show. The GC7000UL accepts
//! all 16 shapes at renderbuffer storage and framebuffer completeness.
//!
//! HOST-ONLY: API verdicts on the host back end, never pictures and not a
//! board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_blit_ds_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::yakogl_backend_vivante;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind as OwnedKind};

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every kick accepted ------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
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
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC || !p.allocs.contains_key(&k.stream_gpu) {
            return -22;
        }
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
/// 64x64 context; the lock serialises the tests.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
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
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_mrt4_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- the shapes -------------------------------------------------------------- */

/// The destination renderbuffer's clear: (depth, stencil).
const DST_CLEAR: (f32, i32) = (0.75, 0x11);

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// One `fbo.blit.depth_stencil.*` case: the renderbuffer format on both
/// sides, where it attaches, the blit mask, and whether the destination is
/// another size than the source (the `_scale` cases).
#[derive(Clone, Copy)]
struct Shape {
    format: GLenum,
    point: GLenum,
    mask: GLbitfield,
    scale: bool,
}

impl Shape {
    fn has_depth(&self) -> bool {
        self.format != GL_STENCIL_INDEX8
    }
    fn has_stencil(&self) -> bool {
        matches!(self.format, GL_DEPTH24_STENCIL8 | GL_DEPTH32F_STENCIL8 | GL_STENCIL_INDEX8)
    }
    /// 32x32 -> 20x40 when scaled (dEQP's non-integer factors).
    fn sizes(&self) -> ((i32, i32), (i32, i32)) {
        ((32, 32), if self.scale { (20, 40) } else { (32, 32) })
    }
}

const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;

/// A `w` x `h` renderbuffer of the shape's format at its attachment point of
/// a new framebuffer, checked complete and bound: (framebuffer, renderbuffer).
fn ds_fbo(s: &Shape, w: i32, h: i32) -> (GLuint, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, s.format, w, h);
        assert_eq!(glGetError(), GL_NO_ERROR, "storage 0x{:x}", s.format);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, s.point, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "0x{:x}", s.format);
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer of 0x{:x}", s.format);
    (fb, rb)
}

/// The owned layout of a `w` x `h` depth or stencil renderbuffer, and the
/// bytes of renderbuffer `rb`'s storage.
fn storage<'a>(rb: GLuint, w: i32, h: i32) -> (owned::Layout, &'a mut [u8]) {
    let l = owned::depth_layout(OwnedKind::Tex2D, w as u32, h as u32, 1, 1).expect("an owned depth layout");
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    let m = c.renderbuffer_object(slot).expect("a renderbuffer").mem;
    assert!(!m.cpu.is_null() && m.size >= l.bytes as usize, "the renderbuffer has owned storage");
    // SAFETY: the stand-in's allocation of `size` bytes, live for the case.
    (l, unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) })
}

/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of `w` x `h`
/// renderbuffer `rb`, untiled.
fn words(rb: GLuint, w: i32, h: i32) -> Vec<u32> {
    let (l, m) = storage(rb, w, h);
    let mut out = vec![0u8; (w * h * 4) as usize];
    owned::read_rect(&l, m, 0, 0, 0, 0, w as u32, h as u32, &mut out, w as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// Put `px` in `w` x `h` renderbuffer `rb` as the pixel engine would have.
fn put(rb: GLuint, w: i32, h: i32, px: &[u32]) {
    let (l, m) = storage(rb, w, h);
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    owned::write_rect(&l, m, 0, 0, 0, 0, w as u32, h as u32, &src, w as usize * 4);
}

struct Pair {
    src_fb: GLuint,
    src_rb: GLuint,
    dst_fb: GLuint,
    dst_rb: GLuint,
}

/// Source and destination, their storages filled (another word at every
/// source pixel, `DST_CLEAR` over the destination), bound as the blit's read
/// and draw framebuffers.
fn pair(s: &Shape) -> Pair {
    let ((sw, sh), (dw, dh)) = s.sizes();
    let (src_fb, src_rb) = ds_fbo(s, sw, sh);
    let (dst_fb, dst_rb) = ds_fbo(s, dw, dh);
    let src: Vec<u32> = (0..(sw * sh) as u32).map(|i| ((i * 16_001 + 5) << 8) | ((i * 7 + 0x5a) & 0xff)).collect();
    let clear = (((DST_CLEAR.0 * 16_777_215.0) as u32) << 8) | DST_CLEAR.1 as u32;
    put(src_rb, sw, sh, &src);
    put(dst_rb, dw, dh, &vec![clear; (dw * dh) as usize]);
    // SAFETY: plain GL calls on live names.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src_fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst_fb);
    }
    Pair { src_fb, src_rb, dst_fb, dst_rb }
}

fn blit(s: &Shape) {
    let ((sw, sh), (dw, dh)) = s.sizes();
    // SAFETY: plain GL calls.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, sw, sh, 0, 0, dw, dh, s.mask, GL_NEAREST);
    }
}

fn release(p: &Pair) {
    // SAFETY: names the test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(2, [p.src_fb, p.dst_fb].as_ptr());
        glDeleteRenderbuffers(2, [p.src_rb, p.dst_rb].as_ptr());
    }
}

/// The source pixel nearest-filtering gives destination pixel `o` of `d`
/// over `s` (ES 3.0.6 4.3.3, the whole source onto the whole destination).
fn src_of(o: i32, s: i32, d: i32) -> i32 {
    (((o as f64 + 0.5) * s as f64 / d as f64).floor() as i32).min(s - 1)
}

/// What a blit that works leaves: no error, each destination pixel takes the
/// nearest source pixel in the planes the mask names, the others keep what
/// they held.
fn check_readback(s: Shape) {
    on_gc7000(|| {
        let p = pair(&s);
        let ((sw, sh), (dw, dh)) = s.sizes();
        let src = words(p.src_rb, sw, sh);
        let before = words(p.dst_rb, dw, dh);
        blit(&s);
        assert_eq!(err(), GL_NO_ERROR, "the blit works");
        let mut bits = 0;
        if s.has_depth() && s.mask & DEPTH != 0 {
            bits |= 0xffff_ff00;
        }
        if s.has_stencil() && s.mask & STENCIL != 0 {
            bits |= 0xff;
        }
        for (i, (got, held)) in words(p.dst_rb, dw, dh).iter().zip(&before).enumerate() {
            let (x, y) = (i as i32 % dw, i as i32 / dw);
            let from = src[(src_of(y, sh, dh) * sw + src_of(x, sw, dw)) as usize];
            let want = (held & !bits) | (from & bits);
            assert_eq!(*got, want, "pixel ({x}, {y}): {got:08x}, want {want:08x}");
        }
        release(&p);
    });
}

macro_rules! shapes {
    ($($name:ident: $format:expr, $point:expr, $mask:expr, $scale:expr;)*) => {$(
        mod $name {
            use super::*;
            const S: Shape = Shape { format: $format, point: $point, mask: $mask, scale: $scale };
            #[test]
            fn reads_back_the_source() {
                check_readback(S);
            }
        }
    )*};
}

const D: GLenum = GL_DEPTH_ATTACHMENT;
const DS: GLenum = GL_DEPTH_STENCIL_ATTACHMENT;
const DS_MASK: GLbitfield = DEPTH | STENCIL;

shapes! {
    depth_component16_basic: GL_DEPTH_COMPONENT16, D, DEPTH, false;
    depth_component16_scale: GL_DEPTH_COMPONENT16, D, DEPTH, true;
    depth_component24_basic: GL_DEPTH_COMPONENT24, D, DEPTH, false;
    depth_component24_scale: GL_DEPTH_COMPONENT24, D, DEPTH, true;
    depth_component32f_basic: GL_DEPTH_COMPONENT32F, D, DEPTH, false;
    depth_component32f_scale: GL_DEPTH_COMPONENT32F, D, DEPTH, true;
    depth24_stencil8_basic: GL_DEPTH24_STENCIL8, DS, DS_MASK, false;
    depth24_stencil8_scale: GL_DEPTH24_STENCIL8, DS, DS_MASK, true;
    depth24_stencil8_depth_only: GL_DEPTH24_STENCIL8, DS, DEPTH, false;
    depth24_stencil8_stencil_only: GL_DEPTH24_STENCIL8, DS, STENCIL, false;
    depth32f_stencil8_basic: GL_DEPTH32F_STENCIL8, DS, DS_MASK, false;
    depth32f_stencil8_scale: GL_DEPTH32F_STENCIL8, DS, DS_MASK, true;
    depth32f_stencil8_depth_only: GL_DEPTH32F_STENCIL8, DS, DEPTH, false;
    depth32f_stencil8_stencil_only: GL_DEPTH32F_STENCIL8, DS, STENCIL, false;
    stencil_index8_basic: GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT, STENCIL, false;
    stencil_index8_scale: GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT, STENCIL, true;
}

/// The table's three depth/stencil entries, for the planes the back end keeps
/// itself (not a renderbuffer's owned storage), are set; `ds_write` is the
/// line gc-ds-write changed.
#[test]
fn the_table_has_ds_write() {
    assert!(yakogl_backend_vivante.ds_write.is_some(), "ds_write (src/vivante/backend.rs gc_ds_write)");
    assert!(yakogl_backend_vivante.stencil_resolve.is_some(), "stencil_resolve (src/vivante/backend.rs)");
    assert!(yakogl_backend_vivante.depth_resolve.is_some(), "depth_resolve stays");
}
