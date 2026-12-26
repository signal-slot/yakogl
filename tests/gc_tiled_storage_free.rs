// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): owned texture storage (one TILED
//! resource the back end owns, issue #24, docs/notes/gc-tiled-storage.md)
//! is given back to the GPU pool whenever its texture goes: on
//! glDeleteTextures, when level 0 is specified at a new size (the texture
//! is laid out again), and when the context is destroyed. The old twin
//! model's failure (gc-pool-oom-cube4) was a pool that filled up; the
//! owned model must never leak.
//!
//! The stand-in OSAL counts the bytes live in the pool. Each case makes the
//! storage of its class, draws from it and deletes it, after one warm-up
//! round that makes what a program and a frame keep for good, and then
//! asserts that the pool's use is *equal* to what it was before:
//!
//! - a mipmapped 64x64 cube, a 2D array and an RGBA32F 2D texture, 200
//!   times each: create, upload, draw, glDeleteTextures;
//! - level 0 of each of the three redefined at a new size 64 times, then
//!   deleted;
//! - a texture deleted while attached to the bound framebuffer, and one
//!   deleted while bound to a unit; the next draw is recorded;
//! - the context destroyed with textures of the three classes still
//!   alive: every allocation they held is gone before the back end shuts
//!   down.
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
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;

/* ---- the stand-in OSAL (as tests/es3_gc_units_cube.rs), counting ------- */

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
    /// Allocations and frees since the platform was made, every heap.
    allocated: u64,
    freed: u64,
    /// Allocations in the data heap, where a tiled copy is made
    /// (where the old twin's `refresh` allocated).
    data_allocated: u64,
    /// Bytes live, every heap (the X2's one carve-out holds them all), and
    /// their high-water.
    live: u64,
    peak: u64,
}

/// The back end's data heap (src/vivante/backend.rs `GC_HEAP_DATA`): buffers,
/// textures, render targets and the tiled copies.
const DATA_HEAP: u64 = 0x4000_0000;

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
        p.allocated += 1;
        p.data_allocated += u64::from(heap_base == DATA_HEAP);
        p.live += size as u64;
        p.peak = p.peak.max(p.live);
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
                p.freed += 1;
                p.live -= a.size as u64;
                /* leaked, not dropped: addresses keep counting up, so a
                 * descriptor naming freed memory is seen, not read */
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

/// Bring the back end up on the stand-in OSAL with owned storage on, run
/// `case` on a fresh context (it returns true if it destroyed it), shut down. The
/// platform starts empty, so its tally is this case's.
fn on_gc7000(case: impl FnOnce(*mut yakogl::gl::context::GlContext) -> bool) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        let bump = core::mem::take(&mut p.bump);
        *p = Platform { bump, ..Platform::default() };
    });
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage */
        owned::set_enabled(true);
        new_context()
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(ctx)));
    if !matches!(r, Ok(true)) {
        // SAFETY: the context made above, not yet destroyed.
        unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    }
    yakogl::vivante::backend::gc_shutdown();
    owned::set_enabled(false);
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

fn new_context() -> *mut yakogl::gl::context::GlContext {
    // SAFETY: the back end is up.
    let c = unsafe { yakogl::gl::context::gl_context_create(64, 64) };
    assert!(!c.is_null(), "context pool exhausted");
    c
}

/// Bytes live in the pool, and how many allocations hold them.
fn pool() -> (u64, usize) {
    with_platform(|p| (p.live, p.allocs.len()))
}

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

/// The three classes of this file.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Class {
    /// A mipmapped 64x64 RGBA8 cube.
    Cube,
    /// A mipmapped 32x32x4 RGBA8 2D array.
    Array,
    /// A 64x64 RGBA32F 2D texture (128-bit texels).
    Float2d,
}

const CLASSES: [Class; 3] = [Class::Cube, Class::Array, Class::Float2d];

impl Class {
    fn target(self) -> GLenum {
        match self {
            Class::Cube => GL_TEXTURE_CUBE_MAP,
            Class::Array => GL_TEXTURE_2D_ARRAY,
            Class::Float2d => GL_TEXTURE_2D,
        }
    }

    fn sampler(self) -> (&'static str, &'static str) {
        match self {
            Class::Cube => ("samplerCube", "vec3(0.3, 0.5, 0.7)"),
            Class::Array => ("sampler2DArray", "vec3(0.3, 0.5, 1.0)"),
            Class::Float2d => ("sampler2D", "vec2(0.3, 0.5)"),
        }
    }

    /// The program that samples a texture of this class on unit 0.
    fn program(self) -> GLuint {
        let (ty, coord) = self.sampler();
        let vs = "#version 300 es\nin highp vec4 a_position;\nvoid main() {\n  gl_Position = a_position;\n}\n";
        let fs = format!(
            "#version 300 es\nprecision highp float;\nuniform highp {ty} s;\nout vec4 o;\n\
             void main() {{\n  o = texture(s, {coord});\n}}\n"
        );
        link(vs, &fs)
    }

    /// Make a texture of this class bound to unit 0, level 0 `size` square
    /// (the array: `size` by `size` by 4), with its levels.
    fn make(self, size: u32) -> GLuint {
        let levels = 32 - size.leading_zeros();
        let (rgba8, rgba32f) = (GL_RGBA8 as GLint, GL_RGBA32F as GLint);
        let data = vec![0x5au8; (size * size * 4 * 16) as usize * 4];
        let mut t: GLuint = 0;
        // SAFETY: plain GL calls; `data` holds the largest image used.
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glGenTextures(1, &mut t);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(self.target(), t);
            for l in 0..levels {
                let s = (size >> l).max(1) as GLsizei;
                match self {
                    Class::Cube => {
                        for face in 0..6 {
                            let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                            let p = data.as_ptr().cast();
                            glTexImage2D(target, l as GLint, rgba8, s, s, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
                        }
                    }
                    Class::Array => {
                        let p = data.as_ptr().cast();
                        glTexImage3D(self.target(), l as GLint, rgba8, s, s, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
                    }
                    Class::Float2d => {
                        if l == 0 {
                            let p = data.as_ptr().cast();
                            glTexImage2D(self.target(), 0, rgba32f, s, s, 0, GL_RGBA, GL_FLOAT, p);
                        }
                    }
                }
            }
            let min = if self == Class::Float2d { GL_NEAREST } else { GL_LINEAR_MIPMAP_NEAREST };
            glTexParameteri(self.target(), GL_TEXTURE_MIN_FILTER, min as GLint);
            glTexParameteri(self.target(), GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        }
        no_error(&format!("{self:?} {size}"));
        t
    }
}

/// One quad with `prog`, sampler `s` on unit 0; glFinish; and whether the
/// draw produced a kick.
fn draw(prog: GLuint) -> bool {
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(prog);
        glUniform1i(glGetUniformLocation(prog, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
    }
    no_error("the draw's state");
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls.
    unsafe {
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    no_error("draw");
    with_platform(|p| {
        let kicked = p.kicks.len() > kicks0;
        p.kicks.clear();
        kicked
    })
}

fn delete(t: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteTextures(1, &t) };
    no_error("glDeleteTextures");
}

/// One round: make, draw, delete. The pool must hold more while the texture
/// lives (the storage is real) and what it held before once it is gone.
fn warm_up(class: Class, prog: GLuint) {
    let t = class.make(64);
    assert!(draw(prog), "{class:?}: the warm-up draw is recorded");
    delete(t);
}

fn round(class: Class, prog: GLuint, size: u32) {
    let before = pool();
    let t = class.make(size);
    let held = pool();
    assert!(held.0 > before.0, "{class:?}: the texture's storage is in the pool ({before:?} -> {held:?})");
    assert!(draw(prog), "{class:?}: the draw is recorded");
    delete(t);
    assert_eq!(pool(), before, "{class:?}: deleting the texture gives its storage back");
}

#[test]
fn creating_drawing_and_deleting_a_texture_200_times_returns_the_pool() {
    on_gc7000(|ctx| {
        for class in CLASSES {
            let prog = class.program();
            /* what a program and a frame keep for good is made here */
            warm_up(class, prog);
            let start = pool();
            for _ in 0..200 {
                round(class, prog, 64);
            }
            assert_eq!(pool(), start, "{class:?}: 200 rounds leave the pool where it began");
            // SAFETY: one program name.
            unsafe { glDeleteProgram(prog) };
        }
        let _ = ctx;
        false
    });
}

#[test]
fn redefining_level_0_at_a_new_size_does_not_grow_the_pool() {
    on_gc7000(|ctx| {
        for class in CLASSES {
            let prog = class.program();
            warm_up(class, prog);
            let start = pool();
            let t = class.make(64);
            let one = pool();
            /* level 0 at a new size lays the texture out again each time:
             * the pool holds only the current layout */
            let sizes = [32u32, 64, 16, 64, 8, 32, 64, 16];
            let mut sized = Vec::new();
            for &s in sizes.iter().cycle().take(64) {
                // SAFETY: plain GL calls; the buffer holds the largest image.
                unsafe {
                    let data = vec![0x33u8; (s * s * 4 * 16 * 4) as usize];
                    glActiveTexture(GL_TEXTURE0);
                    glBindTexture(class.target(), t);
                    let p = data.as_ptr().cast();
                    match class {
                        Class::Cube => {
                            for face in 0..6 {
                                let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                                let (w, h) = (s as GLsizei, s as GLsizei);
                                glTexImage2D(target, 0, GL_RGBA8 as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
                            }
                        }
                        Class::Array => {
                            let (w, h) = (s as GLsizei, s as GLsizei);
                            glTexImage3D(
                                class.target(),
                                0,
                                GL_RGBA8 as GLint,
                                w,
                                h,
                                4,
                                0,
                                GL_RGBA,
                                GL_UNSIGNED_BYTE,
                                p,
                            );
                        }
                        Class::Float2d => {
                            let (w, h) = (s as GLsizei, s as GLsizei);
                            glTexImage2D(class.target(), 0, GL_RGBA32F as GLint, w, h, 0, GL_RGBA, GL_FLOAT, p);
                        }
                    }
                }
                no_error(&format!("{class:?}: level 0 at {s}"));
                /* the same size again gives the same pool use: no growth */
                let now = pool();
                match sized.iter().find(|(z, _)| *z == s) {
                    Some((_, was)) => assert_eq!(&now, was, "{class:?}: level 0 at {s} twice: the same pool"),
                    None => sized.push((s, now)),
                }
                assert!(draw(prog), "{class:?}: the draw at {s} is recorded");
            }
            assert!(one.0 > start.0, "{class:?}: the texture held storage");
            delete(t);
            assert_eq!(pool(), start, "{class:?}: after the redefines and the delete the pool is where it began");
            // SAFETY: one program name.
            unsafe { glDeleteProgram(prog) };
        }
        let _ = ctx;
        false
    });
}

#[test]
fn deleting_a_texture_attached_or_bound_frees_its_storage_and_the_next_draw_is_recorded() {
    on_gc7000(|ctx| {
        for class in CLASSES {
            let prog = class.program();
            warm_up(class, prog);
            let start = pool();
            /* attached to the bound framebuffer (a cube face, a layer, a 2D
             * level) and still bound to unit 0 */
            let t = class.make(64);
            let mut fb: GLuint = 0;
            // SAFETY: plain GL calls.
            unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                match class {
                    Class::Cube => glFramebufferTexture2D(
                        GL_FRAMEBUFFER,
                        GL_COLOR_ATTACHMENT0,
                        GL_TEXTURE_CUBE_MAP_POSITIVE_X,
                        t,
                        0,
                    ),
                    Class::Array => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 0, 1),
                    Class::Float2d => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0),
                }
            }
            no_error(&format!("{class:?}: attach"));
            delete(t);
            // SAFETY: plain GL calls; back to the default framebuffer.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteFramebuffers(1, &fb);
            }
            no_error(&format!("{class:?}: framebuffer"));
            assert_eq!(pool(), start, "{class:?}: deleted while attached: its storage is back");
            /* the next draw samples unit 0, which no longer holds the texture */
            assert!(draw(prog), "{class:?}: the draw after the delete is recorded");
            assert_eq!(pool(), start, "{class:?}: that draw takes no storage from the pool");
            // SAFETY: one program name.
            unsafe { glDeleteProgram(prog) };
        }
        let _ = ctx;
        false
    });
}

#[test]
fn destroying_the_context_frees_every_allocation_its_textures_held() {
    on_gc7000(|ctx| {
        let progs: Vec<GLuint> = CLASSES.iter().map(|c| c.program()).collect();
        for (c, p) in CLASSES.iter().zip(&progs) {
            warm_up(*c, *p);
        }
        let live_before = pool();
        /* textures of every class stay alive, bound, drawn from */
        let mut owned_gpu = Vec::new();
        for (c, p) in CLASSES.iter().zip(&progs) {
            let before = with_platform(|p| p.allocs.keys().copied().collect::<Vec<u64>>());
            let _t = c.make(64);
            assert!(draw(*p), "{c:?}: the draw is recorded");
            let new: Vec<u64> = with_platform(|p| p.allocs.keys().copied().filter(|g| !before.contains(g)).collect());
            assert!(!new.is_empty(), "{c:?}: the texture took storage");
            owned_gpu.extend(new);
        }
        assert!(pool().0 > live_before.0);
        // SAFETY: the context made by on_gc7000, destroyed here and not again.
        unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
        let left: Vec<u64> =
            with_platform(|p| owned_gpu.iter().copied().filter(|g| p.allocs.contains_key(g)).collect());
        assert!(left.is_empty(), "the context's destroy freed every allocation of its textures; left {left:x?}");
        true
    });
}
