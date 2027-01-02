// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which (internalformat, format, type) glTexImage2D/3D and glTexSubImage2D/3D
//! take: every internal format this GL has with every format and every type
//! ES 3.0 knows, on a 2D texture, a cube map face, a 2D array and a 3D
//! texture (issue #24).
//!
//! [`TABLE`] is written from ES 3.0.6 tables 3.2 and 3.3 and the extensions
//! this GL advertises, not from the code under test. A combination that is
//! not in it is GL_INVALID_OPERATION (3.8.3, and 3.8.5 for a sub-image), an
//! enum that is no format or type GL_INVALID_ENUM, an internal format this GL
//! does not have GL_INVALID_VALUE, and a depth format on a 3D texture
//! GL_INVALID_OPERATION.
//!
//! A GL entry point cannot unwind, so a panic in the upload code ends the
//! process. Each walk first asks for the error with null pixels, in this
//! process; then a child process (this binary again, [`CHILD`]) makes the
//! same calls with real pixels. A child that dies is reported with the call it
//! died in and started again after it.
//!
//! The GC7000 back end runs on a stand-in OSAL that only hands out memory; no
//! GPU runs. Where the texels land is tests/gc_tiled_storage_format_sweep.rs's.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texel_pairs
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeSet;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/// The GPU addresses the stand-in has handed out.
static BUMP: AtomicU64 = AtomicU64::new(0x1000);

/// Freed memory goes back, or the walk would keep every image it made.
unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    let cpu = Box::into_raw(vec![0u64; size.div_ceil(8)].into_boxed_slice()) as *mut c_void;
    let gpu = heap_base + BUMP.fetch_add((size as u64).div_ceil(4096) * 4096, Ordering::Relaxed);
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor of p_gpu_alloc; a freed one is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        if !m.impl_.is_null() {
            drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(m.impl_ as *mut u64, m.size.div_ceil(8))));
        }
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    1
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    1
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
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

fn error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn new_texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls; one writable name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

/* ---- what the specification says ------------------------------------------ */

const UB: GLenum = GL_UNSIGNED_BYTE;
const US: GLenum = GL_UNSIGNED_SHORT;
const UI: GLenum = GL_UNSIGNED_INT;
const HALF_OES: GLenum = 0x8D61;
const W565: GLenum = GL_UNSIGNED_SHORT_5_6_5;
const W4444: GLenum = GL_UNSIGNED_SHORT_4_4_4_4;
const W5551: GLenum = GL_UNSIGNED_SHORT_5_5_5_1;
const W1010102: GLenum = GL_UNSIGNED_INT_2_10_10_10_REV;
const W24_8: GLenum = GL_UNSIGNED_INT_24_8;
const F32_24_8: GLenum = GL_FLOAT_32_UNSIGNED_INT_24_8_REV;

/// (internal format, the format and the types it takes).
type Row = (GLenum, GLenum, &'static [GLenum]);

const TABLE: &[Row] = &[
    /* table 3.2, sized colour */
    (GL_RGBA8, GL_RGBA, &[UB]),
    (GL_RGB5_A1, GL_RGBA, &[UB, W5551, W1010102]),
    (GL_RGBA4, GL_RGBA, &[UB, W4444]),
    (GL_SRGB8_ALPHA8, GL_RGBA, &[UB]),
    (GL_RGBA8_SNORM, GL_RGBA, &[GL_BYTE]),
    (GL_RGB10_A2, GL_RGBA, &[W1010102]),
    (GL_RGBA16F, GL_RGBA, &[GL_HALF_FLOAT, GL_FLOAT]),
    (GL_RGBA32F, GL_RGBA, &[GL_FLOAT]),
    (GL_RGBA8UI, GL_RGBA_INTEGER, &[UB]),
    (GL_RGBA8I, GL_RGBA_INTEGER, &[GL_BYTE]),
    (GL_RGBA16UI, GL_RGBA_INTEGER, &[US]),
    (GL_RGBA16I, GL_RGBA_INTEGER, &[GL_SHORT]),
    (GL_RGBA32UI, GL_RGBA_INTEGER, &[UI]),
    (GL_RGBA32I, GL_RGBA_INTEGER, &[GL_INT]),
    (GL_RGB10_A2UI, GL_RGBA_INTEGER, &[W1010102]),
    (GL_RGB8, GL_RGB, &[UB]),
    (GL_RGB565, GL_RGB, &[UB, W565]),
    (GL_SRGB8, GL_RGB, &[UB]),
    (GL_RGB8_SNORM, GL_RGB, &[GL_BYTE]),
    (GL_R11F_G11F_B10F, GL_RGB, &[GL_UNSIGNED_INT_10F_11F_11F_REV, GL_HALF_FLOAT, GL_FLOAT]),
    (GL_RGB9_E5, GL_RGB, &[GL_UNSIGNED_INT_5_9_9_9_REV, GL_HALF_FLOAT, GL_FLOAT]),
    (GL_RGB16F, GL_RGB, &[GL_HALF_FLOAT, GL_FLOAT]),
    (GL_RGB32F, GL_RGB, &[GL_FLOAT]),
    (GL_RGB8UI, GL_RGB_INTEGER, &[UB]),
    (GL_RGB8I, GL_RGB_INTEGER, &[GL_BYTE]),
    (GL_RGB16UI, GL_RGB_INTEGER, &[US]),
    (GL_RGB16I, GL_RGB_INTEGER, &[GL_SHORT]),
    (GL_RGB32UI, GL_RGB_INTEGER, &[UI]),
    (GL_RGB32I, GL_RGB_INTEGER, &[GL_INT]),
    (GL_RG8, GL_RG, &[UB]),
    (GL_RG8_SNORM, GL_RG, &[GL_BYTE]),
    (GL_RG16F, GL_RG, &[GL_HALF_FLOAT, GL_FLOAT]),
    (GL_RG32F, GL_RG, &[GL_FLOAT]),
    (GL_RG8UI, GL_RG_INTEGER, &[UB]),
    (GL_RG8I, GL_RG_INTEGER, &[GL_BYTE]),
    (GL_RG16UI, GL_RG_INTEGER, &[US]),
    (GL_RG16I, GL_RG_INTEGER, &[GL_SHORT]),
    (GL_RG32UI, GL_RG_INTEGER, &[UI]),
    (GL_RG32I, GL_RG_INTEGER, &[GL_INT]),
    (GL_R8, GL_RED, &[UB]),
    (GL_R8_SNORM, GL_RED, &[GL_BYTE]),
    (GL_R16F, GL_RED, &[GL_HALF_FLOAT, GL_FLOAT]),
    (GL_R32F, GL_RED, &[GL_FLOAT]),
    (GL_R8UI, GL_RED_INTEGER, &[UB]),
    (GL_R8I, GL_RED_INTEGER, &[GL_BYTE]),
    (GL_R16UI, GL_RED_INTEGER, &[US]),
    (GL_R16I, GL_RED_INTEGER, &[GL_SHORT]),
    (GL_R32UI, GL_RED_INTEGER, &[UI]),
    (GL_R32I, GL_RED_INTEGER, &[GL_INT]),
    /* table 3.2, depth and stencil */
    (GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT, &[US, UI]),
    (GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, &[UI]),
    (GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, &[GL_FLOAT]),
    (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL, &[W24_8]),
    (GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL, &[F32_24_8]),
    /* table 3.3, unsized, each with GL_OES_texture_half_float's type */
    (GL_RGBA, GL_RGBA, &[UB, W4444, W5551, HALF_OES]),
    (GL_RGB, GL_RGB, &[UB, W565, HALF_OES]),
    (GL_LUMINANCE_ALPHA, GL_LUMINANCE_ALPHA, &[UB, HALF_OES]),
    (GL_LUMINANCE, GL_LUMINANCE, &[UB, HALF_OES]),
    (GL_ALPHA, GL_ALPHA, &[UB, HALF_OES]),
    /* GL_EXT_texture_rg */
    (GL_RED, GL_RED, &[UB, HALF_OES]),
    (GL_RG, GL_RG, &[UB, HALF_OES]),
    /* GL_EXT_texture_format_BGRA8888, and its sized name */
    (GL_BGRA_EXT, GL_BGRA_EXT, &[UB]),
    (GL_BGRA8_EXT, GL_BGRA_EXT, &[UB]),
    /* in no table: this GL takes the unsized depth names on purpose, with the
     * types of their base format */
    (GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, &[US, UI, GL_FLOAT]),
    (GL_DEPTH_STENCIL, GL_DEPTH_STENCIL, &[W24_8, F32_24_8]),
];

/// Names that are no internal format of this GL: no enum at all, a format
/// that is only an external one, a type.
const NO_INTERNAL_FORMAT: [GLenum; 4] = [0, 0x1234, GL_RGBA_INTEGER, GL_FLOAT];

/// Every format of ES 3.0 and the BGRA extension.
const FORMATS: [GLenum; 14] = [
    GL_RED,
    GL_RED_INTEGER,
    GL_RG,
    GL_RG_INTEGER,
    GL_RGB,
    GL_RGB_INTEGER,
    GL_RGBA,
    GL_RGBA_INTEGER,
    GL_DEPTH_COMPONENT,
    GL_DEPTH_STENCIL,
    GL_LUMINANCE_ALPHA,
    GL_LUMINANCE,
    GL_ALPHA,
    GL_BGRA_EXT,
];

/// Every pixel type of ES 3.0 and the half-float extension.
const TYPES: [GLenum; 17] = [
    UB,
    GL_BYTE,
    US,
    GL_SHORT,
    UI,
    GL_INT,
    GL_HALF_FLOAT,
    HALF_OES,
    GL_FLOAT,
    W565,
    W4444,
    W5551,
    W1010102,
    GL_UNSIGNED_INT_10F_11F_11F_REV,
    GL_UNSIGNED_INT_5_9_9_9_REV,
    W24_8,
    F32_24_8,
];

const NO_ENUM: GLenum = 0x1234;
const TARGETS: [GLenum; 4] = [GL_TEXTURE_2D, GL_TEXTURE_CUBE_MAP, GL_TEXTURE_2D_ARRAY, GL_TEXTURE_3D];

fn row(internal: GLenum) -> Option<&'static Row> {
    TABLE.iter().find(|r| r.0 == internal)
}

fn is_depth(internal: GLenum) -> bool {
    row(internal).is_some_and(|r| matches!(r.1, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL))
}

fn listed(internal: GLenum, format: GLenum, type_: GLenum) -> bool {
    row(internal).is_some_and(|r| r.1 == format && r.2.contains(&type_))
}

/// The errors GL may answer an image specification with (several rules may be
/// broken at once; GL names no order).
fn image_errors(target: GLenum, internal: GLenum, format: GLenum, type_: GLenum) -> Vec<GLenum> {
    let mut e = vec![];
    if format == NO_ENUM || type_ == NO_ENUM {
        e.push(GL_INVALID_ENUM);
    } else if row(internal).is_none() {
        e.push(GL_INVALID_VALUE);
        if !TABLE.iter().any(|r| listed(r.0, format, type_)) {
            e.push(GL_INVALID_OPERATION);
        }
    } else if !listed(internal, format, type_) || (target == GL_TEXTURE_3D && is_depth(internal)) {
        e.push(GL_INVALID_OPERATION);
    }
    if e.is_empty() {
        e.push(GL_NO_ERROR);
    }
    e
}

/// The one error of a sub-image into a level of `internal`.
fn sub_error(internal: GLenum, format: GLenum, type_: GLenum) -> GLenum {
    match listed(internal, format, type_) {
        _ if format == NO_ENUM || type_ == NO_ENUM => GL_INVALID_ENUM,
        true => GL_NO_ERROR,
        false => GL_INVALID_OPERATION,
    }
}

/* ---- the calls ------------------------------------------------------------- */

/// The side of level 0, a power of two: the store then holds a level 1 of any
/// format; `DEPTH` layers or slices.
const SIDE: GLsizei = 4;
const DEPTH: GLsizei = 2;

/// Room for any image here: 16 bytes a texel.
static PIXELS: [u32; (SIDE * SIDE * DEPTH * 4) as usize] = [0x3f80_3c01; (SIDE * SIDE * DEPTH * 4) as usize];

fn pixels(real: bool) -> *const c_void {
    if real {
        PIXELS.as_ptr().cast()
    } else {
        core::ptr::null()
    }
}

fn layered(target: GLenum) -> bool {
    matches!(target, GL_TEXTURE_2D_ARRAY | GL_TEXTURE_3D)
}

/// The image target of one call: a cube map's first face, which lays the map out.
fn image_target(target: GLenum) -> GLenum {
    if target == GL_TEXTURE_CUBE_MAP {
        GL_TEXTURE_CUBE_MAP_POSITIVE_X
    } else {
        target
    }
}

/// The sides of `level`, and its layers or slices.
fn size(target: GLenum, level: GLint) -> (GLsizei, GLsizei) {
    ((SIDE >> level).max(1), if target == GL_TEXTURE_3D { (DEPTH >> level).max(1) } else { DEPTH })
}

fn image(target: GLenum, level: GLint, internal: GLenum, (format, type_): (GLenum, GLenum), real: bool) -> GLenum {
    let ((s, d), at, i, p) = (size(target, level), image_target(target), internal as GLint, pixels(real));
    // SAFETY: `p` is null or holds the whole image at 16 bytes a texel.
    unsafe {
        if layered(target) {
            glTexImage3D(at, level, i, s, s, d, 0, format, type_, p);
        } else {
            glTexImage2D(at, level, i, s, s, 0, format, type_, p);
        }
    }
    error()
}

/// A sub-image of the whole `level`.
fn sub_image(target: GLenum, level: GLint, (format, type_): (GLenum, GLenum), real: bool) -> GLenum {
    let ((s, d), at, p) = (size(target, level), image_target(target), pixels(real));
    // SAFETY: as `image`.
    unsafe {
        if layered(target) {
            glTexSubImage3D(at, level, 0, 0, 0, s, s, d, format, type_, p);
        } else {
            glTexSubImage2D(at, level, 0, 0, s, s, format, type_, p);
        }
    }
    error()
}

fn storage(target: GLenum, levels: GLsizei, internal: GLenum) -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        if layered(target) {
            glTexStorage3D(target, levels, internal, SIDE, SIDE, DEPTH);
        } else {
            glTexStorage2D(target, levels, internal, SIDE, SIDE);
        }
    }
    error()
}

fn delete(name: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteTextures(1, &name) };
}

/// `case` in a fresh context of the GC7000 back end.
fn on_gc7000(case: impl FnOnce()) {
    static SERIAL: Mutex<()> = Mutex::new(());
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests of this process; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        /* rows with no padding, so that `PIXELS` holds every image */
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- the walks ------------------------------------------------------------- */

/// One walk's calls: each is announced and counted, and its wrong answers kept.
struct Walk {
    real: bool,
    /// Calls before this one were made by an earlier child.
    from: usize,
    at: usize,
    wrong: Vec<String>,
}

impl Walk {
    /// `call` must answer one of `want`.
    fn expect(&mut self, want: &[GLenum], what: impl Fn() -> String, call: impl FnOnce() -> GLenum) {
        self.at += 1;
        if self.at <= self.from {
            return;
        }
        if self.real {
            eprintln!("{CALL}{} {}", self.at, what());
        }
        let got = call();
        if !want.contains(&got) {
            let line = format!("{}: 0x{got:x}, want {want:x?}", what());
            if self.real {
                eprintln!("{WRONG}{line}");
            }
            self.wrong.push(line);
        }
    }
}

fn every_pair() -> impl Iterator<Item = (GLenum, GLenum)> {
    let pairs = FORMATS.into_iter().flat_map(|f| TYPES.into_iter().map(move |t| (f, t)));
    pairs.chain([(NO_ENUM, UB), (GL_RGBA, NO_ENUM)])
}

/// Every pair, for every internal format, in glTexImage.
fn image_walk(w: &mut Walk, target: GLenum) {
    for internal in TABLE.iter().map(|r| r.0).chain(NO_INTERNAL_FORMAT) {
        let name = new_texture(target);
        for (f, t) in every_pair() {
            let want = image_errors(target, internal, f, t);
            let what = || format!("glTexImage 0x{target:x} 0x{internal:x} (0x{f:x}, 0x{t:x})");
            let real = w.real;
            w.expect(&want, what, || image(target, 0, internal, (f, t), real));
        }
        delete(name);
    }
}

/// Every pair, for every internal format, in glTexSubImage of a texture made
/// by glTexImage and, for a sized name, of one made by glTexStorage.
fn sub_image_walk(w: &mut Walk, target: GLenum) {
    for &(internal, format, types) in TABLE {
        if target == GL_TEXTURE_3D && is_depth(internal) {
            continue;
        }
        let sized = internal != format;
        for immutable in [false, true] {
            if immutable && !sized {
                continue;
            }
            let name = new_texture(target);
            let made = if immutable {
                storage(target, 1, internal)
            } else {
                image(target, 0, internal, (format, types[0]), false)
            };
            assert_eq!(made, GL_NO_ERROR, "storage of 0x{internal:x} on 0x{target:x}");
            for (f, t) in every_pair() {
                let real = w.real;
                let what = || format!("glTexSubImage 0x{target:x} 0x{internal:x} (0x{f:x}, 0x{t:x}) {immutable}");
                w.expect(&[sub_error(internal, f, t)], what, || sub_image(target, 0, (f, t), real));
            }
            delete(name);
        }
    }
}

/// A level 1 of every internal format over a level 0 of every other one. Both
/// are images GL takes (the texture is incomplete), and a sub-image of level 1
/// is judged by level 1's own format.
fn level_walk(w: &mut Walk, target: GLenum) {
    for &(base, bf, bt) in TABLE {
        for &(internal, f, types) in TABLE {
            /* a colour level in a depth texture, and the reverse, is held nowhere */
            if is_depth(base) != is_depth(internal) || (is_depth(base) && bf != f) {
                continue;
            }
            let name = new_texture(target);
            assert_eq!(image(target, 0, base, (bf, bt[0]), false), GL_NO_ERROR, "level 0 of 0x{base:x}");
            let real = w.real;
            for &t in types {
                let what =
                    |call: &str| format!("{call} 0x{target:x} 0x{internal:x} (0x{f:x}, 0x{t:x}) over 0x{base:x}");
                w.expect(&[GL_NO_ERROR], || what("level 1"), || image(target, 1, internal, (f, t), real));
                w.expect(&[GL_NO_ERROR], || what("sub-image of level 1"), || sub_image(target, 1, (f, t), real));
            }
            delete(name);
        }
    }
}

/* ---- the child process ------------------------------------------------------ */

/// Set in a child: `<target> <calls an earlier child made>`.
const CHILD: &str = "ES3_TEXEL_PAIRS_CHILD";
const CALL: &str = "call ";
const WRONG: &str = "wrong ";
/// Children that may die in one walk before it is given up: the test has
/// failed, and each death costs a new process.
const DEATHS: usize = 8;

/// `walk` of `target` with null pixels here, and with real pixels in children.
/// `test` is the calling test's name, which a child runs.
fn walk_target(test: &str, target: GLenum, walk: fn(&mut Walk, GLenum)) -> BTreeSet<String> {
    let mut wrong = BTreeSet::new();
    let mut calls = 0;
    on_gc7000(|| {
        let mut w = Walk { real: false, from: 0, at: 0, wrong: vec![] };
        walk(&mut w, target);
        calls = w.at;
        wrong.extend(w.wrong);
    });
    let (mut from, mut deaths) = (0, 0);
    while from < calls && deaths < DEATHS {
        let out = Command::new(std::env::current_exe().expect("this test binary"))
            .args([test, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, format!("{target} {from}"))
            .output()
            .expect("the child starts");
        let log = String::from_utf8_lossy(&out.stderr);
        wrong.extend(log.lines().filter_map(|l| l.strip_prefix(WRONG)).map(|l| format!("{l} (real pixels)")));
        let last = log.lines().rev().find_map(|l| l.strip_prefix(CALL)).expect("the child made a call");
        let (at, what) = last.split_once(' ').expect("number and call");
        from = at.parse().expect("a number");
        if !out.status.success() {
            wrong.insert(format!("{what}: the process died, {}", out.status));
            deaths += 1;
        } else {
            assert_eq!(from, calls, "the child made every call");
        }
    }
    wrong
}

fn run(test: &str, targets: &[GLenum], walk: fn(&mut Walk, GLenum)) {
    if let Ok(job) = std::env::var(CHILD) {
        let (target, from) = job.split_once(' ').expect("target and call");
        let (target, from) = (target.parse().expect("a target"), from.parse().expect("a number"));
        /* a panic under a GL call would abort, and a crash handler take its time over it */
        std::panic::set_hook(Box::new(|p| {
            eprintln!("{p}");
            std::process::exit(101);
        }));
        on_gc7000(|| walk(&mut Walk { real: true, from, at: 0, wrong: vec![] }, target));
        return;
    }
    let wrong: BTreeSet<String> = targets.iter().flat_map(|&t| walk_target(test, t, walk)).collect();
    let (died, answered): (Vec<_>, Vec<_>) = wrong.iter().cloned().partition(|w| w.contains("the process died"));
    let first: Vec<_> = died.iter().chain(answered.iter().take(40)).cloned().collect();
    assert!(wrong.is_empty(), "{} wrong answers, the first:\n{}", wrong.len(), first.join("\n"));
}

#[test]
fn tex_image_takes_the_pairs_of_the_tables_only() {
    run("tex_image_takes_the_pairs_of_the_tables_only", &TARGETS, image_walk);
}

#[test]
fn tex_sub_image_takes_the_pairs_of_its_levels_format_only() {
    run("tex_sub_image_takes_the_pairs_of_its_levels_format_only", &TARGETS, sub_image_walk);
}

#[test]
fn a_level_of_another_format_is_judged_by_its_own() {
    run("a_level_of_another_format_is_judged_by_its_own", &[GL_TEXTURE_2D, GL_TEXTURE_2D_ARRAY], level_walk);
}

/// glGenerateMipmap gives the levels it makes the base level's format, and a
/// deleted texture's record does not reach the next of its name.
#[test]
fn a_generated_level_has_the_base_levels_format() {
    on_gc7000(|| {
        let name = new_texture(GL_TEXTURE_2D);
        assert_eq!(image(GL_TEXTURE_2D, 0, GL_RGBA8, (GL_RGBA, UB), false), GL_NO_ERROR);
        assert_eq!(image(GL_TEXTURE_2D, 1, GL_RGBA4, (GL_RGBA, W4444), false), GL_NO_ERROR);
        assert_eq!(sub_image(GL_TEXTURE_2D, 1, (GL_RGBA, W4444), false), GL_NO_ERROR, "level 1 is RGBA4");
        // SAFETY: a plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(error(), GL_NO_ERROR, "glGenerateMipmap");
        assert_eq!(sub_image(GL_TEXTURE_2D, 1, (GL_RGBA, W4444), false), GL_INVALID_OPERATION, "level 1 is RGBA8");
        assert_eq!(sub_image(GL_TEXTURE_2D, 1, (GL_RGBA, UB), false), GL_NO_ERROR);
        delete(name);
        assert_eq!(new_texture(GL_TEXTURE_2D), name, "the name is used again");
        assert_eq!(image(GL_TEXTURE_2D, 0, GL_RGB565, (GL_RGB, W565), false), GL_NO_ERROR);
        assert_eq!(sub_image(GL_TEXTURE_2D, 0, (GL_RGB, W565), false), GL_NO_ERROR, "RGB565 takes its word");
        assert_eq!(sub_image(GL_TEXTURE_2D, 0, (GL_RGBA, UB), false), GL_INVALID_OPERATION);
        delete(name);
    });
}
