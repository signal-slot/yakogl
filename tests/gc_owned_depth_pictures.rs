// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; measured on the Armadillo-X2): a depth or stencil
//! image the back end owns starts where the rasteriser and the pixel engine
//! agree about its texels (issue #24, plan #626 item owned-depth-pictures).
//!
//! An owned depth image is a SUPER_TILED D24S8 surface tested and written in
//! place (`vivante::owned::depth_layout`, `GlesDraw::depth_owned_gpu`). Its
//! base was on 64 bytes, a colour level's alignment, and the board's pool
//! gives 64 bytes unless more is asked for. On the X2, dEQP-GLES3
//! fbo.render then failed its image comparison in exactly the cases whose
//! depth image started 64 bytes off a 128-byte boundary and whose draws used
//! both depth stages: the rasteriser's early depth test (a depth-tested draw
//! with no stencil test) and the pixel engine's late stage (a stencil-tested
//! draw, or the clear quad). What one stage wrote the other read at other
//! bytes. The same cases passed with early depth off, with the base on 128
//! bytes and with the base on a page; the page is where Mesa's etnaviv has
//! every super-tiled surface, and is `owned::SUPER_BASE_ALIGN`.
//!
//! The stand-in pool here is the worst the board's can be: every block
//! starts 64 bytes off a 128-byte boundary, unless `gpu_alloc`'s flags ask
//! for more (`OSAL_MEM_ALIGN_SHIFT`, include/gles_osal.h). On it:
//!
//! - a super-tiled layout asks for a page, and every level and layer of it
//!   is on one; a TILED colour layout of narrow texels still asks for 64
//!   bytes;
//! - depth and stencil renderbuffers and depth textures of every format get
//!   storage on a page, and a clear, an early-depth draw and a late
//!   (stencil-tested) draw all name that storage as the depth surface;
//! - from a pool that does not hear the request, the storage is refused
//!   (GL_OUT_OF_MEMORY): no draw addresses a depth surface off a page.
//!
//! The stand-in GPU executes nothing; what the hardware does at each base is
//! the X2 run's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_depth_pictures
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
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, BASE_ALIGN, PAD_X, SUPER_BASE_ALIGN};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: every block 64 bytes off a 128-byte boundary ----- */

const POOL_ALIGN: u64 = 64;
/// The boundary the early and the late depth stage agree on (the X2 runs).
const STAGES_AGREE: u64 = 128;
const PAGE: u64 = 4096;

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    /// The pool does not hear an alignment request (an OSAL without
    /// `OSAL_MEM_ALIGN_SHIFT`).
    deaf: bool,
    fence: i64,
    kicks: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The alignment `flags` ask for, as include/gles_osal.h defines it
/// (`osal_mem_align`): bits 8 to 12 hold its log2.
fn asked_of(flags: u32) -> u64 {
    1 << ((flags >> 8) & 0x1f)
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let align = if p.deaf { POOL_ALIGN } else { asked_of(flags).max(POOL_ALIGN) };
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let next = p.bump.entry(heap_base).or_insert(heap_base + PAGE);
        let mut gpu = next.next_multiple_of(align);
        if align < STAGES_AGREE && gpu.is_multiple_of(STAGES_AGREE) {
            gpu += POOL_ALIGN; /* 64 modulo 128: the base the board's pool may give */
        }
        *next = gpu + size as u64;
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
        with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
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

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

fn writes_since(kicks0: usize) -> Vec<(u32, u32)> {
    with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect())
}

fn all(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

/// Run `case` with the Vivante back end up on the stand-in OSAL (`deaf`: a
/// pool that does not hear an alignment request), owned storage as every
/// build has it, and a fresh 64x64 context.
fn on_gc7000(deaf: bool, case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| p.deaf = false);
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    with_platform(|p| p.deaf = deaf);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    with_platform(|p| p.deaf = false);
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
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
const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";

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

/* ---- the images ---------------------------------------------------------- */

/// The size of dEQP's fbo.render images: two super-tiles each way.
const W: u32 = 128;
const H: u32 = 128;

/// A depth or stencil image: its format, where it attaches, and whether it
/// is a texture or a renderbuffer.
#[derive(Clone, Copy, Debug)]
struct Image {
    internal: GLenum,
    point: GLenum,
    depth: bool,
    stencil: bool,
    texture: bool,
}

const fn image(internal: GLenum, point: GLenum, depth: bool, stencil: bool, texture: bool) -> Image {
    Image { internal, point, depth, stencil, texture }
}

const IMAGES: [Image; 10] = [
    image(GL_DEPTH_COMPONENT16, GL_DEPTH_ATTACHMENT, true, false, false),
    image(GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT, true, false, false),
    image(GL_DEPTH_COMPONENT32F, GL_DEPTH_ATTACHMENT, true, false, false),
    image(GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT, true, true, false),
    image(GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT, true, true, false),
    image(GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT, false, true, false),
    image(GL_DEPTH_COMPONENT16, GL_DEPTH_ATTACHMENT, true, false, true),
    image(GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT, true, false, true),
    image(GL_DEPTH_COMPONENT32F, GL_DEPTH_ATTACHMENT, true, false, true),
    image(GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT, true, true, true),
];

impl Image {
    fn name(self) -> String {
        format!("{} 0x{:x}", if self.texture { "texture" } else { "renderbuffer" }, self.internal)
    }

    fn mask(self) -> GLbitfield {
        let d = if self.depth { GL_DEPTH_BUFFER_BIT } else { 0 };
        d | if self.stencil { GL_STENCIL_BUFFER_BIT } else { 0 }
    }

    /// Make the image, `W` x `H`; its name and the GL error of making it.
    fn make(self) -> (GLuint, GLenum) {
        let mut name = 0;
        // SAFETY: plain GL calls.
        unsafe {
            if self.texture {
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                glTexStorage2D(GL_TEXTURE_2D, 1, self.internal, W as GLsizei, H as GLsizei);
            } else {
                glGenRenderbuffers(1, &mut name);
                glBindRenderbuffer(GL_RENDERBUFFER, name);
                glRenderbufferStorage(GL_RENDERBUFFER, self.internal, W as GLsizei, H as GLsizei);
            }
        }
        (name, err())
    }

    fn mem(self, name: GLuint) -> OsalGpuMem {
        let ctx = yakogl::gl::context::current().expect("a current context");
        if self.texture {
            let slot = names::slot_of(ctx, NameKind::Texture, name).expect("a texture");
            ctx.texture_object(slot).expect("a texture object").mem
        } else {
            let slot = names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer");
            ctx.renderbuffer_object(slot).expect("a renderbuffer object").mem
        }
    }

    /// A new framebuffer, left bound, with a new RGBA8 colour renderbuffer
    /// and this image `name`.
    fn framebuffer(self, name: GLuint) {
        let (mut colour, mut fb) = (0, 0);
        // SAFETY: plain GL calls.
        let status = unsafe {
            glGenRenderbuffers(1, &mut colour);
            glBindRenderbuffer(GL_RENDERBUFFER, colour);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W as GLsizei, H as GLsizei);
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour);
            if self.texture {
                glFramebufferTexture2D(GL_FRAMEBUFFER, self.point, GL_TEXTURE_2D, name, 0);
            } else {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, self.point, GL_RENDERBUFFER, name);
            }
            glCheckFramebufferStatus(GL_FRAMEBUFFER)
        };
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{}: status 0x{status:x}", self.name());
    }
}

/// Which depth stage a draw uses.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Depth test and write, no stencil test: the rasteriser's early depth.
    Early,
    /// A stencil test: the pixel engine's late stage.
    Late,
}

/// Draw the quad into the bound framebuffer; the writes of the streams it
/// submitted. Nothing may be refused.
fn draw(stage: Stage, prog: GLuint, what: &str) -> Vec<(u32, u32)> {
    let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glFinish();
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        if stage == Stage::Early {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LEQUAL);
        } else {
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, 1, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        }
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
    }
    let kicks0 = kicks();
    // SAFETY: as above.
    unsafe {
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the {stage:?} draw");
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "{what}: the {stage:?} draw refused");
    writes_since(kicks0)
}

/// Every depth surface address `w` gives the pixel engine, both pipes.
fn depth_addresses(w: &[(u32, u32)]) -> Vec<u32> {
    (0..2).flat_map(|pipe| all(w, pe_pipe_depth_addr(pipe))).collect()
}

/// The draw of `w` has the depth surface at `m`'s base and nowhere else.
fn assert_surface_is(w: &[(u32, u32)], m: &OsalGpuMem, what: &str) {
    let at = depth_addresses(w);
    assert!(!at.is_empty(), "{what}: no depth surface in the stream");
    assert!(at.iter().all(|&a| u64::from(a) == m.gpu), "{what}: depth surface at {at:x?}, storage at 0x{:x}", m.gpu);
}

/* ---- the cases ----------------------------------------------------------- */

/// The pool is the hostile one: a block that asks for nothing starts 64
/// bytes off a 128-byte boundary, where the two depth stages disagree.
#[test]
fn the_pool_gives_the_base_the_stages_disagree_at() {
    on_gc7000(false, || {
        let mut rb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W as GLsizei, H as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let ctx = yakogl::gl::context::current().expect("a current context");
        let slot = names::slot_of(ctx, NameKind::Renderbuffer, rb).expect("a renderbuffer");
        let m = ctx.renderbuffer_object(slot).expect("a renderbuffer object").mem;
        assert_eq!(m.gpu % STAGES_AGREE, POOL_ALIGN, "an RGBA8 renderbuffer's base 0x{:x}", m.gpu);
    });
}

/// A super-tiled layout asks for a page and has every level and layer on
/// one; a TILED colour layout of narrow texels asks for 64 bytes as before.
#[test]
fn a_super_tiled_layout_and_all_its_images_are_on_a_page() {
    assert_eq!(u64::from(SUPER_BASE_ALIGN), PAGE);
    assert!(u64::from(SUPER_BASE_ALIGN).is_multiple_of(STAGES_AGREE));
    for (kind, w, h, layers, levels) in [
        (Kind::Tex2D, 128, 128, 1, 1),
        (Kind::Tex2D, 64, 32, 1, 1),
        (Kind::Tex2D, 70, 37, 1, 7),
        (Kind::Tex2D, 1, 1, 1, 1),
        (Kind::Cube, 96, 96, 6, 7),
        (Kind::Array2D, 200, 40, 5, 8),
    ] {
        let what = format!("{kind:?} {w}x{h} x{layers}, {levels} levels");
        let l = owned::depth_layout(kind, w, h, layers, levels).expect("a depth layout");
        assert!(l.is_super_tiled(), "{what}");
        assert_eq!(l.align, SUPER_BASE_ALIGN, "{what}: the base alignment");
        assert!(u64::from(l.bytes).is_multiple_of(PAGE), "{what}: {} bytes", l.bytes);
        for level in 0..l.levels {
            for layer in 0..l.level[level as usize].layers {
                let off = l.layer_offset(level, layer) as u64;
                assert!(off.is_multiple_of(PAGE), "{what}: level {level} layer {layer} at {off:#x} from the base");
            }
        }
    }
    for bpp in [1, 2, 4] {
        let l = owned::owned_layout(Kind::Tex2D, bpp, 128, 128, 1, 1, PAD_X).expect("a colour layout");
        assert_eq!(l.align, BASE_ALIGN, "a TILED colour layout of {bpp}-byte texels");
    }
}

/// Every depth and stencil image gets storage on a page from the hostile
/// pool, and a clear, an early-depth draw and a late draw name it in place.
#[test]
fn a_depth_image_is_drawn_where_both_stages_agree() {
    for i in IMAGES {
        on_gc7000(false, || {
            let what = i.name();
            let prog = program();
            let (name, e) = i.make();
            assert_eq!(e, GL_NO_ERROR, "{what}: storage");
            let m = i.mem(name);
            assert!(!m.impl_.is_null(), "{what}: no storage");
            assert_eq!(m.gpu % STAGES_AGREE, 0, "{what}: the base 0x{:x} is where the depth stages disagree", m.gpu);
            assert_eq!(m.gpu % u64::from(SUPER_BASE_ALIGN), 0, "{what}: the base 0x{:x} is off a page", m.gpu);
            i.framebuffer(name);

            // SAFETY: plain GL calls.
            unsafe {
                glClearDepthf(1.0);
                glClearStencil(0);
                glClear(i.mask());
            }
            assert_eq!(err(), GL_NO_ERROR, "{what}: the clear");
            let stages: &[Stage] = match (i.depth, i.stencil) {
                (true, true) => &[Stage::Early, Stage::Late],
                (true, false) => &[Stage::Early],
                _ => &[Stage::Late],
            };
            for &stage in stages {
                let w = draw(stage, prog, &what);
                assert_surface_is(&w, &m, &format!("{what}, {stage:?}"));
                let early = all(&w, GC_RA_EARLY_DEPTH).last().is_some_and(|v| v & GC_RA_EARLY_DEPTH_TEST_ENABLE != 0);
                assert_eq!(early, stage == Stage::Early, "{what}, {stage:?}: the rasteriser's early depth test");
            }
        });
    }
}

/// A pool that does not hear the request gives a base off the alignment:
/// the storage is refused (GL_OUT_OF_MEMORY) and none is kept, so no draw
/// can name a depth surface there.
#[test]
fn a_depth_image_off_the_alignment_gets_no_storage() {
    for i in IMAGES {
        on_gc7000(true, || {
            let what = i.name();
            let (name, e) = i.make();
            assert_eq!(e, GL_OUT_OF_MEMORY, "{what}: storage off the layout's alignment");
            assert!(i.mem(name).impl_.is_null(), "{what}: kept storage it refused");
        });
    }
}
