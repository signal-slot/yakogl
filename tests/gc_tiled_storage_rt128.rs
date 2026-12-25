// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): an owned
//! 64-bit or 128-bit texture level is a render target in place (issue #24,
//! item owned-rt128; docs/notes/gc-tiled-storage.md,
//! docs/notes/gc-128bit-texture-sampling.md).
//!
//! With `vivante::owned::set_enabled(true)` a texture of 8-byte or 16-byte
//! texels is one TILED resource the back end lays out
//! (`vivante::owned::owned_layout`): 16x4-padded levels, and a 128-bit level
//! laid out as two 8-byte planes, R,G in plane 0 and B,A in plane 1, which
//! starts after plane 0's layers of the level
//! (`Layout::second_plane_offset`, Mesa's
//! `etna_resource_level_second_plane_offset`). The texture unit reads the
//! planes there; a draw into such a level renders there too, each plane as
//! its own G32R32F pixel-engine target, as Mesa's etnaviv splits a 128-bit
//! render target into two 64-bit ones. No shadow is made
//! (`vivante::wide_target`'s counters stay put).
//!
//! For RGBA32UI, RGBA16F and RGBA32F, attached as level 1 of a mipmapped 2D
//! texture, a face of a cube and a layer of a 2D array, this file draws a
//! quad and checks:
//!
//! - RGBA32UI: the draw raises no error, nothing is refused and a kick is
//!   submitted; PE_PIPE_COLOR_ADDR is the attached layer's place in plane 0,
//!   the second bank target (PE_RT_ADDR 1) the same layer of plane 1, both
//!   G32R32F at the 8-byte plane's stride, two targets (RT_COUNT), and
//!   SINGLE_BUFFER(2); the distance between the planes is the level's
//!   layers times its 8-byte layer, computed here from the size alone. A
//!   glClearBufferuiv writes the same two addresses.
//! - RGBA16F: one target, A16B16G16R16F, at the layer's place and the
//!   layout's stride; SINGLE_BUFFER(2).
//! - RGBA32F: not colour-renderable on the GC (no
//!   GL_EXT_color_buffer_float): the framebuffer is incomplete and the draw
//!   raises GL_INVALID_FRAMEBUFFER_OPERATION, with nothing submitted.
//!
//! The stand-in GPU executes nothing: what the PE writes at those addresses
//! is the X2 run's to show (the plan's dEQP-GLES3 slices).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_rt128
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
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

fn program(fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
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

/// A colour format under test.
#[derive(Clone, Copy, Debug)]
struct Format {
    name: &'static str,
    internal: GLenum,
    /// Bytes a texel.
    bpp: u32,
    /// The fragment shader writing the target.
    fs: &'static str,
}

const RGBA32UI: Format = Format {
    name: "RGBA32UI",
    internal: GL_RGBA32UI,
    bpp: 16,
    fs: "#version 300 es\nlayout(location = 0) out highp uvec4 o;\n\
         void main() { o = uvec4(0x80000001u, 0xffffffffu, 0x01000001u, 0xdeadbeefu); }\n",
};

const RGBA16F: Format = Format {
    name: "RGBA16F",
    internal: GL_RGBA16F,
    bpp: 8,
    fs: "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
         void main() { o = vec4(1.5, -2.0, 0.25, 4.0); }\n",
};

const RGBA32F: Format = Format {
    name: "RGBA32F",
    internal: GL_RGBA32F,
    bpp: 16,
    fs: "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
         void main() { o = vec4(1.5, -2.0, 0.25, 4.0); }\n",
};

/// Where the target is attached.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Attach {
    /// Level 1 of a two-level 40x12 2D texture (20x6).
    Level2D,
    /// Face -Y of a one-level 20x20 cube.
    CubeFace,
    /// Layer 2 of a three-layer 20x6 2D array.
    ArrayLayer,
}

const ATTACHES: [Attach; 3] = [Attach::Level2D, Attach::CubeFace, Attach::ArrayLayer];

impl Attach {
    /// The texture's level-0 size, layers and levels, the owned layout's
    /// kind, and the attached level and layer.
    fn shape(self) -> (u32, u32, u32, u8, Kind, u8, u32) {
        match self {
            Attach::Level2D => (40, 12, 1, 2, Kind::Tex2D, 1, 0),
            Attach::CubeFace => (20, 20, 6, 1, Kind::Cube, 0, 3),
            Attach::ArrayLayer => (20, 6, 3, 1, Kind::Array2D, 0, 2),
        }
    }
}

/// A framebuffer with a new texture of `f` attached as `a` says: the
/// texture's name, the attached level's size, and the status.
fn attach(f: Format, a: Attach) -> (GLuint, (u32, u32), GLenum) {
    let (w, h, layers, levels, _, level, layer) = a.shape();
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls; no pixels.
    unsafe {
        glGenTextures(1, &mut tex);
        match a {
            Attach::Level2D => {
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexStorage2D(GL_TEXTURE_2D, levels as GLsizei, f.internal, w as GLsizei, h as GLsizei);
            }
            Attach::CubeFace => {
                glBindTexture(GL_TEXTURE_CUBE_MAP, tex);
                glTexStorage2D(GL_TEXTURE_CUBE_MAP, levels as GLsizei, f.internal, w as GLsizei, h as GLsizei);
            }
            Attach::ArrayLayer => {
                glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
                glTexStorage3D(
                    GL_TEXTURE_2D_ARRAY,
                    levels as GLsizei,
                    f.internal,
                    w as GLsizei,
                    h as GLsizei,
                    layers as GLsizei,
                );
            }
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{} {a:?}: the texture's storage", f.name);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match a {
            Attach::Level2D => {
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level as GLint)
            }
            Attach::CubeFace => glFramebufferTexture2D(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer,
                tex,
                level as GLint,
            ),
            Attach::ArrayLayer => {
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, level as GLint, layer as GLint)
            }
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{} {a:?}: the attachment call", f.name);
        let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        (tex, ((w >> level).max(1), (h >> level).max(1)), status)
    }
}

/// The GPU address of texture `name`'s storage, and its size in bytes.
fn storage_gpu(name: GLuint) -> (u64, usize) {
    let ctx = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Texture, name).expect("a texture");
    let t = ctx.texture_object(slot).expect("a texture object");
    (t.mem.gpu, t.mem.size)
}

/// The owned layout of the texture `a` attaches, of `f`'s texels.
fn layout(f: Format, a: Attach) -> owned::Layout {
    let (w, h, layers, levels, kind, _, _) = a.shape();
    owned::owned_layout(kind, f.bpp, w, h, layers, levels, owned::PAD_X).expect("an owned layout")
}

/// Draw the quad over `w` x `h` with `fs`; the error, and the writes of
/// the streams the draw submitted.
fn draw(fs: &str, (w, h): (u32, u32)) -> (GLenum, Vec<(u32, u32)>) {
    let prog = program(fs);
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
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

/// The attached layer's place in the owned layout: plane 0's address, and
/// the 8-byte (or the texel's) row pitch, both from the layout the back end
/// owns the texture by.
fn layer_place(f: Format, a: Attach, base: u64) -> (u64, u32) {
    let (_, _, _, _, _, level, layer) = a.shape();
    let l = layout(f, a);
    (base + l.layer_offset(level, layer) as u64, l.level[level as usize].pitch)
}

/// The layers of the attached level: 1, the cube's 6, the array's.
fn level_layers(a: Attach) -> u32 {
    a.shape().2
}

/// The stand-in's untiled/tiled byte counters of the 64-bit shadows.
fn shadow_counts() -> (u64, u64) {
    yakogl::vivante::wide_target::counts()
}

fn align(v: u32, a: u32) -> u32 {
    v.div_ceil(a) * a
}

/// An owned RGBA32UI level: drawn in place as two G32R32F targets, plane 0
/// at the layer's place and plane 1 at the same layer of the level's second
/// plane.
#[test]
fn an_owned_rgba32ui_level_renders_both_planes_in_place() {
    for a in ATTACHES {
        on_gc7000(|| {
            let f = RGBA32UI;
            let what = format!("{} {a:?}", f.name);
            let (tex, size, status) = attach(f, a);
            assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{what}: status 0x{status:x}");
            let (base, bytes) = storage_gpu(tex);
            assert!(bytes >= layout(f, a).bytes as usize, "{what}: storage of the owned layout's size");
            assert_eq!(base % u64::from(owned::WIDE_BASE_ALIGN), 0, "{what}: the owned storage starts on a page");
            let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
            let shadows0 = shadow_counts();
            let (e, w) = draw(f.fs, size);
            assert_eq!(e, GL_NO_ERROR, "{what}: the draw is taken");
            assert!(!w.is_empty(), "{what}: the draw is recorded and submitted");
            assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "{what}: nothing refused");
            assert_eq!(shadow_counts(), shadows0, "{what}: no shadow tiled in or untiled");

            let (plane0, pitch) = layer_place(f, a, base);
            let (lw, lh) = size;
            assert_eq!(pitch, align(lw, 16) * 8, "{what}: the 8-byte plane's row of a 16-padded level");
            /* plane 1: after plane 0's layers of the level, the same layer */
            let plane1 = plane0 + u64::from(level_layers(a) * pitch * align(lh, 4));

            assert_eq!(last(&w, pe_pipe_color_addr(0)), Some(plane0 as u32), "{what}: RT0 is plane 0's layer");
            assert_eq!(last(&w, pe_pipe_color_addr(1)), Some(plane0 as u32), "{what}: both pixel pipes");
            assert_eq!(last(&w, GC_PE_COLOR_STRIDE), Some(pitch), "{what}: RT0's stride");
            let color = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
            assert_eq!((color >> 24) & 0x7f, GC_PE_FORMAT_G32R32F, "{what}: RT0 G32R32F (FORMAT_EXT)");
            assert_eq!(color & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "{what}: TILED, not super-tiled");
            let control = last(&w, GC_PS_CONTROL).expect("PS_CONTROL");
            assert_eq!((control >> 8) & 0x7, 1, "{what}: RT_COUNT two hardware targets");
            assert_eq!(last(&w, pe_rt_addr_8_pipe(1, 0)), Some(plane1 as u32), "{what}: RT1 is plane 1's layer");
            let config = last(&w, pe_rt_config_8(1)).expect("PE_RT_CONFIG of the B,A plane");
            assert_eq!(config & rt_config_format(0x3f), rt_config_format(GC_PE_FORMAT_G32R32F), "{what}: RT1 G32R32F");
            assert_eq!(config & 0xffff, pitch, "{what}: RT1's stride");
            let logic = last(&w, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP");
            assert_eq!(logic & pe_logic_op_single_buffer(3), pe_logic_op_single_buffer(2), "{what}: SINGLE_BUFFER(2)");

            /* a clear of both planes: two passes, the same two addresses */
            let kicks0 = kicks();
            let bits: [u32; 4] = [1, 2, 3, 4];
            // SAFETY: four values; plain GL calls.
            unsafe {
                glClearBufferuiv(GL_COLOR, 0, bits.as_ptr());
                assert_eq!(glGetError(), GL_NO_ERROR, "{what}: glClearBufferuiv");
                glFinish();
            }
            let c = writes_since(kicks0);
            assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "{what}: clear refused");
            let rt0: Vec<u32> = all(&c, pe_pipe_color_addr(0));
            let rt1: Vec<u32> = all(&c, pe_rt_addr_8_pipe(1, 0));
            assert!(!rt0.is_empty() && rt0.iter().all(|&v| v == plane0 as u32), "{what}: the clear's RT0 {rt0:x?}");
            assert!(rt1.iter().all(|&v| v == plane1 as u32), "{what}: the clear's RT1 {rt1:x?}");
        });
    }
}

/// An owned RGBA16F level: one target in place, at the layer's place and
/// the layout's stride.
#[test]
fn an_owned_rgba16f_level_renders_in_place() {
    for a in ATTACHES {
        on_gc7000(|| {
            let f = RGBA16F;
            let what = format!("{} {a:?}", f.name);
            let (tex, size, status) = attach(f, a);
            assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{what}: status 0x{status:x}");
            let (base, bytes) = storage_gpu(tex);
            assert!(bytes >= layout(f, a).bytes as usize, "{what}: storage of the owned layout's size");
            assert_eq!(base % u64::from(owned::WIDE_BASE_ALIGN), 0, "{what}: the owned storage starts on a page");
            let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
            let shadows0 = shadow_counts();
            let (e, w) = draw(f.fs, size);
            assert_eq!(e, GL_NO_ERROR, "{what}: the draw is taken");
            assert!(!w.is_empty(), "{what}: the draw is recorded and submitted");
            assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "{what}: nothing refused");
            assert_eq!(shadow_counts(), shadows0, "{what}: no shadow tiled in or untiled");

            let (place, pitch) = layer_place(f, a, base);
            assert_eq!(pitch, align(size.0, 16) * 8, "{what}: an 8-byte row of a 16-padded level");
            assert_eq!(last(&w, pe_pipe_color_addr(0)), Some(place as u32), "{what}: RT0 is the layer");
            assert_eq!(last(&w, GC_PE_COLOR_STRIDE), Some(pitch), "{what}: RT0's stride");
            let color = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
            assert_eq!((color >> 24) & 0x7f, GC_PE_FORMAT_A16B16G16R16F, "{what}: A16B16G16R16F (FORMAT_EXT)");
            let control = last(&w, GC_PS_CONTROL).expect("PS_CONTROL");
            assert_eq!((control >> 8) & 0x7, 0, "{what}: RT_COUNT one target");
            let logic = last(&w, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP");
            assert_eq!(logic & pe_logic_op_single_buffer(3), pe_logic_op_single_buffer(2), "{what}: SINGLE_BUFFER(2)");
        });
    }
}

/// RGBA32F is not colour-renderable on the GC (no
/// GL_EXT_color_buffer_float): incomplete at every attachment, and its draw
/// is refused by GL before the back end sees it.
#[test]
fn an_rgba32f_level_is_not_a_target() {
    for a in ATTACHES {
        on_gc7000(|| {
            let f = RGBA32F;
            let what = format!("{} {a:?}", f.name);
            let (_, size, status) = attach(f, a);
            assert_eq!(status, GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "{what}: status 0x{status:x}");
            let kicks0 = kicks();
            let (e, _) = draw(f.fs, size);
            assert_eq!(e, GL_INVALID_FRAMEBUFFER_OPERATION, "{what}: the draw");
            assert_eq!(kicks(), kicks0, "{what}: nothing submitted");
            assert_eq!(err(), GL_NO_ERROR);
        });
    }
}
