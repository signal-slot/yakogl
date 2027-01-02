// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (Vivante; host only), issue #24: glReadPixels of tiled storage
//! whose texels are already the application's pixels reads them with one
//! `read_texels` call, straight into the application's rows at the pack
//! stride. A read that converts them (here: a missing alpha channel, red and
//! blue swapped, an integer format widened) takes a block of rows a call.
//!
//! The calls are counted at the OSAL: the hook invalidates the range of the
//! storage it reads once a call (once a plane for 128-bit texels), and
//! nothing else in a glReadPixels of tiled storage does. The bytes are
//! checked over the whole of the application's buffer, so a pixel outside
//! the framebuffer, a skipped one or a row's padding that was written fails.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_readpixels_one_call
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};

/* ---- the stand-in OSAL --------------------------------------------------- */

/// Serialises the tests: the OSAL and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());
static BUMP: AtomicUsize = AtomicUsize::new(0);
static FENCE: AtomicUsize = AtomicUsize::new(0);
static DONE: AtomicUsize = AtomicUsize::new(0);
/// The CPU addresses of the storage being read, and the invalidates in it.
static FROM: AtomicUsize = AtomicUsize::new(0);
static TO: AtomicUsize = AtomicUsize::new(0);
static INVALIDATES: AtomicUsize = AtomicUsize::new(0);

/// Memory is never given back: a static of the library that still names a
/// block must find memory.
unsafe extern "C" fn p_gpu_alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 28 {
        return -12;
    }
    let mem = Vec::leak(vec![0u64; size.div_ceil(8)]).as_mut_ptr() as *mut c_void;
    /* one bump over every heap: no two blocks share an address */
    let gpu = heap + 0x1000 + BUMP.fetch_add(size.next_multiple_of(4096), Relaxed) as u64;
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu: mem, gpu, phys: gpu, size, impl_: mem } };
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; a freed one is cleared.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_invd(cpu: *mut c_void, _n: usize) {
    if (FROM.load(Relaxed)..TO.load(Relaxed)).contains(&(cpu as usize)) {
        INVALIDATES.fetch_add(1, Relaxed);
    }
}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    FENCE.fetch_add(1, Relaxed) as i64 + 1
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    DONE.fetch_max(fence as usize, Relaxed);
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    DONE.load(Relaxed) as i64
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
    cache_invd: Some(p_invd),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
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

/// `case` on a fresh back end with a context current.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        yakogl::gl::context::gl_context_create(64, 64)
    };
    assert!(!ctx.is_null(), "a context");
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    gc_shutdown();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- the texture and its pixels ------------------------------------------- */

/// Wider than the block a converted read takes at a time.
const W: GLint = 80;
const H: GLint = 20;
const UNTOUCHED: u8 = 0xee;

#[derive(Clone, Copy)]
struct Kind {
    internal: GLenum,
    upload: (GLenum, GLenum),
    read: (GLenum, GLenum),
    /// Bytes of a pixel read.
    bpp: usize,
    /// The planes of a texel: a call invalidates once a plane.
    planes: usize,
    /// The texel uploaded at (x, y), and the pixel read back there.
    texel: fn(GLint, GLint) -> Vec<u8>,
    pixel: fn(GLint, GLint) -> Vec<u8>,
}

fn rgba8(x: GLint, y: GLint) -> Vec<u8> {
    vec![x as u8, y as u8 + 100, (x * 3 + y) as u8, (x + y * 5) as u8]
}

fn words(w: [u32; 4]) -> Vec<u8> {
    w.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

fn rgba32ui(x: GLint, y: GLint) -> Vec<u8> {
    words([x as u32, y as u32, 100_000 + (y * W + x) as u32, u32::MAX - x as u32])
}

fn rgb10a2(x: GLint, y: GLint) -> Vec<u8> {
    (x as u32 | (y as u32) << 10 | ((x + y) as u32) << 20 | (x as u32 & 3) << 30).to_ne_bytes().to_vec()
}

const BYTES: (GLenum, GLenum) = (GL_RGBA, GL_UNSIGNED_BYTE);

const RGBA8: Kind =
    Kind { internal: GL_RGBA8, upload: BYTES, read: BYTES, bpp: 4, planes: 1, texel: rgba8, pixel: rgba8 };

/// The alpha its format lacks is filled in.
const RGB8: Kind = Kind {
    internal: GL_RGB8,
    upload: (GL_RGB, GL_UNSIGNED_BYTE),
    texel: |x, y| rgba8(x, y)[..3].to_vec(),
    pixel: |x, y| [&rgba8(x, y)[..3], &[255]].concat(),
    ..RGBA8
};

/// Four bytes a texel, widened to sixteen a pixel.
const RGBA8UI: Kind = Kind {
    internal: GL_RGBA8UI,
    upload: (GL_RGBA_INTEGER, GL_UNSIGNED_BYTE),
    read: (GL_RGBA_INTEGER, GL_UNSIGNED_INT),
    bpp: 16,
    pixel: |x, y| {
        let t = rgba8(x, y);
        words([0, 1, 2, 3].map(|i| u32::from(t[i])))
    },
    ..RGBA8
};

const RGBA32UI: Kind = Kind {
    internal: GL_RGBA32UI,
    upload: (GL_RGBA_INTEGER, GL_UNSIGNED_INT),
    read: (GL_RGBA_INTEGER, GL_UNSIGNED_INT),
    bpp: 16,
    planes: 2,
    texel: rgba32ui,
    pixel: rgba32ui,
};

const RGB10_A2: Kind = Kind {
    internal: GL_RGB10_A2,
    upload: (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV),
    read: (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV),
    texel: rgb10a2,
    pixel: rgb10a2,
    ..RGBA8
};

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// A `W` x `H` texture of `k`, uploaded, attached to the bound framebuffer,
/// its storage the one whose invalidates are counted.
fn attached(k: &Kind) {
    let texels: Vec<u8> = (0..H).flat_map(|y| (0..W).flat_map(move |x| (k.texel)(x, y))).collect();
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls; the texels outlive the upload.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, k.internal, W, H);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, W, H, k.upload.0, k.upload.1, texels.as_ptr().cast());
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("the texture");
    let c = yakogl::gl::context::current().expect("the context");
    let m = &c.objs_ref().textures[tex as usize].mem;
    assert!(!m.cpu.is_null());
    FROM.store(m.cpu as usize, Relaxed);
    TO.store(m.cpu as usize + m.size, Relaxed);
}

/* ---- the reads ------------------------------------------------------------ */

#[derive(Clone, Copy, Debug)]
struct Pack {
    alignment: GLint,
    row_length: GLint,
    skip_rows: GLint,
    skip_pixels: GLint,
}

const TIGHT: Pack = Pack { alignment: 4, row_length: 0, skip_rows: 0, skip_pixels: 0 };

/// x, y, width, height.
type Rect = (GLint, GLint, GLsizei, GLsizei);

/// The whole image; a rectangle partly outside on each side; one inside with
/// an odd width.
const WHOLE: Rect = (0, 0, W, H);
const AROUND: Rect = (-3, -2, W + 7, H + 5);
const ODD: Rect = (5, 3, 13, 11);

/// What glReadPixels of `r` leaves in a buffer of `UNTOUCHED` bytes of `len`
/// under `p`, the first byte of the read `offset` bytes in: rows written one
/// after another, pixels outside the image not at all (ES 3.0 4.3.2).
fn expected(k: &Kind, p: Pack, r: Rect, offset: usize, len: usize) -> Vec<u8> {
    let (x, y, w, h) = r;
    let row = if p.row_length > 0 { p.row_length } else { w } as usize * k.bpp;
    let stride = row.next_multiple_of(p.alignment as usize);
    let first = offset + p.skip_rows as usize * stride + p.skip_pixels as usize * k.bpp;
    let mut out = vec![UNTOUCHED; len];
    for j in 0..h {
        for i in 0..w {
            if (0..W).contains(&(x + i)) && (0..H).contains(&(y + j)) {
                let at = first + j as usize * stride + i as usize * k.bpp;
                out[at..at + k.bpp].copy_from_slice(&(k.pixel)(x + i, y + j));
            }
        }
    }
    out
}

fn set_pack(p: Pack) {
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_PACK_ALIGNMENT, p.alignment);
        glPixelStorei(GL_PACK_ROW_LENGTH, p.row_length);
        glPixelStorei(GL_PACK_SKIP_ROWS, p.skip_rows);
        glPixelStorei(GL_PACK_SKIP_PIXELS, p.skip_pixels);
    }
    no_error("the pack state");
}

/// Room for every read of this file.
const LEN: usize = 128 * 48 * 16;

/// Read `r` of the attached texture under `p`, check every byte of the
/// buffer, and return the `read_texels` calls it took.
fn read(k: &Kind, p: Pack, r: Rect) -> usize {
    set_pack(p);
    let mut out = vec![UNTOUCHED; LEN];
    let before = INVALIDATES.load(Relaxed);
    // SAFETY: `out` holds the rows the pack state lays out (`expected`).
    unsafe { glReadPixels(r.0, r.1, r.2, r.3, k.read.0, k.read.1, out.as_mut_ptr().cast()) };
    no_error("glReadPixels");
    let moved = INVALIDATES.load(Relaxed) - before;
    let want = expected(k, p, r, 0, LEN);
    let wrong = out.iter().zip(&want).position(|(a, b)| a != b);
    assert_eq!(wrong, None, "{p:?} {r:?}: the first wrong byte");
    assert_eq!(moved % k.planes, 0);
    moved / k.planes
}

/// Each pack parameter alone, then together.
const PACKS: [Pack; 8] = [
    TIGHT,
    Pack { alignment: 1, ..TIGHT },
    Pack { alignment: 2, ..TIGHT },
    Pack { alignment: 8, ..TIGHT },
    Pack { row_length: 101, ..TIGHT },
    Pack { skip_rows: 3, ..TIGHT },
    Pack { skip_pixels: 5, ..TIGHT },
    Pack { alignment: 8, row_length: 97, skip_rows: 2, skip_pixels: 7 },
];

/* ---- the tests ------------------------------------------------------------ */

#[test]
fn an_unconverted_read_is_one_call() {
    for k in [RGBA8, RGBA32UI, RGB10_A2] {
        on_gc7000(|| {
            attached(&k);
            for p in PACKS {
                for r in [WHOLE, AROUND, ODD] {
                    assert_eq!(read(&k, p, r), 1, "0x{:x} {p:?} {r:?}", k.internal);
                }
            }
            /* nothing of the framebuffer: nothing to read */
            for r in [(W, 0, 4, 4), (0, H, 4, 4), (-4, 0, 4, 4), (0, -4, 4, 4)] {
                assert_eq!(read(&k, TIGHT, r), 0, "0x{:x} {r:?}", k.internal);
            }
        });
    }
}

/// A converted read's blocks are up to 64 columns of as many rows as fit in
/// 1 KiB: 4 rows of 64 four-byte texels, 19 of 13.
#[test]
fn a_converted_read_takes_blocks_of_rows() {
    for k in [RGB8, RGBA8UI] {
        on_gc7000(|| {
            attached(&k);
            for p in PACKS {
                /* 80 columns are two blocks wide, 20 rows five blocks high */
                for r in [WHOLE, AROUND] {
                    assert_eq!(read(&k, p, r), 10, "0x{:x} {p:?} {r:?}", k.internal);
                }
                assert_eq!(read(&k, p, ODD), 1, "0x{:x} {p:?}", k.internal);
                assert_eq!(read(&k, p, (0, 0, 13, H)), 2, "0x{:x} {p:?}", k.internal);
            }
        });
    }
}

/// A draw leaves an RGBA8 texture in the pixel engine's B,G,R,A order, which
/// the read swaps back. (The stand-in GPU draws nothing: the texels stay.)
#[test]
fn a_rendered_texture_is_swapped_back_in_blocks() {
    on_gc7000(|| {
        attached(&RGBA8);
        /* the kick is waited for before the count starts: the back end's
         * wait invalidates the target, which is not a read's doing */
        // SAFETY: plain GL calls.
        unsafe {
            glClear(GL_COLOR_BUFFER_BIT);
            glFinish();
        }
        no_error("glClear");
        for p in PACKS {
            assert_eq!(read(&RGBA8, p, AROUND), 10, "{p:?}");
        }
    });
}

/// GL_PACK_ROW_LENGTH below the width lays rows over one another; each is
/// written after the one before it.
#[test]
fn overlapping_rows_are_written_in_order() {
    for k in [RGBA8, RGB8] {
        on_gc7000(|| {
            attached(&k);
            let p = Pack { row_length: 7, ..TIGHT };
            /* a call a row of each of the two column blocks, or of the span */
            for r in [WHOLE, AROUND] {
                assert_eq!(read(&k, p, r), 40, "0x{:x} {r:?}", k.internal);
            }
        });
    }
}

#[test]
fn a_pixel_pack_buffer_takes_the_same_bytes() {
    for (k, calls) in [(RGBA8, 1), (RGB8, 10)] {
        on_gc7000(|| {
            attached(&k);
            let p = PACKS[7];
            set_pack(p);
            let offset = 24;
            let fill = vec![UNTOUCHED; LEN];
            let mut buf = 0;
            let before = INVALIDATES.load(Relaxed);
            // SAFETY: plain GL calls; the buffer holds `LEN` bytes, which the
            // read stays inside (`expected`).
            let got = unsafe {
                glGenBuffers(1, &mut buf);
                glBindBuffer(GL_PIXEL_PACK_BUFFER, buf);
                glBufferData(GL_PIXEL_PACK_BUFFER, LEN as GLsizeiptr, fill.as_ptr().cast(), GL_STREAM_READ);
                let (x, y, w, h) = AROUND;
                glReadPixels(x, y, w, h, k.read.0, k.read.1, offset as *mut c_void);
                no_error("glReadPixels");
                let map = glMapBufferRange(GL_PIXEL_PACK_BUFFER, 0, LEN as GLsizeiptr, GL_MAP_READ_BIT);
                assert!(!map.is_null());
                let got = core::slice::from_raw_parts(map as *const u8, LEN).to_vec();
                glUnmapBuffer(GL_PIXEL_PACK_BUFFER);
                got
            };
            assert_eq!(INVALIDATES.load(Relaxed) - before, calls, "0x{:x}", k.internal);
            let want = expected(&k, p, AROUND, offset, LEN);
            assert_eq!(got.iter().zip(&want).position(|(a, b)| a != b), None, "0x{:x}", k.internal);
        });
    }
}
