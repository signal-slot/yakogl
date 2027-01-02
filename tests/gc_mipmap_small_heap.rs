// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): glGenerateMipmap
//! on the CPU needs the C heap for a few rows of the base level only, never
//! for a level (issue #24). It asked for the base level and the next one (2D,
//! cube, 2D array) or for the whole chain (3D), so a board with a small heap
//! gave GL_OUT_OF_MEMORY.
//!
//! - With every request of level 1's size or more refused, glGenerateMipmap
//!   of an owned (tiled) 2D, cube, 2D array and 3D texture of odd sizes gives
//!   no error and, in every level, the bytes it gives with a large heap.
//! - Those are the bytes of the filter of the GL core's linear storage, which
//!   has no buffer and no bands. Textures with sides of 1 to 9 texels, where a
//!   band is cut short, are compared with it too.
//! - With every request refused, glGenerateMipmap gives GL_OUT_OF_MEMORY and
//!   the levels keep their texels.
//!
//! The formats are those whose chain the CPU makes. An RGBA8 2D texture is
//! left out: the GPU draws its chain.
//!
//! The C heap is the platform's, so this binary defines `malloc` itself
//! (glibc: `__libc_malloc` does the work).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_mipmap_small_heap
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    target_os = "linux",
    target_env = "gnu"
))]

use core::cell::Cell;
use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, GlesTextureBind, TexelRect, YakoglBackend, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D,
    GLES_TEXTYPE_CUBE,
};
use yakogl::gl::{
    consts::*,
    context::GlTexture,
    state::{glGetError, glPixelStorei},
    texture::*,
    types::*,
};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the C heap: refuse large requests ------------------------------------ */

thread_local! {
    /// This thread's requests from this size up are refused.
    static REFUSE_FROM: Cell<usize> = const { Cell::new(usize::MAX) };
    static REFUSED: Cell<u32> = const { Cell::new(0) };
}

extern "C" {
    fn __libc_malloc(size: usize) -> *mut c_void;
}

/// The process's `malloc`: the C library's, but for the refused sizes.
///
/// # Safety
/// As the C library's `malloc`.
#[no_mangle]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    if REFUSE_FROM.try_with(Cell::get).is_ok_and(|from| size >= from) {
        REFUSED.with(|n| n.set(n.get() + 1));
        return core::ptr::null_mut();
    }
    // SAFETY: a plain call of the C library's allocator.
    unsafe { __libc_malloc(size) }
}

/// Run `f` with the heap refusing requests of `from` bytes or more; how many
/// it refused.
fn refusing(from: usize, f: impl FnOnce()) -> u32 {
    REFUSED.with(|n| n.set(0));
    REFUSE_FROM.with(|r| r.set(from));
    f();
    REFUSE_FROM.with(|r| r.set(usize::MAX));
    REFUSED.with(Cell::get)
}

/* ---- the stand-in OSAL: host memory, and streams that do nothing ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: u64,
    fence: i64,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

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
        /* addresses only count up, across heaps too */
        p.bump += (size as u64).div_ceil(4096) * 4096;
        let gpu = heap_base + p.bump;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    /* kept, not dropped: a late reader sees the old bytes, not another's */
    if let Some(old) = with_platform(|p| p.allocs.remove(&m.gpu)) {
        core::mem::forget(old);
    }
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_ptr: *mut c_void, _len: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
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

/// Who lays the texture out: the back end, in tiles, or the GL core, in rows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Storage {
    Owned,
    Linear,
}

/// The Vivante table under another name: the back end owns no layout then
/// (`vivante_table_installed`), and every texture is the GL core's linear
/// chain.
static LINEAR_TABLE: YakoglBackend =
    YakoglBackend { name: c"vivante, linear textures".as_ptr(), ..yakogl::vivante::backend::yakogl_backend_vivante };

/// A fresh back end and context per case.
fn on_gc7000(storage: Storage, case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = match storage {
            Storage::Owned => &yakogl::vivante::backend::yakogl_backend_vivante,
            Storage::Linear => &LINEAR_TABLE,
        };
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
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- the textures --------------------------------------------------------- */

/// How a texture is specified, and the bytes a texel takes, the same in the
/// client's image and in the storage.
#[derive(Clone, Copy, Debug)]
struct Fmt {
    internal: GLenum,
    format: GLenum,
    type_: GLenum,
    bpp: u32,
}

const fn fmt(internal: GLenum, format: GLenum, type_: GLenum, bpp: u32) -> Fmt {
    Fmt { internal, format, type_, bpp }
}

const RGBA8: Fmt = fmt(GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4);
const FORMATS: [Fmt; 7] = [
    RGBA8,
    fmt(GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
    fmt(GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, 4),
    fmt(GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, 8),
    fmt(GL_R16F, GL_RED, GL_HALF_FLOAT, 2),
    fmt(GL_LUMINANCE_ALPHA, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE, 2),
    fmt(GL_LUMINANCE, GL_LUMINANCE, GL_UNSIGNED_BYTE, 1),
];

#[derive(Clone, Copy, Debug)]
struct Shape {
    target: GLenum,
    w: u32,
    h: u32,
    /// Faces, array layers or level 0's slices.
    d: u32,
}

const fn shape(target: GLenum, w: u32, h: u32, d: u32) -> Shape {
    Shape { target, w, h, d }
}

/// Level 1 of each is larger than the few rows the filter may ask for.
const LARGE: [Shape; 5] = [
    shape(GL_TEXTURE_2D, 131, 95, 1),
    shape(GL_TEXTURE_2D, 128, 64, 1),
    shape(GL_TEXTURE_CUBE_MAP, 77, 77, 6),
    shape(GL_TEXTURE_2D_ARRAY, 67, 93, 3),
    shape(GL_TEXTURE_3D, 61, 45, 7),
];

impl Shape {
    fn levels(self) -> u32 {
        let depth = if self.target == GL_TEXTURE_3D { self.d } else { 1 };
        self.w.max(self.h).max(depth).ilog2() + 1
    }

    /// Width, height and layers of level `l`.
    fn level(self, l: u32) -> (u32, u32, u32) {
        let side = |v: u32| (v >> l).max(1);
        (side(self.w), side(self.h), if self.target == GL_TEXTURE_3D { side(self.d) } else { self.d })
    }

    fn level_bytes(self, l: u32, f: Fmt) -> usize {
        let (w, h, d) = self.level(l);
        (w * h * d * f.bpp) as usize
    }
}

fn error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// Level 0: every texel its own value. Halves are of both signs, finite and
/// not subnormal: an upload into linear storage makes those zero.
fn base_texels(f: Fmt, s: Shape) -> Vec<u8> {
    let mixed = |i: usize| (i as u32 + 1).wrapping_mul(2_654_435_761) >> 13;
    let n = s.level_bytes(0, f);
    if f.type_ == GL_HALF_FLOAT {
        return (0..n / 2).flat_map(|i| (mixed(i) as u16 & 0xbfff | 0x2000).to_le_bytes()).collect();
    }
    (0..n).map(|i| mixed(i) as u8).collect()
}

/// A new texture of level 0 alone, bound to its target.
fn upload(f: Fmt, s: Shape, base: &[u8]) -> GLuint {
    let (w, h, d, ifmt) = (s.w as GLsizei, s.h as GLsizei, s.d as GLsizei, f.internal as GLint);
    let mut name = 0;
    // SAFETY: plain GL calls; `base` holds the image, tightly packed.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glBindTexture(s.target, name);
        match s.target {
            GL_TEXTURE_2D => glTexImage2D(s.target, 0, ifmt, w, h, 0, f.format, f.type_, base.as_ptr().cast()),
            GL_TEXTURE_CUBE_MAP => {
                for (face, px) in (GL_TEXTURE_CUBE_MAP_POSITIVE_X..).zip(base.chunks_exact(base.len() / 6)) {
                    glTexImage2D(face, 0, ifmt, w, h, 0, f.format, f.type_, px.as_ptr().cast());
                }
            }
            _ => glTexImage3D(s.target, 0, ifmt, w, h, d, 0, f.format, f.type_, base.as_ptr().cast()),
        }
    }
    assert_eq!(error(), GL_NO_ERROR, "{f:?} {s:?}: the upload");
    name
}

/// New texels for level 0 of the bound texture; the other levels stay.
fn replace_level_0(f: Fmt, s: Shape, base: &[u8]) {
    let (w, h, d) = (s.w as GLsizei, s.h as GLsizei, s.d as GLsizei);
    let (first, images) = match s.target {
        GL_TEXTURE_CUBE_MAP => (GL_TEXTURE_CUBE_MAP_POSITIVE_X, 6),
        target => (target, 1),
    };
    for (target, px) in (first..).zip(base.chunks_exact(base.len() / images)) {
        let px = px.as_ptr().cast();
        // SAFETY: plain GL calls; `px` holds the image, tightly packed.
        unsafe {
            if matches!(s.target, GL_TEXTURE_2D_ARRAY | GL_TEXTURE_3D) {
                glTexSubImage3D(target, 0, 0, 0, 0, w, h, d, f.format, f.type_, px);
            } else {
                glTexSubImage2D(target, 0, 0, 0, w, h, f.format, f.type_, px);
            }
        }
    }
    assert_eq!(error(), GL_NO_ERROR, "{f:?} {s:?}: the new level 0");
}

fn generate_mipmap(s: Shape) {
    // SAFETY: a plain GL call.
    unsafe { glGenerateMipmap(s.target) };
}

fn texture(name: GLuint) -> &'static GlTexture {
    &yakogl::gl::context::current().expect("the context").objs_ref().textures[name as usize]
}

/// Every level of texture `name` as rows, layers back to back.
fn chain(storage: Storage, name: GLuint, f: Fmt, s: Shape) -> Vec<Vec<u8>> {
    let t = texture(name);
    assert_eq!(u32::from(t.chain_levels), s.levels(), "{f:?} {s:?}: the store holds the chain");
    let type_ = match s.target {
        GL_TEXTURE_CUBE_MAP => GLES_TEXTYPE_CUBE,
        GL_TEXTURE_2D_ARRAY => GLES_TEXTYPE_2D_ARRAY,
        GL_TEXTURE_3D => GLES_TEXTYPE_3D,
        _ => GLES_TEXTYPE_2D,
    };
    let bind = GlesTextureBind {
        type_,
        layers: t.layers.max(1),
        mip_levels: t.chain_levels,
        bytes: t.mem.size as u32,
        ..yakogl::gl::draw::texture_bind_2d(t)
    };
    assert_eq!(bind.owned != 0, storage == Storage::Owned, "{f:?} {s:?}, {storage:?}");
    let level = |l: u32| {
        let (w, h, _) = s.level(l);
        let row = (w * f.bpp) as usize;
        let mut out = vec![0u8; s.level_bytes(l, f)];
        if storage == Storage::Linear {
            let pitch = t.level_pitch_at(l) as usize * f.bpp as usize;
            for (y, line) in out.chunks_exact_mut(row).enumerate() {
                let at = t.level_off[l as usize] as usize + y * pitch;
                assert!(at + row <= t.mem.size, "the row lies in the storage");
                // SAFETY: inside the allocation, checked above.
                unsafe { core::ptr::copy_nonoverlapping((t.mem.cpu as *const u8).add(at), line.as_mut_ptr(), row) };
            }
            return out;
        }
        for (layer, slice) in out.chunks_exact_mut(row * h as usize).enumerate() {
            let r = TexelRect { level: l as u8, layer: layer as u32, x: 0, y: 0, w, h, ..Default::default() };
            // SAFETY: `slice` holds the level's rows; the binding is the texture's storage.
            assert!(unsafe { read_texels(&bind, &r, slice.as_mut_ptr(), row as u32) }, "{f:?} {s:?}: level {l}");
        }
        out
    };
    (0..s.levels()).map(level).collect()
}

/// The chain glGenerateMipmap makes of `base` with the heap refusing requests
/// of `refuse_from` bytes or more.
fn generated(storage: Storage, f: Fmt, s: Shape, base: &[u8], refuse_from: usize) -> Vec<Vec<u8>> {
    let name = upload(f, s, base);
    refusing(refuse_from, || generate_mipmap(s));
    assert_eq!(error(), GL_NO_ERROR, "{f:?} {s:?}, {storage:?}, requests from {refuse_from} bytes refused");
    let levels = chain(storage, name, f, s);
    // SAFETY: a plain GL call.
    unsafe { glDeleteTextures(1, &name) };
    levels
}

fn assert_same(got: &[Vec<u8>], want: &[Vec<u8>], what: &str) {
    for (l, (got, want)) in got.iter().zip(want).enumerate() {
        let wrong = got.iter().zip(want).position(|(g, w)| g != w);
        assert_eq!((got.len(), wrong), (want.len(), None), "{what}: level {l}'s first wrong byte");
    }
    assert_eq!(got.len(), want.len(), "{what}: levels");
}

/// Every format on every shape of `shapes` whose chain the CPU makes.
fn for_each(shapes: &[Shape], mut case: impl FnMut(Fmt, Shape)) {
    for &s in shapes {
        for f in FORMATS {
            if s.target != GL_TEXTURE_2D || f.internal != GL_RGBA8 {
                case(f, s);
            }
        }
    }
}

/// The chains the linear storage's filter makes, in [`for_each`]'s order.
fn linear_chains(shapes: &[Shape]) -> Vec<Vec<Vec<u8>>> {
    let mut chains = Vec::new();
    on_gc7000(Storage::Linear, || {
        for_each(shapes, |f, s| {
            chains.push(generated(Storage::Linear, f, s, &base_texels(f, s), usize::MAX));
        });
    });
    chains
}

/* ---- the cases ------------------------------------------------------------ */

#[test]
fn a_heap_without_room_for_a_level_makes_the_same_chain() {
    let mut linear = linear_chains(&LARGE).into_iter();
    on_gc7000(Storage::Owned, || {
        for_each(&LARGE, |f, s| {
            let base = base_texels(f, s);
            let large = generated(Storage::Owned, f, s, &base, usize::MAX);
            assert!(large[0] == base, "{f:?} {s:?}: level 0 is the upload");
            assert_same(&large, &linear.next().expect("a linear chain"), &format!("{f:?} {s:?}, a large heap"));
            let small = generated(Storage::Owned, f, s, &base, s.level_bytes(1, f));
            assert_same(&small, &large, &format!("{f:?} {s:?}, a small heap"));
        });
    });
}

/// Sides of one texel, which are not halved, and levels of fewer rows than a
/// band.
#[test]
fn short_bands_make_the_linear_filters_chain() {
    let shapes = [
        shape(GL_TEXTURE_2D, 37, 1, 1),
        shape(GL_TEXTURE_2D, 1, 37, 1),
        shape(GL_TEXTURE_2D, 9, 3, 1),
        shape(GL_TEXTURE_CUBE_MAP, 5, 5, 6),
        shape(GL_TEXTURE_2D_ARRAY, 3, 9, 4),
        shape(GL_TEXTURE_3D, 5, 3, 7),
        shape(GL_TEXTURE_3D, 9, 7, 1),
        shape(GL_TEXTURE_3D, 1, 1, 9),
        shape(GL_TEXTURE_3D, 1, 9, 2),
    ];
    let mut linear = linear_chains(&shapes).into_iter();
    on_gc7000(Storage::Owned, || {
        for_each(&shapes, |f, s| {
            let got = generated(Storage::Owned, f, s, &base_texels(f, s), usize::MAX);
            assert_same(&got, &linear.next().expect("a linear chain"), &format!("{f:?} {s:?}"));
        });
    });
}

#[test]
fn a_refused_small_buffer_is_out_of_memory_and_writes_no_level() {
    on_gc7000(Storage::Owned, || {
        for_each(&LARGE, |f, s| {
            /* the chain is there, so that the second call only filters; it
             * would make other levels, of another level 0 */
            let mut base = base_texels(f, s);
            let name = upload(f, s, &base);
            generate_mipmap(s);
            assert_eq!(error(), GL_NO_ERROR, "{f:?} {s:?}: the setup");
            base.rotate_left(64);
            replace_level_0(f, s, &base);
            let before = chain(Storage::Owned, name, f, s);
            assert_eq!(refusing(0, || generate_mipmap(s)), 1, "{f:?} {s:?}: one buffer is asked for");
            assert_eq!(error(), GL_OUT_OF_MEMORY, "{f:?} {s:?}");
            assert_same(&chain(Storage::Owned, name, f, s), &before, &format!("{f:?} {s:?}"));
            generate_mipmap(s);
            assert_eq!(error(), GL_NO_ERROR, "{f:?} {s:?}: the same call with memory");
            assert!(chain(Storage::Owned, name, f, s)[1] != before[1], "{f:?} {s:?}: level 1 is made anew");
        });
    });
}
