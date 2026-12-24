// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the owned tiled storage is released
//! (issue #24, docs/notes/gc-tiled-storage.md).
//!
//! The tiled twin's failure `gc-pool-oom-cube4` was a pool that filled: the
//! owned model must never leak. On the stand-in OSAL of
//! tests/gc_tiled_storage_units.rs, which counts every GPU allocation and
//! free and the bytes live, this file shows, with the owned path on:
//!
//! - creating, drawing and deleting 200 times a mipmapped 64x64 cube, a
//!   2D array and an RGBA32F 2D texture leaves the pool's use exactly where
//!   it began (and every one of them did own an allocation meanwhile);
//! - redefining level 0 at a new size many times (a re-layout each time)
//!   ends with the pool's use of one texture of the last size;
//! - deleting a texture still attached to a bound framebuffer or bound to a
//!   unit frees its storage, and a draw after it is recorded;
//! - destroying the context frees every allocation its textures held.
//!
//! The host OSAL reads every pixel black, so only the pool is checked here.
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

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_units.rs), counting --- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    nkicks: usize,
    faults: Vec<String>,
    allocated: u64,
    freed: u64,
    /// Bytes live, every heap.
    live: u64,
    /// (bytes, allocations) live after gc_init, before the context.
    base: (u64, usize),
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
        p.allocated += 1;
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
                p.freed += 1;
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
        p.nkicks += 1;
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

/// Bytes live in the pool now.
fn live() -> u64 {
    with_platform(|p| p.live)
}

/// Live allocation count.
fn live_count() -> usize {
    with_platform(|p| p.allocs.len())
}

/// Run `case(ctx)` with the Vivante back end up on the stand-in OSAL, its
/// owned storage on, and a fresh 64x64 context. The case may destroy the
/// context itself (it then returns true from the closure).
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
        owned::set_enabled(true);
        with_platform(|p| p.base = (p.live, p.allocs.len()));
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(ctx)));
    let destroyed = matches!(r, Ok(true));
    // SAFETY: the context made above, unless the case destroyed it.
    unsafe {
        if !destroyed {
            yakogl::gl::context::gl_context_destroy(ctx);
        }
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(false);
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing --------------------------------------------------------- */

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
        let mut log = vec![0u8; 4096];
        let mut len: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut len, log.as_mut_ptr() as *mut c_char);
        assert_eq!(ok, 1, "{text} did not compile: {}", String::from_utf8_lossy(&log[..len.max(0) as usize]));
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

/// One quad with `prog` (sampler `s` on unit 0): recorded, not refused.
fn draw(prog: GLuint) {
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(prog);
        glUniform1i(glGetUniformLocation(prog, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
    }
    no_error("the draw's state");
    let (kicks0, refused0) = (with_platform(|p| p.nkicks), gc_refused_draws());
    // SAFETY: plain GL calls.
    unsafe {
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    no_error("draw");
    assert_eq!(gc_refused_draws().wrapping_sub(refused0), 0, "the draw is recorded, not refused");
    assert!(with_platform(|p| p.nkicks) > kicks0, "the quad produced a kick");
}

fn sampler_prog(sampler: &str, coord: &str) -> GLuint {
    let vs = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {sampler} s;\nout vec4 o;\n\
         void main() {{ o = texture(s, {coord}); }}\n"
    );
    link(vs, &fs)
}

/// What a texture class is: its target, how it is specified, its program.
#[derive(Clone, Copy)]
enum Class {
    Cube,
    Array,
    F32,
}

const ALL: [(Class, &str); 3] =
    [(Class::Cube, "mipmapped 64x64 cube"), (Class::Array, "2D array"), (Class::F32, "RGBA32F 2D")];

fn prog_of(c: Class) -> GLuint {
    match c {
        Class::Cube => sampler_prog("samplerCube", "vec3(0.3, 0.5, 0.7)"),
        Class::Array => sampler_prog("sampler2DArray", "vec3(0.3, 0.5, 1.0)"),
        Class::F32 => sampler_prog("sampler2D", "vec2(0.3, 0.5)"),
    }
}

const CUBE_FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
];

/// Make a texture of class `c` on unit 0, level 0 `size` square, `levels`
/// levels; returns its name and target.
fn make(c: Class, size: u32, levels: u32) -> (GLuint, GLenum) {
    let data = vec![0x5au8; (size * size * 16 * 4) as usize];
    // SAFETY: plain GL calls; `data` holds the largest level.
    unsafe {
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let target = match c {
            Class::Cube => GL_TEXTURE_CUBE_MAP,
            Class::Array => GL_TEXTURE_2D_ARRAY,
            Class::F32 => GL_TEXTURE_2D,
        };
        glBindTexture(target, t);
        for l in 0..levels {
            let s = (size >> l).max(1) as GLsizei;
            match c {
                Class::Cube => {
                    for &f in &CUBE_FACES {
                        glTexImage2D(
                            f,
                            l as GLint,
                            GL_RGBA8 as GLint,
                            s,
                            s,
                            0,
                            GL_RGBA,
                            GL_UNSIGNED_BYTE,
                            data.as_ptr().cast(),
                        );
                    }
                }
                Class::Array => glTexImage3D(
                    target,
                    l as GLint,
                    GL_RGBA8 as GLint,
                    s,
                    s,
                    3,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    data.as_ptr().cast(),
                ),
                Class::F32 => glTexImage2D(
                    target,
                    l as GLint,
                    GL_RGBA32F as GLint,
                    s,
                    s,
                    0,
                    GL_RGBA,
                    GL_FLOAT,
                    data.as_ptr().cast(),
                ),
            }
        }
        let min = if levels > 1 { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        (t, target)
    }
}

fn delete(t: GLuint) {
    // SAFETY: one live name.
    unsafe { glDeleteTextures(1, &t) };
    no_error("glDeleteTextures");
}

/* ---- the cases ------------------------------------------------------------- */

#[test]
fn creating_drawing_and_deleting_a_texture_200_times_returns_the_pool() {
    for (class, what) in ALL {
        on_gc7000(|_| {
            let prog = prog_of(class);
            /* warm-up: the program's code and the frame's buffers are made
             * once; the texture's shader variant is cached with the program */
            let (t, target) = make(class, 64, 7);
            draw(prog);
            // SAFETY: plain GL call.
            unsafe { glBindTexture(target, 0) };
            delete(t);
            let (start, start_n) = (live(), live_count());
            for i in 0..200 {
                let before = live();
                let (t, target) = make(class, 64, 7);
                no_error(what);
                assert!(live() > before, "{what} #{i}: the texture owns an allocation");
                draw(prog);
                // SAFETY: plain GL call.
                unsafe { glBindTexture(target, 0) };
                delete(t);
                assert_eq!(live(), before, "{what} #{i}: the pool's use returns after the delete");
            }
            assert_eq!(live(), start, "{what}: the pool's use after 200 rounds is its starting value");
            assert_eq!(live_count(), start_n, "{what}: the live allocations are the starting ones");
            false
        });
    }
}

#[test]
fn redefining_level_0_at_a_new_size_does_not_grow_the_pool() {
    for (class, what) in ALL {
        on_gc7000(|_| {
            let prog = prog_of(class);
            let (t, target) = make(class, 64, 7);
            draw(prog);
            let mut bytes_of_last = 0;
            /* the same texture re-laid out many times, a size each time,
             * a full chain each time: the pool's use is a function of the
             * size alone, whatever came before */
            let sizes = [64u32, 48, 32, 40, 24, 64, 16, 56, 8, 64];
            let mut at_size: BTreeMap<u32, u64> = BTreeMap::new();
            for round in 0..60 {
                let size = sizes[round % sizes.len()];
                let data = vec![0x33u8; (size * size * 16 * 4) as usize];
                // SAFETY: plain GL calls; `data` holds a level 0.
                unsafe {
                    glActiveTexture(GL_TEXTURE0);
                    glBindTexture(target, t);
                    let s = size as GLsizei;
                    match class {
                        Class::Cube => {
                            for &f in &CUBE_FACES {
                                glTexImage2D(
                                    f,
                                    0,
                                    GL_RGBA8 as GLint,
                                    s,
                                    s,
                                    0,
                                    GL_RGBA,
                                    GL_UNSIGNED_BYTE,
                                    data.as_ptr().cast(),
                                );
                            }
                        }
                        Class::Array => glTexImage3D(
                            target,
                            0,
                            GL_RGBA8 as GLint,
                            s,
                            s,
                            3,
                            0,
                            GL_RGBA,
                            GL_UNSIGNED_BYTE,
                            data.as_ptr().cast(),
                        ),
                        Class::F32 => glTexImage2D(
                            target,
                            0,
                            GL_RGBA32F as GLint,
                            s,
                            s,
                            0,
                            GL_RGBA,
                            GL_FLOAT,
                            data.as_ptr().cast(),
                        ),
                    }
                }
                no_error(&format!("{what} round {round}: redefine to {size}"));
                draw(prog);
                let now = live();
                bytes_of_last = now;
                match at_size.get(&size) {
                    Some(&seen) => assert_eq!(now, seen, "{what} round {round}: size {size} takes what it took before"),
                    None => {
                        at_size.insert(size, now);
                    }
                }
            }
            assert!(bytes_of_last > 0);
            delete(t);
            false
        });
    }
}

#[test]
fn deleting_a_texture_attached_or_bound_frees_its_storage_and_the_next_draw_is_recorded() {
    on_gc7000(|_| {
        let prog = prog_of(Class::F32);
        let other = sampler_prog("samplerCube", "vec3(0.3, 0.5, 0.7)");
        /* warm the programs with a texture each, then take the baseline */
        for (class, p) in [(Class::F32, prog), (Class::Cube, other)] {
            let (t, target) = make(class, 64, 7);
            draw(p);
            // SAFETY: plain GL call.
            unsafe { glBindTexture(target, 0) };
            delete(t);
        }
        /* the sequence runs twice: the first time makes what a draw to a
         * framebuffer makes once (code for the target's format); the second
         * is measured */
        for round in 0..2 {
            let start = live();
            /* a cube face attached to a bound framebuffer, and still bound to
             * unit 1 (the sampler reads unit 0) */
            let (t, _) = make(Class::Cube, 64, 7);
            let mut fbo: GLuint = 0;
            // SAFETY: plain GL calls.
            unsafe {
                glActiveTexture(GL_TEXTURE1);
                glBindTexture(GL_TEXTURE_CUBE_MAP, t);
                glGenFramebuffers(1, &mut fbo);
                glBindFramebuffer(GL_FRAMEBUFFER, fbo);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_X, t, 0);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            }
            no_error("attach");
            draw(prog);
            assert!(live() > start, "the attached texture holds storage");
            delete(t);
            if round == 1 {
                assert_eq!(live(), start, "the deleted attached, bound texture's storage is freed");
            }
            /* the attachment is gone with the texture: the framebuffer is
             * incomplete and a draw to it is GL_INVALID_FRAMEBUFFER_OPERATION,
             * not a fault; then the default framebuffer draws */
            // SAFETY: plain GL calls.
            unsafe {
                assert_ne!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                assert_eq!(glGetError(), GL_INVALID_FRAMEBUFFER_OPERATION);
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteFramebuffers(1, &fbo);
                glActiveTexture(GL_TEXTURE0);
            }
            no_error("unbind");
            draw(prog);
            if round == 1 {
                assert_eq!(live(), start, "the draw after the delete allocates nothing that stays");
            }
            /* a cube deleted while bound to a unit, then a draw of another texture */
            let (c, _) = make(Class::Cube, 64, 7);
            draw(other);
            delete(c);
            draw(other);
            let (c2, target) = make(Class::Cube, 64, 7);
            draw(other);
            // SAFETY: plain GL call.
            unsafe { glBindTexture(target, 0) };
            delete(c2);
            if round == 1 {
                assert_eq!(live(), start, "no storage is left after the cubes");
            }
        }
        false
    });
}

/// A context that draws with `n` textures of `class` made and never
/// deleted, destroyed while they live; what the pool still holds right after
/// the destroy, and after the back end's shutdown.
fn destroyed_with(class: Class, n: usize, delete_first: bool) -> (u64, usize, u64, usize) {
    let mut held = (0, 0);
    on_gc7000(|ctx| {
        let before = live();
        let prog = prog_of(class);
        let names: Vec<_> = (0..n).map(|_| make(class, 64, 7)).collect();
        draw(prog);
        assert!(live() > before, "the textures hold storage");
        assert_eq!(names.len(), n);
        if delete_first {
            for (t, target) in names {
                // SAFETY: plain GL call.
                unsafe { glBindTexture(target, 0) };
                delete(t);
            }
        }
        // SAFETY: the context made by on_gc7000, destroyed once.
        unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
        held = (live(), live_count());
        true
    });
    (held.0, held.1, live(), live_count())
}

#[test]
fn destroying_the_context_frees_every_allocation_its_textures_held() {
    for (class, what) in ALL {
        let none = destroyed_with(class, 4, true);
        let four = destroyed_with(class, 4, false);
        assert_eq!(
            (four.0, four.1),
            (none.0, none.1),
            "{what}: four undeleted textures leave nothing the context's destroy held back (as when they were deleted first)"
        );
        assert_eq!(
            (four.2, four.3),
            (none.2, none.3),
            "{what}: and after the back end's shutdown, as when they were deleted first"
        );
        /* what is left is the back end's own (gc_init's, freed by no
         * context), the same in both runs */
    }
}
