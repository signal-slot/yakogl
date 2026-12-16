// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Interleaved draws and resolves on one 4x framebuffer, on the GL-core 4x
//! stand-in (gl-msaa-order-tests; docs/notes/es3-msaa-renderbuffers.md (b)5,
//! (b)7).
//!
//! The header and the stand-in are copied from tests/es3_msaa_gl.rs and
//! tests/es3_msaa_gl_switch.rs (`max_samples` 4; its `finish` is the job-end
//! resolve: a 4x target holds the colour of its draw only after `finish`).
//! Here every back-end hook the GL core calls is recorded in one ordered log
//! (`draw`, `flush`, `finish`), and the test writes a `Blit` marker into the
//! same log just before each glBlitFramebuffer. A resolve, as the back end
//! sees it, is what follows its marker: the GL core waits for the GPU
//! (`flush` then `finish`) and copies on the CPU; there is no separate
//! resolve hook in `YakoglBackend`. The pixels of the destinations show that
//! each resolve copied the draw before it.
//!
//! tests/es3_msaa_gl_draws.rs `redraw_after_a_resolve` checks the pixels and
//! the pending job of draw, resolve, draw, resolve; it does not assert the
//! hook sequence, which is what this file adds.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_order
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![allow(dead_code)]
#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::HashMap;
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// One entry of the ordered log.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ev {
    /// `draw` with vertices: (samples, target_id, target_gen).
    Draw(u8, u32, u32),
    /// `draw` with a clear and no vertices (a pending clear sent alone).
    ClearOnly(u8, u32, u32),
    /// `flush`.
    Flush,
    /// `finish`.
    Finish,
    /// The test is about to call glBlitFramebuffer (not a hook).
    Blit,
}

static LOG: Mutex<Vec<Ev>> = Mutex::new(Vec::new());

fn log(e: Ev) {
    LOG.lock().unwrap().push(e);
}

/// 4x targets with a colour waiting for the job-end resolve: gpu -> (w, h, rgba).
type Pending = HashMap<u64, (u32, u32, [u8; 4])>;
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn to_u8(c: [f32; 4]) -> [u8; 4] {
    [0, 1, 2, 3].map(|i| (c[i] * 255.0).round() as u8)
}

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.do_clear {
        let rgba = to_u8(d.clear_rgba);
        if d.samples > 1 {
            PENDING
                .lock()
                .unwrap()
                .get_or_insert_with(HashMap::new)
                .insert(d.target_gpu, (d.target_w, d.target_h, rgba));
        } else {
            /* the stand-in OSAL's gpu address is the CPU pointer; RGBA8 rows of w*4 */
            let px = core::slice::from_raw_parts_mut(d.target_gpu as *mut [u8; 4], (d.target_w * d.target_h) as usize);
            px.fill(rgba);
        }
    }
    if d.index_count != 0 {
        log(Ev::Draw(d.samples, d.target_id, d.target_gen));
    } else if d.do_clear {
        log(Ev::ClearOnly(d.samples, d.target_id, d.target_gen));
    }
    0
}

unsafe extern "C" fn b_flush() -> i32 {
    log(Ev::Flush);
    0
}

/// The job-end resolve of the stand-in: every 4x target holds its own colour
/// when the jobs are complete, and not before.
unsafe extern "C" fn b_finish_resolve() -> i32 {
    log(Ev::Finish);
    let p = PENDING.lock().unwrap().take().unwrap_or_default();
    for (gpu, (w, h, rgba)) in p {
        let px = core::slice::from_raw_parts_mut(gpu as *mut [u8; 4], (w * h) as usize);
        px.fill(rgba);
    }
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-msaa-gl-order".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/// [`BACKEND`] with the multisample capability on, every hook logged.
static BACKEND_MS4: YakoglBackend =
    YakoglBackend { max_samples: 4, flush: Some(b_flush), finish: Some(b_finish_resolve), ..BACKEND };

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The context with the 4x stand-in as the back end, the log empty.
fn context_ms4() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: a static table; the lock above serialises the tests. Plain GL calls.
    unsafe {
        backend::g_backend = &BACKEND_MS4;
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    *PENDING.lock().unwrap() = None;
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    program();
    LOG.lock().unwrap().clear();
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/// The log since the last call, emptied.
fn take() -> Vec<Ev> {
    core::mem::take(&mut *LOG.lock().unwrap())
}

/* ---- framebuffers, the program, the draw ------------------------------- */

struct Fbo {
    fb: GLuint,
    rb: GLuint,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(1, &self.rb);
        }
    }
}

/// An 8x8 RGBA8 framebuffer object of `samples` (0: plain), the window bound
/// after it is made.
fn fbo(samples: GLsizei) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls; one name each out.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, 8, 8);
        assert_eq!(glGetError(), GL_NO_ERROR);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    assert_eq!(err(), GL_NO_ERROR);
    Fbo { fb, rb }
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

/// The current program: one float output.
fn program() {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n",
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
    }
}

/// Bind `fb`, clear it to `c` and draw one covering triangle; no flush.
fn draw_on(fb: GLuint, c: [f32; 4]) {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: TRI is static and outlives the draw; plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glClearColor(c[0], c[1], c[2], c[3]);
        glClear(GL_COLOR_BUFFER_BIT);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// The (target_id, target_gen) of the last `Draw` of `seen`.
fn last_draw(seen: &[Ev]) -> (u32, u32) {
    let Some(Ev::Draw(_, id, gen)) = seen.iter().rev().find(|e| matches!(e, Ev::Draw(..))) else {
        panic!("no draw in {seen:?}");
    };
    (*id, *gen)
}

/// glBlitFramebuffer of colour from `read` to `draw_fb` over the whole 8x8,
/// with a `Blit` marker in the log first; the GL error.
fn resolve(read: GLuint, draw_fb: GLuint) -> GLenum {
    log(Ev::Blit);
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw_fb);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    err()
}

/// The 8x8 RGBA8 pixels of the 1x `fb` through glReadPixels (its own
/// flush and finish are taken out of the log).
fn read(fb: GLuint) -> Vec<[u8; 4]> {
    let before = LOG.lock().unwrap().len();
    let mut px = vec![[0x11u8; 4]; 64];
    // SAFETY: room for 8x8 RGBA/UNSIGNED_BYTE pixels.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadPixels(0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let mut l = LOG.lock().unwrap();
    assert!(
        l[before..].iter().all(|e| matches!(e, Ev::Flush | Ev::Finish)),
        "a read draws nothing: {:?}",
        &l[before..]
    );
    l.truncate(before);
    px
}

// Every channel is a multiple of 0.2, so it survives the round trip to u8.
const A: [f32; 4] = [1.0, 0.2, 0.0, 1.0];
const B: [f32; 4] = [0.0, 1.0, 0.4, 1.0];
const C: [f32; 4] = [0.6, 0.0, 0.8, 1.0];

/// What a resolve looks like to the back end: the marker, then the wait.
const RESOLVE: [Ev; 3] = [Ev::Blit, Ev::Flush, Ev::Finish];

fn seq(parts: &[&[Ev]]) -> Vec<Ev> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

/// One 4x draw of `c` into `ms`: its `Draw` event, checked to be 4x and to
/// name the renderbuffer.
fn draw_4x(ms: &Fbo, c: [f32; 4]) -> Ev {
    draw_on(ms.fb, c);
    let l = LOG.lock().unwrap().clone();
    let (id, gen) = last_draw(&l);
    assert_ne!(id, 0, "the 4x colour renderbuffer has an identity");
    Ev::Draw(4, id, gen)
}

/* ---- the cases ----------------------------------------------------------- */

/// Draw A, resolve, draw B, resolve: the back end sees draw(A), the wait,
/// draw(B), the wait, in that order, and the second resolve is neither merged
/// into the first nor dropped (it copies B).
#[test]
fn draw_resolve_draw_resolve() {
    let _g = context_ms4();
    let ms = fbo(4);
    let dst = fbo(0);
    let da = draw_4x(&ms, A);
    assert_eq!(resolve(ms.fb, dst.fb), GL_NO_ERROR);
    assert_eq!(read(dst.fb), vec![to_u8(A); 64], "the first resolve copied A");
    let db = draw_4x(&ms, B);
    assert_eq!(da, db, "both draws go to the same 4x target");
    assert_eq!(resolve(ms.fb, dst.fb), GL_NO_ERROR);
    assert_eq!(read(dst.fb), vec![to_u8(B); 64], "the second resolve copied B");
    assert_eq!(take(), seq(&[&[da], &RESOLVE, &[db], &RESOLVE]));
}

/// Two resolves of one 4x FBO into two different 1x targets: each waits, and
/// both hold the draw.
#[test]
fn two_resolves_into_two_targets() {
    let _g = context_ms4();
    let ms = fbo(4);
    let d1 = fbo(0);
    let d2 = fbo(0);
    let da = draw_4x(&ms, A);
    assert_eq!(resolve(ms.fb, d1.fb), GL_NO_ERROR);
    assert_eq!(resolve(ms.fb, d2.fb), GL_NO_ERROR);
    assert_eq!(read(d1.fb), vec![to_u8(A); 64]);
    assert_eq!(read(d2.fb), vec![to_u8(A); 64]);
    assert_eq!(take(), seq(&[&[da], &RESOLVE, &RESOLVE]));
}

/// A resolve with no draw since the last one still reaches the back end:
/// pinned, the GL core waits (flush, finish) again before every copy, even
/// with nothing new submitted; and it copies the same pixels.
#[test]
fn resolve_without_a_draw_since_the_last() {
    let _g = context_ms4();
    let ms = fbo(4);
    let dst = fbo(0);
    let da = draw_4x(&ms, A);
    assert_eq!(resolve(ms.fb, dst.fb), GL_NO_ERROR);
    /* the destination is redrawn on the CPU side so the second copy shows */
    // SAFETY: plain GL calls on a name this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, dst.fb);
        glClearColor(0.0, 0.0, 0.0, 0.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let l = take();
    assert_eq!(l[..4], seq(&[&[da], &RESOLVE])[..], "{l:?}");
    let Ev::ClearOnly(1, ..) = l[4] else { panic!("the 1x clear goes out alone: {l:?}") };
    assert_eq!(l[5..], [Ev::Flush], "{l:?}");
    assert_eq!(read(dst.fb), vec![[0; 4]; 64], "cleared");
    assert_eq!(resolve(ms.fb, dst.fb), GL_NO_ERROR);
    assert_eq!(take(), RESOLVE, "the second resolve, with no draw before it, still waits");
    assert_eq!(read(dst.fb), vec![to_u8(A); 64], "and copies the 4x FBO again");
}

/// A draw into the 1x destination between two resolves: it goes out between
/// them, and the second resolve overwrites it with the 4x FBO's colour, which
/// the 1x draw did not touch.
#[test]
fn draw_into_the_destination_between_resolves() {
    let _g = context_ms4();
    let ms = fbo(4);
    let dst = fbo(0);
    let da = draw_4x(&ms, A);
    assert_eq!(resolve(ms.fb, dst.fb), GL_NO_ERROR);
    draw_on(dst.fb, C);
    let l = LOG.lock().unwrap().clone();
    let Some(&Ev::Draw(1, id1, gen1)) = l.last() else { panic!("a 1x draw last: {l:?}") };
    assert_ne!(
        (id1, gen1),
        match da {
            Ev::Draw(_, i, g) => (i, g),
            _ => unreachable!(),
        }
    );
    assert_eq!(read(dst.fb), vec![to_u8(C); 64], "the 1x draw landed");
    assert_eq!(resolve(ms.fb, dst.fb), GL_NO_ERROR);
    assert_eq!(read(dst.fb), vec![to_u8(A); 64], "the second resolve copies the 4x FBO, still A");
    assert_eq!(take(), seq(&[&[da], &RESOLVE, &[Ev::Draw(1, id1, gen1)], &RESOLVE]));
}

/// glFlush and glFinish between the steps of draw A, resolve, draw B, resolve
/// add their own hooks where they are called and change nothing else: the
/// draws and resolves keep their order and the pixels are as without them.
#[test]
fn flush_and_finish_between_steps_keep_the_order() {
    let _g = context_ms4();
    let ms = fbo(4);
    let dst = fbo(0);
    let da = draw_4x(&ms, A);
    // SAFETY: plain GL calls.
    unsafe { glFlush() };
    assert_eq!(resolve(ms.fb, dst.fb), GL_NO_ERROR);
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let db = draw_4x(&ms, B);
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glFlush();
    }
    assert_eq!(resolve(ms.fb, dst.fb), GL_NO_ERROR);
    // SAFETY: plain GL calls.
    unsafe { glFlush() };
    assert_eq!(read(dst.fb), vec![to_u8(B); 64], "the second resolve copied B");
    let l = take();
    assert_eq!(
        l,
        seq(&[
            &[da, Ev::Flush],
            &RESOLVE,
            &[Ev::Flush, Ev::Finish],
            &[db, Ev::Flush, Ev::Finish, Ev::Flush],
            &RESOLVE,
            &[Ev::Flush],
        ])
    );
    /* without the extra hooks it is the sequence of draw_resolve_draw_resolve */
    let core: Vec<Ev> = {
        let mut v = Vec::new();
        let mut it = l.iter().copied().peekable();
        while let Some(e) = it.next() {
            match e {
                Ev::Blit => {
                    v.extend(RESOLVE);
                    it.next();
                    it.next();
                }
                Ev::Draw(..) => v.push(e),
                _ => {}
            }
        }
        v
    };
    assert_eq!(core, seq(&[&[da], &RESOLVE, &[db], &RESOLVE]));
}
