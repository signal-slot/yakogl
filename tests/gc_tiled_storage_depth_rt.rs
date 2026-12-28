// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): an image
//! of an owned depth texture is the depth attachment in place (issue #24,
//! item depth-owned-attach; docs/notes/gc-tiled-storage.md).
//!
//! With `vivante::owned::set_enabled(true)` a depth texture is one
//! SUPER_TILED D24S8 resource the back end lays out (`owned::depth_layout`,
//! Mesa's `setup_miptree` with 64x64 padding). Attached as a framebuffer's
//! depth, its image is the surface the pixel engine tests and writes: the
//! GL core hands its place over (`GlesDraw::depth_owned_gpu` /
//! `depth_owned_pitch`) and the back end points PE_DEPTH_ADDR there, as
//! Mesa's etnaviv points it at the `etna_surface` of the resource's level
//! and layer. No surface of `ds_cache` is made for it, nothing is seeded
//! into one from the texels before the draw and nothing is resolved back
//! after it.
//!
//! For level 1 of a two-level 2D DEPTH_COMPONENT32F texture, face +Z of a
//! DEPTH_COMPONENT32F cube and layer 2 of a three-layer DEPTH24_STENCIL8
//! 2D array (attached at GL_DEPTH_STENCIL_ATTACHMENT), each written by the
//! CPU first, this file draws a depth-tested quad and checks, from the
//! streams submitted, that
//!
//! - the draw is taken (no error, nothing refused) and submitted;
//! - PE_PIPE_DEPTH_ADDR (both pipes) is the attached image's place in the
//!   owned allocation, computed here from the texture's size alone
//!   (`owned::depth_layout(..).layer_offset(level, layer)`), inside the
//!   allocation with the whole padded image; PE_DEPTH_STRIDE is the level's
//!   pitch (`align(w, 64) * 4`); PE_DEPTH_CONFIG is D24S8 and SUPER_TILED;
//! - no copy before or after the draw: the streams start no resolve-engine
//!   job, the owned storage holds the same bytes after the draw as before
//!   (the stand-in GPU executes nothing, so a CPU seed or copy back would be
//!   the only writer), the back end keeps no plane of the texture
//!   (`gc_depth_resolve` answers 1), and a later 1x1 glTexSubImage (which
//!   settles the texture's rendered depth first) changes one texel's word
//!   and nothing else;
//! - for the 2D texture, a glClear of the depth buffer writes only that
//!   place (the clear quad's PE_PIPE_DEPTH_ADDR or the resolve engine's
//!   fill, RS_PIPE_DEST_ADDR) and copies nothing out of it.
//!
//! What the PE makes of the super-tiled words is the X2 run's to show (the
//! plan's dEQP-GLES3 slices).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_depth_rt
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_depth_resolve, gc_refused_draws};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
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
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else { return -22 };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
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

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
}

/// The writes of the streams submitted since `kicks0`.
fn writes_since(kicks0: usize) -> Vec<(u32, u32)> {
    with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect())
}

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

fn all(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* owned tiled storage, before any texture has storage */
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
        owned::set_enabled(false);
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_int_rt_gc.rs: an address a static
         * still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, m) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n <= m.len() * 8, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x}");
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts((m.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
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

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
const FS: &str = "#version 300 es\nprecision mediump float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(1.0, 0.5, 0.25, 1.0); }\n";

fn program() -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/* ---- the cases ----------------------------------------------------------- */

/// Where the depth texture is attached.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Attach {
    /// Level 1 of a two-level 40x12 DEPTH_COMPONENT32F 2D texture (20x6).
    Level2D,
    /// Face +Z of a one-level 20x20 DEPTH_COMPONENT32F cube.
    CubeFace,
    /// Layer 2 of a three-layer 20x6 DEPTH24_STENCIL8 2D array, at
    /// GL_DEPTH_STENCIL_ATTACHMENT.
    ArrayLayer,
}

const ATTACHES: [Attach; 3] = [Attach::Level2D, Attach::CubeFace, Attach::ArrayLayer];

impl Attach {
    /// The texture's level-0 size, layers and levels, the owned layout's
    /// kind, and the attached level and layer.
    fn shape(self) -> (u32, u32, u32, u8, Kind, u8, u32) {
        match self {
            Attach::Level2D => (40, 12, 1, 2, Kind::Tex2D, 1, 0),
            Attach::CubeFace => (20, 20, 6, 1, Kind::Cube, 0, 4),
            Attach::ArrayLayer => (20, 6, 3, 1, Kind::Array2D, 0, 2),
        }
    }

    fn internal(self) -> GLenum {
        if self == Attach::ArrayLayer {
            GL_DEPTH24_STENCIL8
        } else {
            GL_DEPTH_COMPONENT32F
        }
    }

    /// The attached level's size.
    fn size(self) -> (u32, u32) {
        let (w, h, _, _, _, level, _) = self.shape();
        ((w >> level).max(1), (h >> level).max(1))
    }
}

/// The texels of the attached image the CPU writes, in the attachment's
/// upload format: R32F depths, or DEPTH24_STENCIL8 words.
fn texels(a: Attach, (w, h): (u32, u32), seed: u32) -> Vec<u32> {
    (0..w * h)
        .map(|i| {
            let z = (0.125 + 0.5 * (i + seed) as f32 / (w * h + seed) as f32).min(1.0);
            if a == Attach::ArrayLayer {
                ((z * 16_777_215.0) as u32) << 8 | (i & 0xff)
            } else {
                z.to_bits()
            }
        })
        .collect()
}

/// Write `px` (`w` x `h` at `(x, y)`) into the attached image of the bound
/// texture.
fn put(a: Attach, (x, y): (u32, u32), (w, h): (u32, u32), px: &[u32]) {
    let (_, _, _, _, _, level, layer) = a.shape();
    let (format, ty) =
        if a == Attach::ArrayLayer { (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8) } else { (GL_DEPTH_COMPONENT, GL_FLOAT) };
    let p = px.as_ptr() as *const c_void;
    let (x, y, w, h) = (x as GLint, y as GLint, w as GLsizei, h as GLsizei);
    // SAFETY: `px` holds `w * h` words; plain GL calls.
    unsafe {
        match a {
            Attach::Level2D => glTexSubImage2D(GL_TEXTURE_2D, level as GLint, x, y, w, h, format, ty, p),
            Attach::CubeFace => {
                glTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer, level as GLint, x, y, w, h, format, ty, p)
            }
            Attach::ArrayLayer => {
                glTexSubImage3D(GL_TEXTURE_2D_ARRAY, level as GLint, x, y, layer as GLint, w, h, 1, format, ty, p)
            }
        }
    }
}

/// A framebuffer with a new depth texture attached as `a` says, written by
/// the CPU, and an RGBA8 colour renderbuffer of the attached level's size:
/// the texture's name and the status.
fn attach(a: Attach) -> (GLuint, GLenum) {
    let (w, h, layers, levels, _, level, layer) = a.shape();
    let size = a.size();
    let (mut tex, mut fb, mut rb) = (0, 0, 0);
    // SAFETY: plain GL calls; no pixels.
    unsafe {
        glGenTextures(1, &mut tex);
        match a {
            Attach::Level2D => {
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexStorage2D(GL_TEXTURE_2D, levels as GLsizei, a.internal(), w as GLsizei, h as GLsizei);
            }
            Attach::CubeFace => {
                glBindTexture(GL_TEXTURE_CUBE_MAP, tex);
                glTexStorage2D(GL_TEXTURE_CUBE_MAP, levels as GLsizei, a.internal(), w as GLsizei, h as GLsizei);
            }
            Attach::ArrayLayer => {
                glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
                glTexStorage3D(
                    GL_TEXTURE_2D_ARRAY,
                    levels as GLsizei,
                    a.internal(),
                    w as GLsizei,
                    h as GLsizei,
                    layers as GLsizei,
                );
            }
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{a:?}: the texture's storage");
        put(a, (0, 0), size, &texels(a, size, 3));
        assert_eq!(glGetError(), GL_NO_ERROR, "{a:?}: the CPU write of the image");
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, size.0 as GLsizei, size.1 as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        match a {
            Attach::Level2D => {
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, level as GLint)
            }
            Attach::CubeFace => glFramebufferTexture2D(
                GL_FRAMEBUFFER,
                GL_DEPTH_ATTACHMENT,
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer,
                tex,
                level as GLint,
            ),
            Attach::ArrayLayer => glFramebufferTextureLayer(
                GL_FRAMEBUFFER,
                GL_DEPTH_STENCIL_ATTACHMENT,
                tex,
                level as GLint,
                layer as GLint,
            ),
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{a:?}: the attachment calls");
        (tex, glCheckFramebufferStatus(GL_FRAMEBUFFER))
    }
}

/// The GPU address of texture `name`'s storage, its size in bytes, and the
/// `GlesDraw::depth_id` of the texture.
fn storage_of(name: GLuint) -> (u64, usize, u32) {
    let ctx = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Texture, name).expect("a texture");
    let t = ctx.texture_object(slot).expect("a texture object");
    (t.mem.gpu, t.mem.size, yakogl::gl::context::ds_object_id(t.serial, true))
}

/// The owned layout of the texture `a` attaches.
fn layout(a: Attach) -> owned::Layout {
    let (w, h, layers, levels, kind, _, _) = a.shape();
    owned::depth_layout(kind, w, h, layers, levels).expect("an owned depth layout")
}

/// Draw the depth-tested quad over the attached level; the error, and the
/// writes of the streams the draw submitted.
fn draw(a: Attach) -> (GLenum, Vec<(u32, u32)>) {
    let (w, h) = a.size();
    let prog = program();
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glDepthMask(1);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        let kicks0 = kicks();
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        let e = glGetError();
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "glFinish after the draw");
        (e, writes_since(kicks0))
    }
}

/// Does the back end keep a depth plane of its own for GL object `id`?
fn backend_plane(id: u32, (w, h): (u32, u32)) -> bool {
    let mut v = vec![0f32; (w * h) as usize];
    // SAFETY: `h` rows of `w` floats.
    let rc = unsafe { gc_depth_resolve(id, v.as_mut_ptr(), w, h, w) };
    assert!(rc == 0 || rc == 1, "gc_depth_resolve: {rc}");
    rc == 0
}

/// An owned depth texture's image is the PE's depth surface: the depth
/// address is the image's place in the owned allocation, super-tiled at the
/// level's pitch, with no copy before or after the draw.
#[test]
fn an_owned_depth_image_is_the_depth_attachment_in_place() {
    for a in ATTACHES {
        on_gc7000(|| {
            let what = format!("{a:?}");
            let (tex, status) = attach(a);
            assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{what}: status 0x{status:x}");
            let (base, bytes, id) = storage_of(tex);
            let l = layout(a);
            assert!(l.is_super_tiled(), "{what}: the depth layout is SUPER_TILED");
            assert!(bytes >= l.bytes as usize, "{what}: storage of the owned layout's size");
            let (_, _, _, _, _, level, layer) = a.shape();
            let lv = l.level[level as usize];
            let (lw, lh) = a.size();
            let place = base + l.layer_offset(level, layer) as u64;
            assert_eq!(lv.pitch, lw.div_ceil(64) * 64 * 4, "{what}: the pitch of a 64-padded D24S8 level");
            assert!(
                place >= base && place + u64::from(lv.layer_stride) <= base + bytes as u64,
                "{what}: the padded image lies inside the allocation"
            );
            assert_eq!(lv.layer_stride, lv.pitch * lh.div_ceil(64) * 64, "{what}: one 64-row padded image");

            let before = read_gpu(base, bytes);
            let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
            let (e, w) = draw(a);
            assert_eq!(e, GL_NO_ERROR, "{what}: the draw is taken");
            assert!(!w.is_empty(), "{what}: the draw is recorded and submitted");
            assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "{what}: nothing refused");

            for pipe in 0..2 {
                let addrs = all(&w, pe_pipe_depth_addr(pipe));
                assert!(!addrs.is_empty(), "{what}: PE_PIPE_DEPTH_ADDR {pipe} is written");
                assert!(addrs.iter().all(|&v| u64::from(v) == place), "{what}: pipe {pipe}'s depth {addrs:x?}");
            }
            assert_eq!(last(&w, GC_PE_DEPTH_STRIDE), Some(lv.pitch), "{what}: PE_DEPTH_STRIDE is the level's pitch");
            let config = last(&w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
            assert_ne!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: the depth surface is super-tiled");
            assert_eq!(config & 0x30, GC_PE_DEPTH_FORMAT_D24S8, "{what}: D24S8");
            assert_ne!(config & GC_PE_DEPTH_WRITE_ENABLE, 0, "{what}: the draw writes depth");

            /* no copy before or after the draw */
            assert!(all(&w, GC_RS_KICKER).is_empty(), "{what}: no resolve-engine job");
            for r in [GC_RS_DEST_ADDR, rs_pipe_dest_addr(0), rs_pipe_dest_addr(1)] {
                assert!(all(&w, r).is_empty(), "{what}: no resolve-engine destination");
            }
            assert!(read_gpu(base, bytes) == before, "{what}: the owned storage is not written by the CPU");
            assert!(!backend_plane(id, (lw, lh)), "{what}: the back end keeps no plane of the texture");

            /* the CPU write settles the rendered depth first: nothing is
             * resolved over the texels, one texel's word changes */
            let one = texels(a, (1, 1), 77);
            put(a, (0, 0), (1, 1), &one);
            assert_eq!(err(), GL_NO_ERROR, "{what}: the 1x1 write");
            let after = read_gpu(base, bytes);
            let changed: Vec<usize> = (0..bytes).filter(|&i| after[i] != before[i]).collect();
            assert!(!changed.is_empty(), "{what}: the 1x1 write lands");
            let word = changed[0] / 4;
            assert!(changed.iter().all(|&i| i / 4 == word), "{what}: one word changes, not {} bytes", changed.len());
            let at = base + (word * 4) as u64;
            assert!(at >= place && at < place + u64::from(lv.layer_stride), "{what}: inside the attached image");
        });
    }
}

/// A depth clear of an owned 2D level writes the level's image in place:
/// the clear quad's depth address or the resolve engine's fill, nothing
/// else, and the back end keeps no plane of it.
#[test]
fn a_depth_clear_of_an_owned_level_writes_it_in_place() {
    let a = Attach::Level2D;
    on_gc7000(|| {
        let (tex, status) = attach(a);
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "status 0x{status:x}");
        let (base, _, id) = storage_of(tex);
        let (_, _, _, _, _, level, layer) = a.shape();
        let place = base + layout(a).layer_offset(level, layer) as u64;
        let (w, h) = a.size();
        let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
        let kicks0 = kicks();
        // SAFETY: plain GL calls.
        unsafe {
            glViewport(0, 0, w as GLsizei, h as GLsizei);
            glDepthMask(1);
            glClearDepthf(0.5);
            glClear(GL_DEPTH_BUFFER_BIT);
            assert_eq!(glGetError(), GL_NO_ERROR, "glClear");
            glFinish();
        }
        let c = writes_since(kicks0);
        assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "the clear is taken");
        let pe: Vec<u32> = all(&c, pe_pipe_depth_addr(0));
        let rs: Vec<u32> = [GC_RS_DEST_ADDR, rs_pipe_dest_addr(0), rs_pipe_dest_addr(1)]
            .iter()
            .flat_map(|&r| all(&c, r))
            .filter(|&v| v != 0)
            .collect();
        assert!(!pe.is_empty() || !rs.is_empty(), "the clear writes the depth surface");
        assert!(pe.iter().chain(&rs).all(|&v| u64::from(v) == place), "the clear's addresses {pe:x?} {rs:x?}");
        let src: Vec<u32> = [GC_RS_SOURCE_ADDR, rs_pipe_source_addr(0), rs_pipe_source_addr(1)]
            .iter()
            .flat_map(|&r| all(&c, r))
            .collect();
        assert!(src.iter().all(|&v| u64::from(v) != place), "nothing is copied out of it: {src:x?}");
        assert!(!backend_plane(id, (w, h)), "the back end keeps no plane of the texture");
    });
}
