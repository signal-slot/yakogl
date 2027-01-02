// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which colour buffers glCopyTexImage2D, glCopyTexSubImage2D and
//! glCopyTexSubImage3D copy into which formats (ES 3.0.6 3.8.5, tables 3.12
//! and 3.16; issue #24), and that a refused copy changes nothing (2.5).
//!
//! [`SOURCES`] lists, for each kind of colour buffer, every destination that
//! takes it; any other format of [`DESTS`] is GL_INVALID_OPERATION. The lists
//! are written out from the specification:
//!
//! - channels are dropped, never added (table 3.16);
//! - both are sRGB encoded or neither is;
//! - a sized image has the buffer's component sizes; an unsized one takes any
//!   but RGB10_A2 with both colour and alpha, which has no effective format;
//! - RGB9_E5 and the signed normalised formats take no copy;
//! - fixed point and half float copy into each other whatever their sizes
//!   (GL_EXT_color_buffer_half_float, issue 9), but half float not into
//!   RGB10_A2, whose sizes differ; integers only into integers
//!   (tests/es3_copytex_int.rs has every pair of those).
//!
//! After a refused copy the destination's record (size, levels, format,
//! storage) and every byte of its storage are what they were. Host only: the
//! GC7000UL back end keeps the images in its tiled storage, every copy here
//! is the CPU's, and no board is measured.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_copy_rules
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GLES_SURF_RGB565, GLES_SURF_RGBA16F, GLES_SURF_RGBA8888, GLES_SURF_XRGB8888};
use yakogl::gl::consts::*;
use yakogl::gl::context;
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn gl() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the tables are statics; the lock serialises the tests.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
            assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
            assert!(!context::gl_context_create(16, 16).is_null());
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

/* ---- the destinations --------------------------------------------------- */

/// (name, internal format, format, type, bytes of a texel)
type Dest = (&'static str, GLenum, GLenum, GLenum, usize);

const DESTS: [Dest; 43] = [
    ("R8", GL_R8, GL_RED, GL_UNSIGNED_BYTE, 1),
    ("RG8", GL_RG8, GL_RG, GL_UNSIGNED_BYTE, 2),
    ("RGB8", GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE, 3),
    ("RGBA8", GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
    ("RGB565", GL_RGB565, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, 2),
    ("RGBA4", GL_RGBA4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, 2),
    ("RGB5_A1", GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1, 2),
    ("RGB10_A2", GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, 4),
    ("SRGB8", GL_SRGB8, GL_RGB, GL_UNSIGNED_BYTE, 3),
    ("SRGB8_ALPHA8", GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
    ("RED", GL_RED, GL_RED, GL_UNSIGNED_BYTE, 1),
    ("RG", GL_RG, GL_RG, GL_UNSIGNED_BYTE, 2),
    ("RGB", GL_RGB, GL_RGB, GL_UNSIGNED_BYTE, 3),
    ("RGBA", GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, 4),
    ("LUMINANCE", GL_LUMINANCE, GL_LUMINANCE, GL_UNSIGNED_BYTE, 1),
    ("ALPHA", GL_ALPHA, GL_ALPHA, GL_UNSIGNED_BYTE, 1),
    ("LUMINANCE_ALPHA", GL_LUMINANCE_ALPHA, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE, 2),
    ("R16F", GL_R16F, GL_RED, GL_HALF_FLOAT, 2),
    ("RG16F", GL_RG16F, GL_RG, GL_HALF_FLOAT, 4),
    ("RGB16F", GL_RGB16F, GL_RGB, GL_HALF_FLOAT, 6),
    ("RGBA16F", GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, 8),
    ("R32F", GL_R32F, GL_RED, GL_FLOAT, 4),
    ("RG32F", GL_RG32F, GL_RG, GL_FLOAT, 8),
    ("RGB32F", GL_RGB32F, GL_RGB, GL_FLOAT, 12),
    ("RGBA32F", GL_RGBA32F, GL_RGBA, GL_FLOAT, 16),
    ("R11F_G11F_B10F", GL_R11F_G11F_B10F, GL_RGB, GL_UNSIGNED_INT_10F_11F_11F_REV, 4),
    ("RGB9_E5", GL_RGB9_E5, GL_RGB, GL_UNSIGNED_INT_5_9_9_9_REV, 4),
    ("R8_SNORM", GL_R8_SNORM, GL_RED, GL_BYTE, 1),
    ("RG8_SNORM", GL_RG8_SNORM, GL_RG, GL_BYTE, 2),
    ("RGB8_SNORM", GL_RGB8_SNORM, GL_RGB, GL_BYTE, 3),
    ("RGBA8_SNORM", GL_RGBA8_SNORM, GL_RGBA, GL_BYTE, 4),
    ("R8UI", GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE, 1),
    ("RG8UI", GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE, 2),
    ("RGB8UI", GL_RGB8UI, GL_RGB_INTEGER, GL_UNSIGNED_BYTE, 3),
    ("RGBA8UI", GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, 4),
    ("RGB10_A2UI", GL_RGB10_A2UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT_2_10_10_10_REV, 4),
    ("R8I", GL_R8I, GL_RED_INTEGER, GL_BYTE, 1),
    ("RGBA8I", GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, 4),
    ("RGBA16UI", GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT, 8),
    ("RGBA16I", GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT, 8),
    ("RGBA32UI", GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, 16),
    ("RGBA32I", GL_RGBA32I, GL_RGBA_INTEGER, GL_INT, 16),
    ("DEPTH_COMPONENT24", GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 4),
];

fn dest(name: &str) -> Dest {
    *DESTS.iter().find(|d| d.0 == name).expect("a format of the table")
}

/* ---- the sources -------------------------------------------------------- */

#[derive(Clone, Copy, Debug)]
enum Src {
    /// The window, its surface format set to this `GLES_SURF_*`.
    Window(u8),
    /// A texture of (internal format, format, type).
    Tex(GLenum, GLenum, GLenum),
    /// A renderbuffer.
    Rb(GLenum),
}
use Src::{Rb, Tex, Window};

const R8: &[&str] = &["R8", "RED", "LUMINANCE", "R16F"];
const RG8: &[&str] = &["R8", "RG8", "RED", "RG", "LUMINANCE", "R16F", "RG16F"];
const RGB8: &[&str] = &["R8", "RG8", "RGB8", "RED", "RG", "RGB", "LUMINANCE", "R16F", "RG16F", "RGB16F"];
#[rustfmt::skip]
const RGBA8: &[&str] = &[
    "R8", "RG8", "RGB8", "RGBA8",
    "RED", "RG", "RGB", "RGBA", "LUMINANCE", "ALPHA", "LUMINANCE_ALPHA",
    "R16F", "RG16F", "RGB16F", "RGBA16F",
];
const RGB565: &[&str] = &["RGB565", "RED", "RG", "RGB", "LUMINANCE", "R16F", "RG16F", "RGB16F"];
#[rustfmt::skip]
const RGBA4: &[&str] = &[
    "RGBA4",
    "RED", "RG", "RGB", "RGBA", "LUMINANCE", "ALPHA", "LUMINANCE_ALPHA",
    "R16F", "RG16F", "RGB16F", "RGBA16F",
];
#[rustfmt::skip]
const RGB5_A1: &[&str] = &[
    "RGB5_A1",
    "RED", "RG", "RGB", "RGBA", "LUMINANCE", "ALPHA", "LUMINANCE_ALPHA",
    "R16F", "RG16F", "RGB16F", "RGBA16F",
];
const RGB10_A2: &[&str] = &["RGB10_A2", "RED", "RG", "RGB", "LUMINANCE", "ALPHA", "R16F", "RG16F", "RGB16F", "RGBA16F"];
const SRGB8_ALPHA8: &[&str] = &["SRGB8", "SRGB8_ALPHA8"];
const R16F: &[&str] = &["R16F", "R8", "RED", "LUMINANCE"];
const RG16F: &[&str] = &["R16F", "RG16F", "R8", "RG8", "RED", "RG", "LUMINANCE"];
#[rustfmt::skip]
const RGB16F: &[&str] = &[
    "R16F", "RG16F", "RGB16F",
    "R8", "RG8", "RGB8", "RGB565",
    "RED", "RG", "RGB", "LUMINANCE",
];
#[rustfmt::skip]
const RGBA16F: &[&str] = &[
    "R16F", "RG16F", "RGB16F", "RGBA16F",
    "R8", "RG8", "RGB8", "RGBA8", "RGB565", "RGBA4", "RGB5_A1",
    "RED", "RG", "RGB", "RGBA", "LUMINANCE", "ALPHA", "LUMINANCE_ALPHA",
];

/// Each colour buffer with the destinations that take it.
const SOURCES: &[(Src, &[&str])] = &[
    (Window(GLES_SURF_RGBA8888), RGBA8),
    /* its config and GL_ALPHA_BITS say eight bits of alpha */
    (Window(GLES_SURF_XRGB8888), RGBA8),
    (Window(GLES_SURF_RGB565), RGB565),
    (Window(GLES_SURF_RGBA16F), RGBA16F),
    /* sized textures */
    (Tex(GL_R8, GL_RED, GL_UNSIGNED_BYTE), R8),
    (Tex(GL_RG8, GL_RG, GL_UNSIGNED_BYTE), RG8),
    (Tex(GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE), RGB8),
    (Tex(GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE), RGBA8),
    /* a sized format is itself, whatever type its texels came in */
    (Tex(GL_RGB565, GL_RGB, GL_UNSIGNED_BYTE), RGB565),
    (Tex(GL_RGBA4, GL_RGBA, GL_UNSIGNED_BYTE), RGBA4),
    (Tex(GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_BYTE), RGB5_A1),
    (Tex(GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV), RGB10_A2),
    (Tex(GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE), SRGB8_ALPHA8),
    (Tex(GL_R16F, GL_RED, GL_HALF_FLOAT), R16F),
    (Tex(GL_RG16F, GL_RG, GL_HALF_FLOAT), RG16F),
    (Tex(GL_RGB16F, GL_RGB, GL_HALF_FLOAT), RGB16F),
    (Tex(GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT), RGBA16F),
    (Tex(GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE), &["R8UI", "RG8UI", "RGB8UI", "RGBA8UI"]),
    (Tex(GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE), &["R8I", "RGBA8I"]),
    (Tex(GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT), &["RGBA32UI"]),
    /* unsized textures: table 3.12 */
    (Tex(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE), RGBA8),
    (Tex(GL_RGB, GL_RGB, GL_UNSIGNED_BYTE), RGB8),
    (Tex(GL_RGBA, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4), RGBA4),
    (Tex(GL_RGBA, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1), RGB5_A1),
    (Tex(GL_RGB, GL_RGB, GL_UNSIGNED_SHORT_5_6_5), RGB565),
    /* renderbuffers */
    (Rb(GL_RGB8), RGB8),
    (Rb(GL_RGBA8), RGBA8),
    (Rb(GL_RGB565), RGB565),
    (Rb(GL_RGBA4), RGBA4),
    (Rb(GL_RGB5_A1), RGB5_A1),
    (Rb(GL_RGB10_A2), RGB10_A2),
    (Rb(GL_SRGB8_ALPHA8), SRGB8_ALPHA8),
    (Rb(GL_RGBA16F), RGBA16F),
];

const SIDE: GLsizei = 8;

/// A source bound as the framebuffer; its names go with it.
struct Bound {
    fb: GLuint,
    tex: GLuint,
    rb: GLuint,
}

impl Drop for Bound {
    fn drop(&mut self) {
        window_format(GLES_SURF_RGBA8888);
        // SAFETY: names this test made (0 is ignored).
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteTextures(1, &self.tex);
            glDeleteRenderbuffers(1, &self.rb);
        }
    }
}

fn window_format(f: u8) {
    context::current().expect("a context").default_format = f;
}

/// The source, an 8 x 8 image (16 x 16: the window) of zeros, or `data`.
fn bind(s: Src, data: Option<&[u8]>) -> Bound {
    let mut b = Bound { fb: 0, tex: 0, rb: 0 };
    let zeros = [0u8; (SIDE * SIDE) as usize * 16];
    let data = data.unwrap_or(&zeros);
    // SAFETY: plain GL calls; `data` holds an image of the format.
    unsafe {
        if let Window(f) = s {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            window_format(f);
            return b;
        }
        glGenFramebuffers(1, &mut b.fb);
        glBindFramebuffer(GL_FRAMEBUFFER, b.fb);
        match s {
            Tex(internal, format, type_) => {
                glGenTextures(1, &mut b.tex);
                glBindTexture(GL_TEXTURE_2D, b.tex);
                glTexImage2D(
                    GL_TEXTURE_2D,
                    0,
                    internal as GLint,
                    SIDE,
                    SIDE,
                    0,
                    format,
                    type_,
                    data.as_ptr() as *const c_void,
                );
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, b.tex, 0);
            }
            Rb(internal) => {
                glGenRenderbuffers(1, &mut b.rb);
                glBindRenderbuffer(GL_RENDERBUFFER, b.rb);
                glRenderbufferStorage(GL_RENDERBUFFER, internal, SIDE, SIDE);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, b.rb);
            }
            Window(_) => unreachable!(),
        }
        assert_eq!(err(), GL_NO_ERROR, "{s:x?}");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{s:x?}");
    }
    b
}

/* ---- the destination's state -------------------------------------------- */

/// The record of a texture and every byte of its storage.
#[derive(PartialEq)]
struct State {
    record: String,
    bytes: Vec<u8>,
}

fn state(name: GLuint) -> State {
    let t = context::current().and_then(|c| c.texture_ref(name)).expect("a texture");
    let record = format!(
        "{}x{}x{} levels {} defined {:#x} bad {:#x} written {} faces {:#x} format {:#x} type {:#x} class {} es3 {} \
         storage {:#x} gen {}",
        t.width,
        t.height,
        t.layers,
        t.levels,
        t.level_defined,
        t.level_bad,
        t.levels_written,
        t.faces_set,
        t.format,
        t.type_,
        t.texfmt,
        t.es3_fmt,
        t.mem.gpu,
        t.storage_gen,
    );
    // SAFETY: a live allocation of the stand-in OSAL, `size` bytes long.
    let bytes = unsafe { core::slice::from_raw_parts(t.mem.cpu as *const u8, t.mem.size) }.to_vec();
    State { record, bytes }
}

/// Run `copy` on texture `name`: the error, and a complaint when it was
/// refused and the texture is not what it was.
fn attempt(name: GLuint, copy: impl FnOnce()) -> (GLenum, Option<String>) {
    let before = state(name);
    copy();
    let e = err();
    if e == GL_NO_ERROR {
        return (e, None);
    }
    let after = state(name);
    let changed = if before.record != after.record {
        Some(format!("was {}, is {}", before.record, after.record))
    } else {
        (before.bytes != after.bytes).then(|| "its texels changed".to_string())
    };
    (e, changed)
}

/// A texture of `d` bound to `target`: SIDE x SIDE (x 2 layers), two levels,
/// every byte written.
fn texture(d: Dest, target: GLenum) -> GLuint {
    let (name, internal, format, type_, bytes) = d;
    let px = vec![0x35u8; (SIDE * SIDE) as usize * 2 * bytes];
    let p = px.as_ptr() as *const c_void;
    let mut tex = 0;
    // SAFETY: plain GL calls; `px` holds the largest level.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(target, tex);
        for l in 0..2 {
            let s = SIDE >> l;
            if target == GL_TEXTURE_2D {
                glTexImage2D(target, l, internal as GLint, s, s, 0, format, type_, p);
            } else {
                glTexImage3D(target, l, internal as GLint, s, s, 2, 0, format, type_, p);
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "a texture of {name}");
    tex
}

/// Every source into every destination by `copy`, which gets the texture
/// [`texture`] made of `made_as` (the destination itself when None).
fn sweep(target: GLenum, made_as: Option<&str>, copy: impl Fn(Dest)) {
    let _g = gl();
    let mut wrong = Vec::new();
    for &(s, takes) in SOURCES {
        let _b = bind(s, None);
        for d in DESTS {
            let tex = texture(made_as.map_or(d, dest), target);
            let (e, changed) = attempt(tex, || copy(d));
            let want = if takes.contains(&d.0) { GL_NO_ERROR } else { GL_INVALID_OPERATION };
            if e != want {
                wrong.push(format!("{s:x?} into {}: {e:#x}, not {want:#x}", d.0));
            }
            if let Some(c) = changed {
                wrong.push(format!("{s:x?} into {}: refused, but {c}", d.0));
            }
            // SAFETY: a name this test made.
            unsafe { glDeleteTextures(1, &tex) };
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// glCopyTexImage2D over level 0 of an RGBA8 texture of another size.
#[test]
fn copy_tex_image_2d_takes_what_the_tables_list() {
    sweep(GL_TEXTURE_2D, Some("RGBA8"), |d| {
        // SAFETY: plain GL call; the rectangle is inside the source.
        unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 0, d.1, 0, 0, 4, 4, 0) }
    });
}

/// The same over level 1, which a taken copy defines in the texture's chain.
#[test]
fn copy_tex_image_2d_refused_at_level_1_keeps_the_level() {
    sweep(GL_TEXTURE_2D, Some("RGBA8"), |d| {
        // SAFETY: plain GL call; the rectangle is inside the source.
        unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 1, d.1, 0, 0, 4, 4, 0) }
    });
}

#[test]
fn copy_tex_sub_image_2d_takes_what_the_tables_list() {
    sweep(GL_TEXTURE_2D, None, |_| {
        // SAFETY: plain GL call; the rectangle is inside both images.
        unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 1, 1, 1, 2, 2, 3, 3) }
    });
}

#[test]
fn copy_tex_sub_image_3d_takes_what_the_tables_list() {
    sweep(GL_TEXTURE_2D_ARRAY, None, |_| {
        // SAFETY: plain GL call; the rectangle is inside both images.
        unsafe { glCopyTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 1, 1, 1, 2, 2, 3, 3) }
    });
}

/* ---- the copies the extension keeps ------------------------------------- */

/// Half the texels (1, 0, 1, 1), half (0, 1, 0, 1), read from the copy: the
/// conversions between fixed point and half float move the values.
#[test]
fn fixed_point_and_half_float_copy_into_each_other() {
    let _g = gl();
    const COLOURS: [[u8; 4]; 2] = [[255, 0, 255, 255], [0, 255, 0, 255]];
    let texels = || (0..SIDE * SIDE).map(|i| COLOURS[(i % 2) as usize]);
    let bytes: Vec<u8> = texels().flatten().collect();
    let halves: Vec<u8> = texels().flatten().flat_map(|v| (if v == 0 { 0u16 } else { 0x3c00 }).to_ne_bytes()).collect();
    let fixed = (Tex(GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE), &bytes);
    let half = (Tex(GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT), &halves);
    for ((s, data), into, comps) in [
        (fixed, "RGBA16F", 4),
        (fixed, "RGB16F", 3),
        (fixed, "RG16F", 2),
        (fixed, "R16F", 1),
        (half, "RGBA8", 4),
        (half, "RGB8", 3),
        (half, "RGBA4", 4),
    ] {
        for sub in [false, true] {
            let _b = bind(s, Some(data));
            let d = dest(into);
            let tex = texture(d, GL_TEXTURE_2D);
            let mut px = [0u8; (SIDE * SIDE) as usize * 4];
            let mut fb = 0;
            // SAFETY: plain GL calls; `px` holds the image as RGBA8.
            unsafe {
                if sub {
                    glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, SIDE, SIDE);
                } else {
                    glCopyTexImage2D(GL_TEXTURE_2D, 0, d.1, 0, 0, SIDE, SIDE, 0);
                }
                assert_eq!(err(), GL_NO_ERROR, "{s:x?} into {into}");
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
                glReadPixels(0, 0, SIDE, SIDE, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
                assert_eq!(err(), GL_NO_ERROR, "{into} read back");
                glDeleteFramebuffers(1, &fb);
                glDeleteTextures(1, &tex);
            }
            for (i, (got, c)) in px.as_chunks::<4>().0.iter().zip(texels()).enumerate() {
                let want: [u8; 4] = core::array::from_fn(|k| if k < comps || k == 3 { c[k] } else { 0 });
                assert_eq!(*got, want, "{s:x?} into {into}, sub {sub}, texel {i}");
            }
        }
    }
}
