// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (Vivante; host only), issue #24: an upload into tiled storage
//! whose texels are already the storage's makes one `write_texels` call a
//! layer, from the application's rows at the unpack stride. An upload that
//! converts them (here: a missing alpha channel, floats to halves, red and
//! blue swapped) takes blocks one row of 4x4 tiles high.
//!
//! The calls are counted at the OSAL: the hook flushes the range of the
//! storage it wrote once a call (once a plane for 128-bit texels), and
//! nothing else in an upload into settled storage does. Every texel of every
//! layer is then read back as stored (`read_texels`), so a wrong stride, a
//! skip left out or a texel written outside the rectangle fails.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_upload_one_call
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use yakogl::backend::{read_texels, GlesTextureBind, TexelRect, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY};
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
/// The CPU addresses of the storage being written, and the flushes in it.
static FROM: AtomicUsize = AtomicUsize::new(0);
static TO: AtomicUsize = AtomicUsize::new(0);
static FLUSHES: AtomicUsize = AtomicUsize::new(0);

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

unsafe extern "C" fn p_flush(cpu: *mut c_void, _n: usize) {
    if (FROM.load(Relaxed)..TO.load(Relaxed)).contains(&(cpu as usize)) {
        FLUSHES.fetch_add(1, Relaxed);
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
    cache_flush: Some(p_flush),
    cache_invd: Some(p_cache),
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

/* ---- the texture and its texels ------------------------------------------- */

/// Wider than a block of a converted upload, and not a whole number of them.
const W: usize = 80;
const H: usize = 20;
const LAYERS: usize = 3;

#[derive(Clone, Copy)]
struct Kind {
    internal: GLenum,
    upload: (GLenum, GLenum),
    /// The planes of a texel: a call flushes once a plane.
    planes: usize,
    /// Texel `i` as the application gives it and as the storage holds it.
    given: fn(u32) -> Vec<u8>,
    stored: fn(u32) -> Vec<u8>,
}

fn rgba8(i: u32) -> Vec<u8> {
    vec![i as u8, (i >> 8) as u8 + 100, (i * 3) as u8, (i * 7 + 1) as u8]
}

fn bgra8(i: u32) -> Vec<u8> {
    let t = rgba8(i);
    vec![t[2], t[1], t[0], t[3]]
}

/// Any 16 bits, so infinities, subnormals and NaNs with a payload too.
fn halves(i: u32) -> Vec<u8> {
    [i * 13, 0x7c00 + i, 0xfc00 + i % 0x400, i].iter().flat_map(|v| (*v as u16).to_ne_bytes()).collect()
}

fn floats(i: u32) -> Vec<u8> {
    [i * 0x1_0001, 0x7f80_0000 + i, 0xff80_0000 + i, i].iter().flat_map(|v| v.to_ne_bytes()).collect()
}

const RGBA8: Kind =
    Kind { internal: GL_RGBA8, upload: (GL_RGBA, GL_UNSIGNED_BYTE), planes: 1, given: rgba8, stored: rgba8 };
const RGBA16F: Kind =
    Kind { internal: GL_RGBA16F, upload: (GL_RGBA, GL_HALF_FLOAT), planes: 1, given: halves, stored: halves };
const RGBA32F: Kind =
    Kind { internal: GL_RGBA32F, upload: (GL_RGBA, GL_FLOAT), planes: 2, given: floats, stored: floats };
const RGBA8UI: Kind = Kind { internal: GL_RGBA8UI, upload: (GL_RGBA_INTEGER, GL_UNSIGNED_BYTE), ..RGBA8 };
const R32F: Kind = Kind {
    internal: GL_R32F,
    upload: (GL_RED, GL_FLOAT),
    given: |i| floats(i)[4..8].to_vec(),
    stored: |i| floats(i)[4..8].to_vec(),
    ..RGBA8
};
/// One byte a texel (an R8 texture is stored as RGBA8 here).
const LUMINANCE: Kind = Kind {
    internal: GL_LUMINANCE,
    upload: (GL_LUMINANCE, GL_UNSIGNED_BYTE),
    given: |i| vec![i as u8],
    stored: |i| vec![i as u8],
    ..RGBA8
};
const RGB10_A2: Kind = Kind { internal: GL_RGB10_A2, upload: (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV), ..RGBA8 };

/// The alpha its format lacks is filled in.
const RGB8: Kind = Kind {
    internal: GL_RGB8,
    upload: (GL_RGB, GL_UNSIGNED_BYTE),
    given: |i| rgba8(i)[..3].to_vec(),
    stored: |i| [&rgba8(i)[..3], &[255]].concat(),
    ..RGBA8
};

/// Whole numbers up to 1024, exact in both forms: 2^e * (1 + m / 1024).
const RGBA16F_FROM_FLOAT: Kind = Kind {
    upload: (GL_RGBA, GL_FLOAT),
    given: |i| [i % 1024 + 1, 1, 2, i / 1024 + 1].iter().flat_map(|v| (*v as f32).to_ne_bytes()).collect(),
    stored: |i| {
        [i % 1024 + 1, 1, 2, i / 1024 + 1]
            .iter()
            .flat_map(|v| {
                let e = v.ilog2();
                (((e + 15) << 10 | (v << (10 - e) & 0x3ff)) as u16).to_ne_bytes()
            })
            .collect()
    },
    ..RGBA16F
};

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// The bound texture `tex`, whose flushes are counted from now on.
fn counted(tex: GLuint, type_: u8) -> GlesTextureBind {
    let c = yakogl::gl::context::current().expect("the context");
    let t = &c.objs_ref().textures[tex as usize];
    assert!(!t.mem.cpu.is_null());
    FROM.store(t.mem.cpu as usize, Relaxed);
    TO.store(t.mem.cpu as usize + t.mem.size, Relaxed);
    GlesTextureBind {
        format: t.texfmt,
        type_,
        layers: t.layers.max(1),
        base_gpu: t.mem.gpu,
        cpu: t.mem.cpu as *const c_void,
        width: t.width,
        height: t.height,
        bytes: t.mem.size as u32,
        mip_levels: 1,
        owned: 1,
        ..GlesTextureBind::ZERO
    }
}

/// A `W` x `H` array of `LAYERS` layers of `k`, its texels zero.
fn array(k: &Kind) -> GlesTextureBind {
    let mut tex = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
        let (w, h, d) = (W as GLint, H as GLint, LAYERS as GLint);
        if k.internal == GL_LUMINANCE {
            /* no sized name for glTexStorage3D */
            let zeros = [0u8; W * H * LAYERS];
            let (f, t) = k.upload;
            glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, f as GLint, w, h, d, 0, f, t, zeros.as_ptr().cast());
        } else {
            glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, k.internal, w, h, d);
        }
    }
    no_error("the array");
    counted(tex, GLES_TEXTYPE_2D_ARRAY)
}

/// Every texel of `layers` layers of `b`, `bpp` bytes each, as stored.
fn texels(b: &GlesTextureBind, layers: usize, bpp: usize) -> Vec<u8> {
    let mut out = vec![0u8; layers * W * H * bpp];
    for (layer, to) in out.chunks_exact_mut(W * H * bpp).enumerate() {
        let r = TexelRect { layer: layer as u32, w: W as u32, h: H as u32, ..Default::default() };
        // SAFETY: `to` holds the layer's rows; no kick uses the texture.
        assert!(unsafe { read_texels(b, &r, to.as_mut_ptr(), (W * bpp) as u32) });
    }
    out
}

/* ---- the uploads ------------------------------------------------------------ */

#[derive(Clone, Copy, Debug)]
struct Unpack {
    alignment: usize,
    row_length: usize,
    image_height: usize,
    skip_images: usize,
    skip_rows: usize,
    skip_pixels: usize,
}

const TIGHT: Unpack =
    Unpack { alignment: 4, row_length: 0, image_height: 0, skip_images: 0, skip_rows: 0, skip_pixels: 0 };

/// Each unpack parameter alone, then together.
const UNPACKS: [Unpack; 8] = [
    TIGHT,
    Unpack { alignment: 1, ..TIGHT },
    Unpack { alignment: 8, ..TIGHT },
    Unpack { row_length: 101, ..TIGHT },
    Unpack { image_height: 23, ..TIGHT },
    Unpack { skip_rows: 3, ..TIGHT },
    Unpack { skip_pixels: 5, ..TIGHT },
    Unpack { alignment: 8, row_length: 97, image_height: 29, skip_images: 1, skip_rows: 2, skip_pixels: 7 },
];

/// x, y, width, height.
type Rect = (usize, usize, usize, usize);

const WHOLE: Rect = (0, 0, W, H);
/// Every edge cuts a tile.
const ODD: Rect = (5, 3, 13, 11);

fn set_unpack(u: Unpack) {
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, u.alignment as GLint);
        glPixelStorei(GL_UNPACK_ROW_LENGTH, u.row_length as GLint);
        glPixelStorei(GL_UNPACK_IMAGE_HEIGHT, u.image_height as GLint);
        glPixelStorei(GL_UNPACK_SKIP_IMAGES, u.skip_images as GLint);
        glPixelStorei(GL_UNPACK_SKIP_ROWS, u.skip_rows as GLint);
        glPixelStorei(GL_UNPACK_SKIP_PIXELS, u.skip_pixels as GLint);
    }
    no_error("the unpack state");
}

/// Texel (x, y) of the rectangle's layer z in the upload told apart by `seed`.
fn id(seed: u32, (x, y, z): (usize, usize, usize)) -> u32 {
    seed + ((z * H + y) * W + x) as u32
}

/// The application's memory under `u` for `layers` layers of `r` (ES 3.0
/// 3.7.4), its last byte the last texel's; what is no texel is 0xa5.
fn source(k: &Kind, u: Unpack, (_, _, w, h): Rect, layers: usize, seed: u32) -> Vec<u8> {
    let bpp = (k.given)(0).len();
    let stride = (if u.row_length > 0 { u.row_length } else { w } * bpp).next_multiple_of(u.alignment);
    let image = stride * if u.image_height > 0 { u.image_height } else { h };
    let at = |x, y, z| (u.skip_images + z) * image + (u.skip_rows + y) * stride + (u.skip_pixels + x) * bpp;
    let mut out = vec![0xa5; at(w - 1, h - 1, layers - 1) + bpp];
    for z in 0..layers {
        for y in 0..h {
            for x in 0..w {
                out[at(x, y, z)..][..bpp].copy_from_slice(&(k.given)(id(seed, (x, y, z))));
            }
        }
    }
    out
}

/// Put what the upload of [`source`] stores into `image`, the model of the
/// texture's texels.
fn model(k: &Kind, image: &mut [u8], (x0, y0, w, h): Rect, layers: usize, seed: u32) {
    let bpp = (k.stored)(0).len();
    for z in 0..layers {
        for y in 0..h {
            for x in 0..w {
                let at = ((z * H + y0 + y) * W + x0 + x) * bpp;
                image[at..at + bpp].copy_from_slice(&(k.stored)(id(seed, (x, y, z))));
            }
        }
    }
}

fn same(got: &[u8], want: &[u8], what: &str) {
    assert_eq!(got.len(), want.len());
    assert_eq!(got.iter().zip(want).position(|(a, b)| a != b), None, "{what}: the first wrong byte");
}

/// Upload rectangles into every layer of an array of `k` under every unpack
/// state; `calls` is the `write_texels` calls a layer of each rectangle takes.
fn check_array(k: &Kind, calls: [(Rect, usize); 2]) {
    on_gc7000(|| {
        let b = array(k);
        let bpp = (k.stored)(0).len();
        let mut want = vec![0u8; LAYERS * W * H * bpp];
        let mut seed = 1;
        for u in UNPACKS {
            set_unpack(u);
            for (r, calls) in calls {
                let what = format!("0x{:x} {u:?} {r:?}", k.internal);
                let src = source(k, u, r, LAYERS, seed);
                let (x, y, w, h) = (r.0 as GLint, r.1 as GLint, r.2 as GLint, r.3 as GLint);
                let before = FLUSHES.load(Relaxed);
                // SAFETY: `src` holds what the unpack state lays out.
                unsafe {
                    glTexSubImage3D(
                        GL_TEXTURE_2D_ARRAY,
                        0,
                        x,
                        y,
                        0,
                        w,
                        h,
                        LAYERS as GLint,
                        k.upload.0,
                        k.upload.1,
                        src.as_ptr().cast(),
                    )
                };
                no_error(&what);
                assert_eq!(FLUSHES.load(Relaxed) - before, calls * LAYERS * k.planes, "{what}: calls");
                model(k, &mut want, r, LAYERS, seed);
                same(&texels(&b, LAYERS, bpp), &want, &what);
                seed += 977;
            }
        }
    });
}

/* ---- the tests ------------------------------------------------------------ */

#[test]
fn an_upload_in_the_storage_s_format_is_one_call_a_layer() {
    for k in [RGBA8, RGBA16F, RGBA32F, RGBA8UI, R32F, LUMINANCE, RGB10_A2] {
        check_array(&k, [(WHOLE, 1), (ODD, 1)]);
    }
}

/// 80 x 20 texels are five rows of tiles of two blocks of 64 columns, or of
/// three of 32 eight-byte texels; the odd rectangle touches four rows of tiles.
#[test]
fn a_converted_upload_takes_a_row_of_tiles_a_call() {
    check_array(&RGB8, [(WHOLE, 10), (ODD, 4)]);
    check_array(&RGBA16F_FROM_FLOAT, [(WHOLE, 15), (ODD, 4)]);
}

/// A 2D texture a render left in the pixel engine's B,G,R,A order: R,G,B,A
/// texels are swapped on their way, and B,G,R,A ones are the storage's.
/// (The stand-in GPU draws nothing: the texels stay zero.)
#[test]
fn a_swapped_channel_order_gives_the_right_texels() {
    let rgba = Kind { stored: bgra8, ..RGBA8 };
    let bgra = Kind { internal: GL_BGRA_EXT, upload: (GL_BGRA_EXT, GL_UNSIGNED_BYTE), ..RGBA8 };
    /* the same texture before the render: stored R,G,B,A */
    let bgra_unswapped = Kind { stored: bgra8, ..bgra };
    for (k, rendered, calls) in [(rgba, true, [10, 4]), (bgra, true, [1, 1]), (bgra_unswapped, false, [10, 4])] {
        on_gc7000(|| {
            let (mut tex, mut fb) = (0, 0);
            // SAFETY: plain GL calls.
            unsafe {
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                let (w, h) = (W as GLint, H as GLint);
                glTexImage2D(GL_TEXTURE_2D, 0, k.internal as GLint, w, h, 0, k.upload.0, k.upload.1, core::ptr::null());
                if rendered {
                    glGenFramebuffers(1, &mut fb);
                    glBindFramebuffer(GL_FRAMEBUFFER, fb);
                    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
                    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                    glClear(GL_COLOR_BUFFER_BIT);
                    glFinish();
                }
            }
            no_error("the texture");
            let c = yakogl::gl::context::current().expect("the context");
            assert_eq!(c.objs_ref().textures[tex as usize].pe_order, rendered);
            let mut want = vec![0u8; W * H * 4];
            let mut b = None;
            for (n, u) in UNPACKS.into_iter().enumerate() {
                set_unpack(u);
                for (r, calls) in [WHOLE, ODD].into_iter().zip(calls) {
                    let what = format!("0x{:x} {u:?} {r:?}", k.internal);
                    let seed = 1 + n as u32 * 977;
                    /* a 2D upload skips no images */
                    let src = source(&k, Unpack { skip_images: 0, ..u }, r, 1, seed);
                    set_unpack(Unpack { skip_images: 0, ..u });
                    let (x, y, w, h) = (r.0 as GLint, r.1 as GLint, r.2 as GLint, r.3 as GLint);
                    let before = FLUSHES.load(Relaxed);
                    // SAFETY: `src` holds what the unpack state lays out.
                    unsafe {
                        glTexSubImage2D(GL_TEXTURE_2D, 0, x, y, w, h, k.upload.0, k.upload.1, src.as_ptr().cast())
                    };
                    no_error(&what);
                    /* the first upload may allocate the storage */
                    if b.is_some() {
                        assert_eq!(FLUSHES.load(Relaxed) - before, calls, "{what}: calls");
                    }
                    let b = b.get_or_insert_with(|| counted(tex, GLES_TEXTYPE_2D));
                    model(&k, &mut want, r, 1, seed);
                    same(&texels(b, 1, 4), &want, &what);
                }
            }
        });
    }
}

#[test]
fn a_pixel_unpack_buffer_gives_the_same_texels() {
    for (k, calls) in [(RGBA8, 1), (RGBA16F, 1), (RGBA32F, 1), (RGB8, 10)] {
        on_gc7000(|| {
            let b = array(&k);
            let bpp = (k.stored)(0).len();
            let u = UNPACKS[7];
            set_unpack(u);
            let offset = 48;
            let src = [vec![0x5a; offset], source(&k, u, WHOLE, LAYERS, 1)].concat();
            let mut buf = 0;
            let before = FLUSHES.load(Relaxed);
            // SAFETY: plain GL calls; the buffer holds what the unpack state
            // lays out from `offset`.
            unsafe {
                glGenBuffers(1, &mut buf);
                glBindBuffer(GL_PIXEL_UNPACK_BUFFER, buf);
                glBufferData(GL_PIXEL_UNPACK_BUFFER, src.len() as GLsizeiptr, src.as_ptr().cast(), GL_STREAM_DRAW);
                glTexSubImage3D(
                    GL_TEXTURE_2D_ARRAY,
                    0,
                    0,
                    0,
                    0,
                    W as GLint,
                    H as GLint,
                    LAYERS as GLint,
                    k.upload.0,
                    k.upload.1,
                    offset as *const c_void,
                );
            }
            no_error("the upload");
            assert_eq!(FLUSHES.load(Relaxed) - before, calls * LAYERS * k.planes, "0x{:x}", k.internal);
            let mut want = vec![0u8; LAYERS * W * H * bpp];
            model(&k, &mut want, WHOLE, LAYERS, 1);
            same(&texels(&b, LAYERS, bpp), &want, "a pixel unpack buffer");
        });
    }
}
