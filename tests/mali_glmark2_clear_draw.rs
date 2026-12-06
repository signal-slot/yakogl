// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: glmark2's per-frame clear, viewport and scissor state
//! on the Mali back end (plan #367). Every glmark2-es2 scene starts its frame
//! with `glClearColor` + `glClear(COLOR | DEPTH)` and sets the viewport;
//! some draw with the depth test on between clears, and the scissor test
//! limits a clear. The shaders are written for this test; no glmark2 text is
//! copied.
//!
//! The mock OSAL runs no GPU, so nothing draws pixels. As in
//! `tests/mali_glmark2_fbo_depth_rb.rs`, the back end is the Mali's own table
//! (and `mali_draw`, which must accept every clear and draw) with its `draw`
//! hook wrapped: the wrapper plays the rasteriser at the level of the draw
//! the back end is handed (`GlesDraw`). A clear fills the colour surface at
//! `target_gpu` and a CPU depth plane per `depth_id` (only inside
//! `scissor_rect` when the clear is a scissored `clear_quad`); a quad is
//! mapped through the draw's `viewport`, cut by its `scissor` and
//! depth-tested with its `depth_func` / `depth_write`. What the test pins is
//! the GL core's hand-over of the clear, viewport and scissor state to the
//! Mali; the pixel values are the emulation's, read back with glReadPixels.
//!
//! Cases: 40 frames of changing clear colours and depths; a clear under a
//! scissor rectangle (colour and depth, then a depth-tested draw over it);
//! a clear after a viewport change (the clear ignores the viewport, the draw
//! keeps to it); a draw between clears with the depth test on. glGetError is
//! checked after every step.
//!
//! Not yet a tools/check.sh row (a later check-rows item adds it).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_clear_draw
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, YakoglBackend};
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
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/* ---- the Mali over a mock OSAL ------------------------------------------ */

const GPU: OsalMaliGpu = OsalMaliGpu::T6;
const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

static FENCES: AtomicI64 = AtomicI64::new(0);

/// Buffers made so far: (GPU VA, CPU address, bytes). Each VA is its number
/// times 16 MiB, far from any CPU address.
static BUFFERS: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr().cast::<c_void>();
    let mut b = BUFFERS.lock().unwrap();
    let gpu = 0x40_0000_0000 + (b.len() as u64 + 1) * (16 << 20);
    b.push((gpu, cpu as usize, size));
    *out = OsalGpuMem { cpu, gpu, phys: 0, size, impl_: cpu };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem::ZERO;
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

/// The CPU address of `n` bytes at GPU VA `gpu`, inside one buffer.
fn cpu_of(gpu: u64, n: usize) -> Option<usize> {
    let b = BUFFERS.lock().unwrap();
    let &(g, cpu, size) = b.iter().find(|&&(g, _, s)| (g..g + s as u64).contains(&gpu))?;
    let off = (gpu - g) as usize;
    (off + n <= size).then_some(cpu + off)
}

unsafe extern "C" fn m_submit(_kick: *const c_void, _len: usize) -> i64 {
    FENCES.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCES.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    match what {
        OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => *out.cast::<OsalMaliGpu>() = GPU,
        OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => *out.cast::<OsalMaliHeap>() = HEAP,
        _ => return -ENOTSUP,
    }
    0
}

/// The OSAL's log hook: the library only calls it as `log("%s", line)`.
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    eprintln!("osal log: {}", core::ffi::CStr::from_ptr(line).to_string_lossy());
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    // SAFETY: see `m_log`: the same calling convention for these arguments.
    log: Some(unsafe {
        core::mem::transmute::<
            unsafe extern "C" fn(*const c_char, *const c_char),
            unsafe extern "C" fn(*const c_char, ...),
        >(m_log)
    }),
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/* ---- the emulated rasteriser -------------------------------------------- */

/// What the back end was handed for one draw or clear (the fields the test
/// reads).
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
struct Seen {
    index_count: u32,
    do_clear: bool,
    do_clear_depth: bool,
    clear_rgba: [f32; 4],
    clear_depth: f32,
    clear_quad: bool,
    scissor: bool,
    scissor_rect: [i32; 4],
    viewport: [i32; 4],
    depth_test: bool,
    depth_func: u32,
    depth_write: bool,
    depth_id: u32,
    flip_y: bool,
    mali: i32,
}

/// One quad the next draw rasterises: an NDC rectangle (x0, y0, x1, y1) at
/// NDC depth `z`, colour `rgba`.
#[derive(Clone, Copy)]
struct Quad {
    rect: [f32; 4],
    z: f32,
    rgba: [u8; 4],
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
static QUAD: Mutex<Option<Quad>> = Mutex::new(None);
/// The CPU depth planes, by (`depth_id`, `depth_gen`) (1.0 when made).
static PLANES: Mutex<Vec<(u32, u32, Vec<f32>)>> = Mutex::new(Vec::new());

/// Whether pixel (x, y) of the target (row y from the surface's first row,
/// GL window y when `flip_y` is off) lies in the window rectangle `r`
/// (x, y, w, h, GL's bottom-left origin).
fn inside(d: &GlesDraw, x: usize, y: usize, r: [i32; 4]) -> bool {
    let gy = if d.flip_y { d.target_h as i32 - 1 - y as i32 } else { y as i32 };
    let gx = x as i32;
    gx >= r[0] && gx < r[0] + r[2] && gy >= r[1] && gy < r[1] + r[3]
}

/// Plays the rasteriser for one draw into the mock buffers.
unsafe fn rasterise(d: &GlesDraw, q: Option<Quad>) {
    let (w, h) = (d.target_w as usize, d.target_h as usize);
    let pitch = if d.target_pitch != 0 { 4 * d.target_pitch as usize } else { 4 * w };
    let Some(cpu) = cpu_of(d.target_gpu, pitch * h) else { return };
    let px = core::slice::from_raw_parts_mut(cpu as *mut u8, pitch * h);
    let mut planes = PLANES.lock().unwrap();
    let key = (d.depth_id, d.depth_gen);
    if d.depth_id != 0 && !planes.iter().any(|p| (p.0, p.1) == key) {
        planes.retain(|p| p.0 != d.depth_id);
        planes.push((d.depth_id, d.depth_gen, vec![1.0; w * h]));
    }
    /* a clear: the whole target, or the scissor box of a clear quad */
    let cut = |x: usize, y: usize| !(d.clear_quad && d.scissor) || inside(d, x, y, d.scissor_rect);
    if d.do_clear {
        let c = d.clear_rgba.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        for y in 0..h {
            for x in 0..w {
                if cut(x, y) {
                    px[y * pitch + 4 * x..][..4].copy_from_slice(&c);
                }
            }
        }
    }
    if d.do_clear_depth {
        if let Some(p) = planes.iter_mut().find(|p| (p.0, p.1) == key) {
            for y in 0..h {
                for x in 0..w {
                    if cut(x, y) {
                        p.2[y * w + x] = d.clear_depth;
                    }
                }
            }
        }
    }
    let Some(q) = q else { return };
    let mut plane = planes.iter_mut().find(|p| (p.0, p.1) == key).map(|p| &mut p.2);
    let z = q.z * 0.5 + 0.5;
    let [vx, vy, vw, vh] = d.viewport.map(|v| v as f32);
    for y in 0..h {
        for x in 0..w {
            if d.scissor && !inside(d, x, y, d.scissor_rect) {
                continue;
            }
            /* the pixel centre in window coordinates, then in NDC */
            let gy = if d.flip_y { h - 1 - y } else { y };
            let (cx, cy) = (x as f32 + 0.5, gy as f32 + 0.5);
            let (nx, ny) = ((cx - vx) / vw * 2.0 - 1.0, (cy - vy) / vh * 2.0 - 1.0);
            if nx < q.rect[0] || nx >= q.rect[2] || ny < q.rect[1] || ny >= q.rect[3] {
                continue;
            }
            if d.depth_test {
                let Some(pl) = plane.as_deref_mut() else { continue };
                let old = pl[y * w + x];
                let pass = match d.depth_func {
                    backend::GLES_CMP_LESS => z < old,
                    backend::GLES_CMP_LEQUAL => z <= old,
                    backend::GLES_CMP_ALWAYS => true,
                    f => panic!("depth func {f} not emulated"),
                };
                if !pass {
                    continue;
                }
                if d.depth_write {
                    pl[y * w + x] = z;
                }
            }
            px[y * pitch + 4 * x..][..4].copy_from_slice(&q.rgba);
        }
    }
}

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let dr = &*d;
    let mali = yakogl::mali::backend::mali_draw(d);
    let quad = if dr.index_count > 0 { QUAD.lock().unwrap().take() } else { None };
    if mali == 0 {
        rasterise(dr, quad);
    }
    SEEN.lock().unwrap().push(Seen {
        index_count: dr.index_count,
        do_clear: dr.do_clear,
        do_clear_depth: dr.do_clear_depth,
        clear_rgba: dr.clear_rgba,
        clear_depth: dr.clear_depth,
        clear_quad: dr.clear_quad,
        scissor: dr.scissor,
        scissor_rect: dr.scissor_rect,
        viewport: dr.viewport,
        depth_test: dr.depth_test,
        depth_func: dr.depth_func,
        depth_write: dr.depth_write,
        depth_id: dr.depth_id,
        flip_y: dr.flip_y,
        mali,
    });
    mali
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The framebuffer object's size (glmark2 draws at the canvas size; a small
/// NPOT one keeps the per-pixel checks short).
const W: GLsizei = 24;
const H: GLsizei = 18;

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the Mali table copied bit for bit with only `draw`
        // replaced; the OSAL and the copy are leaked; the lock serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            let mut b: YakoglBackend = core::ptr::read(&yakogl::mali::backend::yakogl_backend_mali);
            b.draw = Some(b_draw);
            backend::g_backend = Box::leak(Box::new(b));
            assert_eq!(yakogl::mali::backend::mali_init(), 0);
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(W as u32, H as u32).is_null());
        }
    });
    SEEN.lock().unwrap().clear();
    *QUAD.lock().unwrap() = None;
    PLANES.lock().unwrap().clear();
    // SAFETY: plain GL calls; every test starts from glmark2's default state.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glDisable(GL_SCISSOR_TEST);
        glDisable(GL_DEPTH_TEST);
        glDepthMask(1);
        glViewport(0, 0, W, H);
    }
    g
}

fn ok(what: &str) {
    // SAFETY: plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: glGetError 0x{e:x}, back end saw {:?}", SEEN.lock().unwrap());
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

const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
/// A flat colour from a uniform (the emulation draws the quad's own colour).
const FS: &str = "precision mediump float;\nuniform vec4 c;\nvoid main() { gl_FragColor = c; }\n";

fn program() -> GLuint {
    let v = shader(GL_VERTEX_SHADER, VS);
    let f = shader(GL_FRAGMENT_SHADER, FS);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link");
        glUseProgram(p);
        p
    }
}

/// glmark2's offscreen shape: an RGBA texture and a GL_DEPTH_COMPONENT16
/// renderbuffer on one framebuffer object, bound.
#[derive(Clone, Copy)]
struct Target {
    tex: GLuint,
    rb: GLuint,
    fbo: GLuint,
}

fn target() -> Target {
    let (mut tex, mut rb, mut fbo) = (0, 0, 0);
    // SAFETY: room for one name each; null pixels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, W, H, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glBindTexture(GL_TEXTURE_2D, 0);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, W, H);
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        let st = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        assert_eq!(st, GL_FRAMEBUFFER_COMPLETE, "status 0x{st:x}");
    }
    ok("target set-up");
    Target { tex, rb, fbo }
}

fn delete(t: Target) {
    // SAFETY: names this test made.
    unsafe {
        glDisable(GL_SCISSOR_TEST);
        glDisable(GL_DEPTH_TEST);
        glViewport(0, 0, W, H);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &t.fbo);
        glDeleteRenderbuffers(1, &t.rb);
        glDeleteTextures(1, &t.tex);
    }
    ok("teardown");
}

fn rgba8(c: [f32; 4]) -> [u8; 4] {
    c.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// glClearColor, glClearDepthf and glClear of the colour and depth buffers,
/// each checked.
fn clear(c: [f32; 4], depth: f32, what: &str) {
    // SAFETY: plain GL calls.
    unsafe { glClearColor(c[0], c[1], c[2], c[3]) };
    ok(&format!("{what}: glClearColor"));
    // SAFETY: plain GL call.
    unsafe { glClearDepthf(depth) };
    ok(&format!("{what}: glClearDepthf"));
    // SAFETY: plain GL call.
    unsafe { glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT) };
    ok(&format!("{what}: glClear"));
}

/// The whole framebuffer through glReadPixels, rows bottom-up as GL gives
/// them; the read is checked.
fn read(what: &str) -> Vec<[u8; 4]> {
    let mut px = vec![[0u8; 4]; (W * H) as usize];
    // SAFETY: `px` holds W x H RGBA8 pixels (pack alignment 4 divides 4 W).
    unsafe { glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    ok(&format!("{what}: glReadPixels"));
    px
}

/// One pixel through glReadPixels, apart from the whole-frame read.
fn read1(x: i32, y: i32, what: &str) -> [u8; 4] {
    let mut px = [0u8; 4];
    // SAFETY: one pixel into `px`.
    unsafe { glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    ok(&format!("{what}: glReadPixels ({x}, {y})"));
    px
}

/// Every pixel against `want(x, y)` (GL window coordinates).
fn check(what: &str, want: impl Fn(i32, i32) -> [u8; 4]) {
    let px = read(what);
    for y in 0..H {
        for x in 0..W {
            assert_eq!(px[(y * W + x) as usize], want(x, y), "{what}: pixel ({x}, {y})");
        }
    }
}

/// One quad of `rect` (NDC x0, y0, x1, y1) at NDC depth `z` and `rgba` with
/// the current program, as two triangles; the draw is checked and must reach
/// the Mali, which must accept it.
fn quad(p: GLuint, rect: [f32; 4], z: f32, rgba: [u8; 4], what: &str) -> Seen {
    let [x0, y0, x1, y1] = rect;
    let v: [f32; 16] = [x0, y0, z, 1.0, x0, y1, z, 1.0, x1, y0, z, 1.0, x1, y1, z, 1.0];
    static IDX: [u16; 6] = [0, 2, 1, 2, 1, 3];
    SEEN.lock().unwrap().clear();
    *QUAD.lock().unwrap() = Some(Quad { rect, z, rgba });
    let before = backend::draws_refused();
    // SAFETY: `v` and `IDX` outlive the draw, which `glFinish` completes.
    unsafe {
        let c = rgba.map(|b| f32::from(b) / 255.0);
        glUniform4f(glGetUniformLocation(p, c"c".as_ptr()), c[0], c[1], c[2], c[3]);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, v.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
    }
    ok(&format!("{what}: glDrawElements"));
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    ok(&format!("{what}: glFinish"));
    assert_eq!(backend::draws_refused(), before, "{what}: a draw was refused");
    let seen = SEEN.lock().unwrap().clone();
    assert!(seen.iter().all(|s| s.mali == 0), "{what}: mali_draw refused: {seen:?}");
    let s = seen.iter().rev().find(|s| s.index_count == 6).copied();
    s.unwrap_or_else(|| panic!("{what}: the draw did not reach the back end"))
}

/// glFinish after clears alone: every clear the back end was handed is
/// accepted by the Mali.
fn finish(what: &str) -> Vec<Seen> {
    let before = backend::draws_refused();
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    ok(&format!("{what}: glFinish"));
    assert_eq!(backend::draws_refused(), before, "{what}: a clear was refused");
    let seen = core::mem::take(&mut *SEEN.lock().unwrap());
    assert!(seen.iter().all(|s| s.mali == 0), "{what}: mali_draw refused: {seen:?}");
    seen
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// Forty frames as glmark2 runs them back to back: each clears colour and
/// depth to a new colour and depth, and the whole framebuffer reads back as
/// that colour. A depth-tested quad at NDC z 0 (depth 0.5) then shows which
/// depth the clear left: drawn where 0.5 < the cleared depth, not where it
/// is not.
#[test]
fn many_frames_of_changing_clear_colours() {
    let _g = context();
    let t = target();
    let p = program();
    for frame in 0..40u32 {
        let what = format!("frame {frame}");
        let f = frame as f32;
        let c = [(f * 0.025) % 1.0, 1.0 - f * 0.02, ((frame * 7) % 11) as f32 / 10.0, 1.0];
        let depth = if frame % 2 == 0 { 1.0 } else { 0.25 };
        clear(c, depth, &what);
        let seen = finish(&what);
        assert!(seen.iter().any(|s| s.do_clear), "{what}: the clear reached the back end: {seen:?}");
        let want = rgba8(c);
        check(&what, |_, _| want);
        assert_eq!(read1(0, 0, &what), want);
        assert_eq!(read1(W - 1, H - 1, &what), want);
        if frame % 4 < 2 {
            /* the depth the clear left, through the depth test */
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_DEPTH_TEST);
                glDepthFunc(GL_LESS);
            }
            ok(&format!("{what}: depth test"));
            let s = quad(p, [-1.0, -1.0, 1.0, 1.0], 0.0, GREEN, &what);
            assert!(s.depth_test && s.depth_id != 0, "{what}: the draw tests the renderbuffer: {s:?}");
            let after = if depth > 0.5 { GREEN } else { want };
            check(&format!("{what}: after the depth-tested quad"), |_, _| after);
            // SAFETY: plain GL call.
            unsafe { glDisable(GL_DEPTH_TEST) };
            ok(&format!("{what}: depth test off"));
        }
    }
    delete(t);
}

/// A clear under a scissor rectangle: the colour and the depth change inside
/// the box only. The back end is handed a clear quad with the box. A
/// depth-tested draw over the whole target after the scissor is off then
/// shows the depth: it passes outside the box (depth 1.0) and fails inside
/// (depth 0.0).
#[test]
fn clear_under_a_scissor_rectangle() {
    let _g = context();
    let t = target();
    let p = program();
    let outer = [0.0, 0.0, 1.0, 1.0];
    clear(outer, 1.0, "whole clear");
    finish("whole clear");
    let bx = [5, 3, 9, 7];
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(bx[0], bx[1], bx[2], bx[3]);
    }
    ok("glScissor");
    let inner = [1.0, 0.5, 0.25, 1.0];
    clear(inner, 0.0, "scissored clear");
    let seen = finish("scissored clear");
    let s = seen.iter().rev().find(|s| s.do_clear).copied().expect("the scissored clear reached the back end");
    assert!(s.clear_quad && s.scissor && s.do_clear_depth, "a scissored clear is a quad: {s:?}");
    assert_eq!(s.scissor_rect, bx, "the box");
    let in_box = |x: i32, y: i32| x >= bx[0] && x < bx[0] + bx[2] && y >= bx[1] && y < bx[1] + bx[3];
    check("scissored clear", |x, y| if in_box(x, y) { rgba8(inner) } else { rgba8(outer) });
    assert_eq!(read1(bx[0], bx[1], "box corner"), rgba8(inner));
    assert_eq!(read1(bx[0] - 1, bx[1], "left of the box"), rgba8(outer));
    assert_eq!(read1(bx[0] + bx[2], bx[1] + bx[3] - 1, "right of the box"), rgba8(outer));
    assert_eq!(read1(bx[0], bx[1] + bx[3], "above the box"), rgba8(outer));

    /* a draw under the scissor stays in the box */
    // SAFETY: plain GL calls.
    unsafe { glScissor(0, 0, 4, 4) };
    ok("glScissor 4x4");
    quad(p, [-1.0, -1.0, 1.0, 1.0], 0.0, BLUE, "scissored draw");
    let blue = |x: i32, y: i32| x < 4 && y < 4;
    check("scissored draw", |x, y| {
        if blue(x, y) {
            BLUE
        } else if in_box(x, y) {
            rgba8(inner)
        } else {
            rgba8(outer)
        }
    });

    /* the depth the scissored clear left, through the depth test */
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_SCISSOR_TEST);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
    }
    ok("depth test");
    let d = quad(p, [-1.0, -1.0, 1.0, 1.0], 0.0, GREEN, "depth-tested draw");
    assert!(d.depth_test && !d.scissor, "{d:?}");
    check("depth-tested draw", |x, y| if in_box(x, y) { rgba8(inner) } else { GREEN });

    /* an empty box clears nothing and raises no error */
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(3, 3, 0, 0);
    }
    ok("empty glScissor");
    clear([1.0, 1.0, 1.0, 1.0], 1.0, "empty-box clear");
    finish("empty-box clear");
    check("empty-box clear", |x, y| if in_box(x, y) { rgba8(inner) } else { GREEN });

    /* a box that holds the target clears all of it */
    // SAFETY: plain GL call.
    unsafe { glScissor(0, 0, W, H) };
    ok("whole-target glScissor");
    clear([0.5, 0.5, 0.5, 1.0], 1.0, "whole-box clear");
    finish("whole-box clear");
    check("whole-box clear", |_, _| rgba8([0.5, 0.5, 0.5, 1.0]));
    delete(t);
}

/// A clear after a viewport change clears the whole target (the viewport
/// does not limit a clear, ES 2.0 4.2.3), and a draw after it is mapped to
/// the new viewport: a full-NDC quad covers the viewport only.
#[test]
fn clear_after_a_viewport_change() {
    let _g = context();
    let t = target();
    let p = program();
    clear([0.0, 0.0, 0.0, 1.0], 1.0, "first clear");
    finish("first clear");
    let vp = [6, 4, 12, 8];
    // SAFETY: plain GL call.
    unsafe { glViewport(vp[0], vp[1], vp[2], vp[3]) };
    ok("glViewport");
    let mut got = [0; 4];
    // SAFETY: four ints.
    unsafe { glGetIntegerv(GL_VIEWPORT, got.as_mut_ptr()) };
    ok("glGetIntegerv(GL_VIEWPORT)");
    assert_eq!(got, vp);
    let c = [0.5, 0.25, 0.75, 1.0];
    clear(c, 1.0, "clear after the viewport change");
    let seen = finish("clear after the viewport change");
    let s = seen.iter().rev().find(|s| s.do_clear).copied().expect("the clear reached the back end");
    assert!(!(s.clear_quad && s.scissor), "the viewport is no scissor: {s:?}");
    check("clear after the viewport change", |_, _| rgba8(c));
    assert_eq!(read1(0, 0, "outside the viewport"), rgba8(c));
    assert_eq!(read1(vp[0] + 1, vp[1] + 1, "inside the viewport"), rgba8(c));

    let d = quad(p, [-1.0, -1.0, 1.0, 1.0], 0.0, RED, "draw in the viewport");
    assert_eq!(d.viewport, vp, "the draw carries the viewport");
    let in_vp = |x: i32, y: i32| x >= vp[0] && x < vp[0] + vp[2] && y >= vp[1] && y < vp[1] + vp[3];
    check("draw in the viewport", |x, y| if in_vp(x, y) { RED } else { rgba8(c) });

    /* the left half of NDC lands in the viewport's left half */
    clear(c, 1.0, "clear before the half quad");
    quad(p, [-1.0, -1.0, 0.0, 1.0], 0.0, BLUE, "half quad");
    check("half quad", |x, y| if in_vp(x, y) && x < vp[0] + vp[2] / 2 { BLUE } else { rgba8(c) });

    /* back to the whole target, as the next scene starts */
    // SAFETY: plain GL call.
    unsafe { glViewport(0, 0, W, H) };
    ok("glViewport whole");
    clear([0.0, 1.0, 0.0, 1.0], 1.0, "next scene's clear");
    let d = quad(p, [-1.0, -1.0, 0.0, 0.0], 0.0, RED, "next scene's draw");
    assert_eq!(d.viewport, [0, 0, W, H]);
    check("next scene's draw", |x, y| if x < W / 2 && y < H / 2 { RED } else { GREEN });
    delete(t);
}

/// Draws between clears with the depth test on, frame after frame: a near
/// quad over the left half, then a far quad over the whole target, which the
/// near one hides on the left. A second clear in the frame (another colour,
/// a depth of 0.5) wipes them, and a quad at depth 0.5 then fails GL_LESS
/// while one at 0.4 passes.
#[test]
fn draws_between_clears() {
    let _g = context();
    let t = target();
    let p = program();
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
    }
    ok("depth test");
    for frame in 0..8u32 {
        let what = format!("frame {frame}");
        let first = [frame as f32 / 8.0, 0.2, 0.4, 1.0];
        clear(first, 1.0, &format!("{what}: first clear"));
        let near = quad(p, [-1.0, -1.0, 0.0, 1.0], -0.5, RED, &format!("{what}: near quad"));
        assert!(near.depth_test && near.depth_write && near.depth_id != 0, "{what}: {near:?}");
        assert_eq!(near.depth_func, backend::GLES_CMP_LESS);
        quad(p, [-1.0, -1.0, 1.0, 1.0], 0.5, BLUE, &format!("{what}: far quad"));
        check(&format!("{what}: after the draws"), |x, _| if x < W / 2 { RED } else { BLUE });

        let second = [0.9, frame as f32 / 8.0, 0.1, 1.0];
        clear(second, 0.5, &format!("{what}: second clear"));
        finish(&format!("{what}: second clear"));
        check(&format!("{what}: second clear"), |_, _| rgba8(second));
        quad(p, [-1.0, -1.0, 1.0, 1.0], 0.0, GREEN, &format!("{what}: quad at the cleared depth"));
        check(&format!("{what}: equal depth fails GL_LESS"), |_, _| rgba8(second));
        quad(p, [0.0, -1.0, 1.0, 1.0], -0.2, GREEN, &format!("{what}: nearer quad"));
        check(&format!("{what}: nearer quad"), |x, _| if x >= W / 2 { GREEN } else { rgba8(second) });
    }
    delete(t);
}
