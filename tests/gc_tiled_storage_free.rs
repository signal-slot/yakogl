// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): owned texture storage (issue #24,
//! docs/notes/gc-tiled-storage.md) is released, never leaked. The old model's
//! failure gc-pool-oom-cube4 filled the 128 MiB pool; the owned model must
//! give back every byte it takes. The stand-in OSAL of
//! tests/gc_tiled_storage_units.rs counts the GPU memory live (bytes and
//! allocations); each case compares it before and after, for equality:
//!
//! - 200 times a texture is created, drawn and deleted (a mipmapped 64x64
//!   cube, a 12x5x3 2D array, an RGBA32F 2D): the pool is back at its
//!   starting value (after one round that makes the shared per-program
//!   allocations);
//! - level 0 is redefined at a new size many times: the pool at each step
//!   of a later cycle through the sizes equals the first cycle's, and
//!   deleting the texture returns it to its start;
//! - a texture deleted while attached to the bound framebuffer, or bound to
//!   a unit, frees its storage, and the next draw is recorded;
//! - destroying the context with textures still alive leaves the pool as
//!   deleting them first did.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_free
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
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
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;

/* ---- the stand-in OSAL, counting live memory ---------------------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
    /// Bytes live, every heap.
    live: u64,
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
        p.live += size as u64;
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if m.impl_.is_null() {
            return;
        }
        match p.allocs.remove(&m.gpu) {
            Some(a) => {
                p.live -= a.size as u64;
                /* leaked, not dropped: addresses keep counting up */
                core::mem::forget(a.mem);
            }
            None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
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

/// The pool's use: bytes and allocations live.
fn pool() -> (u64, usize) {
    with_platform(|p| (p.live, p.allocs.len()))
}

fn reset_platform() {
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        let bump = core::mem::take(&mut p.bump);
        *p = Platform { bump, ..Platform::default() };
    });
}

/// Bring the back end up with owned storage on and make a 64x64 context.
fn start() -> *mut yakogl::gl::context::GlContext {
    reset_platform();
    // SAFETY: the caller holds SERIAL; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    }
}

/// Destroy the context and shut the back end down.
fn stop(ctx: *mut yakogl::gl::context::GlContext) {
    // SAFETY: the context `start` made.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(false);
}

/// Run `case` with the back end and a context up, and check the OSAL
/// contract was kept.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = start();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    stop(ctx);
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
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

fn shader(ty: GLenum, text: &str) -> GLuint {
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

fn link(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

/// One quad with `prog` (sampler `s` on unit 0); the draw must be recorded.
fn draw(prog: GLuint) {
    let refused0 = gc_refused_draws();
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(prog);
        let at = glGetUniformLocation(prog, c"s".as_ptr());
        assert!(at >= 0, "the program has s");
        glUniform1i(at, 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    no_error("draw");
    assert_eq!(gc_refused_draws().wrapping_sub(refused0), 0, "the draw is recorded, not refused");
}

/// The classes of this file.
#[derive(Clone, Copy, Debug)]
enum Class {
    Cube,
    Array,
    Rgba32f,
}

impl Class {
    fn target(self) -> GLenum {
        match self {
            Class::Cube => GL_TEXTURE_CUBE_MAP,
            Class::Array => GL_TEXTURE_2D_ARRAY,
            Class::Rgba32f => GL_TEXTURE_2D,
        }
    }

    fn sampler(self) -> &'static str {
        match self {
            Class::Cube => "samplerCube",
            Class::Array => "sampler2DArray",
            Class::Rgba32f => "sampler2D",
        }
    }

    fn program(self) -> GLuint {
        let coord = match self {
            Class::Cube => "vec3(0.3, 0.5, 0.7)",
            Class::Array => "vec3(0.5, 0.5, 1.0)",
            Class::Rgba32f => "vec2(0.5, 0.5)",
        };
        let fs = format!(
            "#version 300 es\nprecision highp float;\nuniform highp {} s;\nout vec4 o;\n\
             void main() {{ o = texture(s, {coord}); }}\n",
            self.sampler()
        );
        link(VS, &fs)
    }

    /// Upload every level of a texture of side `side` (bound to unit 0).
    fn upload(self, side: u32) {
        let levels = 32 - side.leading_zeros();
        let data = vec![0x5au8; (side * side * 16 * 3) as usize];
        // SAFETY: plain GL calls; `data` covers every level (largest: 16 bytes a texel, 3 layers).
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            for l in 0..levels {
                let s = (side >> l).max(1) as GLsizei;
                match self {
                    Class::Cube => {
                        for f in 0..6 {
                            let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f;
                            let (i, t) = (GL_RGBA8 as GLint, GL_UNSIGNED_BYTE);
                            glTexImage2D(face, l as GLint, i, s, s, 0, GL_RGBA, t, data.as_ptr().cast());
                        }
                    }
                    Class::Array => {
                        let (i, t) = (GL_RGBA8 as GLint, GL_UNSIGNED_BYTE);
                        glTexImage3D(GL_TEXTURE_2D_ARRAY, l as GLint, i, s, s, 3, 0, GL_RGBA, t, data.as_ptr().cast());
                    }
                    Class::Rgba32f => {
                        let (i, t) = (GL_RGBA32F as GLint, GL_FLOAT);
                        glTexImage2D(GL_TEXTURE_2D, l as GLint, i, s, s, 0, GL_RGBA, t, data.as_ptr().cast());
                    }
                }
            }
            let min = GL_LINEAR_MIPMAP_NEAREST as GLint;
            let (t, mag) = (self.target(), GL_NEAREST as GLint);
            glTexParameteri(
                t,
                GL_TEXTURE_MIN_FILTER,
                if matches!(self, Class::Rgba32f) { GL_NEAREST as GLint } else { min },
            );
            glTexParameteri(t, GL_TEXTURE_MAG_FILTER, mag);
        }
        no_error("upload");
    }

    /// Make a texture on unit 0, upload it at `side`, return its name.
    fn make(self, side: u32) -> GLuint {
        let mut t: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut t);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(self.target(), t);
        }
        self.upload(side);
        t
    }
}

fn delete(t: GLuint) {
    // SAFETY: plain GL call.
    unsafe { glDeleteTextures(1, &t) };
    no_error("glDeleteTextures");
}

const CLASSES: [Class; 3] = [Class::Cube, Class::Array, Class::Rgba32f];

/* ---- the cases ---------------------------------------------------------- */

#[test]
fn creating_drawing_and_deleting_a_texture_200_times_returns_the_pool() {
    for class in CLASSES {
        on_gc7000(|| {
            let prog = class.program();
            /* one round makes what the program and the frame keep for good */
            let t = class.make(64);
            draw(prog);
            delete(t);
            let start = pool();
            for i in 0..200 {
                let t = class.make(64);
                draw(prog);
                delete(t);
                if i % 50 == 49 {
                    assert_eq!(pool(), start, "{class:?}: the pool after {} rounds", i + 1);
                }
            }
            assert_eq!(pool(), start, "{class:?}: 200 create/draw/delete rounds leave the pool as it was");
        });
    }
}

#[test]
fn redefining_level_0_at_a_new_size_does_not_grow_the_pool() {
    for class in CLASSES {
        on_gc7000(|| {
            let prog = class.program();
            let sides = [64u32, 32, 48, 16, 64, 8, 40, 64];
            /* the first draw of a program makes what it keeps for good */
            let t = class.make(64);
            draw(prog);
            delete(t);
            /* the same texture redefined through every size, cycle after
             * cycle: the pool at each step of a later cycle is exactly what
             * the first cycle had there (storage is reused or swapped, never
             * piled up) */
            let base = pool();
            let t = class.make(sides[0]);
            let mut first = Vec::new();
            for cycle in 0..6 {
                for (i, &s) in sides.iter().enumerate() {
                    class.upload(s);
                    draw(prog);
                    if cycle == 0 {
                        first.push(pool());
                    } else {
                        assert_eq!(pool(), first[i], "{class:?}: cycle {cycle}, redefined to {s}");
                    }
                }
            }
            delete(t);
            assert_eq!(pool(), base, "{class:?}: deleting the redefined texture frees it");
        });
    }
}

#[test]
fn deleting_a_texture_attached_or_bound_frees_its_storage_and_the_next_draw_is_recorded() {
    for class in CLASSES {
        on_gc7000(|| {
            let prog = class.program();
            let t0 = class.make(64);
            draw(prog);
            delete(t0);
            let start = pool();

            /* bound to unit 0 and sampled, deleted, drawn again */
            let t = class.make(64);
            draw(prog);
            delete(t);
            draw(prog);
            assert_eq!(pool(), start, "{class:?}: deleted while bound to a unit");

            /* attached to the bound framebuffer (2D only: a colour attachment) */
            if matches!(class, Class::Rgba32f) {
                let t = class.make(64);
                // SAFETY: plain GL calls.
                let fbo = unsafe {
                    let mut fbo: GLuint = 0;
                    glGenFramebuffers(1, &mut fbo);
                    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
                    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
                    fbo
                };
                no_error("the attachment");
                delete(t);
                /* the texture's name is gone; the framebuffer is incomplete, so draw to the default one */
                // SAFETY: plain GL calls.
                unsafe {
                    glBindFramebuffer(GL_FRAMEBUFFER, 0);
                    glDeleteFramebuffers(1, &fbo);
                }
                no_error("the framebuffer");
                draw(prog);
                assert_eq!(pool(), start, "{class:?}: deleted while attached to the bound framebuffer");
            }
        });
    }
}

#[test]
fn destroying_the_context_frees_every_allocation_its_textures_held() {
    for class in CLASSES {
        /* the pool after destroy when the textures were deleted first ... */
        let deleted_first = {
            let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            let ctx = start();
            let prog = class.program();
            let ts: Vec<GLuint> = (0..4).map(|_| class.make(64)).collect();
            draw(prog);
            for t in ts {
                delete(t);
            }
            stop(ctx);
            pool()
        };
        /* ... and when the context destroyed them */
        let left_alive = {
            let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            let ctx = start();
            let prog = class.program();
            let _ts: Vec<GLuint> = (0..4).map(|_| class.make(64)).collect();
            draw(prog);
            stop(ctx);
            pool()
        };
        assert_eq!(
            left_alive, deleted_first,
            "{class:?}: four undeleted textures leave nothing the context's destroy held back"
        );
        assert_eq!(
            left_alive,
            (0, 0),
            "{class:?}: nothing stays allocated after the context and the back end are gone"
        );
    }
}
