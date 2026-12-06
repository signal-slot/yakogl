// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glReadPixels as glmark2-es2 uses it, on the Mali back end through the GL
//! API on the host (plan #367, item test-readpixels).
//!
//! glmark2 reads the framebuffer back with `glReadPixels(x, y, w, h,
//! GL_RGBA, GL_UNSIGNED_BYTE)` (its `--validate` and screenshot paths) and
//! asks GL_IMPLEMENTATION_COLOR_READ_FORMAT/TYPE. Covered here:
//!
//! - the whole target and odd-sized sub-rectangles at odd offsets, under
//!   GL_PACK_ALIGNMENT 1 and 4: every pixel at its place, the row padding
//!   and the bytes after the rectangle untouched;
//! - GL_IMPLEMENTATION_COLOR_READ_FORMAT/TYPE and a read in that pair;
//! - a read from an RGBA8 FBO colour texture (13x9, NPOT) and from the
//!   default framebuffer, each after a clear, a scissored clear and a draw;
//! - the errors of a format/type pair that is not allowed, an unknown enum
//!   and a negative size, and a good read afterwards.
//!
//! The real Mali back end runs over a mock OSAL; no GPU runs. The mock draw
//! hook calls `mali_draw` (which must accept the draw) and plays the GPU's
//! part: it writes the clear colour over the clear's rectangle and, for a
//! draw, a per-pixel pattern over the viewport (inside the scissor), at the
//! draw's target address and pitch, in GL rows (`flip_y`) and in the
//! target's byte order. So what is checked is what glReadPixels does with
//! the target: where it reads, in which row order and byte order, how it
//! packs. The shader's output is not computed.
//!
//! Run by the whole-suite Mali test rows of tools/check.sh (every live tests/ target).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_readpixels
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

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
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OsalMaliKick, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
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

unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    if len == core::mem::size_of::<OsalMaliKick>() {
        let _ = *kick.cast::<OsalMaliKick>();
    }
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

/* ---- the mock GPU's part ------------------------------------------------- */

/// What the back end was given for one draw.
#[derive(Clone, Copy, Debug)]
struct Seen {
    index_count: u32,
    clear_quad: bool,
    target_gpu: u64,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// The pixel a draw writes at GL (x, y): every one differs from its
/// neighbours and from the clear colours below, in every channel.
fn drawn(x: usize, y: usize) -> [u8; 4] {
    [(x * 17 + 3) as u8, (y * 29 + 5) as u8, ((x + y) * 7 + 0x40) as u8, 0xC0 | (x as u8 & 0x0F)]
}

/// RGBA8 of a clear colour, as the GPU rounds it.
fn rgba8(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Writes `px(x, y)` over the GL rectangle `r` (x, y, w, h), cut to the
/// target, at the draw's target in its row and byte order.
unsafe fn fill(dr: &GlesDraw, r: [i32; 4], px: impl Fn(usize, usize) -> [u8; 4]) {
    let (tw, th) = (dr.target_w as i32, dr.target_h as i32);
    let pitch = if dr.target_pitch != 0 { dr.target_pitch } else { dr.target_w } as usize;
    let dp = cpu_of(dr.target_gpu, 4 * pitch * th as usize).expect("the target's buffer");
    let bgra = backend::rt_rgba8888_is_bgra();
    for y in r[1].max(0)..(r[1] + r[3]).min(th) {
        let row = if dr.flip_y { th - 1 - y } else { y } as usize;
        for x in r[0].max(0)..(r[0] + r[2]).min(tw) {
            let mut p = px(x as usize, y as usize);
            if bgra {
                p.swap(0, 2);
            }
            *((dp + 4 * (row * pitch + x as usize)) as *mut [u8; 4]) = p;
        }
    }
}

/// `a` cut to `b`, both (x, y, w, h).
fn cut(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    let (x0, y0) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x1, y1) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    [x0, y0, (x1 - x0).max(0), (y1 - y0).max(0)]
}

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let dr = &*d;
    let mali = yakogl::mali::backend::mali_draw(d);
    SEEN.lock().unwrap().push(Seen {
        index_count: dr.index_count,
        clear_quad: dr.clear_quad,
        target_gpu: dr.target_gpu,
        mali,
    });
    if mali != 0 || dr.target_gpu == 0 {
        return mali;
    }
    let whole = [0, 0, dr.target_w as i32, dr.target_h as i32];
    let area = if dr.scissor { cut(whole, dr.scissor_rect) } else { whole };
    if dr.do_clear {
        let c = rgba8(dr.clear_rgba);
        fill(dr, area, |_, _| c);
    }
    if dr.index_count != 0 && !dr.clear_quad {
        fill(dr, cut(area, dr.viewport), drawn);
    }
    mali
}

/* ---- the context --------------------------------------------------------- */

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The default framebuffer's size.
const DW: usize = 16;
const DH: usize = 12;
/// The FBO's size: NPOT and odd, as glmark2's window-sized targets.
const FW: usize = 13;
const FH: usize = 9;

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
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
            assert!(!yakogl::gl::context::gl_context_create(DW as u32, DH as u32).is_null());
        }
    });
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; the state every test starts from.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_SCISSOR_TEST);
        glPixelStorei(GL_PACK_ALIGNMENT, 4);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn ok(what: &str) {
    let e = err();
    assert_eq!(e, GL_NO_ERROR, "{what}: glGetError 0x{e:x}");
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

/// glmark2's simplest pair: a position and a uniform colour.
const VS: &str = "attribute vec3 position;\nvoid main() { gl_Position = vec4(position, 1.0); }\n";
const FS: &str = "precision mediump float;\nuniform vec4 u_color;\nvoid main() { gl_FragColor = u_color; }\n";

fn program() -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link");
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/// A full-viewport quad drawn with `program()`; the draw must reach
/// `mali_draw` and be accepted.
fn draw_quad(what: &str) {
    static Q: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, 1.0, 1.0, 0.0];
    let p = program();
    SEEN.lock().unwrap().clear();
    let before = backend::draws_refused();
    // SAFETY: `Q` is static; the draw completes at glFinish.
    unsafe {
        glUseProgram(p);
        glUniform4f(glGetUniformLocation(p, c"u_color".as_ptr()), 1.0, 0.5, 0.25, 1.0);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 0, Q.as_ptr().cast());
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
        glDisableVertexAttribArray(0);
        glUseProgram(0);
        glDeleteProgram(p);
    }
    ok(what);
    assert_eq!(backend::draws_refused(), before, "{what}: a draw was refused");
    let seen = SEEN.lock().unwrap();
    let s = seen.iter().rev().find(|s| s.index_count != 0 && !s.clear_quad);
    let s = s.unwrap_or_else(|| panic!("{what}: the draw did not reach the back end: {seen:?}"));
    assert_eq!(s.mali, 0, "{what}: mali_draw refused: {s:?}");
    assert_ne!(s.target_gpu, 0, "{what}: no target: {s:?}");
}

fn clear(c: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(c[0], c[1], c[2], c[3]);
        glClear(GL_COLOR_BUFFER_BIT);
    }
}

fn scissored_clear(r: [i32; 4], c: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(r[0], r[1], r[2], r[3]);
        clear(c);
        glDisable(GL_SCISSOR_TEST);
    }
}

/// An RGBA8 texture of FW x FH as the only attachment of a framebuffer,
/// left bound, with the viewport on it.
fn fbo() -> (GLuint, GLuint) {
    let (mut fbo, mut tex) = (0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        let (w, h) = (FW as GLsizei, FH as GLsizei);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        let st = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        assert_eq!(st, GL_FRAMEBUFFER_COMPLETE, "RGBA8 colour FBO: status 0x{st:x}");
        glViewport(0, 0, w, h);
    }
    ok("fbo");
    (fbo, tex)
}

fn release(fbo: GLuint, tex: GLuint) {
    // SAFETY: names the test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
    }
}

/* ---- reads and what they must give -------------------------------------- */

/// What the bound framebuffer must hold, pixel by pixel (GL rows, bottom
/// first), `w` wide.
struct Expect {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

impl Expect {
    fn new(w: usize, h: usize, c: [f32; 4]) -> Expect {
        Expect { w, h, px: vec![rgba8(c); w * h] }
    }
    fn rect(&mut self, r: [i32; 4], px: impl Fn(usize, usize) -> [u8; 4]) {
        let r = cut(r, [0, 0, self.w as i32, self.h as i32]);
        for y in r[1] as usize..(r[1] + r[3]) as usize {
            for x in r[0] as usize..(r[0] + r[2]) as usize {
                self.px[y * self.w + x] = px(x, y);
            }
        }
    }
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.px[y * self.w + x]
    }
}

/// Bytes of one row of `w` RGBA8 pixels under pack alignment `a`.
fn stride(w: usize, a: usize) -> usize {
    (w * 4).div_ceil(a) * a
}

const POISON: u8 = 0xEE;

/// Reads (x, y, w, h) as RGBA/UNSIGNED_BYTE under pack alignment `a` and
/// compares every pixel with `e`; the row padding and the bytes past the
/// last row stay the poison byte.
fn check_rect(e: &Expect, r: [usize; 4], a: usize, what: &str) {
    let [x, y, w, h] = r;
    let st = stride(w, a);
    /* the last row ends after its pixels (ES 2.0 4.3.1); a further row of
     * poison checks that nothing is written past it */
    let mut buf = vec![POISON; st * h + st];
    // SAFETY: `buf` holds `h` rows of `st` bytes and more.
    unsafe {
        glPixelStorei(GL_PACK_ALIGNMENT, a as GLint);
        glReadPixels(x as i32, y as i32, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, buf.as_mut_ptr().cast());
    }
    ok(&format!("{what}: read ({x},{y}) {w}x{h} align {a}"));
    for row in 0..h {
        for p in 0..w {
            let got = &buf[row * st + p * 4..][..4];
            assert_eq!(
                got,
                e.at(x + p, y + row),
                "{what}: pixel ({},{}) of ({x},{y}) {w}x{h} align {a}",
                x + p,
                y + row
            );
        }
        if row + 1 < h {
            let pad = &buf[row * st + w * 4..(row + 1) * st];
            assert!(pad.iter().all(|&b| b == POISON), "{what}: row {row} padding written, align {a}: {pad:?}");
        }
    }
    let tail = &buf[(h - 1) * st + w * 4..];
    assert!(tail.iter().all(|&b| b == POISON), "{what}: bytes past the rectangle written, align {a}");
}

/// The rectangles every target is read in: the whole of it, then odd sizes
/// at odd offsets (one pixel wide, one row high, the far corner).
fn rects(w: usize, h: usize) -> [[usize; 4]; 5] {
    [[0, 0, w, h], [3, 1, 3, 5], [1, 5, 5, 3], [w - 1, h - 1, 1, 1], [5, 3, 7, 1]]
}

fn check_all(e: &Expect, what: &str) {
    for a in [1, 4] {
        for r in rects(e.w, e.h) {
            check_rect(e, r, a, what);
        }
    }
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE_ISH: [f32; 4] = [0.2, 0.4, 0.6, 0.8];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/* ---- the cases ----------------------------------------------------------- */

#[test]
fn fbo_after_clear_whole_and_odd_rects_both_alignments() {
    let _g = context();
    let (fbo, tex) = fbo();
    clear(BLUE_ISH);
    check_all(&Expect::new(FW, FH, BLUE_ISH), "FBO after a clear");
    release(fbo, tex);
}

#[test]
fn fbo_after_scissored_clear_rows_are_in_gl_order() {
    let _g = context();
    let (fbo, tex) = fbo();
    clear(RED);
    /* a band at the bottom-left: a read with the rows upside down, or the
     * columns shifted, shows */
    let band = [2, 1, 4, 3];
    scissored_clear(band, GREEN);
    let mut e = Expect::new(FW, FH, RED);
    e.rect(band, |_, _| rgba8(GREEN));
    check_all(&e, "FBO after a scissored clear");
    release(fbo, tex);
}

#[test]
fn fbo_after_clear_and_draw() {
    let _g = context();
    let (fbo, tex) = fbo();
    clear(RED);
    /* the draw covers the viewport's right part; the rest keeps the clear */
    // SAFETY: plain GL call.
    unsafe { glViewport(4, 2, 7, 6) };
    draw_quad("FBO draw");
    let mut e = Expect::new(FW, FH, RED);
    e.rect([4, 2, 7, 6], drawn);
    check_all(&e, "FBO after a clear and a draw");
    release(fbo, tex);
}

#[test]
fn default_framebuffer_after_clear_and_draw() {
    let _g = context();
    // SAFETY: plain GL call.
    unsafe { glViewport(0, 0, DW as GLsizei, DH as GLsizei) };
    clear(BLUE_ISH);
    check_all(&Expect::new(DW, DH, BLUE_ISH), "default framebuffer after a clear");
    let band = [1, 7, 9, 2];
    scissored_clear(band, GREEN);
    // SAFETY: plain GL call.
    unsafe { glViewport(3, 1, 10, 5) };
    draw_quad("default framebuffer draw");
    let mut e = Expect::new(DW, DH, BLUE_ISH);
    e.rect(band, |_, _| rgba8(GREEN));
    e.rect([3, 1, 10, 5], drawn);
    check_all(&e, "default framebuffer after a clear, a scissored clear and a draw");
    // SAFETY: plain GL call.
    unsafe { glViewport(0, 0, DW as GLsizei, DH as GLsizei) };
}

#[test]
fn implementation_read_pair_and_a_read_in_it() {
    let _g = context();
    for on_fbo in [true, false] {
        let names = on_fbo.then(fbo);
        let (w, h) = if on_fbo { (FW, FH) } else { (DW, DH) };
        // SAFETY: plain GL call.
        unsafe { glViewport(0, 0, w as GLsizei, h as GLsizei) };
        clear(BLUE_ISH);
        let (mut f, mut t) = (0, 0);
        // SAFETY: one int each.
        unsafe {
            glGetIntegerv(GL_IMPLEMENTATION_COLOR_READ_FORMAT, &mut f);
            glGetIntegerv(GL_IMPLEMENTATION_COLOR_READ_TYPE, &mut t);
        }
        ok("implementation read pair");
        let what = if on_fbo { "RGBA8 FBO" } else { "default framebuffer" };
        /* an RGBA8 buffer's pair is RGBA/UNSIGNED_BYTE, the one glmark2 reads */
        assert_eq!((f as GLenum, t as GLenum), (GL_RGBA, GL_UNSIGNED_BYTE), "{what}: pair {f:#x}/{t:#x}");
        let mut b = vec![POISON; 4 * w * h];
        // SAFETY: `b` holds the whole target in that pair at alignment 4.
        unsafe { glReadPixels(0, 0, w as i32, h as i32, f as GLenum, t as GLenum, b.as_mut_ptr().cast()) };
        ok(&format!("{what}: read in the implementation pair"));
        assert!(b.chunks(4).all(|p| p == rgba8(BLUE_ISH)), "{what}: read in the implementation pair");
        if let Some((fbo, tex)) = names {
            release(fbo, tex);
        }
    }
}

#[test]
fn invalid_format_type_pairs_are_refused() {
    let _g = context();
    let (fbo, tex) = fbo();
    clear(RED);
    let mut b = vec![POISON; 4 * FW * FH * 4];
    let read = |f: GLenum, t: GLenum, w: i32, b: &mut [u8]| {
        // SAFETY: `b` holds far more than any read below writes.
        unsafe { glReadPixels(0, 0, w, 2, f, t, b.as_mut_ptr().cast()) };
        err()
    };
    /* ES 2.0 4.3.1: RGBA/UNSIGNED_BYTE and the implementation pair only;
     * two known enums in a pair that is neither are GL_INVALID_OPERATION, and
     * nothing is written */
    for (f, t) in [
        (GL_RGB, GL_UNSIGNED_BYTE),
        (GL_RGBA, GL_UNSIGNED_SHORT_5_6_5),
        (GL_RGB, GL_UNSIGNED_SHORT_4_4_4_4),
        (GL_ALPHA, GL_UNSIGNED_BYTE),
        (GL_LUMINANCE, GL_UNSIGNED_BYTE),
    ] {
        assert_eq!(read(f, t, 2, &mut b), GL_INVALID_OPERATION, "{f:#x}/{t:#x}");
        assert!(b.iter().all(|&x| x == POISON), "{f:#x}/{t:#x}: a refused read wrote");
    }
    /* an enum that is no format or no type at all: GL_INVALID_ENUM */
    assert_eq!(read(0x1234, GL_UNSIGNED_BYTE, 2, &mut b), GL_INVALID_ENUM, "unknown format");
    assert_eq!(read(GL_RGBA, 0x1234, 2, &mut b), GL_INVALID_ENUM, "unknown type");
    /* a negative size: GL_INVALID_VALUE */
    assert_eq!(read(GL_RGBA, GL_UNSIGNED_BYTE, -1, &mut b), GL_INVALID_VALUE, "negative width");
    assert!(b.iter().all(|&x| x == POISON), "a refused read wrote");
    /* the good pair still reads afterwards */
    assert_eq!(read(GL_RGBA, GL_UNSIGNED_BYTE, 2, &mut b), GL_NO_ERROR, "RGBA/UNSIGNED_BYTE after the errors");
    assert!(b[..16].chunks(4).all(|p| p == rgba8(RED)), "the good read: {:?}", &b[..16]);
    release(fbo, tex);
}
