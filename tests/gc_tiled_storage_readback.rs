// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the CPU reads a texture whose storage
//! the back end owns from its one TILED resource (issue #24,
//! docs/notes/gc-tiled-storage.md section 2 row 11, section 5 row 5).
//!
//! glReadPixels of a framebuffer whose colour attachment is a level of an
//! owned texture reads through the `read_texels` hook
//! (`vivante::storage::gc_read_texels`): the hook waits for the kicks that
//! write the texture, invalidates the tiles it reads and untiles the
//! rectangle. For a cube face's level, an array layer, a 3D slice and an
//! RGBA16F texture wider than the GL core's read chunk this file reads an
//! odd rectangle back
//!
//! - after a CPU upload (glTexImage*, glTexStorage3D + glTexSubImage3D):
//!   the texels uploaded;
//! - after a render into it: the texels the GPU wrote into the tiled
//!   resource. For the RGBA16F texture that case is ignored until the item
//!   tiled-render lands: a 64-bit target still renders into
//!   `wide_target`'s shadow, which is untiled over the owned storage.
//!
//! The array's level 1, defined after level 0, makes the GL core re-lay the
//! storage keeping level 0 (row 15): its layers come out of the old layout
//! and go into the new one through the texel hooks too.
//!
//! The host OSAL runs no GPU. Its stand-in "renders" instead: before a draw
//! into the texture, the test arms tiled texels (4x4 tiles at the layout's
//! offsets, the pixel engine's B,G,R,A for RGBA8) that reach the storage
//! only when the kick is waited for, so a read that skipped the wait would
//! see the uploaded texels. One test calls the hook itself with the kick
//! still being recorded: its own wait submits and waits. The last one
//! blits between two owned textures (row 12): the source untiled, the
//! destination untiled, blitted and tiled back.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_readback
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{read_texels, GlesTextureBind, TexelRect, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA8};
use yakogl::backend::{GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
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

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/* ---- the textures ------------------------------------------------------- */

/// One owned texture, and the level and layer of it this file reads.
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
    /// The level and layer (cube face, array layer, 3D slice) attached and
    /// read, and the rectangle read of it.
    level: u32,
    layer: u32,
    rect: (u32, u32, u32, u32),
}

impl Tex {
    fn layout(&self) -> Layout {
        owned::owned_layout(self.kind, self.bpp, self.w, self.h, self.layers, self.levels, owned::PAD_X)
            .expect("a layout")
    }
}

/// Level 1 of face 3 (-Y) of a mipmapped RGBA8 cube.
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
    rect: (1, 2, 5, 3),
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
    rect: (3, 1, 19, 9),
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
    rect: (1, 3, 6, 5),
};

/// An RGBA16F 2D texture wider than the 64 texels glReadPixels untiles at
/// a time, read across that boundary.
const HALF: Tex = Tex {
    id: 4,
    target: GL_TEXTURE_2D,
    kind: Kind::Tex2D,
    type_: GLES_TEXTYPE_2D,
    internal: GL_RGBA16F,
    data_type: GL_HALF_FLOAT,
    texfmt: GLES_TEXFMT_RGBA16F,
    bpp: 8,
    w: 100,
    h: 6,
    layers: 1,
    levels: 1,
    level: 0,
    layer: 0,
    rect: (2, 1, 97, 3),
};

/// Layers level `l` of `t` holds: six faces, the array's layers, a volume's
/// halving depth.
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

/// The R,G,B,A bytes of texel (x, y) of layer `layer` of level `l` of `t`,
/// from source `salt` (0 the upload, 1 the render): they name all of
/// those. Halves of 1 + n/1024, exact in a float.
fn texel(t: &Tex, salt: u32, l: u32, layer: u32, x: u32, y: u32) -> Vec<u8> {
    let tag = t.id * 64 + salt * 32 + l * 8 + layer;
    match t.bpp {
        4 => vec![tag as u8, (x + 1) as u8, (y + 1) as u8, 0xa5 ^ salt as u8],
        _ => [tag, x, y, 0x2a].iter().flat_map(|v| ((0x3c00 + v) as u16).to_le_bytes()).collect(),
    }
}

/// The rectangle (`x`, `y`, `w`, `h`) of one layer as GL takes it.
fn image(t: &Tex, l: u32, layer: u32, (x, y, w, h): (u32, u32, u32, u32)) -> Vec<u8> {
    (0..h).flat_map(|j| (0..w).flat_map(move |i| texel(t, 0, l, layer, x + i, y + j))).collect()
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of `bpp`-byte
/// texels: tiles row-major, a tile's texels row-major.
fn tiled_at(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// GPU address of the storage the GL core allocated for texture `name`:
/// the one allocation of the layout's size the uploads made.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// Make `t` on unit 0 and upload every level and layer: a cube and a 2D
/// texture by glTexImage2D, an array by glTexImage3D, a volume by
/// glTexStorage3D and a glTexSubImage3D per slice. Returns the name and the
/// storage's GPU address.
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

/// glReadPixels of `t`'s rectangle from the bound framebuffer, as R,G,B,A
/// texels in `t`'s own bytes (an RGBA16F texel read as floats and turned
/// back into its halves, which the values here keep exact).
fn read_back(t: &Tex) -> Vec<u8> {
    let (x, y, w, h) = t.rect;
    let half = t.bpp == 8;
    let mut out = vec![0xeeu8; (w * h * if half { 16 } else { 4 }) as usize];
    // SAFETY: `out` holds h rows of w pixels of the type's size, PACK_ALIGNMENT 4.
    unsafe {
        glPixelStorei(GL_PACK_ALIGNMENT, 4);
        let ty = if half { GL_FLOAT } else { GL_UNSIGNED_BYTE };
        glReadPixels(x as GLint, y as GLint, w as GLsizei, h as GLsizei, GL_RGBA, ty, out.as_mut_ptr().cast());
    }
    no_error("glReadPixels");
    if !half {
        return out;
    }
    out.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|f| {
            let v = f32::from_ne_bytes(*f);
            assert!((1.0..2.0).contains(&v), "a half of this file: {v}");
            ((0x3c00 + ((v - 1.0) * 1024.0).round() as u32) as u16).to_le_bytes()
        })
        .collect()
}

/// The texels of `t`'s rectangle from source `salt`, row by row.
fn want(t: &Tex, salt: u32) -> Vec<u8> {
    let (x, y, w, h) = t.rect;
    (y..y + h).flat_map(|j| (x..x + w).flat_map(move |i| texel(t, salt, t.level, t.layer, i, j))).collect()
}

/// Arm the stand-in's "GPU" with what the pixel engine writes into `t`'s level and layer at
/// storage `gpu`: render texels (salt 1) tiled at the layout's offsets, an
/// RGBA8 texel's bytes B,G,R,A, then draw one quad into the bound
/// framebuffer. They land when the kick is waited for.
fn render(t: &Tex, gpu: u64) {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";
    let (lw, lh) = level_size(t, t.level);
    /* armed first: the draw's kick may be submitted while it is recorded */
    let layout = t.layout();
    let lv = layout.level[t.level as usize];
    let at = gpu + layout.layer_offset(t.level as u8, t.layer) as u64;
    let mut writes = Vec::new();
    for y in 0..lh {
        for x in 0..lw {
            let mut px = texel(t, 1, t.level, t.layer, x, y);
            if t.bpp == 4 {
                px.swap(0, 2);
            }
            writes.push((at + tiled_at(x, y, lv.padded_width, t.bpp) as u64, px));
        }
    }
    with_platform(|p| p.armed.push(GpuWrite { fence: None, writes }));
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glViewport(0, 0, lw as GLsizei, lh as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The whole case of one texture: upload, read back, render, read back.
fn check(t: &Tex) {
    let (name, gpu) = upload(t);
    attach(t, name);
    assert_eq!(read_back(t), want(t, 0), "texture {}: the rectangle after the upload", t.id);
    render(t, gpu);
    assert_eq!(read_back(t), want(t, 1), "texture {}: the rectangle after the render", t.id);
}

#[test]
fn a_cube_face_level_reads_back_untiled_after_an_upload_and_a_render() {
    on_gc7000(|| check(&CUBE));
}

#[test]
fn an_array_layer_reads_back_untiled_after_an_upload_and_a_render() {
    on_gc7000(|| check(&ARRAY));
}

#[test]
fn a_3d_slice_reads_back_untiled_after_an_upload_and_a_render() {
    on_gc7000(|| check(&VOLUME));
}

#[test]
fn an_rgba16f_texture_reads_back_untiled_across_the_read_chunk() {
    on_gc7000(|| {
        let (name, _) = upload(&HALF);
        attach(&HALF, name);
        assert_eq!(read_back(&HALF), want(&HALF, 0), "the rectangle after the upload");
    });
}

/// The render half of the RGBA16F case. A 64-bit target is still rendered
/// into `wide_target`'s shadow, whose `retire` untiles the shadow over the
/// owned storage as if it were linear (and the shadow was tiled in from
/// it at the draw): the render's texels are lost. Making an owned target's
/// render land in its tiled resource, with no shadow, is the item
/// tiled-render's (docs/notes/gc-tiled-storage.md section 5 row 4).
#[test]
#[ignore = "until tiled-render: an owned 64-bit target still renders into wide_target's shadow"]
fn an_rgba16f_texture_reads_back_its_render_untiled() {
    on_gc7000(|| check(&HALF));
}

/// The hook's own wait: called with the kick that renders the texture
/// still being recorded (no glFlush, no glFinish), it submits and waits
/// for it before untiling, and reads the render's texels.
#[test]
fn the_read_hook_waits_for_the_kick_that_renders_the_texture() {
    on_gc7000(|| {
        let t = &CUBE;
        let (name, gpu) = upload(t);
        attach(t, name);
        let kick = yakogl::vivante::backend::gc_kick_id();
        render(t, gpu);
        assert!(yakogl::vivante::backend::gc_kick_pending(kick), "the render's kick is still to complete");
        let (x, y, w, h) = t.rect;
        let b = GlesTextureBind {
            format: t.texfmt,
            type_: t.type_,
            layers: 6,
            base_gpu: gpu,
            cpu: with_platform(|p| p.allocs[&gpu].mem.as_ptr() as *const c_void),
            width: t.w,
            height: t.h,
            bytes: t.layout().bytes,
            mip_levels: t.levels,
            owned: 1,
            target_kick: kick,
            ..GlesTextureBind::ZERO
        };
        let mut got = vec![0u8; (w * h * t.bpp) as usize];
        let r = TexelRect { level: t.level as u8, layer: t.layer, x, y, w, h };
        // SAFETY: `got` holds h rows of w texels; `b` names the live storage.
        unsafe { read_texels(&b, &r, got.as_mut_ptr(), w * t.bpp) };
        assert!(!yakogl::vivante::backend::gc_kick_pending(kick), "the hook waited for the kick");
        /* the storage's bytes: the pixel engine's B,G,R,A */
        let bgra: Vec<u8> = want(t, 1).chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        assert_eq!(got, bgra, "the render's texels, untiled");
    });
}

/// glBlitFramebuffer between two owned textures: an odd rectangle of the
/// cube face's level is untiled from the read framebuffer's texture and
/// tiled into the array layer of the draw framebuffer's, which keeps its
/// texels around the rectangle.
#[test]
fn a_blit_between_owned_textures_untiles_its_source_and_tiles_its_destination() {
    on_gc7000(|| {
        let (cube, _) = upload(&CUBE);
        let (array, _) = upload(&ARRAY);
        let read = attach(&CUBE, cube);
        let draw = attach(&ARRAY, array);
        let (sx, sy, w, h) = (1u32, 2u32, 5u32, 3u32);
        let (dx, dy) = (7u32, 4u32);
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
            let (sx, sy, dx, dy, w, h) = (sx as GLint, sy as GLint, dx as GLint, dy as GLint, w as GLint, h as GLint);
            glBlitFramebuffer(sx, sy, sx + w, sy + h, dx, dy, dx + w, dy + h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            no_error("glBlitFramebuffer");
            glBindFramebuffer(GL_FRAMEBUFFER, draw);
        }
        let (lw, lh) = level_size(&ARRAY, ARRAY.level);
        let whole = Tex { rect: (0, 0, lw, lh), ..ARRAY };
        let want: Vec<u8> = (0..lh)
            .flat_map(|y| {
                (0..lw).flat_map(move |x| {
                    if (dx..dx + w).contains(&x) && (dy..dy + h).contains(&y) {
                        texel(&CUBE, 0, CUBE.level, CUBE.layer, x - dx + sx, y - dy + sy)
                    } else {
                        texel(&ARRAY, 0, ARRAY.level, ARRAY.layer, x, y)
                    }
                })
            })
            .collect();
        assert_eq!(read_back(&whole), want, "the array layer after the blit");
    });
}
