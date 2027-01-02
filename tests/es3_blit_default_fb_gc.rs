// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP, measured on the Armadillo-X2): glBlitFramebuffer from the
//! default framebuffer into a fixed-point texture that was cleared just
//! before keeps the window's channel order (cause `gc-blit-default-fb`;
//! issue #24).
//!
//! dEQP-GLES3 fbo.blit.default_framebuffer.<format>_{nearest,linear}_scale_
//! blit_from_default and <format>_linear_out_of_bounds_blit_from_default
//! (es3fFramebufferBlitTests.cpp, `DefaultFramebufferBlitCase`, direction
//! BLIT_DEFAULT_TO_TARGET) draw a grid into the window, bind the window as
//! READ and a 128x128 texture framebuffer of <format> as DRAW, clear the DRAW
//! one to yellow with glClearBufferfv, blit (scaled, or partly out of
//! bounds) and read the texture back with glReadPixels. On the X2 at
//! a6ce30fe every fixed-point format failed with "Image comparison failed"
//! (r8, rg8, rgb8, rgba8, rgb565, rgb5_a1, rgba4; srgb8_alpha8 is
//! `gc-srgb-target`), while the floating-point formats, every
//! `_blit_to_default` case and the plain `<format>` cases (no clear before
//! the blit) passed.
//!
//! The cause is the one tests/gc_narrow_blit.rs pins (93215abe2): the clear
//! is still pending when the blit starts; its emission (inside
//! `framebuffer::gpu_idle_for_cpu`) is a resolve-engine fill of the A8R8G8B8
//! word, which takes the texture into the pixel engine's order (B, G, R, A,
//! `texture::take_pe_order`). Before 93215abe2 `gl::blit::blit_framebuffer`
//! took its colour images, and with them that order, before the flush: the
//! window's pixels were written R, G, B, A into a texture glReadPixels then
//! read as B, G, R, A, so red and blue swapped over the whole blitted
//! rectangle (and an R8 or RG8 texture's red went to the blue byte that
//! `narrow_rt` keeps at 0). The float formats do not take the order, so
//! they passed. 93215abe2 takes the images again after the flush; this test
//! is dEQP's from-default sequence on the real GL core and Vivante back end
//! and fails without it (every format, both window formats).
//!
//! How it runs: the stand-in OSAL of tests/gc_narrow_blit.rs (host memory,
//! the resolve engine's linear fills of each submitted stream carried out).
//! No GPU runs, so the window's picture is written into its storage by the
//! test, one uniform colour (dEQP draws a grid; a uniform source makes
//! NEAREST and LINEAR give the same exact values while the geometry,
//! scaling and the out-of-bounds cut still decide which pixels change).
//! The board's answer is the X2's run of the dEQP rows.
//!
//! HOST-ONLY: not a board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_blit_default_fb_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{rt_rgba8888_is_bgra, GLES_SURF_RGBA8888, GLES_SURF_XRGB8888};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::es3::glClearBufferfv;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBlitFramebuffer, glCheckFramebufferStatus, glFramebufferTexture2D, glGenFramebuffers,
    glGetFramebufferAttachmentParameteriv, glReadPixels,
};
use yakogl::gl::state::{glFinish, glGetError};
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexImage2D, glTexParameteri};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_debug_rs_clear, gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the resolve engine's fills ------------ */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// Resolve-engine fills carried out.
    fills: usize,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are
/// process-global.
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
        /* leaked, not freed: a static of the library that still names the
         * block must find memory (tests/gc_npot_repeat.rs) */
        match p.allocs.remove(&m.gpu) {
            Some(a) => core::mem::forget(a.mem),
            None if !m.impl_.is_null() => {
                p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu))
            }
            None => {}
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Every register write of `words`, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if let Some(&v) = words.get(i + 1 + k) {
                        out.push((base + 4 * k as u32, v));
                    }
                }
                i += 1 + count;
                /* a LOAD_STATE of an even count is padded to 64 bits */
                if count.is_multiple_of(2) {
                    i += 1;
                }
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

/// Carry out the resolve engine's fills of one stream on host memory: a
/// linear or TILED destination (4x4 tiles, RS_DEST_STRIDE a row of tiles),
/// 32 bits a pixel (A8R8G8B8 / X8R8G8B8), every byte of the word
/// (CLEAR_CONTROL BITS 0xffff). Anything else the stream asks of the
/// resolve engine is a fault: the test's sequence needs no more.
fn run_fills(p: &mut Platform, words: &[u32]) {
    let mut regs: BTreeMap<u32, u32> = BTreeMap::new();
    for (r, v) in writes(words) {
        regs.insert(r, v);
        if r != GC_RS_KICKER {
            continue;
        }
        let get = |r: u32| regs.get(&r).copied().unwrap_or(0);
        let clear = get(GC_RS_CLEAR_CONTROL);
        if clear & GC_RS_CLEAR_CONTROL_MODE_ENABLED1 == 0 {
            p.faults.push(format!("a resolve-engine copy (config 0x{:x}), not a fill", get(GC_RS_CONFIG)));
            continue;
        }
        let config = get(GC_RS_CONFIG);
        let stride = get(GC_RS_DEST_STRIDE);
        let fmt = (config >> 8) & 0x1f;
        let tiled = config & GC_RS_DEST_TILED != 0;
        if stride & (GC_RS_DEST_STRIDE_TILING | GC_RS_DEST_STRIDE_SUPER_TILED_NEW) != 0
            || !(fmt == GC_RS_FORMAT_A8R8G8B8 || fmt == GC_RS_FORMAT_X8R8G8B8)
            || clear & 0xffff != 0xffff
        {
            p.faults.push(format!(
                "a fill this stand-in does not carry out: config 0x{config:x} stride 0x{stride:x} clear 0x{clear:x}"
            ));
            continue;
        }
        let window = get(GC_RS_WINDOW_SIZE);
        let (w, h) = (window & 0xffff, window >> 16);
        let dest = get(rs_pipe_dest_addr(0)) as u64;
        let value = get(rs_fill_value(0));
        let Some((&base, a)) = p.allocs.range_mut(..=dest).next_back() else {
            p.faults.push(format!("a fill of 0x{dest:x}, which is no allocation"));
            continue;
        };
        let at = |x: usize, y: usize| {
            if tiled {
                y / 4 * stride as usize + x / 4 * 64 + (y % 4 * 4 + x % 4) * 4
            } else {
                y * stride as usize + x * 4
            }
        };
        let bytes = at((w as usize).saturating_sub(1), (h as usize).saturating_sub(1)) + 4;
        let off = (dest - base) as usize;
        if off + bytes > a.size {
            p.faults.push(format!("a fill of {bytes} bytes at 0x{dest:x}, past its allocation"));
            continue;
        }
        // SAFETY: the allocation holds `size` bytes, checked above.
        let mem = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
        for y in 0..h as usize {
            for x in 0..w as usize {
                let at = off + at(x, y);
                mem[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        p.fills += 1;
    }
}

/// The stream's resolve-engine fills are carried out, its fence raised;
/// every kick completes at once.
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
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        run_fills(p, &words);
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

/* ---- GL plumbing ------------------------------------------------------------------- */

/// The window: at least dEQP's 128x128, and not square.
const WIN_W: u32 = 160;
const WIN_H: u32 = 144;
/// dEQP's texture framebuffer side (`fboTexW`, `fboTexH`).
const TEX: i32 = 128;

/// Run `case` on the real Vivante back end over the stand-in OSAL and a
/// fresh `WIN_W` x `WIN_H` context whose window is a `window` surface.
fn with_backend<R>(window: u8, case: impl FnOnce() -> R) -> R {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        *p = Platform::default();
    });
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        gc_debug_rs_clear(true);
        let c = yakogl::gl::context::gl_context_create(WIN_W, WIN_H);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    {
        /* both window formats are 4 bytes a pixel: the surface the context
         * made holds either */
        let c = context::current().expect("a current context");
        assert!(c.default_surface_valid, "the context has a window");
        c.default_format = window;
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract or the stand-in's reach: {faults:?}");
    r
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// The window's picture: dEQP's first grid colour (0.9, 0.5, 0.1, 0.9) as
/// bytes, red and blue far apart so an order mix-up shows.
const SRC: [u8; 4] = [230, 128, 26, 230];

/// Write `SRC` into every pixel of the window's storage, in the window's
/// byte order: X8R8G8B8 is B, G, R, X; A8R8G8B8 is B, G, R, A on a pixel
/// engine that stores it so (the GC7000's), else R, G, B, A.
fn paint_window() {
    let c = context::current().expect("a current context");
    let bgra = c.default_format == GLES_SURF_XRGB8888 || rt_rgba8888_is_bgra();
    let px: [u8; 4] = if bgra { [SRC[2], SRC[1], SRC[0], SRC[3]] } else { SRC };
    let pitch = c.default_pitch_px() as usize * 4;
    let s = c.default_surface;
    assert!(!s.cpu.is_null() && s.size >= pitch * WIN_H as usize, "the window's storage");
    // SAFETY: the window's storage holds `WIN_H` rows of `pitch` bytes.
    let mem = unsafe { core::slice::from_raw_parts_mut(s.cpu as *mut u8, s.size) };
    for y in 0..WIN_H as usize {
        for x in 0..WIN_W as usize {
            mem[y * pitch + 4 * x..][..4].copy_from_slice(&px);
        }
    }
}

/// A fixed-point format of dEQP's list: its internal format and
/// glTexImage2D's transfer format and type (`glu::getTransferFormat`).
struct Format {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    type_: GLenum,
}

const FORMATS: [Format; 7] = [
    Format { name: "r8", internal: GL_R8, format: GL_RED, type_: GL_UNSIGNED_BYTE },
    Format { name: "rg8", internal: GL_RG8, format: GL_RG, type_: GL_UNSIGNED_BYTE },
    Format { name: "rgb8", internal: GL_RGB8, format: GL_RGB, type_: GL_UNSIGNED_BYTE },
    Format { name: "rgba8", internal: GL_RGBA8, format: GL_RGBA, type_: GL_UNSIGNED_BYTE },
    Format { name: "rgb565", internal: GL_RGB565, format: GL_RGB, type_: GL_UNSIGNED_SHORT_5_6_5 },
    Format { name: "rgb5_a1", internal: GL_RGB5_A1, format: GL_RGBA, type_: GL_UNSIGNED_SHORT_5_5_5_1 },
    Format { name: "rgba4", internal: GL_RGBA4, format: GL_RGBA, type_: GL_UNSIGNED_SHORT_4_4_4_4 },
];

/// The two areas of `DefaultFramebufferBlitCase::init` for
/// BLIT_DEFAULT_TO_TARGET: (name, source rectangle, destination rectangle).
const AREAS: [(&str, [i32; 4], [i32; 4]); 2] = [
    ("scale", [10, 20, 65, 100], [25, 30, 125, 94]),
    /* ubound (128, 128) + (-75, -99, 8, 16) */
    ("out_of_bounds", [-10, -15, 100, 63], [53, 29, 136, 144]),
];

/// dEQP's from-default sequence: a `TEX` x `TEX` texture of `f` (no data,
/// `filter` both ways) at colour 0 of a framebuffer; READ the window, DRAW
/// the texture; the DRAW one cleared to yellow with glClearBufferfv and,
/// with that clear still pending, the blit; the texture read back as RGBA
/// bytes (rows bottom-up). Also the bits a channel the framebuffer reports
/// for the texture (GL_FRAMEBUFFER_ATTACHMENT_{RED,GREEN,BLUE,ALPHA}_SIZE):
/// what the GL stores it at, which ES 3.0 lets be more than the format's
/// (the GL core keeps the 16-bit unorm formats in eight bits a channel).
fn blit_from_default(f: &Format, filter: GLenum, src: [i32; 4], dst: [i32; 4]) -> (Vec<[u8; 4]>, [u32; 4]) {
    let mut out = vec![[0u8; 4]; (TEX * TEX) as usize];
    let mut bits = [0u32; 4];
    // SAFETY: plain GL calls; `out` holds TEX x TEX RGBA texels.
    unsafe {
        let mut tex: GLuint = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, filter as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, filter as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, f.internal as GLint, TEX, TEX, 0, f.format, f.type_, core::ptr::null());
        no_error("the texture");
        let mut fb: GLuint = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{}", f.name);
        for (ch, pname) in [
            GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
        ]
        .into_iter()
        .enumerate()
        {
            let mut v: GLint = -1;
            glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, pname, &mut v);
            assert!((0..=8).contains(&v), "{}: channel {ch} of {v} bits", f.name);
            bits[ch] = v as u32;
        }
        no_error("the attachment's sizes");

        /* the window's picture (dEQP draws its grid into it here) */
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        paint_window();

        glBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
        glClearBufferfv(GL_COLOR, 0, [1.0f32, 1.0, 0.0, 1.0].as_ptr());
        glBlitFramebuffer(src[0], src[1], src[2], src[3], dst[0], dst[1], dst[2], dst[3], GL_COLOR_BUFFER_BIT, filter);
        no_error("the blit");

        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glReadPixels(0, 0, TEX, TEX, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        glFinish();
    }
    no_error("the read-back");
    (out, bits)
}

/// The byte glReadPixels gives for unorm byte `b` stored at `bits` bits; a
/// channel the format lacks reads 0 (alpha 1).
fn through(b: u8, bits: u32, alpha: bool) -> u8 {
    if bits == 0 {
        return if alpha { 255 } else { 0 };
    }
    let max = ((1u32 << bits) - 1) as f64;
    let q = (b as f64 / 255.0 * max).round();
    (q / max * 255.0).round() as u8
}

/// Does the blit write texel (x, y): inside the destination rectangle and its
/// centre's sample point inside the source rectangle cut to the window (the
/// spec's arithmetic, ES 3.0.6 4.3.3)? `None` for a point within 1/1000 of a
/// pixel of an edge, where the rounding is the implementation's.
fn written(x: i32, y: i32, src: [i32; 4], dst: [i32; 4]) -> Option<bool> {
    let axis = |p: i32, s0: i32, s1: i32, d0: i32, d1: i32, size: u32| -> Option<bool> {
        let (lo, hi) = (d0.min(d1), d0.max(d1));
        if p < lo || p >= hi {
            return Some(false);
        }
        let at = s0 as f64 + (p as f64 + 0.5 - d0 as f64) * (s1 - s0) as f64 / (d1 - d0) as f64;
        let (cut_lo, cut_hi) = (s0.min(s1).max(0) as f64, s0.max(s1).min(size as i32) as f64);
        if (at - cut_lo).abs() < 1e-3 || (at - cut_hi).abs() < 1e-3 {
            return None;
        }
        Some(at >= cut_lo && at < cut_hi)
    };
    let wx = axis(x, src[0], src[2], dst[0], dst[2], WIN_W)?;
    let wy = axis(y, src[1], src[3], dst[1], dst[3], WIN_H)?;
    Some(wx && wy)
}

/// Every format, filter and area of dEQP's from-default cases over a window
/// of format `window`: each texel is the window's colour where the blit
/// writes it and the clear's yellow elsewhere, both as the format stores
/// them. A failure lists the first texels that differ (by more than one
/// step of 255, the read-back's rounding) per case.
fn check(window: u8) {
    with_backend(window, || {
        let window_alpha = if window == GLES_SURF_XRGB8888 { 255 } else { SRC[3] };
        let src_px = [SRC[0], SRC[1], SRC[2], window_alpha];
        let yellow = [255u8, 255, 0, 255];
        let mut wrong = Vec::new();
        for f in &FORMATS {
            for filter in [GL_NEAREST, GL_LINEAR] {
                for (area, src, dst) in AREAS {
                    /* dEQP has no nearest out_of_bounds case for the
                     * fixed-point formats; running it costs nothing */
                    let (px, bits) = blit_from_default(f, filter, src, dst);
                    let fills = with_platform(|p| p.fills);
                    assert!(fills > 0, "no resolve-engine fill: the clear did not go to the resolve engine");
                    let mut bad = Vec::new();
                    let mut changed = 0usize;
                    for y in 0..TEX {
                        for x in 0..TEX {
                            let Some(w) = written(x, y, src, dst) else { continue };
                            changed += w as usize;
                            let from = if w { src_px } else { yellow };
                            let want: [u8; 4] = core::array::from_fn(|ch| through(from[ch], bits[ch], ch == 3));
                            let got = px[(y * TEX + x) as usize];
                            if (0..4).any(|ch| got[ch].abs_diff(want[ch]) > 1) && bad.len() < 3 {
                                bad.push(format!("({x}, {y}) {got:02x?} want {want:02x?}"));
                            }
                        }
                    }
                    assert!(changed > 0, "{area}: the model writes no texel");
                    if !bad.is_empty() {
                        let filt = if filter == GL_NEAREST { "nearest" } else { "linear" };
                        wrong.push(format!("{}_{filt}_{area}: {}", f.name, bad.join(", ")));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "window format {window}:\n{}", wrong.join("\n"));
    });
}

/// The window as the X2's dEQP image has it when it is a scan-out buffer
/// (B, G, R, X).
#[test]
fn blit_from_an_xrgb8888_window_into_cleared_fixed_point_textures() {
    check(GLES_SURF_XRGB8888);
}

/// The window as an A8R8G8B8 surface (B, G, R, A on the GC7000).
#[test]
fn blit_from_an_rgba8888_window_into_cleared_fixed_point_textures() {
    check(GLES_SURF_RGBA8888);
}
