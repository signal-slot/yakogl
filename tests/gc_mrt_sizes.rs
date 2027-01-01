// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): colour targets of different sizes are
//! drawn and cleared, clipped to the smallest (issue #24, item mrt-sizes).
//!
//! ES 3.0 calls a framebuffer whose colour attachments differ in size
//! complete (4.4.4.2) and defines rendering within the largest area that
//! fits in all of them (4.4.1). Mesa limits the framebuffer to its smallest
//! attachment (st_atom_framebuffer.c:61-69, :196-198). The core has one SE
//! scissor and clip for every target of a draw, so the back end sets them to
//! the intersection (`colour_area`, src/vivante/backend.rs). Before, a later
//! draw buffer smaller than the first was refused and the draw or clear gave
//! GL_INVALID_OPERATION.
//!
//! Two RGBA8 textures, one 64x48 and one smaller in width, in height and in
//! both, each in either order. For draws and for clears, with and without a
//! scissor box: no GL error, nothing refused, the SE scissor and clip words
//! are the intersection's. The stand-in GPU stores each drawn rectangle into
//! the surfaces the stream names, 4x4-tiled, as the pixel engine would; read
//! back, the texels outside the intersection keep their values in both.
//!
//! Also: two draws of one stream that differ only in the second target's
//! size each write their own window (the raster group's key holds the area);
//! and a depth clear beside a target smaller than the depth image is the
//! quad, clipped, not the resolve engine's fill of the whole image; depth the
//! CPU uploaded keeps its values outside the intersection, whether the depth
//! texture is the pixel engine's surface itself or the back end keeps a plane
//! for it (a table that owns no layout, as tests/es3_depth32f_upload_gc.rs).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_mrt_sizes
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, GlesTextureBind, TexelAspect, TexelRect, GLES_TEXBIND_OWNED_DEPTH, GLES_TEXFMT_R32F, GLES_TEXTYPE_2D,
};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_depth_resolve, gc_refused_draws};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::layout::{depth_offset, Layout};
use yakogl::vivante::owned::z24_of;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_mrt.rs) ---------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

/// One DRAW of a submitted stream: the window the SE registers held, `[x0,
/// y0, x1, y1]` in pixels, and the stream it was in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Drawn {
    window: [u32; 4],
    stream: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    streams: usize,
    draws: Vec<Drawn>,
    /// Resolve-engine kicks submitted.
    rs_kicks: usize,
    faults: Vec<String>,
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
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// What the model stores for a fragment at `(x, y)` of target `rt`.
fn pixel(rt: u32, x: u32, y: u32) -> [u8; 4] {
    [x as u8, y as u8, (rt + 1) as u8 * 40, 255]
}

/// The depth of every glClear here.
const CLEAR_DEPTH: f32 = 0.5;

/// The depth uploaded at `(x, y)`, 24 bits; never [`CLEAR_DEPTH`]'s.
fn uploaded(x: u32, y: u32) -> u32 {
    (y * 64 + x + 1) << 8
}

/// Store [`CLEAR_DEPTH`] over `window` in the depth surface `regs` name, when
/// the draw writes depth: D24S8, row-linear or super-tiled, stencil kept.
fn store_depth(p: &mut Platform, regs: &BTreeMap<u32, u32>, window: [u32; 4]) {
    let r = |reg: u32| regs.get(&reg).copied().unwrap_or(0);
    let config = r(GC_PE_DEPTH_CONFIG);
    if config & GC_PE_DEPTH_WRITE_ENABLE == 0 || config & GC_PE_DEPTH_DISABLE_ZS != 0 {
        return;
    }
    let layout = if config & GC_PE_DEPTH_SUPER_TILED != 0 { Layout::SuperTiled } else { Layout::Linear };
    let (addr, stride) = (u64::from(r(pe_pipe_depth_addr(0))), r(GC_PE_DEPTH_STRIDE));
    let Some((base, a)) = p.allocs.range_mut(..=addr).next_back() else { return };
    let off = (addr - base) as usize;
    // SAFETY: the allocation's own bytes.
    let bytes = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
    for y in window[1]..window[3] {
        for x in window[0]..window[2] {
            let at = off + depth_offset(layout, x, y, 4, stride);
            let word = z24_of(CLEAR_DEPTH) << 8;
            bytes[at + 1..at + 4].copy_from_slice(&word.to_le_bytes()[1..]);
        }
    }
}

/// What both textures hold before anything is drawn.
const BEFORE: [u8; 4] = [201, 202, 203, 204];

/// The window the SE registers of `regs` name. The scissor's and the clip's
/// right and bottom edges must agree, each with its own margin.
fn window(p: &mut Platform, regs: &BTreeMap<u32, u32>) -> [u32; 4] {
    let r = |reg: u32| regs.get(&reg).copied().unwrap_or(0);
    let right = r(GC_SE_SCISSOR_RIGHT).wrapping_sub(GC_SE_SCISSOR_MARGIN_RIGHT);
    let bottom = r(GC_SE_SCISSOR_BOTTOM).wrapping_sub(GC_SE_SCISSOR_MARGIN_BOTTOM);
    let clip = [r(GC_SE_CLIP_RIGHT), r(GC_SE_CLIP_BOTTOM)].map(|v| v.wrapping_sub(GC_SE_CLIP_MARGIN));
    if clip != [right, bottom] {
        p.faults.push(format!("the clip {clip:x?} is not the scissor's {right:x}, {bottom:x}"));
    }
    [r(GC_SE_SCISSOR_LEFT) >> 16, r(GC_SE_SCISSOR_TOP) >> 16, right >> 16, bottom >> 16]
}

/// Store [`pixel`] over `window` in target `rt` as `regs` name it: RT0
/// through PE_PIPE_COLOR_ADDR / PE_COLOR_STRIDE, RT1 through the 8-RT bank;
/// A8R8G8B8, 4x4-tiled.
fn store(p: &mut Platform, regs: &BTreeMap<u32, u32>, rt: u32, window: [u32; 4]) {
    let r = |reg: u32| regs.get(&reg).copied().unwrap_or(0);
    let (addr, stride, mask) = if rt == 0 {
        (r(pe_pipe_color_addr(0)), r(GC_PE_COLOR_STRIDE), r(GC_PE_COLOR_FORMAT) & pe_color_format_components(0xf))
    } else {
        let mask = r(pe_halti5_rt_colormask(rt)) & pe_halti5_rt_colormask_components(0xf);
        (r(pe_rt_addr_8_pipe(rt, 0)), rt_config_stride(r(pe_rt_config_8(rt))), mask)
    };
    if mask == 0 {
        return;
    }
    let Some((base, a)) = p.allocs.range_mut(..=u64::from(addr)).next_back() else { return };
    let off = (u64::from(addr) - base) as usize;
    // SAFETY: the allocation's own bytes.
    let bytes = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
    for y in window[1]..window[3] {
        for x in window[0]..window[2] {
            let at = off + ((((y / 4) * (stride / 16) + x / 4) * 16 + (y % 4) * 4 + x % 4) * 4) as usize;
            let [r, g, b, a] = pixel(rt, x, y);
            match bytes.get_mut(at..at + 4) {
                Some(px) => px.copy_from_slice(&[b, g, r, a]),
                None => {
                    p.faults.push(format!("RT{rt}: pixel ({x}, {y}) is past its storage"));
                    return;
                }
            }
        }
    }
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<GcKick>());
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        let Some(a) = p.allocs.get(&k.stream_gpu).filter(|_| k.magic == GC_KICK_MAGIC) else {
            p.faults.push(format!("a kick of 0x{:x} with magic 0x{:x}", k.stream_gpu, k.magic));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        let mut regs = BTreeMap::new();
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            i += match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = (w >> 16 & 0x3ff) as usize;
                    for (n, v) in words[i + 1..].iter().take(count).enumerate() {
                        let reg = (w & 0xffff) * 4 + 4 * n as u32;
                        p.rs_kicks += usize::from(reg == GC_RS_KICKER);
                        regs.insert(reg, *v);
                    }
                    1 + count
                }
                GC_OP_DRAW_INSTANCED => {
                    let win = window(p, &regs);
                    p.draws.push(Drawn { window: win, stream: p.streams });
                    for rt in 0..2 {
                        store(p, &regs, rt, win);
                    }
                    store_depth(p, &regs, win);
                    4
                }
                GC_OP_STALL => 2,
                _ => 1,
            };
        }
        p.streams += 1;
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a
/// fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    on_table(true, case);
}

/// [`on_gc7000`]; without `owned` the table is a copy under another name,
/// for which the back end owns no layout: a depth texture is the GL core's
/// linear texels and the back end keeps a depth plane for it.
fn on_table(owned: bool, case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| p.draws.clear());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        if !owned {
            /* before any texture has storage; a table is plain data */
            let mut t: yakogl::backend::YakoglBackend = core::ptr::read(yakogl::backend::g_backend);
            t.name = c"GC7000 rig, linear storage".as_ptr();
            yakogl::backend::g_backend = Box::leak(Box::new(t));
        }
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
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

/// A program whose fragment shader writes `n` draw buffers, output `i` a
/// value of its own.
fn program(n: u32) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o[{n}];\n\
         void main() {{ for (int i = 0; i < {n}; i++) o[i] = vec4(0.25, 0.5, float(i + 1) / 8.0, 1.0); }}\n"
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// A `w` x `h` RGBA8 texture of [`BEFORE`].
fn texture(w: u32, h: u32) -> GLuint {
    let texels = BEFORE.repeat((w * h) as usize);
    let mut name = 0;
    // SAFETY: plain GL calls; `texels` holds the image.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, w as GLsizei, h as GLsizei);
        glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            0,
            0,
            w as GLsizei,
            h as GLsizei,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr() as *const c_void,
        );
    }
    no_error("the texture");
    name
}

fn attach(k: u32, tex: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k, GL_TEXTURE_2D, tex, 0) };
    no_error("the attachment");
}

/// A new framebuffer, bound, with `a` and `b` its two draw buffers.
fn framebuffer(a: GLuint, b: GLuint) {
    let mut fbo = 0;
    // SAFETY: plain GL calls; the array outlives them.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        attach(0, a);
        attach(1, b);
        glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1].as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("glDrawBuffers");
}

/// The quad over [`BIG`] by program `p`, which writes both draw buffers.
fn draw_quad(p: GLuint) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, BIG.0 as GLsizei, BIG.1 as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

/// Attachment `rt`'s `w` x `h` pixels are the model's inside `win` and
/// [`BEFORE`] outside it.
fn check_texels(what: &str, rt: u32, (w, h): (u32, u32), win: [u32; 4]) {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    // SAFETY: the buffer holds w * h RGBA8 pixels.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + rt);
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, buf.as_mut_ptr() as *mut _);
    }
    no_error("glReadPixels");
    for (i, px) in buf.chunks(4).enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let inside = (win[0]..win[2]).contains(&x) && (win[1]..win[3]).contains(&y);
        let want = if inside { pixel(rt, x, y) } else { BEFORE };
        assert_eq!(px, want, "{what}: attachment {rt}, pixel ({x}, {y})");
    }
}

/// The larger target, and the other one: smaller in width, in height, in both.
const BIG: (u32, u32) = (64, 48);
const SMALL: [(u32, u32); 3] = [(32, 48), (64, 20), (36, 20)];

/// Run `op` on each pair of sizes in either order, without a scissor box,
/// with one that reaches past the intersection and with one inside it.
fn each_shape(op_name: &str, op: fn()) {
    for small in SMALL {
        for (first, second) in [(BIG, small), (small, BIG)] {
            for scissor in [None, Some([8, 4, 60, 60]), Some([4, 8, 12, 8])] {
                let what = format!("{op_name}, {first:?} then {second:?}, scissor {scissor:?}");
                on_gc7000(|| {
                    framebuffer(texture(first.0, first.1), texture(second.0, second.1));
                    let mut want = [0, 0, small.0, small.1];
                    if let Some([x, y, w, h]) = scissor {
                        want = [x, y, small.0.min(x + w), small.1.min(y + h)];
                        // SAFETY: plain GL calls.
                        unsafe {
                            glEnable(GL_SCISSOR_TEST);
                            glScissor(x as GLint, y as GLint, w as GLsizei, h as GLsizei);
                        }
                    }
                    let (refused0, rs0) = (gc_refused_draws(), with_platform(|p| p.rs_kicks));
                    op();
                    no_error(&what);
                    // SAFETY: a plain GL call.
                    unsafe { glFinish() };
                    no_error(&what);
                    assert_eq!(gc_refused_draws(), refused0, "{what}: nothing is refused");
                    let (draws, rs) = with_platform(|p| (p.draws.clone(), p.rs_kicks));
                    assert!(!draws.is_empty(), "{what}: it is submitted");
                    assert!(draws.iter().all(|d| d.window == want), "{what}: {draws:?}, not {want:?}");
                    assert_eq!(rs, rs0, "{what}: no resolve-engine fill");
                    check_texels(&what, 0, first, want);
                    check_texels(&what, 1, second, want);
                });
            }
        }
    }
}

/* ---- the tests ----------------------------------------------------------- */

#[test]
fn a_draw_is_clipped_to_the_smallest_target() {
    each_shape("draw", || draw_quad(program(2)));
}

#[test]
fn a_clear_is_clipped_to_the_smallest_target() {
    each_shape("glClear", || {
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(0.25, 0.5, 0.75, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
    });
}

/// Three draws of one stream by one program; only the second target's size
/// changes.
#[test]
fn a_changed_second_target_changes_the_window_within_a_stream() {
    on_gc7000(|| {
        let (big, small) = (texture(BIG.0, BIG.1), texture(36, 20));
        framebuffer(texture(BIG.0, BIG.1), big);
        let p = program(2);
        for second in [big, small, big] {
            attach(1, second);
            draw_quad(p);
            no_error("the draw");
        }
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let draws = with_platform(|p| p.draws.clone());
        let windows: Vec<[u32; 4]> = draws.iter().map(|d| d.window).collect();
        assert_eq!(windows, [[0, 0, 64, 48], [0, 0, 36, 20], [0, 0, 64, 48]]);
        assert!(draws.iter().all(|d| d.stream == draws[0].stream), "one stream: {draws:?}");
    });
}

/// glClear(GL_DEPTH_BUFFER_BIT) with a depth image of the first target's
/// size: the clipped quad, not the resolve engine's fill, which writes the
/// whole image.
#[test]
fn a_depth_clear_beside_a_smaller_target_is_not_a_fill_of_the_whole_image() {
    for second in SMALL {
        on_gc7000(|| {
            framebuffer(texture(BIG.0, BIG.1), texture(second.0, second.1));
            let mut depth = 0;
            // SAFETY: plain GL calls.
            unsafe {
                glGenTextures(1, &mut depth);
                glBindTexture(GL_TEXTURE_2D, depth);
                glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH24_STENCIL8, BIG.0 as GLsizei, BIG.1 as GLsizei);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            }
            let rs0 = with_platform(|p| p.rs_kicks);
            // SAFETY: plain GL calls.
            unsafe {
                glClearDepthf(0.5);
                glClear(GL_DEPTH_BUFFER_BIT);
                glFinish();
            }
            no_error("the depth clear");
            let (draws, rs) = with_platform(|p| (p.draws.clone(), p.rs_kicks - rs0));
            let windows: Vec<[u32; 4]> = draws.iter().map(|d| d.window).collect();
            assert_eq!((rs, windows), (0, vec![[0, 0, second.0, second.1]]), "beside {second:?}: the quad");
        });
    }
}

/// The 24-bit depths of `BIG` depth texture `name`, row by row: of the
/// owned surface, or of the plane the back end keeps for it.
fn depths(name: GLuint, owned: bool) -> Vec<u32> {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Texture, name).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    let (w, h) = BIG;
    let mut got = vec![f32::NAN; (w * h) as usize];
    if owned {
        let b = GlesTextureBind {
            format: GLES_TEXFMT_R32F,
            type_: GLES_TEXTYPE_2D,
            layers: 1,
            base_gpu: t.mem.gpu,
            cpu: t.mem.cpu as *const c_void,
            width: w,
            height: h,
            bytes: t.mem.size as u32,
            mip_levels: 1,
            owned: GLES_TEXBIND_OWNED_DEPTH,
            ..GlesTextureBind::ZERO
        };
        let r = TexelRect { level: 0, layer: 0, x: 0, y: 0, w, h, aspect: TexelAspect::Depth };
        // SAFETY: `got` holds h rows of w 4-byte depths; `b` names live storage.
        unsafe { read_texels(&b, &r, got.as_mut_ptr().cast(), w * 4) };
    } else {
        // SAFETY: `got` holds h rows of w floats.
        let rc = unsafe { gc_depth_resolve(context::ds_object_id(t.serial, true), got.as_mut_ptr(), w, h, w) };
        assert_eq!(rc, 0, "the back end keeps the texture's depth");
    }
    got.into_iter().map(z24_of).collect()
}

/// Depth the CPU uploaded, then glClear(GL_DEPTH_BUFFER_BIT) through two
/// targets of which one is smaller than the depth image, alone or followed
/// by a draw: inside the intersection the clear's depth, outside it the
/// uploaded one.
#[test]
fn a_depth_clear_keeps_the_depth_outside_the_intersection() {
    let (w, h) = BIG;
    let texels: Vec<u32> = (0..w * h).map(|i| uploaded(i % w, i / w) << 8).collect();
    for owned in [true, false] {
        for small in SMALL {
            for (first, second) in [(BIG, small), (small, BIG)] {
                for then_draw in [false, true] {
                    let what = format!("owned {owned}, {first:?} then {second:?}, then a draw {then_draw}");
                    on_table(owned, || {
                        framebuffer(texture(first.0, first.1), texture(second.0, second.1));
                        let p = program(2);
                        let mut depth = 0;
                        // SAFETY: plain GL calls; `texels` holds the image.
                        unsafe {
                            glGenTextures(1, &mut depth);
                            glBindTexture(GL_TEXTURE_2D, depth);
                            let (gw, gh) = (w as GLsizei, h as GLsizei);
                            glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT24, gw, gh);
                            let px = texels.as_ptr() as *const c_void;
                            glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, gw, gh, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, px);
                            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
                            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                            glClearDepthf(CLEAR_DEPTH);
                            glClear(GL_DEPTH_BUFFER_BIT);
                            if then_draw {
                                draw_quad(p);
                            }
                            glFinish();
                        }
                        no_error(&what);
                        for (i, got) in depths(depth, owned).into_iter().enumerate() {
                            let (x, y) = (i as u32 % w, i as u32 / w);
                            let inside = x < small.0 && y < small.1;
                            let want = if inside { z24_of(CLEAR_DEPTH) } else { uploaded(x, y) };
                            assert_eq!(got, want, "{what}: depth at ({x}, {y})");
                        }
                    });
                }
            }
        }
    }
}
