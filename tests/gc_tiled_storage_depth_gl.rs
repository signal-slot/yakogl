// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the GL core lays a depth texture out
//! as the back end's owned SUPER_TILED D24S8 resource and moves its texels
//! through the texel hooks alone (issue #24, item depth-owned-gl,
//! docs/notes/gc-tiled-storage.md).
//!
//! With `vivante::owned::set_enabled(true)` a GL_DEPTH_COMPONENT16, 24,
//! 32F, DEPTH24_STENCIL8 or DEPTH32F_STENCIL8 2D texture, cube or 2D array
//! is asked about as `GLES_TEXFMT_D24S8` (`gl::texture::owned_layout_of`),
//! allocated as `owned::depth_layout` says, and bound as
//! `GLES_TEXBIND_OWNED_DEPTH` with the GL core's R32F format. The reference
//! of every case is the same GL calls with owned storage off: the R32F
//! texels the GL core's linear chain then holds. For each format and target
//! this file checks that
//!
//! - glTexImage2D/3D of every level, or glTexStorage2D/3D and a
//!   glTexSubImage of every level, leave the storage byte-equal to those
//!   reference texels packed into the layout (`owned::write_depth_rect`, the
//!   Z24 of each depth and a zero stencil, zero padding);
//! - a glTexSubImage of a rectangle of one image, from client memory and
//!   from a GL_PIXEL_UNPACK_BUFFER, lands there and nowhere else;
//! - `read_texels` gives back every texel of every level and layer as the
//!   Z24 the reference depth rounds to (depth, stencil and both aspects);
//! - a level 0 of another size lays the texture out again for that size
//!   (redefine), and deleting the textures, and the redefines, leave the
//!   GPU pool as it was (no allocation is left behind);
//! - glGenerateMipmap and glCopyTexSubImage2D into a depth texture are
//!   refused without touching the storage;
//! - a 2D depth texture written by the CPU and then attached as the depth
//!   buffer is its own depth surface: the back end keeps no plane of it,
//!   nothing is seeded into one and nothing resolved back over the texels
//!   (item depth-owned-attach; tests/gc_tiled_storage_depth_rt.rs checks
//!   the depth address).
//!
//! The host OSAL runs no GPU; what the texture unit and the pixel engine
//! make of the resource is the board's to say (item depth-owned-sample and
//! the plan's X2 slices).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_depth_gl
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, GlesTextureBind, TexelAspect, TexelRect, GLES_TEXBIND_OWNED_DEPTH, GLES_TEXFMT_D24S8,
    GLES_TEXFMT_R32F, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_CUBE,
};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_depth_resolve;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Layout};

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_r32f.rs) -------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: usize,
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
        p.kicks += 1;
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

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

/// The live allocations of the stand-in: how many, and their bytes.
fn pool() -> (usize, usize) {
    with_platform(|p| (p.allocs.len(), p.allocs.values().map(|a| a.size).sum()))
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, owned
/// storage `owned_on`, and a fresh 64x64 context; the switch is put back.
fn on_gc7000<R>(owned_on: bool, case: impl FnOnce() -> R) -> R {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let (ctx, was) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage */
        let was = owned::set_enabled(owned_on);
        let c = context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        (c, was)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(was);
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_tiled_storage_upload.rs */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    match r {
        Err(e) => std::panic::resume_unwind(e),
        Ok(v) => {
            assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
            v
        }
    }
}

fn gl_error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn no_error(what: &str) {
    let e = gl_error();
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- formats, targets and texels ---------------------------------------- */

/// A depth internal format with the (format, type) its texels come in.
#[derive(Clone, Copy, Debug)]
struct Fmt {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    type_: GLenum,
}

const FORMATS: [Fmt; 5] = [
    Fmt {
        name: "DEPTH_COMPONENT16",
        internal: GL_DEPTH_COMPONENT16,
        format: GL_DEPTH_COMPONENT,
        type_: GL_UNSIGNED_SHORT,
    },
    Fmt {
        name: "DEPTH_COMPONENT24",
        internal: GL_DEPTH_COMPONENT24,
        format: GL_DEPTH_COMPONENT,
        type_: GL_UNSIGNED_INT,
    },
    Fmt { name: "DEPTH_COMPONENT32F", internal: GL_DEPTH_COMPONENT32F, format: GL_DEPTH_COMPONENT, type_: GL_FLOAT },
    Fmt {
        name: "DEPTH24_STENCIL8",
        internal: GL_DEPTH24_STENCIL8,
        format: GL_DEPTH_STENCIL,
        type_: GL_UNSIGNED_INT_24_8,
    },
    Fmt {
        name: "DEPTH32F_STENCIL8",
        internal: GL_DEPTH32F_STENCIL8,
        format: GL_DEPTH_STENCIL,
        type_: GL_FLOAT_32_UNSIGNED_INT_24_8_REV,
    },
];

impl Fmt {
    /// Bytes of one texel of the source.
    fn bytes(&self) -> usize {
        if self.type_ == GL_UNSIGNED_SHORT {
            2
        } else if self.type_ == GL_FLOAT_32_UNSIGNED_INT_24_8_REV {
            8
        } else {
            4
        }
    }

    /// The source texels of depths `d` (in [0, 1]), stencils `s`.
    fn encode(&self, d: &[f64], s: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(d.len() * self.bytes());
        for (&d, &s) in d.iter().zip(s) {
            match self.type_ {
                GL_UNSIGNED_SHORT => out.extend_from_slice(&((d * 65535.0).round() as u16).to_le_bytes()),
                GL_UNSIGNED_INT => out.extend_from_slice(&((d * 4_294_967_295.0).round() as u32).to_le_bytes()),
                GL_FLOAT => out.extend_from_slice(&(d as f32).to_le_bytes()),
                GL_UNSIGNED_INT_24_8 => {
                    let z = (d * 16_777_215.0).round() as u32;
                    out.extend_from_slice(&((z << 8) | u32::from(s)).to_le_bytes())
                }
                _ => {
                    out.extend_from_slice(&(d as f32).to_le_bytes());
                    out.extend_from_slice(&u32::from(s).to_le_bytes());
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Tex2D,
    Cube,
    Array,
}

const TARGETS: [Target; 3] = [Target::Tex2D, Target::Cube, Target::Array];

const FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
];

impl Target {
    fn gl(self) -> GLenum {
        match self {
            Target::Tex2D => GL_TEXTURE_2D,
            Target::Cube => GL_TEXTURE_CUBE_MAP,
            Target::Array => GL_TEXTURE_2D_ARRAY,
        }
    }

    fn type_(self) -> u8 {
        match self {
            Target::Tex2D => GLES_TEXTYPE_2D,
            Target::Cube => GLES_TEXTYPE_CUBE,
            Target::Array => GLES_TEXTYPE_2D_ARRAY,
        }
    }

    /// Level 0's size: sides off the 64-texel super-tile, an odd array.
    fn size(self) -> (u32, u32) {
        match self {
            Target::Tex2D => (13, 7),
            Target::Cube => (8, 8),
            Target::Array => (9, 5),
        }
    }

    /// Images a level holds.
    fn layers(self) -> u32 {
        match self {
            Target::Tex2D => 1,
            Target::Cube => 6,
            Target::Array => 3,
        }
    }
}

const LEVELS: u32 = 2;

/// The depth the test gives texel (x, y) of image `k` of level `l`, seed
/// `seed`: spread over (0.05, 0.95).
fn depth(seed: u32, l: u32, k: u32, x: u32, y: u32) -> f64 {
    let n = (seed * 7919 + l * 1031 + k * 131 + y * 17 + x * 3) % 1000;
    0.05 + f64::from(n) * 0.0009
}

fn stencil(seed: u32, k: u32, x: u32, y: u32) -> u8 {
    (seed * 31 + k * 7 + y * 5 + x) as u8 | 1
}

/// The source of a `w` x `h` rectangle of image `k` of level `l`, its
/// top-left at (x0, y0).
#[allow(clippy::too_many_arguments)]
fn source(f: &Fmt, seed: u32, l: u32, k: u32, x0: u32, y0: u32, w: u32, h: u32) -> Vec<u8> {
    let at: Vec<(u32, u32)> = (0..h).flat_map(|y| (0..w).map(move |x| (x0 + x, y0 + y))).collect();
    let d: Vec<f64> = at.iter().map(|&(x, y)| depth(seed, l, k, x, y)).collect();
    let s: Vec<u8> = at.iter().map(|&(x, y)| stencil(seed, k, x, y)).collect();
    f.encode(&d, &s)
}

fn level_size(t: Target, l: u32) -> (u32, u32) {
    let (w, h) = t.size();
    ((w >> l).max(1), (h >> l).max(1))
}

/* ---- the GL calls of a case --------------------------------------------- */

/// How a case specifies its texture.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spec {
    /// glTexImage2D/3D of every level, with data.
    Image,
    /// glTexStorage2D/3D, then a glTexSubImage of every level.
    Storage,
}

/// The sub-rectangle every case writes after the specification: on level
/// 0, its last image, from client memory; and a second one from a
/// GL_PIXEL_UNPACK_BUFFER on level 1, image 0.
const SUB: (u32, u32, u32, u32) = (1, 2, 3, 2);
const SUB_PBO: (u32, u32, u32, u32) = (0, 1, 2, 1);

/// glTexImage / glTexSubImage of image `k` (a face or a layer) of level `l`.
#[allow(clippy::too_many_arguments)]
unsafe fn put(t: Target, f: &Fmt, l: u32, k: u32, rect: (u32, u32, u32, u32), whole: bool, px: *const c_void) {
    let (x, y, w, h) = rect;
    let (x, y, w, h) = (x as GLint, y as GLint, w as GLsizei, h as GLsizei);
    let l = l as GLint;
    // SAFETY: the caller's pixels hold the rectangle's texels.
    unsafe {
        match (t, whole) {
            (Target::Tex2D, true) => {
                glTexImage2D(GL_TEXTURE_2D, l, f.internal as GLint, w, h, 0, f.format, f.type_, px)
            }
            (Target::Tex2D, false) => glTexSubImage2D(GL_TEXTURE_2D, l, x, y, w, h, f.format, f.type_, px),
            (Target::Cube, true) => {
                glTexImage2D(FACES[k as usize], l, f.internal as GLint, w, h, 0, f.format, f.type_, px)
            }
            (Target::Cube, false) => glTexSubImage2D(FACES[k as usize], l, x, y, w, h, f.format, f.type_, px),
            (Target::Array, false) => {
                glTexSubImage3D(GL_TEXTURE_2D_ARRAY, l, x, y, k as GLint, w, h, 1, f.format, f.type_, px)
            }
            (Target::Array, true) => unreachable!("an array is specified whole"),
        }
    }
}

/// Make the texture of a case on unit 0 and write it: the specification,
/// then [`SUB`] and [`SUB_PBO`]. Returns its name.
fn make(t: Target, f: &Fmt, spec: Spec, seed: u32) -> GLuint {
    let mut name: GLuint = 0;
    let what = format!("{t:?} {} {spec:?}", f.name);
    // SAFETY: plain GL calls; every source holds its rectangle's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.gl(), name);
        let (w0, h0) = t.size();
        if spec == Spec::Storage {
            if t == Target::Array {
                glTexStorage3D(GL_TEXTURE_2D_ARRAY, LEVELS as GLsizei, f.internal, w0 as _, h0 as _, t.layers() as _);
            } else {
                glTexStorage2D(t.gl(), LEVELS as GLsizei, f.internal, w0 as GLsizei, h0 as GLsizei);
            }
            no_error(&format!("{what}: glTexStorage"));
        }
        for l in 0..LEVELS {
            let (lw, lh) = level_size(t, l);
            if t == Target::Array {
                let all: Vec<u8> = (0..t.layers()).flat_map(|k| source(f, seed, l, k, 0, 0, lw, lh)).collect();
                let (w, h, d) = (lw as GLsizei, lh as GLsizei, t.layers() as GLsizei);
                if spec == Spec::Image {
                    let i = f.internal as GLint;
                    glTexImage3D(
                        GL_TEXTURE_2D_ARRAY,
                        l as GLint,
                        i,
                        w,
                        h,
                        d,
                        0,
                        f.format,
                        f.type_,
                        all.as_ptr().cast(),
                    );
                } else {
                    let p = all.as_ptr().cast();
                    glTexSubImage3D(GL_TEXTURE_2D_ARRAY, l as GLint, 0, 0, 0, w, h, d, f.format, f.type_, p);
                }
            } else {
                for k in 0..t.layers() {
                    let img = source(f, seed, l, k, 0, 0, lw, lh);
                    put(t, f, l, k, (0, 0, lw, lh), spec == Spec::Image, img.as_ptr().cast());
                }
            }
            no_error(&format!("{what}: level {l}"));
        }
        glTexParameteri(t.gl(), GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(t.gl(), GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);

        /* the client-memory sub-image */
        let last = t.layers() - 1;
        let (x, y, w, h) = SUB;
        let sub = source(f, seed + 100, 0, last, x, y, w, h);
        put(t, f, 0, last, SUB, false, sub.as_ptr().cast());
        no_error(&format!("{what}: the sub-image"));

        /* the pixel-unpack-buffer sub-image, at an offset into the buffer */
        let (x, y, w, h) = SUB_PBO;
        let mut buf = vec![0u8; f.bytes()];
        buf.extend(source(f, seed + 200, 1, 0, x, y, w, h));
        let mut pbo: GLuint = 0;
        glGenBuffers(1, &mut pbo);
        glBindBuffer(GL_PIXEL_UNPACK_BUFFER, pbo);
        glBufferData(GL_PIXEL_UNPACK_BUFFER, buf.len() as GLsizeiptr, buf.as_ptr().cast(), GL_STATIC_DRAW);
        put(t, f, 1, 0, SUB_PBO, false, f.bytes() as *const c_void);
        glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
        glDeleteBuffers(1, &pbo);
        no_error(&format!("{what}: the unpack-buffer sub-image"));
    }
    name
}

/* ---- what the GL core holds --------------------------------------------- */

/// The GL core's record of texture name `tex`.
struct Held {
    gpu: u64,
    cpu: *const c_void,
    size: usize,
    level_off: Vec<u32>,
    pitch: Vec<u32>,
    owned_bind_2d: u8,
}

fn held(tex: GLuint) -> Held {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Texture, tex).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    Held {
        gpu: t.mem.gpu,
        cpu: t.mem.cpu as *const c_void,
        size: t.mem.size,
        level_off: t.level_off.to_vec(),
        pitch: (0..LEVELS).map(|l| t.level_pitch_at(l)).collect(),
        owned_bind_2d: texture_bind_2d(t).owned,
    }
}

/// Every image of every level of `tex` (owned storage off): the R32F
/// texels of the GL core's linear chain, image k of level l at row k * lh
/// of the level.
fn linear_images(t: Target, tex: GLuint) -> Vec<Vec<Vec<f32>>> {
    let s = held(tex);
    (0..LEVELS)
        .map(|l| {
            let (lw, lh) = level_size(t, l);
            (0..t.layers())
                .map(|k| {
                    (0..lh)
                        .flat_map(|y| {
                            let row =
                                u64::from(s.level_off[l as usize]) + u64::from((k * lh + y) * s.pitch[l as usize] * 4);
                            let b = read_gpu(s.gpu + row, (lw * 4) as usize);
                            b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect::<Vec<_>>()
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// The owned layout the back end answers for a depth texture of target `t`.
fn depth_layout(t: Target, (w, h): (u32, u32), levels: u8) -> Layout {
    owned::layout_of(t.type_(), GLES_TEXFMT_D24S8, w, h, t.layers(), levels).expect("a depth texture's layout")
}

/// The binding the texel hooks are told an owned depth texture by.
fn depth_bind(t: Target, s: &Held, (w, h): (u32, u32), levels: u8) -> GlesTextureBind {
    GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: t.type_(),
        layers: t.layers() as u16,
        base_gpu: s.gpu,
        cpu: s.cpu,
        width: w,
        height: h,
        bytes: s.size as u32,
        mip_levels: levels,
        owned: GLES_TEXBIND_OWNED_DEPTH,
        ..GlesTextureBind::ZERO
    }
}

/// Rectangle (whole image `k` of level `l`) of `aspect` read through `read_texels`.
fn read_image(b: &GlesTextureBind, l: u32, k: u32, (lw, lh): (u32, u32), aspect: TexelAspect) -> Vec<u8> {
    let tb = owned::depth_texel_bytes(aspect);
    let mut got = vec![0xa5u8; (lw * lh * tb) as usize];
    let r = TexelRect { level: l as u8, layer: k, x: 0, y: 0, w: lw, h: lh, aspect };
    // SAFETY: `got` holds lh rows of lw texels of `tb` bytes; `b` names live storage.
    unsafe { read_texels(b, &r, got.as_mut_ptr(), lw * tb) };
    got
}

/// The depth `read_texels` gives for reference depth `z`: its Z24.
fn z24_back(z: f32) -> f32 {
    owned::z32_of(owned::z24_of(z))
}

/// Check that owned texture `tex` (levels `levels`, level 0 `size`) holds
/// `images` (levels, images, texels): its storage is the layout's, byte-
/// equal to the texels packed by `owned::write_depth_rect`, and
/// `read_texels` gives each texel back in every aspect.
fn check_owned(t: Target, tex: GLuint, size: (u32, u32), levels: u8, images: &[Vec<Vec<f32>>], what: &str) {
    let layout = depth_layout(t, size, levels);
    assert!(layout.is_super_tiled(), "{what}: the layout is SUPER_TILED");
    let s = held(tex);
    assert_eq!(s.gpu % u64::from(layout.align), 0, "{what}: the storage starts on the layout's alignment");
    assert!(s.size >= layout.bytes as usize, "{what}: the storage ({}) holds the layout ({})", s.size, layout.bytes);
    for l in 0..usize::from(levels) {
        assert_eq!(s.level_off[l], layout.level[l].off, "{what}: level {l}'s offset is the owned layout's");
    }
    if t == Target::Tex2D {
        assert_eq!(s.owned_bind_2d, GLES_TEXBIND_OWNED_DEPTH, "{what}: a draw binds it as an owned depth texture");
    }

    let mut want = vec![0u8; layout.bytes as usize];
    for (l, level) in images.iter().enumerate().take(usize::from(levels)) {
        let (lw, lh) = (layout.level[l].width, layout.level[l].height);
        for (k, img) in level.iter().enumerate() {
            let bytes: Vec<u8> = img.iter().flat_map(|v| v.to_le_bytes()).collect();
            owned::write_depth_rect(
                &layout,
                &mut want,
                l as u8,
                k as u32,
                0,
                0,
                lw,
                lh,
                TexelAspect::Depth,
                &bytes,
                (lw * 4) as usize,
            );
        }
    }
    let got = read_gpu(s.gpu, layout.bytes as usize);
    if got != want {
        let first = got.iter().zip(&want).position(|(a, b)| a != b).unwrap();
        panic!("{what}: the storage differs from the packed texels first at byte {first}");
    }

    let b = depth_bind(t, &s, size, levels);
    for (l, level) in images.iter().enumerate().take(usize::from(levels)) {
        let lsz = (layout.level[l].width, layout.level[l].height);
        for (k, img) in level.iter().enumerate() {
            let (l32, k32) = (l as u32, k as u32);
            let d = read_image(&b, l32, k32, lsz, TexelAspect::Depth);
            let d: Vec<u32> = d.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
            let z: Vec<u32> = img.iter().map(|&v| z24_back(v).to_bits()).collect();
            assert_eq!(d, z, "{what}: read_texels depth of level {l} image {k}");
            let st = read_image(&b, l32, k32, lsz, TexelAspect::Stencil);
            assert!(st.iter().all(|&v| v == 0), "{what}: level {l} image {k}: the GL core keeps no stencil");
            let both = read_image(&b, l32, k32, lsz, TexelAspect::Both);
            let both: Vec<(u32, u32)> = both
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| {
                    (u32::from_le_bytes(c[..4].try_into().unwrap()), u32::from_le_bytes(c[4..].try_into().unwrap()))
                })
                .collect();
            assert_eq!(both, z.iter().map(|&z| (z, 0)).collect::<Vec<_>>(), "{what}: both of level {l} image {k}");
        }
    }
}

/// The R32F reference of a case: the same calls with owned storage off.
fn reference(t: Target, f: &Fmt, spec: Spec, seed: u32) -> Vec<Vec<Vec<f32>>> {
    on_gc7000(false, || {
        let tex = make(t, f, spec, seed);
        let s = held(tex);
        assert_eq!(s.owned_bind_2d, 0, "owned storage off: the linear chain");
        linear_images(t, tex)
    })
}

/* ---- the cases ---------------------------------------------------------- */

/// Upload, sub-upload (client memory and unpack buffer) and readback of
/// every depth format in a 2D texture, a cube and a 2D array, through
/// glTexImage and glTexStorage alike.
#[test]
fn every_depth_format_and_target_uploads_into_owned_d24s8_and_reads_back() {
    for t in TARGETS {
        for (i, f) in FORMATS.iter().enumerate() {
            for spec in [Spec::Image, Spec::Storage] {
                let seed = i as u32 + 1;
                let what = format!("{t:?} {} {spec:?}", f.name);
                let want = reference(t, f, spec, seed);
                /* the reference has the sub-images: they are what they wrote */
                let (x, y, w, h) = SUB;
                let k = t.layers() as usize - 1;
                let (lw, _) = level_size(t, 0);
                let at = ((y + h - 1) * lw + x + w - 1) as usize;
                let expect = depth(seed + 100, 0, k as u32, x + w - 1, y + h - 1) as f32;
                assert!((want[0][k][at] - expect).abs() < 1e-4, "{what}: the reference has the sub-image");
                on_gc7000(true, || {
                    let tex = make(t, f, spec, seed);
                    check_owned(t, tex, t.size(), LEVELS as u8, &want, &what);
                });
            }
        }
    }
}

/// A level 0 of another size lays an owned depth texture out again for that
/// size, and the old storage goes: deleting the textures leaves the pool
/// as it was before them.
#[test]
fn redefine_and_delete_leave_no_storage_behind() {
    for t in TARGETS {
        for (i, f) in FORMATS.iter().enumerate() {
            let what = format!("{t:?} {}", f.name);
            let seed = 40 + i as u32;
            let (w1, h1) = (t.size().0 + 7, t.size().1 + 3);
            let (w1, h1) = if t == Target::Cube { (w1, w1) } else { (w1, h1) };
            let want: Vec<Vec<f32>> = on_gc7000(false, || {
                let tex = make(t, f, Spec::Image, seed);
                // SAFETY: plain GL calls; the sources hold the level's texels.
                unsafe { redefine(t, f, seed + 1, (w1, h1)) };
                no_error(&format!("{what}: redefine"));
                let s = held(tex);
                (0..t.layers())
                    .map(|k| {
                        (0..h1)
                            .flat_map(|y| {
                                let row = u64::from(s.level_off[0]) + u64::from((k * h1 + y) * s.pitch[0] * 4);
                                let b = read_gpu(s.gpu + row, (w1 * 4) as usize);
                                b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect::<Vec<_>>()
                            })
                            .collect()
                    })
                    .collect()
            });
            on_gc7000(true, || {
                let before = pool();
                for round in 0..3 {
                    let tex = make(t, f, Spec::Image, seed);
                    let first = held(tex).gpu;
                    // SAFETY: as above.
                    unsafe { redefine(t, f, seed + 1, (w1, h1)) };
                    no_error(&format!("{what}: redefine"));
                    let layout = depth_layout(t, (w1, h1), 1);
                    let s = held(tex);
                    assert!(s.size >= layout.bytes as usize, "{what}: the storage holds the new layout");
                    check_owned(
                        t,
                        tex,
                        (w1, h1),
                        1,
                        core::slice::from_ref(&want),
                        &format!("{what}, redefined, round {round}"),
                    );
                    assert!(
                        s.gpu == first || with_platform(|p| !p.allocs.contains_key(&first)),
                        "{what}: the storage of the first definition was released"
                    );
                    // SAFETY: the name made above.
                    unsafe { glDeleteTextures(1, &tex) };
                    no_error(&format!("{what}: delete"));
                    assert_eq!(pool(), before, "{what}: round {round}: the pool after the delete");
                }
            });
        }
    }
}

/// Level 0 of the bound texture of target `t` specified again at `size`,
/// one level: every image, from client memory.
unsafe fn redefine(t: Target, f: &Fmt, seed: u32, (w, h): (u32, u32)) {
    // SAFETY: plain GL calls; the sources hold the level's texels.
    unsafe {
        if t == Target::Array {
            let all: Vec<u8> = (0..t.layers()).flat_map(|k| source(f, seed, 0, k, 0, 0, w, h)).collect();
            let (wi, hi, d) = (w as GLsizei, h as GLsizei, t.layers() as GLsizei);
            let i = f.internal as GLint;
            glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, i, wi, hi, d, 0, f.format, f.type_, all.as_ptr().cast());
        } else {
            for k in 0..t.layers() {
                let img = source(f, seed, 0, k, 0, 0, w, h);
                put(t, f, 0, k, (0, 0, w, h), true, img.as_ptr().cast());
            }
        }
        glTexParameteri(t.gl(), GL_TEXTURE_MAX_LEVEL, 0);
    }
}

/// glGenerateMipmap of an owned depth texture is refused (ES 3.0.6 3.8.9:
/// no colour-renderable, filterable base level) and leaves its storage as
/// it was. glCopyTexSubImage2D into one, which the GL core takes today (it
/// copies the read buffer's colour into the depth texels), reaches the
/// storage through `write_texels` alone: every byte outside the words of
/// the copied 2x2 rectangle of the face is as it was, and every texel
/// outside the rectangle reads back as uploaded.
#[test]
fn mipmap_is_refused_and_a_colour_copy_reaches_owned_depth_only_through_the_hooks() {
    const RECT: (u32, u32, u32, u32) = (1, 2, 2, 2);
    for t in [Target::Tex2D, Target::Cube] {
        let f = &FORMATS[1];
        let what = format!("{t:?} {}", f.name);
        let want = reference(t, f, Spec::Image, 7);
        on_gc7000(true, || {
            let tex = make(t, f, Spec::Image, 7);
            let layout = depth_layout(t, t.size(), LEVELS as u8);
            let before = read_gpu(held(tex).gpu, layout.bytes as usize);
            // SAFETY: a plain GL call on the bound texture.
            unsafe { glGenerateMipmap(t.gl()) };
            assert_eq!(gl_error(), GL_INVALID_OPERATION, "{what}: glGenerateMipmap");
            assert_eq!(read_gpu(held(tex).gpu, layout.bytes as usize), before, "{what}: the storage after it");
            check_owned(t, tex, t.size(), LEVELS as u8, &want, &what);

            let k = if t == Target::Cube { 2u32 } else { 0 };
            let target = if t == Target::Cube { FACES[2] } else { GL_TEXTURE_2D };
            let (x, y, w, h) = RECT;
            // SAFETY: a plain GL call; the window is 64x64.
            unsafe { glCopyTexSubImage2D(target, 0, x as GLint, y as GLint, 0, 0, w as GLsizei, h as GLsizei) };
            let e = gl_error();
            let after = read_gpu(held(tex).gpu, layout.bytes as usize);
            if e != GL_NO_ERROR {
                assert_eq!(e, GL_INVALID_OPERATION, "{what}: glCopyTexSubImage2D refused");
                assert_eq!(after, before, "{what}: the storage after a refused copy");
                return;
            }
            /* the words the rectangle has in the layout: those that two
             * different fills of it change */
            let mut words = vec![false; before.len()];
            for fill in [0x00u8, 0xff] {
                let mut m = before.clone();
                let src = vec![fill; (w * h * 8) as usize];
                owned::write_depth_rect(&layout, &mut m, 0, k, x, y, w, h, TexelAspect::Both, &src, (w * 8) as usize);
                for (i, (a, b)) in m.iter().zip(&before).enumerate() {
                    words[i] |= a != b;
                }
            }
            for (i, (a, b)) in after.iter().zip(&before).enumerate() {
                assert!(words[i] || a == b, "{what}: the copy changed byte {i}, outside its rectangle's words");
            }
            let b = depth_bind(t, &held(tex), t.size(), LEVELS as u8);
            let d = read_image(&b, 0, k, t.size(), TexelAspect::Depth);
            let d: Vec<u32> = d.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
            let lw = t.size().0;
            for (i, (&g, &r)) in d.iter().zip(&want[0][k as usize]).enumerate() {
                let (px, py) = (i as u32 % lw, i as u32 / lw);
                if !(x..x + w).contains(&px) || !(y..y + h).contains(&py) {
                    assert_eq!(g, z24_back(r).to_bits(), "{what}: texel ({px}, {py}) outside the copy");
                }
            }
        });
    }
}

/* ---- the depth attachment: the texture is its own plane ------------------ */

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

/// A quad at depth `z` (NDC), drawn with the bound framebuffer.
fn quad(z: f32) {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let v: [f32; 16] = [-1.0, -1.0, z, 1.0, 1.0, -1.0, z, 1.0, -1.0, 1.0, z, 1.0, 1.0, 1.0, z, 1.0];
    // SAFETY: plain GL calls; `v` outlives the draw (glFinish below).
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, v.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    no_error("the quad");
}

/// Does the GC back end keep a depth plane of its own for depth texture
/// `tex` (`gc_depth_resolve` answers 0, else 1)?
fn backend_plane(tex: GLuint, (w, h): (u32, u32)) -> bool {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Texture, tex).expect("a texture name");
    let id = context::ds_object_id(c.texture_object(slot).expect("a texture object").serial, true);
    let mut v = vec![-1.0f32; (w * h) as usize];
    // SAFETY: `h` rows of `w` floats.
    let r = unsafe { gc_depth_resolve(id, v.as_mut_ptr(), w, h, w) };
    assert!(r == 0 || r == 1, "gc_depth_resolve: {r}");
    r == 0
}

/// A 2D depth texture the CPU wrote, then attached as the depth buffer of a
/// draw that tests against it without writing (GL_LESS, mask off), and of a
/// depth clear: the attached level is the depth surface itself (item
/// depth-owned-attach, `GlesDraw::depth_owned_gpu`,
/// tests/gc_tiled_storage_depth_rt.rs), so the back end keeps no plane of
/// the texture, nothing is seeded into one and nothing is resolved back: a
/// CPU write of one texel afterwards (which settles the texture) leaves
/// every other texel as the CPU wrote it (the host's stand-in GPU executes
/// neither the draw nor the clear), and level 1 untouched.
#[test]
fn an_owned_depth_texture_is_its_own_plane() {
    let t = Target::Tex2D;
    let f = &FORMATS[1];
    let size = t.size();
    let want = reference(t, f, Spec::Image, 9);
    on_gc7000(true, || {
        let tex = make(t, f, Spec::Image, 9);
        let (mut fb, mut rb) = (0, 0);
        // SAFETY: plain GL calls; one name each.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 0);
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, size.0 as GLsizei, size.1 as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            glViewport(0, 0, size.0 as GLsizei, size.1 as GLsizei);
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
            glDepthMask(0);
        }
        no_error("the depth target");
        quad(0.9);
        assert!(!backend_plane(tex, size), "no plane is seeded for the texture");

        // SAFETY: plain GL calls.
        unsafe {
            glDepthMask(1);
            glClearDepthf(0.25);
            glClear(GL_DEPTH_BUFFER_BIT);
            glFinish();
        }
        no_error("the depth clear");
        assert!(!backend_plane(tex, size), "the clear keeps no plane of the texture");
        let v = [0.75f32];
        // SAFETY: one float of pixels, a 1x1 sub-image inside level 0.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_DEPTH_COMPONENT, GL_FLOAT, v.as_ptr().cast());
        }
        no_error("the settling write");
        let s = held(tex);
        let b = depth_bind(t, &s, size, LEVELS as u8);
        let d = read_image(&b, 0, 0, size, TexelAspect::Depth);
        let d: Vec<f32> = d.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        assert!((d[0] - 0.75).abs() <= 1.0 / 16_777_215.0, "the texel written: {}", d[0]);
        for (i, (&g, &w)) in d.iter().zip(&want[0][0]).enumerate().skip(1) {
            assert_eq!(g.to_bits(), z24_back(w).to_bits(), "texel {i}: {g}, the CPU's {w}: nothing resolved over it");
        }
        let lsz = level_size(t, 1);
        let d1 = read_image(&b, 1, 0, lsz, TexelAspect::Depth);
        let d1: Vec<u32> = d1.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        assert_eq!(d1, want[1][0].iter().map(|&v| z24_back(v).to_bits()).collect::<Vec<_>>(), "level 1");
        // SAFETY: names made above.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fb);
            glDeleteRenderbuffers(1, &rb);
            glDeleteTextures(1, &tex);
        }
    });
}
