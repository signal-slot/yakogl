// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The alpha bits of each draw target reach the back end
//! (`GlesDraw::target_alpha_bits_rt`, plan #505 item rgb-alpha-iface).
//!
//! `GlesDraw::target_alpha_bits` describes the frame target (target 0) only.
//! With four draw targets on the V3D an alpha-less format (GL_RGB8,
//! GL_RGB565) can sit at draw buffer 1..3, and the back end must make its
//! alpha read 1 there too (the write mask, the GL_DST_ALPHA blend factor and
//! the tile load's force-alpha-1 of tests/es3_mrt4_rgb_v3d.rs). The GL core
//! now hands over every target's width: `src/gl/draw.rs`
//! `resolve_target_alpha_bits`, from `framebuffer::fb_target_alpha_bits_n`
//! of the attachment behind each target. A slot with nothing attached keeps
//! 8, as does `GlesDraw::ZERO`, so a back end that does not read the field
//! sees no change.
//!
//! The back end here records what it is handed and draws nothing. Four draw
//! targets: the V3D knob `v3d_debug_set_draw_targets(4)` in a `test-knobs`
//! build, the host stand-in `backend::HOST_DRAW_TARGETS` otherwise (the V3D
//! build answers 3 until DRAW_TARGETS moves to 4).
//!
//! Run:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_draw_alpha_bits_rt
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, GLES_MAX_TARGETS};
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

/// What the back end was handed by one call of `draw`.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    do_clear: bool,
    num_targets: u8,
    /// Which targets have memory (`targets[k].gpu != 0`).
    written: [bool; GLES_MAX_TARGETS],
    alpha0: u8,
    alpha_rt: [u8; GLES_MAX_TARGETS],
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        do_clear: d.do_clear,
        num_targets: d.num_targets,
        written: core::array::from_fn(|k| d.targets[k].gpu != 0),
        alpha0: d.target_alpha_bits,
        alpha_rt: d.target_alpha_bits_rt,
    });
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
    name: c"es3-draw-alpha-bits-rt".as_ptr() as *const c_char,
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// Four draw targets: the V3D knob where the build has it, else the host
/// stand-in.
fn four_targets() {
    #[cfg(feature = "test-knobs")]
    yakogl::v3d::debug::v3d_debug_set_draw_targets(4);
    #[cfg(not(feature = "test-knobs"))]
    backend::HOST_DRAW_TARGETS.store(4, core::sync::atomic::Ordering::Relaxed);
}

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    four_targets();
    assert_eq!(backend::draw_targets(), 4);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

/// A bound 8x8 framebuffer with a renderbuffer of each format on colour
/// attachments 0.. (GL_NONE: nothing attached there); `bufs` is the
/// glDrawBuffers list.
fn framebuffer(formats: &[GLenum], bufs: &[GLenum]) -> Fbo {
    let (mut fb, mut rbs) = (0, Vec::new());
    // SAFETY: room for one name each.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, f) in formats.iter().enumerate() {
            if *f == GL_NONE {
                continue;
            }
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *f, 8, 8);
            assert_eq!(err(), GL_NO_ERROR, "storage {f:#x}");
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as GLenum, GL_RENDERBUFFER, rb);
            rbs.push(rb);
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{formats:#x?}");
    }
    Fbo { fb, rbs }
}

/// Every attachment of `formats` is a draw buffer, in order.
fn all_bufs(n: usize) -> Vec<GLenum> {
    (0..n).map(|i| GL_COLOR_ATTACHMENT0 + i as GLenum).collect()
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

/// The current program: four vec4 outputs.
fn program() {
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    for i in 0..4 {
        fs += &format!("layout(location = {i}) out vec4 o{i};\n");
    }
    fs += "void main() {\n";
    for i in 0..4 {
        fs += &format!("o{i} = vec4(0.25, 0.5, 0.75, 0.5);\n");
    }
    fs += "}\n";
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(GL_FRAGMENT_SHADER, &fs);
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

/// Draw one triangle; what the back end was handed for it.
fn draw() -> Seen {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    SEEN.lock().unwrap().clear();
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

/// glClear(GL_COLOR_BUFFER_BIT) alone; what the back end was handed for it.
fn clear() -> Seen {
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.25, 0.5, 0.75, 0.5);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.do_clear).expect("the clear reached the back end")
}

#[test]
fn zero_draw_says_eight_bits_for_every_target() {
    assert_eq!(GlesDraw::ZERO.target_alpha_bits_rt, [8; GLES_MAX_TARGETS]);
    assert_eq!(GlesDraw::ZERO.target_alpha_bits, 8);
}

/// The item's case: RGBA8, RGB8, RGB8, RGBA8 at draw buffers 0-3.
#[test]
fn draw_rgba8_rgb8_rgb8_rgba8_hands_over_8_0_0_8() {
    let _g = context();
    let formats = [GL_RGBA8, GL_RGB8, GL_RGB8, GL_RGBA8];
    let _fb = framebuffer(&formats, &all_bufs(4));
    program();
    let s = draw();
    assert_eq!(s.num_targets, 4, "{s:?}");
    assert_eq!(s.written, [true; 4], "{s:?}");
    assert_eq!(s.alpha_rt, [8, 0, 0, 8], "{s:?}");
    assert_eq!(s.alpha0, s.alpha_rt[0], "[0] is target_alpha_bits");
}

/// The same framebuffer, cleared: the clear carries the same widths.
#[test]
fn clear_rgba8_rgb8_rgb8_rgba8_hands_over_8_0_0_8() {
    let _g = context();
    let _fb = framebuffer(&[GL_RGBA8, GL_RGB8, GL_RGB8, GL_RGBA8], &all_bufs(4));
    let s = clear();
    assert_eq!(s.num_targets, 4, "{s:?}");
    assert_eq!(s.alpha_rt, [8, 0, 0, 8], "{s:?}");
}

/// Each width the GL core knows, at a target past the first: RGB565 0,
/// RGB5_A1 1, RGBA4 4; target 0 alpha-less too.
#[test]
fn draw_hands_over_each_formats_own_width() {
    let _g = context();
    let _fb = framebuffer(&[GL_RGB565, GL_RGB5_A1, GL_RGBA4, GL_RGB565], &all_bufs(4));
    program();
    let s = draw();
    assert_eq!(s.alpha_rt, [0, 1, 4, 0], "{s:?}");
    assert_eq!(s.alpha0, 0);
}

/// glDrawBuffers(NONE, ATT1, ATT2, ATT3): the list starts at attachment 1,
/// so target k is attachment k + 1 and the slot past the list keeps 8.
#[test]
fn leading_none_shifts_the_widths_with_the_targets() {
    let _g = context();
    let bufs = [GL_NONE, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];
    let _fb = framebuffer(&[GL_RGBA8, GL_RGB8, GL_RGBA8, GL_RGB8], &bufs);
    program();
    let s = draw();
    assert_eq!(s.num_targets, 3, "{s:?}");
    assert_eq!(s.alpha_rt, [0, 8, 0, 8], "{s:?}");
    assert_eq!(s.alpha0, 0);
}

/// A GL_NONE draw buffer in the middle has no memory: its slot keeps 8.
#[test]
fn none_slot_keeps_eight() {
    let _g = context();
    let bufs = [GL_COLOR_ATTACHMENT0, GL_NONE, GL_COLOR_ATTACHMENT2, GL_NONE];
    let _fb = framebuffer(&[GL_RGBA8, GL_RGB8, GL_RGB8, GL_NONE], &bufs);
    program();
    let s = draw();
    assert_eq!(s.written[..3], [true, false, true], "{s:?}");
    assert_eq!(s.alpha_rt, [8, 8, 0, 8], "{s:?}");
}

/// The default framebuffer: one target, the others keep 8.
#[test]
fn default_framebuffer_keeps_eight_past_target_0() {
    let _g = context();
    program();
    let s = draw();
    assert_eq!(s.alpha_rt[1..], [8; GLES_MAX_TARGETS - 1], "{s:?}");
    assert_eq!(s.alpha_rt[0], s.alpha0, "{s:?}");
}
