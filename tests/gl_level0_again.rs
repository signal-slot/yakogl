// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Level 0 of a mipmapped 2D texture specified again, at its size and format,
//! keeps the levels above it whether the draw that sampled it is done, queued
//! or in flight: each level is its own image (ES 2.0.25 3.7.10, ES 3.0.6
//! 3.8.14). A busy one-level texture takes new storage and waits for nothing.
//!
//! The stand-in OSAL and back end are as in tests/gl_texture_respec_busy.rs:
//! one kick stays in flight after a glFlush. A back end that samples in place
//! (PowerVR, Vivante, Mali) reads a draw's texture when its kick completes;
//! one that samples texel copies (V3D) reads it when the draw is recorded.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_level0_again
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_level0_again
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::*;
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

/* ---- the model: allocations, waits, and what each draw sampled ------------ */

#[derive(Default)]
struct Model {
    /// The back end copies a draw's texels when the draw is recorded.
    copies: bool,
    allocs: u32,
    /// Every storage, `(address, bytes)`; none is ever released.
    storages: Vec<(u64, usize)>,
    /// Calls that waited for a kick (`wait_kick`, `finish`).
    waits: u32,
    submitted: u32,
    completed: u32,
    recording: bool,
    /// What each draw of a kick samples in place, `(address, bytes)`.
    open: Vec<(u64, usize)>,
    in_flight: Vec<Vec<(u64, usize)>>,
    /// The bytes each draw sampled, in order.
    read: Vec<Vec<u8>>,
}

/// # Safety
/// `gpu` is the address of at least `n` bytes of a storage of `m_gpu_alloc`,
/// none of which is ever released.
unsafe fn texels(gpu: u64, n: usize) -> Vec<u8> {
    core::slice::from_raw_parts(gpu as *const u8, n).to_vec()
}

impl Model {
    fn submit(&mut self) {
        if self.recording {
            self.in_flight.push(core::mem::take(&mut self.open));
            self.submitted += 1;
            self.recording = false;
        }
    }

    fn complete_to(&mut self, kick: u32) {
        while self.completed < kick.min(self.submitted) {
            for (gpu, n) in self.in_flight.remove(0) {
                // SAFETY: a storage a draw named, never released.
                self.read.push(unsafe { texels(gpu, n) });
            }
            self.completed += 1;
        }
    }
}

static MODEL: Mutex<Option<Model>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Model) -> R) -> R {
    f(MODEL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Model::default))
}

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut u8;
    with(|m| {
        m.allocs += 1;
        m.storages.push((p as u64, size));
    });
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
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    assert_eq!(d.num_textures, 1, "every draw here samples the texture");
    let gpu = d.textures[0].base_gpu;
    with(|m| {
        /* the binding's `bytes` are level 0's: the whole chain is what the
         * storage holds from there */
        let storage = m.storages.iter().find(|&&(at, size)| (at..at + size as u64).contains(&gpu));
        let &(at, size) = storage.expect("a draw samples a storage");
        let n = size - (gpu - at) as usize;
        if m.copies {
            m.read.push(texels(gpu, n));
        } else {
            m.open.push((gpu, n));
        }
        m.recording = true;
    });
    0
}
unsafe extern "C" fn b_flush() -> i32 {
    with(|m| {
        m.submit();
        m.complete_to(m.submitted.saturating_sub(1));
    });
    0
}
unsafe extern "C" fn b_finish() -> i32 {
    with(|m| {
        m.waits += 1;
        m.submit();
        m.complete_to(m.submitted);
    });
    0
}
unsafe extern "C" fn b_wait_kick(kick: u32) -> i32 {
    with(|m| {
        m.waits += 1;
        m.complete_to(kick);
    });
    0
}
unsafe extern "C" fn b_kick_id() -> u32 {
    with(|m| m.submitted + 1)
}
unsafe extern "C" fn b_kick_pending(id: u32) -> bool {
    with(|m| id != 0 && id > m.completed && (id <= m.submitted || (id == m.submitted + 1 && m.recording)))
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

static IN_PLACE: YakoglBackend = YakoglBackend {
    name: c"gl-level0-again".as_ptr() as *const c_char,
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
    flush: Some(b_flush),
    finish: Some(b_finish),
    finish_previous: None,
    kick_id: Some(b_kick_id),
    kick_pending: Some(b_kick_pending),
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: Some(b_wait_kick),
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

static TEXEL_COPIES: YakoglBackend = YakoglBackend { samples_texel_copies: true, ..IN_PLACE };

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context on the back end asked for, with every kick completed.
fn context(copies: bool) -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &IN_PLACE;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context; no kick is pending when the
    // back end changes.
    unsafe {
        glFinish();
        yakogl::backend::g_backend = if copies { &TEXEL_COPIES } else { &IN_PLACE };
        while glGetError() != GL_NO_ERROR {}
    }
    with(|m| {
        m.copies = copies;
        m.read.clear();
    });
    g
}

/* ---- the scene ------------------------------------------------------------ */

/// The textures' side at level 0.
const SIDE: u32 = 8;
/// Every byte of level `l` as first uploaded, and of level 0 the second time.
const FIRST: [u8; 4] = [0x11, 0x22, 0x33, 0x44];
const SECOND: u8 = 0x99;

/// When level 0 is specified again, relative to the draw that sampled it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    Idle,
    Queued,
    InFlight,
}

const WHENS: [When; 3] = [When::Idle, When::Queued, When::InFlight];

fn program() -> GLuint {
    let shader = |kind: GLenum, text: &core::ffi::CStr| -> GLuint {
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(kind);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{text:?} did not compile");
            s
        }
    };
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(
            p,
            shader(GL_VERTEX_SHADER, c"attribute vec3 a;\nvoid main() { gl_Position = vec4(a, 1.0); }\n"),
        );
        glAttachShader(
            p,
            shader(
                GL_FRAGMENT_SHADER,
                c"precision mediump float;\nuniform sampler2D t;\nvoid main() { gl_FragColor = texture2D(t, vec2(0.5)); }\n",
            ),
        );
        glBindAttribLocation(p, 0, c"a".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        p
    }
}

fn image(level: u32, value: u8) {
    let side = SIDE >> level;
    let data = vec![value; (side * side * 4) as usize];
    let p = data.as_ptr() as *const c_void;
    let (l, s) = (level as GLint, side as GLsizei);
    // SAFETY: plain GL calls; `p` holds the image.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, l, GL_RGBA as GLint, s, s, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        assert_eq!(glGetError(), GL_NO_ERROR, "level {level}");
    }
}

/// A new texture of `levels` levels, level `l` of `FIRST[l]`, sampled by a
/// draw that is then as `when` says.
fn sampled(levels: u32, when: When) -> GLuint {
    let program = program();
    let mut tex = 0;
    // SAFETY: plain GL calls; room for one name each, 36 bytes of data.
    unsafe {
        let mut vbo = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(GL_ARRAY_BUFFER, 36, [0f32; 9].as_ptr() as *const c_void, GL_STATIC_DRAW);
        glVertexAttribPointer(0, 3, GL_FLOAT, GL_FALSE_B, 12, core::ptr::null());
        glEnableVertexAttribArray(0);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        let min = if levels > 1 { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glUseProgram(program);
    }
    (0..levels).for_each(|l| image(l, FIRST[l as usize]));
    draw();
    // SAFETY: plain GL calls.
    unsafe {
        match when {
            When::Idle => glFinish(),
            When::Queued => {}
            When::InFlight => glFlush(),
        }
    }
    tex
}

fn draw() {
    // SAFETY: plain GL calls; the array reads the vertex buffer.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

/// `(gpu_alloc calls, waits)` that `f` makes.
fn cost(f: impl FnOnce()) -> (u32, u32) {
    let before = with(|m| (m.allocs, m.waits));
    f();
    with(|m| (m.allocs - before.0, m.waits - before.1))
}

/// Wait for every kick and give what each draw sampled.
fn finish() -> Vec<Vec<u8>> {
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    with(|m| core::mem::take(&mut m.read))
}

/// Level `level` of `tex`, read back through a framebuffer.
fn read_level(tex: GLuint, level: u32) -> Vec<u8> {
    let side = SIDE >> level;
    let mut out = vec![0u8; (side * side * 4) as usize];
    let s = side as GLsizei;
    // SAFETY: plain GL calls; `out` holds the `side` x `side` RGBA texels.
    unsafe {
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level as GLint);
        glReadPixels(0, 0, s, s, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        assert_eq!(glGetError(), GL_NO_ERROR, "level {level}");
    }
    out
}

/// The draw's texels hold exactly `levels` levels, level `l` of `values[l]`,
/// wherever the layout puts them (the padding is zero).
fn assert_holds(read: &[u8], values: &[u8], what: &str) {
    for value in FIRST.into_iter().chain([SECOND]) {
        let level = values.iter().position(|&v| v == value);
        let want = level.map_or(0, |l| ((SIDE >> l) * (SIDE >> l) * 4) as usize);
        assert_eq!(read.iter().filter(|&&b| b == value).count(), want, "{what}: bytes of {value:#x}");
    }
}

/* ---- the tests ------------------------------------------------------------ */

#[test]
fn level_0_again_keeps_the_levels_above_it() {
    for copies in [false, true] {
        for when in WHENS {
            let what = format!("texel copies {copies}, {when:?}");
            let _g = context(copies);
            let tex = sampled(4, when);
            /* the storage stays; only sampling in place has a kick to wait for */
            let waits = u32::from(!copies && when != When::Idle);
            assert_eq!(cost(|| image(0, SECOND)), (0, waits), "{what}: (allocations, waits)");
            draw();
            let read = finish();
            let second = [SECOND, FIRST[1], FIRST[2], FIRST[3]];
            assert_holds(&read[0], &FIRST, &format!("{what}: the earlier draw"));
            assert_holds(&read[1], &second, &format!("{what}: the later draw"));
            for (level, value) in second.into_iter().enumerate() {
                let got = read_level(tex, level as u32);
                assert!(got.iter().all(|&b| b == value), "{what}: level {level} reads {got:?}");
            }
            // SAFETY: a plain GL call.
            unsafe { glDeleteTextures(1, &tex) };
        }
    }
}

#[test]
fn a_busy_one_level_texture_takes_new_storage_without_a_wait() {
    for copies in [false, true] {
        for when in WHENS {
            let what = format!("texel copies {copies}, {when:?}");
            let _g = context(copies);
            let tex = sampled(1, when);
            let allocations = u32::from(when != When::Idle);
            assert_eq!(cost(|| image(0, SECOND)), (allocations, 0), "{what}: (allocations, waits)");
            draw();
            let read = finish();
            assert_holds(&read[0], &FIRST[..1], &format!("{what}: the earlier draw"));
            assert_holds(&read[1], &[SECOND], &format!("{what}: the later draw"));
            // SAFETY: a plain GL call.
            unsafe { glDeleteTextures(1, &tex) };
        }
    }
}
