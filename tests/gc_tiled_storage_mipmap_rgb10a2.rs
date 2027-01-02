// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): glGenerateMipmap
//! of a GL_RGB10_A2 texture whose storage the back end owns (issue #24,
//! docs/notes/gc-tiled-storage.md section 2 row 8).
//!
//! The texture is one 4x4-tiled resource of 10/10/10/2 words and the GPU
//! chain is not offered it, so the GL core filters it: each level read
//! untiled, averaged field by field (round half up) and tiled back, never
//! addressed as linear rows. A one-value and a varying image of a 2D
//! texture (POT and NPOT), a cube, a 2D array and a 3D texture are uploaded,
//! glGenerateMipmap is called and every texel of every level is read out of
//! the storage with `owned::read_rect` and compared with a box filter
//! computed here.
//!
//! The last test does the one-value check for every colour format
//! glGenerateMipmap takes, on every target: a filter that addressed the
//! tiles as rows would leave texels of the levels unwritten or misplaced.
//! An RGBA8 2D texture is left out: its chain is drawn by the GPU
//! (tests/gc_tiled_storage_mipmap.rs) and the host OSAL renders nothing.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_mipmap_rgb10a2
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind};

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_mip3d.rs) -------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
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
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage, and for every test of this file */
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
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing -------------------------------------------------------- */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// How a texture is specified: its internal format, format and type, and the
/// bytes a texel takes as the client gives it and in the storage.
#[derive(Clone, Copy)]
struct Fmt {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    type_: GLenum,
    stored: u32,
}

const RGB10A2: Fmt =
    Fmt { name: "RGB10_A2", internal: GL_RGB10_A2, format: GL_RGBA, type_: GL_UNSIGNED_INT_2_10_10_10_REV, stored: 4 };

#[derive(Clone, Copy)]
struct Shape {
    kind: Kind,
    w: u32,
    h: u32,
    /// Faces, array layers or level 0's slices.
    d: u32,
}

const fn shape(kind: Kind, w: u32, h: u32, d: u32) -> Shape {
    Shape { kind, w, h, d }
}

impl Shape {
    fn levels(&self) -> u32 {
        let depth = if self.kind == Kind::Tex3D { self.d } else { 1 };
        self.w.max(self.h).max(depth).ilog2() + 1
    }

    /// Width, height and layers of level `l`.
    fn level(&self, l: u32) -> (u32, u32, u32) {
        let half = |v: u32| (v >> l).max(1);
        (half(self.w), half(self.h), if self.kind == Kind::Tex3D { half(self.d) } else { self.d })
    }
}

/// Upload `base` (level 0, layers back to back) as a new texture, make its
/// chain and return every level's texels as stored, untiled: one `Vec` a
/// level, layers back to back.
fn generated(f: Fmt, s: Shape, base: &[u8]) -> Vec<Vec<u8>> {
    let name = format!("{} {:?} {}x{}x{}", f.name, s.kind, s.w, s.h, s.d);
    let layout =
        owned::owned_layout(s.kind, f.stored, s.w, s.h, s.d, s.levels() as u8, owned::PAD_X).expect("an owned layout");
    let bytes = layout.bytes as usize;
    let before = allocations();
    let (w, h, d) = (s.w as GLsizei, s.h as GLsizei, s.d as GLsizei);
    let (ifmt, face) = (f.internal as GLint, base.len() / s.d as usize);
    let mut tex: GLuint = 0;
    // SAFETY: plain GL calls; `base` holds level 0's texels, `face` bytes a layer.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        let target = match s.kind {
            Kind::Tex2D => GL_TEXTURE_2D,
            Kind::Cube => GL_TEXTURE_CUBE_MAP,
            Kind::Array2D => GL_TEXTURE_2D_ARRAY,
            Kind::Tex3D => GL_TEXTURE_3D,
        };
        glBindTexture(target, tex);
        match s.kind {
            Kind::Tex2D => glTexImage2D(target, 0, ifmt, w, h, 0, f.format, f.type_, base.as_ptr().cast()),
            Kind::Cube => {
                for k in 0..6 {
                    let px = base[k * face..].as_ptr().cast();
                    let t = GL_TEXTURE_CUBE_MAP_POSITIVE_X + k as GLenum;
                    glTexImage2D(t, 0, ifmt, w, h, 0, f.format, f.type_, px);
                }
            }
            _ => glTexImage3D(target, 0, ifmt, w, h, d, 0, f.format, f.type_, base.as_ptr().cast()),
        }
        no_error(&format!("{name}: glTexImage"));
        glGenerateMipmap(target);
        no_error(&format!("{name}: glGenerateMipmap"));
        glFinish();
    }
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "{name}: one allocation of the layout's {bytes} bytes: {new:x?}");
    let storage = with_platform(|p| {
        let a = &p.allocs[&new[0].0];
        // SAFETY: inside the allocation, which is at least `bytes` long.
        unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, bytes) }.to_vec()
    });
    // SAFETY: a plain GL call.
    unsafe { glDeleteTextures(1, &tex) };
    (0..s.levels())
        .map(|l| {
            let (lw, lh, ld) = s.level(l);
            let row = (lw * f.stored) as usize;
            let mut out = vec![0u8; row * (lh * ld) as usize];
            for (z, slab) in out.chunks_exact_mut(row * lh as usize).enumerate() {
                owned::read_rect(&layout, &storage, l as u8, z as u32, 0, 0, lw, lh, slab, row);
            }
            out
        })
        .collect()
}

/* ---- RGB10_A2 ------------------------------------------------------------- */

fn pack(c: [u32; 4]) -> u32 {
    c[0] | c[1] << 10 | c[2] << 20 | c[3] << 30
}

fn unpack(w: u32) -> [u32; 4] {
    [w & 0x3ff, (w >> 10) & 0x3ff, (w >> 20) & 0x3ff, w >> 30]
}

/// The box of level `l` over level `l - 1`'s words: 2 texels along a side
/// that halves (a 3D texture's depth too), each field rounded half up.
fn filter(s: Shape, l: u32, src: &[u32]) -> Vec<u32> {
    let ((sw, sh, sd), (dw, dh, dd)) = (s.level(l - 1), s.level(l));
    let side = |from: u32, halves: bool| if halves && from > 1 { 2 } else { 1 };
    let (bx, by, bz) = (side(sw, true), side(sh, true), side(sd, s.kind == Kind::Tex3D));
    let mut out = Vec::new();
    for z in 0..dd {
        for y in 0..dh {
            for x in 0..dw {
                let mut sum = [0u32; 4];
                for k in 0..bx * by * bz {
                    let (kx, ky, kz) = (k % bx, k / bx % by, k / (bx * by));
                    let at = ((z * bz + kz) * sh + y * by + ky) * sw + x * bx + kx;
                    for (a, b) in sum.iter_mut().zip(unpack(src[at as usize])) {
                        *a += b;
                    }
                }
                let n = bx * by * bz;
                out.push(pack(sum.map(|v| (v + n / 2) / n)));
            }
        }
    }
    out
}

/// Both images of an RGB10_A2 texture of shape `s`.
fn rgb10a2(s: Shape) {
    let texels = s.w * s.h * s.d;
    let one = vec![pack([0x155, 0x2aa, 0x3c1, 2]); texels as usize];
    /* every field of its own, and different in every texel's neighbours */
    let varying: Vec<u32> = (0..texels).map(|i| i.wrapping_add(1).wrapping_mul(2_654_435_761)).collect();
    on_gc7000(|| {
        for (image, base) in [("one-value", one), ("varying", varying)] {
            let bytes: Vec<u8> = base.iter().flat_map(|w| w.to_le_bytes()).collect();
            let got = generated(RGB10A2, s, &bytes);
            let mut want = base;
            for (l, level) in got.iter().enumerate() {
                if l > 0 {
                    want = filter(s, l as u32, &want);
                }
                let level: Vec<u32> = level.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
                assert_eq!(level.len(), want.len(), "{image}: level {l}'s size");
                if let Some(i) = (0..want.len()).find(|&i| level[i] != want[i]) {
                    panic!(
                        "{image}: level {l} texel {i} of {}: got {:x?}, want {:x?}",
                        want.len(),
                        unpack(level[i]),
                        unpack(want[i])
                    );
                }
            }
        }
    });
}

#[test]
fn rgb10a2_2d() {
    rgb10a2(shape(Kind::Tex2D, 16, 16, 1));
}

#[test]
fn rgb10a2_2d_npot() {
    rgb10a2(shape(Kind::Tex2D, 21, 6, 1));
}

#[test]
fn rgb10a2_cube() {
    rgb10a2(shape(Kind::Cube, 16, 16, 6));
}

#[test]
fn rgb10a2_2d_array() {
    rgb10a2(shape(Kind::Array2D, 16, 8, 3));
}

#[test]
fn rgb10a2_3d() {
    rgb10a2(shape(Kind::Tex3D, 16, 8, 4));
}

/* ---- every format ---------------------------------------------------------- */

/// The colour formats glGenerateMipmap takes, one value a texture; SRGB8 and
/// R32F it refuses.
#[test]
fn one_value_of_every_format() {
    const fn f(name: &'static str, internal: GLenum, format: GLenum, type_: GLenum, stored: u32) -> Fmt {
        Fmt { name, internal, format, type_, stored }
    }
    const U8: GLenum = GL_UNSIGNED_BYTE;
    const HALF: GLenum = GL_HALF_FLOAT;
    /* 0.5, 0.25, 1.0 and 2.0 as halves */
    const HALVES: &[u8] = &[0x00, 0x38, 0x00, 0x34, 0x00, 0x3c, 0x00, 0x40];
    const BYTES: &[u8] = &[0x35, 0x8a, 0xc1, 0x77];
    let formats: [(Fmt, &[u8]); 17] = [
        (f("RGBA8", GL_RGBA8, GL_RGBA, U8, 4), BYTES),
        (f("RGB8", GL_RGB8, GL_RGB, U8, 4), &BYTES[..3]),
        (f("RGB565", GL_RGB565, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, 4), &BYTES[..2]),
        (f("RGBA4", GL_RGBA4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, 4), &BYTES[..2]),
        (f("RGB5_A1", GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1, 4), &BYTES[..2]),
        (f("R8", GL_R8, GL_RED, U8, 4), &BYTES[..1]),
        (f("RG8", GL_RG8, GL_RG, U8, 4), &BYTES[..2]),
        (f("BGRA", GL_BGRA_EXT, GL_BGRA_EXT, U8, 4), BYTES),
        (f("RGB16F", GL_RGB16F, GL_RGB, HALF, 8), &HALVES[..6]),
        (f("SRGB8_ALPHA8", GL_SRGB8_ALPHA8, GL_RGBA, U8, 4), BYTES),
        (f("LUMINANCE", GL_LUMINANCE, GL_LUMINANCE, U8, 1), &BYTES[..1]),
        (f("ALPHA", GL_ALPHA, GL_ALPHA, U8, 1), &BYTES[..1]),
        (f("LUMINANCE_ALPHA", GL_LUMINANCE_ALPHA, GL_LUMINANCE_ALPHA, U8, 2), &BYTES[..2]),
        (f("RGBA16F", GL_RGBA16F, GL_RGBA, HALF, 8), HALVES),
        (f("RG16F", GL_RG16F, GL_RG, HALF, 8), &HALVES[..4]),
        (f("R16F", GL_R16F, GL_RED, HALF, 2), &HALVES[..2]),
        (RGB10A2, BYTES),
    ];
    let shapes = [
        shape(Kind::Tex2D, 16, 16, 1),
        shape(Kind::Cube, 16, 16, 6),
        shape(Kind::Array2D, 16, 8, 3),
        shape(Kind::Tex3D, 16, 8, 4),
    ];
    /* the formats held as RGBA8, whose 2D chain the GPU draws */
    let gpu_2d = ["RGBA8", "RGB8", "RGB565", "RGBA4", "RGB5_A1", "R8", "RG8", "BGRA"];
    on_gc7000(|| {
        let mut wrong = Vec::new();
        for (fmt, texel) in formats {
            for s in shapes {
                if s.kind == Kind::Tex2D && gpu_2d.contains(&fmt.name) {
                    continue;
                }
                let levels = generated(fmt, s, &texel.repeat((s.w * s.h * s.d) as usize));
                let stored = levels[0][..fmt.stored as usize].to_vec();
                assert!(stored.iter().any(|&b| b != 0), "{}: level 0 holds the value", fmt.name);
                for (l, level) in levels.iter().enumerate() {
                    if level.chunks_exact(stored.len()).any(|t| t != stored) {
                        wrong.push(format!("{} {:?} level {l}", fmt.name, s.kind));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "levels that are not level 0's one value: {wrong:#?}");
        /* not renderable and not filterable (ES 3.0.6 3.8.10.5): no chain */
        for (name, ifmt, format, type_) in [("SRGB8", GL_SRGB8, GL_RGB, U8), ("R32F", GL_R32F, GL_RED, GL_FLOAT)] {
            let mut tex: GLuint = 0;
            // SAFETY: plain GL calls; no texels are given.
            unsafe {
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, 16, 16, 0, format, type_, core::ptr::null());
                no_error(&format!("{name}: glTexImage2D"));
                glGenerateMipmap(GL_TEXTURE_2D);
                assert_eq!(glGetError(), GL_INVALID_OPERATION, "{name}: glGenerateMipmap");
                glDeleteTextures(1, &tex);
            }
        }
    });
}
