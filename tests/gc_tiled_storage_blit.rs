// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): glBlitFramebuffer to and
//! from the attachments of owned tiled storage (issue #24,
//! docs/notes/gc-tiled-storage.md section 5 row 12).
//!
//! With `vivante::owned::set_enabled(true)` a mipmapped cube, a 2D array, a
//! 3D texture and a 64-bit texel texture are one TILED resource. The GL
//! core's blit is a CPU copy over linear images, so an owned source is
//! untiled into a scratch first and an owned destination's cut is untiled,
//! blitted and tiled back through the `write_texels` hook. This file checks
//!
//! - a blit from a renderbuffer into level 1 of cube face 3
//!   (`glFramebufferTexture2D`), a layer of a 2D array and a slice of a 3D
//!   texture (`glFramebufferTextureLayer`), at an unaligned rectangle with
//!   NEAREST: the whole storage is what it was but for the rectangle's
//!   tiles, which hold the renderbuffer's pixels;
//! - the same with a scaled LINEAR blit, against the spec's arithmetic;
//! - a blit out of such an attachment, and out of an RGBA16F owned texture,
//!   into a linear 2D texture, NEAREST (equal size and scaled down) and
//!   scaled LINEAR;
//! - a blit after `glGenerateMipmap`: the GL core waits for the chain the
//!   back end drew (`texture::chain_back`), so a blit out of the generated
//!   level reads what the chain wrote, and a blit into it is not overwritten
//!   by the chain landing later. The host OSAL renders nothing, so the test
//!   arms the chain's texels; they reach the storage only when its kick is
//!   waited for.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_blit
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{read_texels, GlesTextureBind, TexelRect, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA8};
use yakogl::backend::{GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs) --------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

/// Bytes the stand-in's "GPU" writes at `gpu` once fence `fence` (the
/// first submit after they were armed) is waited for.
struct GpuWrite {
    fence: Option<i64>,
    writes: Vec<(u64, Vec<u8>)>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The newest fence a wait was asked for: what has completed.
    done: i64,
    armed: Vec<GpuWrite>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The bytes at GPU address `gpu`, `n` of them, inside one allocation.
fn bytes_at(p: &mut Platform, gpu: u64, n: usize) -> &mut [u8] {
    let (base, a) = p.allocs.range_mut(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
    let off = (gpu - base) as usize;
    assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
    // SAFETY: inside the allocation (checked just above).
    unsafe { core::slice::from_raw_parts_mut((a.mem.as_mut_ptr() as *mut u8).add(off), n) }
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
        p.fence += 1;
        let fence = p.fence;
        for w in p.armed.iter_mut().filter(|w| w.fence.is_none()) {
            w.fence = Some(fence);
        }
        fence
    })
}

/// The kick of `fence` completes now: the texels armed for it land.
unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.done = p.done.max(fence);
        let done = p.done;
        let (land, keep): (Vec<GpuWrite>, Vec<GpuWrite>) =
            core::mem::take(&mut p.armed).into_iter().partition(|w| w.fence.is_some_and(|f| f <= done));
        p.armed = keep;
        for w in land {
            for (gpu, bytes) in w.writes {
                bytes_at(p, gpu, bytes.len()).copy_from_slice(&bytes);
            }
        }
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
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
        owned::set_enabled(true);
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
    owned::set_enabled(false);
    let (faults, armed) = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        (core::mem::take(&mut p.faults), core::mem::take(&mut p.armed).len())
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    assert_eq!(armed, 0, "a render's texels never landed: no wait for its kick");
}

/* ---- GL plumbing -------------------------------------------------------- */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- the textures ------------------------------------------------------- */

type Rect = (u32, u32, u32, u32);

/// One owned texture, and the level and layer of it a framebuffer attaches.
#[derive(Clone, Copy)]
struct Tex {
    /// Tells the textures of this file apart in their texels.
    id: u32,
    target: GLenum,
    kind: Kind,
    type_: u8,
    internal: GLenum,
    data_type: GLenum,
    texfmt: u8,
    bpp: u32,
    w: u32,
    h: u32,
    /// An array's layers or a 3D texture's depth; 1 otherwise.
    layers: u32,
    levels: u8,
    level: u32,
    layer: u32,
}

impl Tex {
    fn layout(&self) -> Layout {
        owned::owned_layout(self.kind, self.bpp, self.w, self.h, self.layers, self.levels, owned::PAD_X)
            .expect("a layout")
    }
    /// The attached level's size.
    fn size(&self) -> (u32, u32) {
        level_size(self, self.level)
    }
}

/// Level 1 (8x8) of face 3 (-Y) of a mipmapped RGBA8 cube.
const CUBE: Tex = Tex {
    id: 1,
    target: GL_TEXTURE_CUBE_MAP,
    kind: Kind::Cube,
    type_: GLES_TEXTYPE_CUBE,
    internal: GL_RGBA8,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_RGBA8,
    bpp: 4,
    w: 16,
    h: 16,
    layers: 1,
    levels: 5,
    level: 1,
    layer: 3,
};

/// Layer 2 of level 0 of a mipmapped RGBA8 2D array.
const ARRAY: Tex = Tex {
    id: 2,
    target: GL_TEXTURE_2D_ARRAY,
    kind: Kind::Array2D,
    type_: GLES_TEXTYPE_2D_ARRAY,
    internal: GL_RGBA8,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_RGBA8,
    bpp: 4,
    w: 24,
    h: 12,
    layers: 3,
    levels: 3,
    level: 0,
    layer: 2,
};

/// Slice 2 of level 0 of a mipmapped volume.
const VOLUME: Tex = Tex {
    id: 3,
    target: GL_TEXTURE_3D,
    kind: Kind::Tex3D,
    type_: GLES_TEXTYPE_3D,
    internal: GL_RGBA8,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_RGBA8,
    bpp: 4,
    w: 8,
    h: 8,
    layers: 4,
    levels: 4,
    level: 0,
    layer: 2,
};

/// An RGBA16F 2D texture (64-bit texels are owned).
const HALF: Tex = Tex {
    id: 4,
    target: GL_TEXTURE_2D,
    kind: Kind::Tex2D,
    type_: GLES_TEXTYPE_2D,
    internal: GL_RGBA16F,
    data_type: GL_HALF_FLOAT,
    texfmt: GLES_TEXFMT_RGBA16F,
    bpp: 8,
    w: 20,
    h: 10,
    layers: 1,
    levels: 1,
    level: 0,
    layer: 0,
};

fn level_layers(t: &Tex, l: u32) -> u32 {
    match t.kind {
        Kind::Cube => 6,
        Kind::Array2D => t.layers,
        Kind::Tex3D => (t.layers >> l).max(1),
        Kind::Tex2D => 1,
    }
}

fn level_size(t: &Tex, l: u32) -> (u32, u32) {
    ((t.w >> l).max(1), (t.h >> l).max(1))
}

/// The bytes of texel (x, y) of layer `layer` of level `l` of `t` from
/// source `salt`; they name all of those. RGBA16F halves are 1 + n/1024.
fn texel(t: &Tex, salt: u32, l: u32, layer: u32, x: u32, y: u32) -> Vec<u8> {
    let tag = t.id * 64 + salt * 32 + l * 8 + layer;
    match t.bpp {
        4 => vec![tag as u8, (x * 7 + 1) as u8, (y * 9 + 1) as u8, 0xa5 ^ salt as u8],
        _ => [tag, x, y, 0x2a].iter().flat_map(|v| ((0x3c00 + v) as u16).to_le_bytes()).collect(),
    }
}

/// A 16-bit half (a normal one, as this file makes them) as a float.
fn half(b: &[u8]) -> f64 {
    let v = u16::from_le_bytes([b[0], b[1]]);
    let e = i32::from((v >> 10) & 0x1f);
    2f64.powi(e - 15) * (1.0 + f64::from(v & 0x3ff) / 1024.0)
}

/// A texel as four floats: unorm bytes over 255, halves as they are.
fn decode(t: &Tex, b: &[u8]) -> [f64; 4] {
    if t.bpp == 4 {
        [0, 1, 2, 3].map(|i| f64::from(b[i]) / 255.0)
    } else {
        [0, 1, 2, 3].map(|i| half(&b[2 * i..]))
    }
}

/// The rectangle of one layer as GL takes it.
fn image(t: &Tex, l: u32, layer: u32, (x, y, w, h): Rect) -> Vec<u8> {
    (0..h).flat_map(|j| (0..w).flat_map(move |i| texel(t, 0, l, layer, x + i, y + j))).collect()
}

fn tiled_at(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let a = &p.allocs[&gpu];
        assert!(n <= a.size);
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, n) }.to_vec()
    })
}

/// Make `t` on unit 0 and upload every level and layer (salt 0). Returns
/// the name and the storage's GPU address.
fn upload(t: &Tex) -> (GLuint, u64) {
    let before = allocations();
    let internal = t.internal as GLint;
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        if t.kind == Kind::Tex3D {
            glTexStorage3D(
                t.target,
                GLsizei::from(t.levels),
                t.internal,
                t.w as GLsizei,
                t.h as GLsizei,
                t.layers as GLsizei,
            );
            no_error("glTexStorage3D");
        }
        for l in 0..u32::from(t.levels) {
            let (lw, lh) = level_size(t, l);
            let (wi, hi, li) = (lw as GLsizei, lh as GLsizei, l as GLint);
            match t.kind {
                Kind::Tex2D => {
                    let img = image(t, l, 0, (0, 0, lw, lh));
                    glTexImage2D(t.target, li, internal, wi, hi, 0, GL_RGBA, t.data_type, img.as_ptr().cast());
                }
                Kind::Cube => {
                    for face in 0..6 {
                        let img = image(t, l, face, (0, 0, lw, lh));
                        let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                        glTexImage2D(target, li, internal, wi, hi, 0, GL_RGBA, t.data_type, img.as_ptr().cast());
                    }
                }
                Kind::Array2D => {
                    let img: Vec<u8> = (0..t.layers).flat_map(|k| image(t, l, k, (0, 0, lw, lh))).collect();
                    let d = t.layers as GLsizei;
                    glTexImage3D(t.target, li, internal, wi, hi, d, 0, GL_RGBA, t.data_type, img.as_ptr().cast());
                }
                Kind::Tex3D => {
                    for k in 0..level_layers(t, l) {
                        let img = image(t, l, k, (0, 0, lw, lh));
                        let k = k as GLint;
                        glTexSubImage3D(t.target, li, 0, 0, k, wi, hi, 1, GL_RGBA, t.data_type, img.as_ptr().cast());
                    }
                }
            }
            no_error(&format!("upload of level {l}"));
        }
        let mip = if t.levels > 1 { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(t.target, GL_TEXTURE_MIN_FILTER, mip as GLint);
        glTexParameteri(t.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    no_error("texture");
    let bytes = t.layout().bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for the texture: {new:x?}");
    (name, new[0].0)
}

/// A framebuffer whose colour attachment 0 is `t`'s level and layer.
fn attach(t: &Tex, name: GLuint) -> GLuint {
    let mut fb: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let level = t.level as GLint;
        match t.kind {
            Kind::Tex2D => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t.target, name, level),
            Kind::Cube => glFramebufferTexture2D(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + t.layer,
                name,
                level,
            ),
            Kind::Array2D | Kind::Tex3D => {
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, level, t.layer as GLint)
            }
        }
        no_error("attach");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "texture {} attached", t.id);
    }
    fb
}

/// Texel (x, y) of the renderbuffer source: names both.
fn src_px(x: u32, y: u32) -> [u8; 4] {
    [(x * 16 + 1) as u8, (y * 16 + 2) as u8, 0x5a, 0xc3]
}

/// A 16x12 RGBA8 renderbuffer holding [`src_px`], filled by a CPU blit from
/// a linear texture, as a framebuffer's colour attachment. Returns the
/// framebuffer.
fn renderbuffer_source() -> GLuint {
    let img: Vec<u8> = (0..12).flat_map(|y| (0..16).flat_map(move |x| src_px(x, y))).collect();
    let (mut tex, mut rb, mut from, mut to) = (0, 0, 0, 0);
    // SAFETY: plain GL calls; `img` holds 16x12 texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, 16, 12, 0, GL_RGBA, GL_UNSIGNED_BYTE, img.as_ptr().cast());
        glGenFramebuffers(1, &mut from);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, from);
        glFramebufferTexture2D(GL_READ_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 16, 12);
        glGenFramebuffers(1, &mut to);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, to);
        glFramebufferRenderbuffer(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_DRAW_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "renderbuffer fbo");
        glBlitFramebuffer(0, 0, 16, 12, 0, 0, 16, 12, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    no_error("renderbuffer source");
    to
}

fn blit(read: GLuint, draw: GLuint, s: Rect, d: Rect, filter: GLenum) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
        let g = |v: u32| v as GLint;
        glBlitFramebuffer(
            g(s.0),
            g(s.1),
            g(s.0 + s.2),
            g(s.1 + s.3),
            g(d.0),
            g(d.1),
            g(d.0 + d.2),
            g(d.1 + d.3),
            GL_COLOR_BUFFER_BIT,
            filter,
        );
    }
    no_error("glBlitFramebuffer");
}

/// The value the blit puts at destination pixel (`i`, `j`) of rectangle `d`:
/// the spec's arithmetic, pixel centre mapped into the source rectangle `s`,
/// NEAREST the texel under it, LINEAR the four around it clamped to the
/// rectangle.
fn blit_ref(src: &dyn Fn(u32, u32) -> [f64; 4], s: Rect, d: Rect, linear: bool, i: u32, j: u32) -> [f64; 4] {
    let u = (f64::from(i) + 0.5) * f64::from(s.2) / f64::from(d.2);
    let v = (f64::from(j) + 0.5) * f64::from(s.3) / f64::from(d.3);
    if !linear {
        return src(s.0 + u.floor() as u32, s.1 + v.floor() as u32);
    }
    let (u, v) = (u - 0.5, v - 0.5);
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = (u - x0, v - y0);
    let at = |x: f64, w: u32| (x.max(0.0) as u32).min(w - 1);
    let (xa, xb, ya, yb) = (at(x0, s.2), at(x0 + 1.0, s.2), at(y0, s.3), at(y0 + 1.0, s.3));
    let p = |x: u32, y: u32| src(s.0 + x, s.1 + y);
    let (a, b, c, e) = (p(xa, ya), p(xb, ya), p(xa, yb), p(xb, yb));
    [0, 1, 2, 3].map(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + e[k] * fx) * fy)
}

fn near(got: [f64; 4], want: [f64; 4], tol: f64, what: &str) {
    for k in 0..4 {
        assert!((got[k] - want[k]).abs() <= tol, "{what}: channel {k}: {got:?} against {want:?}");
    }
}

/* ---- a blit into owned storage ----------------------------------------- */

/// Blit rectangle `s` of the renderbuffer into rectangle `d` of `t`'s
/// attachment. NEAREST at equal size: the whole storage is what it was but
/// for the rectangle's tiles, byte for byte. LINEAR scaled: the rectangle's
/// texels follow the arithmetic, and the texels outside it are as they were.
fn blit_into(t: &Tex, s: Rect, d: Rect, linear: bool) {
    let (name, gpu) = upload(t);
    let draw = attach(t, name);
    let read = renderbuffer_source();
    let layout = t.layout();
    let lv = layout.level[t.level as usize];
    let base = layout.layer_offset(t.level as u8, t.layer);
    let before = read_gpu(gpu, layout.bytes as usize);
    let allocs0 = allocations();
    blit(read, draw, s, d, if linear { GL_LINEAR } else { GL_NEAREST });
    let after = read_gpu(gpu, layout.bytes as usize);
    let src = |x: u32, y: u32| src_px(x, y).map(|b| f64::from(b) / 255.0);
    let mut want = before.clone();
    for j in 0..d.3 {
        for i in 0..d.2 {
            let o = base + tiled_at(d.0 + i, d.1 + j, lv.padded_width, 4);
            if linear {
                let v = blit_ref(&src, s, d, true, i, j);
                near(decode(t, &after[o..o + 4]), v, 1.5 / 255.0, &format!("texel ({i}, {j}) of the rectangle"));
                want[o..o + 4].copy_from_slice(&after[o..o + 4]);
            } else {
                want[o..o + 4].copy_from_slice(&src_px(s.0 + i, s.1 + j));
            }
        }
    }
    assert_eq!(after, want, "texture {}: the storage after the blit: the rectangle's tiles alone", t.id);
    let fresh: Vec<_> = allocations().into_iter().filter(|a| !allocs0.contains(a)).collect();
    assert!(fresh.is_empty(), "the blit left an allocation behind: {fresh:x?}");
    /* and the hook reads the rectangle back through the layout */
    let (_, got) = read_level(t, gpu, (0, 0, level_size(t, t.level).0, level_size(t, t.level).1));
    for j in 0..d.3 {
        for i in 0..d.2 {
            let (x, y) = (d.0 + i, d.1 + j);
            let at = ((y * level_size(t, t.level).0 + x) * 4) as usize;
            let o = base + tiled_at(x, y, lv.padded_width, 4);
            assert_eq!(&got[at..at + 4], &after[o..o + 4], "read_texels of ({x}, {y})");
        }
    }
}

/// The attached level of `t` through `read_texels`, rows packed.
fn read_level(t: &Tex, gpu: u64, (x, y, w, h): Rect) -> (Vec<u8>, Vec<u8>) {
    let b = GlesTextureBind {
        format: t.texfmt,
        type_: t.type_,
        layers: if t.kind == Kind::Cube { 6 } else { t.layers as u16 },
        base_gpu: gpu,
        cpu: with_platform(|p| p.allocs[&gpu].mem.as_ptr() as *const c_void),
        width: t.w,
        height: t.h,
        bytes: t.layout().bytes,
        mip_levels: t.levels,
        owned: 1,
        ..GlesTextureBind::ZERO
    };
    let mut got = vec![0u8; (w * h * t.bpp) as usize];
    let r = TexelRect { level: t.level as u8, layer: t.layer, x, y, w, h, ..Default::default() };
    // SAFETY: `got` holds h rows of w texels; `b` names the live storage.
    unsafe { read_texels(&b, &r, got.as_mut_ptr(), w * t.bpp) };
    (Vec::new(), got)
}

#[test]
fn a_blit_into_a_cube_face_level_lands_in_its_tiles() {
    on_gc7000(|| blit_into(&CUBE, (1, 2, 5, 3), (3, 1, 5, 3), false));
}

#[test]
fn a_blit_into_a_2d_array_layer_lands_in_its_tiles() {
    on_gc7000(|| blit_into(&ARRAY, (1, 2, 9, 7), (5, 3, 9, 7), false));
}

#[test]
fn a_blit_into_a_3d_slice_lands_in_its_tiles() {
    on_gc7000(|| blit_into(&VOLUME, (1, 2, 6, 5), (1, 3, 6, 5), false));
}

#[test]
fn a_scaled_linear_blit_into_a_cube_face_level_follows_the_spec() {
    on_gc7000(|| blit_into(&CUBE, (1, 1, 3, 3), (1, 1, 6, 6), true));
}

#[test]
fn a_scaled_linear_blit_into_a_2d_array_layer_follows_the_spec() {
    on_gc7000(|| blit_into(&ARRAY, (1, 2, 5, 3), (5, 3, 10, 6), true));
}

#[test]
fn a_scaled_linear_blit_into_a_3d_slice_follows_the_spec() {
    on_gc7000(|| blit_into(&VOLUME, (2, 1, 3, 3), (1, 1, 7, 5), true));
}

/* ---- a blit out of owned storage --------------------------------------- */

/// Blit rectangle `s` of `t`'s attachment (texels of salt 0) into rectangle
/// `d` of a linear 2D texture of the level's size and read the texture back:
/// the rectangle follows the arithmetic and the rest is the fill.
fn blit_out(t: &Tex, s: Rect, d: Rect, linear: bool) {
    let (name, _gpu) = upload(t);
    let read = attach(t, name);
    let (lw, lh) = t.size();
    let half_t = t.bpp == 8;
    let (mut tex, mut draw) = (0, 0);
    let fill = vec![0x11u8; (lw * lh * t.bpp) as usize];
    // SAFETY: plain GL calls; `fill` holds the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            t.internal as GLint,
            lw as GLsizei,
            lh as GLsizei,
            0,
            GL_RGBA,
            t.data_type,
            fill.as_ptr().cast(),
        );
        glGenFramebuffers(1, &mut draw);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
        glFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_DRAW_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "linear destination");
    }
    no_error("linear destination");
    blit(read, draw, s, d, if linear { GL_LINEAR } else { GL_NEAREST });
    let px = (lw * lh) as usize;
    let mut out = vec![0f32; px * 4];
    let mut bytes = vec![0u8; px * 4];
    // SAFETY: `out` holds the image as floats (a unorm texel reads as its value).
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, draw);
        glPixelStorei(GL_PACK_ALIGNMENT, 4);
        if half_t {
            glReadPixels(0, 0, lw as GLsizei, lh as GLsizei, GL_RGBA, GL_FLOAT, out.as_mut_ptr().cast());
        } else {
            glReadPixels(0, 0, lw as GLsizei, lh as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, bytes.as_mut_ptr().cast());
        }
    }
    no_error("glReadPixels");
    if !half_t {
        out = bytes.iter().map(|&b| f32::from(b) / 255.0).collect();
    }
    let src = |x: u32, y: u32| decode(t, &texel(t, 0, t.level, t.layer, x, y));
    let (fill_v, tol) = if half_t { (0.0, 3e-3) } else { (f64::from(0x11u8) / 255.0, 1.5 / 255.0) };
    for y in 0..lh {
        for x in 0..lw {
            let o = ((y * lw + x) * 4) as usize;
            let got = [0, 1, 2, 3].map(|k| f64::from(out[o + k]));
            let inside = (d.0..d.0 + d.2).contains(&x) && (d.1..d.1 + d.3).contains(&y);
            let want = if inside { blit_ref(&src, s, d, linear, x - d.0, y - d.1) } else { [fill_v; 4] };
            near(got, want, tol, &format!("texture {} pixel ({x}, {y}), inside {inside}", t.id));
        }
    }
}

#[test]
fn a_blit_out_of_a_cube_face_level_into_a_linear_texture() {
    on_gc7000(|| blit_out(&CUBE, (1, 2, 5, 3), (2, 3, 5, 3), false));
}

#[test]
fn a_blit_out_of_a_2d_array_layer_into_a_linear_texture() {
    on_gc7000(|| blit_out(&ARRAY, (3, 1, 17, 9), (2, 1, 17, 9), false));
}

#[test]
fn a_blit_out_of_a_3d_slice_into_a_linear_texture() {
    on_gc7000(|| blit_out(&VOLUME, (1, 3, 6, 5), (1, 1, 6, 5), false));
}

#[test]
fn a_scaled_down_nearest_blit_out_of_an_array_layer() {
    on_gc7000(|| blit_out(&ARRAY, (1, 1, 20, 10), (3, 1, 10, 5), false));
}

#[test]
fn a_scaled_linear_blit_out_of_a_cube_face_level_and_a_3d_slice() {
    on_gc7000(|| blit_out(&CUBE, (1, 1, 4, 3), (0, 0, 8, 7), true));
    on_gc7000(|| blit_out(&VOLUME, (0, 1, 3, 4), (1, 0, 7, 8), true));
}

#[test]
fn a_blit_out_of_an_rgba16f_owned_texture_nearest_and_linear() {
    on_gc7000(|| blit_out(&HALF, (3, 1, 9, 7), (2, 0, 9, 7), false));
    on_gc7000(|| blit_out(&HALF, (2, 1, 4, 3), (1, 1, 8, 6), true));
}

/* ---- a blit after glGenerateMipmap ------------------------------------- */

/// Level 1 of `t`'s face `t.layer` as glGenerateMipmap makes it from the
/// uploaded level 0: the 2x2 box, round half up. (The GL core filters an
/// owned class itself, in the storage; no GPU chain is pending for it. The
/// blit still runs the `chain_back` wait of every CPU access of a texture.)
fn generated_level(t: &Tex) -> Vec<u8> {
    let (lw, lh) = t.size();
    let (pw, ph) = level_size(t, t.level - 1);
    assert_eq!((pw, ph), (lw * 2, lh * 2));
    let mut out = Vec::new();
    for y in 0..lh {
        for x in 0..lw {
            for k in 0..4 {
                let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .iter()
                    .map(|(i, j)| u32::from(texel(t, 0, t.level - 1, t.layer, 2 * x + i, 2 * y + j)[k]))
                    .sum();
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    out
}

fn generate(t: &Tex, name: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(t.target, name);
        glGenerateMipmap(t.target);
    }
    no_error("glGenerateMipmap");
}

#[test]
fn a_blit_out_of_a_generated_level_reads_the_generated_level() {
    on_gc7000(|| {
        let t = &CUBE;
        let (name, _gpu) = upload(t);
        generate(t, name);
        let read = attach(t, name);
        let (lw, lh) = t.size();
        let (mut tex, mut draw) = (0, 0);
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            let (w, h) = (lw as GLsizei, lh as GLsizei);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
            glGenFramebuffers(1, &mut draw);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
            glFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        }
        blit(read, draw, (0, 0, lw, lh), (0, 0, lw, lh), GL_NEAREST);
        let mut out = vec![0u8; (lw * lh * 4) as usize];
        // SAFETY: `out` holds the image.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, draw);
            glPixelStorei(GL_PACK_ALIGNMENT, 4);
            glReadPixels(0, 0, lw as GLsizei, lh as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
        }
        assert_eq!(out, generated_level(t), "the blit read the level glGenerateMipmap made, not the uploaded one");
    });
}

#[test]
fn a_blit_into_a_generated_level_keeps_the_generated_texels_around_it() {
    on_gc7000(|| {
        let t = &CUBE;
        let (name, gpu) = upload(t);
        generate(t, name);
        let draw = attach(t, name);
        let read = renderbuffer_source();
        let mut want = generated_level(t);
        let (s, d) = ((1, 2, 5, 3), (3, 1, 5, 3));
        blit(read, draw, s, d, GL_NEAREST);
        let (lw, lh) = t.size();
        for j in 0..d.3 {
            for i in 0..d.2 {
                let o = (((d.1 + j) * lw + d.0 + i) * 4) as usize;
                want[o..o + 4].copy_from_slice(&src_px(s.0 + i, s.1 + j));
            }
        }
        // SAFETY: plain GL call.
        unsafe { glFinish() };
        let (_, got) = read_level(t, gpu, (0, 0, lw, lh));
        assert_eq!(got, want, "the generated texels around the blit's rectangle, the blit's inside it");
    });
}
