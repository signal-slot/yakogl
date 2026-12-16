// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: the depth test and face culling state glmark2-es2's
//! model scenes (build, shading, bump) set every frame, on the Mali back end
//! (plan #367). glmark2 enables GL_DEPTH_TEST with glDepthFunc(GL_LEQUAL),
//! clears with glClearDepthf(1.0), and turns GL_CULL_FACE on with
//! glCullFace(GL_BACK) and the default glFrontFace(GL_CCW); this test also
//! covers GL_LESS, glDepthMask(GL_FALSE) and glFrontFace(GL_CW). The shaders
//! are written for this test: a position with a uniform depth and a flat
//! uniform colour.
//!
//! Two overlapping triangles at different depths, in either draw order, and a
//! back-facing (clockwise) triangle are drawn into an RGBA8 framebuffer
//! object with a 16-bit depth renderbuffer, and the cull cases also into the
//! default framebuffer (whose y is flipped).
//!
//! Checked: both shaders compile and the program links on the Mali compiler,
//! the framebuffer is complete, each draw raises no GL error and reaches the
//! Mali with the depth test, function and write, the clear depth, the cull
//! winding and the front face that the GL state set, and the Mali takes it.
//!
//! Pixels: the host has no Mali OSAL, so `mali_draw` takes the draw and ends
//! at `-ENODEV`; no shader executes and no pixel is written (the stand-in of
//! `tests/mali_glmark2_blend_draw.rs`). This is a host limit, not a back-end
//! defect. glReadPixels therefore returns the zeroed storage, which is
//! asserted as the current behaviour. Beside it, `Board` replays the recorded
//! draws through the per-fragment rules of ES 2.0 3.5.1 (culling) and 4.1.5
//! (depth test, depth write), so the colour each case should show on a board
//! is computed from the state the Mali was handed and checked against the
//! triangle that must be visible; the board session reads the real pixels.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_depth_cull
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesCmp, GlesCull, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::backend::{mali_draw, yakogl_backend_mali};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENODEV;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u8; size].into_boxed_slice()).as_mut_ptr();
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

/// What the back end was handed for one call, and what the Mali made of it.
#[derive(Clone, Copy, Debug)]
struct Seen {
    index_count: u32,
    do_clear: bool,
    clear_rgba: [f32; 4],
    do_clear_depth: bool,
    clear_depth: f32,
    depth_test: bool,
    depth_func: GlesCmp,
    depth_write: bool,
    depth_range: [f32; 2],
    cull: GlesCull,
    front_cw: bool,
    flip_y: bool,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let mali = if d.index_count == 0 { 0 } else { mali_draw(d) };
    SEEN.lock().unwrap().push(Seen {
        index_count: d.index_count,
        do_clear: d.do_clear,
        clear_rgba: d.clear_rgba,
        do_clear_depth: d.do_clear_depth,
        clear_depth: d.clear_depth,
        depth_test: d.depth_test,
        depth_func: d.depth_func,
        depth_write: d.depth_write,
        depth_range: d.depth_range,
        cull: d.cull,
        front_cw: d.front_cw,
        flip_y: d.flip_y,
        mali,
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

/// The Mali's table with the stand-in's own entries (a draw that records, a
/// heap base, no hardware to start or wait for).
fn stand_in() -> &'static YakoglBackend {
    let m = &yakogl_backend_mali;
    Box::leak(Box::new(YakoglBackend {
        name: m.name,
        native_attrib_formats: m.native_attrib_formats,
        rt_rgba8888_is_bgra: m.rt_rgba8888_is_bgra,
        mip_level_align: m.mip_level_align,
        compressed_blocks_in_rows: m.compressed_blocks_in_rows,
        native_layered_textures: m.native_layered_textures,
        front_facing_shader_variant: m.front_facing_shader_variant,
        etc1_decoded_at_upload: m.etc1_decoded_at_upload,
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
        max_instance_divisor: m.max_instance_divisor,
        wait_kick: None,
        samples_texel_copies: m.samples_texel_copies,
        attachment_gone: None,
        depth_resolve: None,
        query_begin: None,
        query_end: None,
        query_result: None,
        generate_mipmap: m.generate_mipmap,
        return_mipmap_chain: m.return_mipmap_chain,
        linear_row_align: m.linear_row_align,
        uniforms_host_only: m.uniforms_host_only,
        ds_write: None,
        stencil_resolve: None,
        max_samples: m.max_samples,
        max_index_size: 0,
    }))
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = stand_in();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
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
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n as usize]));
        s
    }
}

fn program() -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const VS: &str = "attribute vec2 a_pos;
uniform float u_z;
void main()
{
    gl_Position = vec4(a_pos, u_z, 1.0);
}
";
const FS: &str = "precision mediump float;
uniform vec4 u_color;
void main()
{
    gl_FragColor = u_color;
}
";

/// Counter-clockwise in GL's window space (y up): a front face under the
/// default glFrontFace(GL_CCW). It covers the whole 8x8 target.
static CCW: [f32; 6] = [-1.0, -1.0, 3.0, -1.0, -1.0, 3.0];
/// The same triangle wound clockwise.
static CW: [f32; 6] = [-1.0, -1.0, -1.0, 3.0, 3.0, -1.0];

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const CLEAR: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

/// What glReadPixels returns on the host: the clear and the draws are handed
/// to the stand-in back end, which writes nothing, so the zeroed storage is
/// read.
const UNWRITTEN: [u8; 4] = [0, 0, 0, 0];

fn rgba8(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

/// Clockwise in GL's window space (twice the signed area is negative).
fn is_cw(v: &[f32; 6]) -> bool {
    let (ax, ay, bx, by, cx, cy) = (v[0], v[1], v[2], v[3], v[4], v[5]);
    (bx - ax) * (cy - ay) - (cx - ax) * (by - ay) < 0.0
}

/// One pixel of a board that honours the state the Mali was handed: the
/// clear, the cull winding (ES 2.0 3.5.1) and the depth test and write
/// (4.1.5) of each recorded call, in order.
struct Board {
    colour: [f32; 4],
    depth: f32,
}

impl Board {
    fn new() -> Self {
        Board { colour: [0.0; 4], depth: 0.0 }
    }

    fn pass(func: GlesCmp, z: f32, stored: f32) -> bool {
        match func {
            backend::GLES_CMP_NEVER => false,
            backend::GLES_CMP_LESS => z < stored,
            backend::GLES_CMP_EQUAL => z == stored,
            backend::GLES_CMP_LEQUAL => z <= stored,
            backend::GLES_CMP_GREATER => z > stored,
            backend::GLES_CMP_NOTEQUAL => z != stored,
            backend::GLES_CMP_GEQUAL => z >= stored,
            backend::GLES_CMP_ALWAYS => true,
            f => panic!("depth function {f} is not a GLES_CMP_*"),
        }
    }

    /// Apply one recorded call whose triangle is `tri`, at clip depth `z`,
    /// with `colour`. The cull code is in GL's winding terms whatever the
    /// target's orientation (`flip_y` is the back end's to mirror).
    fn apply(&mut self, s: &Seen, tri: &[f32; 6], z: f32, colour: [f32; 4]) {
        if s.do_clear {
            self.colour = s.clear_rgba;
        }
        if s.do_clear_depth {
            self.depth = s.clear_depth;
        }
        if s.index_count == 0 {
            return;
        }
        let culled = match s.cull {
            backend::GLES_CULL_NONE => false,
            backend::GLES_CULL_CW => is_cw(tri),
            backend::GLES_CULL_CCW => !is_cw(tri),
            c => panic!("cull code {c} is not a GLES_CULL_*"),
        };
        if culled {
            return;
        }
        let [n, f] = s.depth_range;
        let zw = n + (f - n) * (z * 0.5 + 0.5);
        if s.depth_test && !Self::pass(s.depth_func, zw, self.depth) {
            return;
        }
        self.colour = colour;
        if s.depth_test && s.depth_write {
            self.depth = zw;
        }
    }
}

/// One triangle of a case: its vertices, clip depth and colour.
#[derive(Clone, Copy)]
struct Tri {
    v: &'static [f32; 6],
    z: f32,
    colour: [f32; 4],
}

/// The per-frame state glmark2 sets before a model scene's draws.
#[derive(Clone, Copy)]
struct State {
    depth: Option<GLenum>,
    depth_mask: bool,
    clear_depth: f32,
    cull: Option<GLenum>,
    front: GLenum,
}

/// glmark2's model scenes: LEQUAL, depth writes on, clear depth 1.0, back
/// faces culled, counter-clockwise fronts.
const GLMARK2: State =
    State { depth: Some(GL_LEQUAL), depth_mask: true, clear_depth: 1.0, cull: Some(GL_BACK), front: GL_CCW };

/// An RGBA8 texture and a 16-bit depth renderbuffer as a framebuffer's
/// attachments.
fn target(w: i32, h: i32) -> (GLuint, GLuint, GLuint) {
    let (mut fbo, mut tex, mut rb) = (0, 0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, w, h);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    (fbo, tex, rb)
}

fn release(t: Option<(GLuint, GLuint, GLuint)>) {
    // SAFETY: names this test made.
    unsafe {
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_CULL_FACE);
        glDepthMask(1);
        glDepthFunc(GL_LESS);
        glFrontFace(GL_CCW);
        glCullFace(GL_BACK);
        glClearDepthf(1.0);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        if let Some(t) = t {
            glDeleteFramebuffers(1, &t.0);
            glDeleteTextures(1, &t.1);
            glDeleteRenderbuffers(1, &t.2);
        }
    }
}

/// Set `st`, clear colour and depth, draw `tris` in order, read pixel (4, 4).
/// Returns every call the back end saw and the colour a board would show.
fn run(fbo: bool, st: State, tris: &[Tri]) -> (Vec<Seen>, [u8; 4]) {
    let _g = context();
    let t = fbo.then(|| target(8, 8));
    let p = program();
    let mut px = [0xa5u8; 4];
    // SAFETY: the arrays are static; `px` holds one RGBA8 pixel.
    unsafe {
        glViewport(0, 0, 8, 8);
        match st.depth {
            Some(f) => {
                glEnable(GL_DEPTH_TEST);
                glDepthFunc(f);
            }
            None => glDisable(GL_DEPTH_TEST),
        }
        glDepthMask(st.depth_mask as GLboolean);
        match st.cull {
            Some(m) => {
                glEnable(GL_CULL_FACE);
                glCullFace(m);
            }
            None => glDisable(GL_CULL_FACE),
        }
        glFrontFace(st.front);
        glClearColor(CLEAR[0], CLEAR[1], CLEAR[2], CLEAR[3]);
        glClearDepthf(st.clear_depth);
        // glDepthMask(GL_FALSE) also masks the depth clear (ES 2.0 4.2.3):
        // glmark2 clears with writes on, so the mask goes off after it.
        glDepthMask(1);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glDepthMask(st.depth_mask as GLboolean);
        let (zl, cl) = (glGetUniformLocation(p, c"u_z".as_ptr()), glGetUniformLocation(p, c"u_color".as_ptr()));
        assert!(zl >= 0 && cl >= 0, "uniform locations");
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glEnableVertexAttribArray(0);
        for tri in tris {
            glUniform1f(zl, tri.z);
            glUniform4f(cl, tri.colour[0], tri.colour[1], tri.colour[2], tri.colour[3]);
            glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, tri.v.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "the draws");
    // SAFETY: one pixel into `px`.
    unsafe { glReadPixels(4, 4, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    assert_eq!(err(), GL_NO_ERROR, "the read");
    if fbo {
        // Current behaviour: the host runs no shader and clears nothing.
        assert_eq!(px, UNWRITTEN, "no pixel is written on the host");
    }
    let seen = core::mem::take(&mut *SEEN.lock().unwrap());
    // SAFETY: a name this test made.
    unsafe { glDeleteProgram(p) };
    release(t);

    let draws: Vec<&Seen> = seen.iter().filter(|s| s.index_count > 0).collect();
    assert_eq!(draws.len(), tris.len(), "one back-end draw per glDrawArrays: {seen:?}");
    let mut board = Board::new();
    let mut k = 0;
    for s in &seen {
        if s.index_count > 0 {
            assert_eq!(s.mali, -ENODEV, "the Mali takes the draw: {s:?}");
            assert_eq!(s.flip_y, !fbo, "the default framebuffer is y-flipped, an FBO is not");
            board.apply(s, tris[k].v, tris[k].z, tris[k].colour);
            k += 1;
        } else {
            board.apply(s, &CCW, 0.0, [0.0; 4]);
        }
    }
    (seen, rgba8(board.colour))
}

fn draws(seen: &[Seen]) -> Vec<Seen> {
    seen.iter().filter(|s| s.index_count > 0).copied().collect()
}

const NEAR: f32 = -0.5;
const FAR: f32 = 0.5;

#[test]
fn hand_computed_values() {
    assert!(!is_cw(&CCW) && is_cw(&CW), "the two windings");
    assert_eq!(rgba8(CLEAR), [64, 128, 191, 255]);
    // A board with the glmark2 state: LEQUAL keeps the nearer of two.
    let s = Seen {
        index_count: 3,
        do_clear: true,
        clear_rgba: CLEAR,
        do_clear_depth: true,
        clear_depth: 1.0,
        depth_test: true,
        depth_func: backend::GLES_CMP_LEQUAL,
        depth_write: true,
        depth_range: [0.0, 1.0],
        cull: backend::GLES_CULL_CW,
        front_cw: false,
        flip_y: false,
        mali: -ENODEV,
    };
    let mut b = Board::new();
    b.apply(&s, &CCW, NEAR, RED);
    assert_eq!((b.colour, b.depth), (RED, 0.25));
    let s2 = Seen { do_clear: false, do_clear_depth: false, ..s };
    b.apply(&s2, &CCW, FAR, GREEN);
    assert_eq!(b.colour, RED, "the far one fails LEQUAL");
    b.apply(&s2, &CW, NEAR - 0.25, BLUE);
    assert_eq!(b.colour, RED, "the clockwise one is culled");
}

#[test]
fn glmark2_state_reaches_the_mali() {
    let (seen, _) = run(true, GLMARK2, &[Tri { v: &CCW, z: 0.0, colour: RED }]);
    let clear = seen.iter().find(|s| s.do_clear_depth).expect("the depth clear reaches the back end");
    assert_eq!(clear.clear_depth, 1.0, "glClearDepthf(1.0)");
    assert!(seen.iter().any(|s| s.do_clear && s.clear_rgba == CLEAR), "the colour clear");
    let d = draws(&seen)[0];
    assert!(d.depth_test && d.depth_write);
    assert_eq!(d.depth_func, backend::GLES_CMP_LEQUAL);
    assert_eq!(d.depth_range, [0.0, 1.0]);
    assert_eq!(d.cull, backend::GLES_CULL_CW, "GL_BACK under GL_CCW culls clockwise faces");
    assert!(!d.front_cw);
}

#[test]
fn clear_depth_value_reaches_the_mali() {
    let st = State { clear_depth: 0.5, ..GLMARK2 };
    // At window depth 0.75 (clip 0.5) the triangle is behind the 0.5 clear.
    let (seen, px) = run(true, st, &[Tri { v: &CCW, z: FAR, colour: RED }]);
    let clear = seen.iter().find(|s| s.do_clear_depth).expect("the depth clear");
    assert_eq!(clear.clear_depth, 0.5, "glClearDepthf(0.5)");
    assert_eq!(px, rgba8(CLEAR), "the triangle behind the clear depth is hidden");
}

#[test]
fn lequal_near_after_far() {
    let (seen, px) =
        run(true, GLMARK2, &[Tri { v: &CCW, z: FAR, colour: GREEN }, Tri { v: &CCW, z: NEAR, colour: RED }]);
    assert!(draws(&seen).iter().all(|d| d.depth_test && d.depth_func == backend::GLES_CMP_LEQUAL));
    assert_eq!(px, rgba8(RED), "the near triangle is visible");
}

#[test]
fn lequal_far_after_near() {
    let (_, px) = run(true, GLMARK2, &[Tri { v: &CCW, z: NEAR, colour: RED }, Tri { v: &CCW, z: FAR, colour: GREEN }]);
    assert_eq!(px, rgba8(RED), "the far triangle fails the test");
}

#[test]
fn lequal_equal_depth_passes() {
    let (_, px) = run(true, GLMARK2, &[Tri { v: &CCW, z: NEAR, colour: RED }, Tri { v: &CCW, z: NEAR, colour: GREEN }]);
    assert_eq!(px, rgba8(GREEN), "LEQUAL passes the same depth: the second draw wins");
}

#[test]
fn less_equal_depth_fails() {
    let st = State { depth: Some(GL_LESS), ..GLMARK2 };
    let (seen, px) = run(true, st, &[Tri { v: &CCW, z: NEAR, colour: RED }, Tri { v: &CCW, z: NEAR, colour: GREEN }]);
    assert!(draws(&seen).iter().all(|d| d.depth_func == backend::GLES_CMP_LESS));
    assert_eq!(px, rgba8(RED), "LESS fails the same depth: the first draw stays");
}

#[test]
fn less_near_after_far() {
    let st = State { depth: Some(GL_LESS), ..GLMARK2 };
    let (_, px) = run(true, st, &[Tri { v: &CCW, z: FAR, colour: GREEN }, Tri { v: &CCW, z: NEAR, colour: RED }]);
    assert_eq!(px, rgba8(RED));
}

#[test]
fn depth_mask_off_keeps_the_cleared_depth() {
    let st = State { depth_mask: false, ..GLMARK2 };
    let (seen, px) = run(true, st, &[Tri { v: &CCW, z: NEAR, colour: RED }, Tri { v: &CCW, z: FAR, colour: GREEN }]);
    let clear = seen.iter().find(|s| s.do_clear_depth).expect("the depth clear is not masked");
    assert_eq!(clear.clear_depth, 1.0);
    assert!(draws(&seen).iter().all(|d| d.depth_test && !d.depth_write), "glDepthMask(GL_FALSE)");
    assert_eq!(px, rgba8(GREEN), "the near draw wrote no depth, so the far one passes");
}

#[test]
fn depth_test_off_draw_order_wins() {
    let st = State { depth: None, ..GLMARK2 };
    let (seen, px) = run(true, st, &[Tri { v: &CCW, z: NEAR, colour: RED }, Tri { v: &CCW, z: FAR, colour: GREEN }]);
    assert!(draws(&seen).iter().all(|d| !d.depth_test));
    assert_eq!(px, rgba8(GREEN));
}

#[test]
fn back_face_culled_ccw_front() {
    // The clockwise triangle is the nearest; culled, the red one stays.
    let (seen, px) = run(true, GLMARK2, &[Tri { v: &CCW, z: FAR, colour: RED }, Tri { v: &CW, z: NEAR, colour: BLUE }]);
    assert!(draws(&seen).iter().all(|d| d.cull == backend::GLES_CULL_CW && !d.front_cw));
    assert_eq!(px, rgba8(RED), "the back-facing triangle is culled");
}

#[test]
fn back_face_culled_cw_front() {
    // glFrontFace(GL_CW): the clockwise triangle is now the front one.
    let st = State { front: GL_CW, ..GLMARK2 };
    let (seen, px) = run(true, st, &[Tri { v: &CW, z: FAR, colour: RED }, Tri { v: &CCW, z: NEAR, colour: BLUE }]);
    assert!(draws(&seen).iter().all(|d| d.cull == backend::GLES_CULL_CCW && d.front_cw));
    assert_eq!(px, rgba8(RED), "under GL_CW the counter-clockwise triangle is the back face");
}

#[test]
fn cull_off_draws_both_windings() {
    let st = State { cull: None, ..GLMARK2 };
    let (seen, px) = run(true, st, &[Tri { v: &CCW, z: FAR, colour: RED }, Tri { v: &CW, z: NEAR, colour: BLUE }]);
    assert!(draws(&seen).iter().all(|d| d.cull == backend::GLES_CULL_NONE));
    assert_eq!(px, rgba8(BLUE));
}

#[test]
fn cull_front() {
    let st = State { cull: Some(GL_FRONT), ..GLMARK2 };
    let (seen, px) = run(true, st, &[Tri { v: &CW, z: FAR, colour: RED }, Tri { v: &CCW, z: NEAR, colour: BLUE }]);
    assert!(draws(&seen).iter().all(|d| d.cull == backend::GLES_CULL_CCW));
    assert_eq!(px, rgba8(RED), "GL_FRONT under GL_CCW culls the counter-clockwise one");
}

#[test]
fn default_framebuffer_cull_in_gl_terms() {
    // The window surface is y-flipped; the cull code stays in GL's winding
    // terms (the back end mirrors it), for either front face.
    for (front, want, kept, culled) in
        [(GL_CCW, backend::GLES_CULL_CW, &CCW, &CW), (GL_CW, backend::GLES_CULL_CCW, &CW, &CCW)]
    {
        let st = State { front, ..GLMARK2 };
        let (seen, px) =
            run(false, st, &[Tri { v: kept, z: FAR, colour: RED }, Tri { v: culled, z: NEAR, colour: BLUE }]);
        let d = draws(&seen);
        assert!(d.iter().all(|d| d.flip_y && d.cull == want && d.front_cw == (front == GL_CW)), "{d:?}");
        assert!(d.iter().all(|d| d.depth_test && d.depth_func == backend::GLES_CMP_LEQUAL));
        assert_eq!(px, rgba8(RED), "front 0x{front:x}: the back face is culled");
    }
}
