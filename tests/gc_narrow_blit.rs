// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP, measured on the Armadillo-X2): an R8 or RG8 texture
//! cleared by the resolve engine and then copied with glBlitFramebuffer
//! keeps its red (and green) (cause `gc-narrow-target`; issue #24).
//!
//! dEQP-GLES3 fbo.color.repeated_clear.blit.tex2d.{r8,rg8} clears a 16x16
//! texture framebuffer sixteen times, each time to another colour, and blits
//! it into a cell of a 64x64 texture framebuffer of the same format that is
//! read back at the end. On the X2 they failed with "Image comparison
//! failed" while rgb8, rgba8 and the renderbuffer cases passed.
//!
//! The cause: a whole clear of a framebuffer is a resolve-engine fill, which
//! writes the A8R8G8B8 word (bytes B, G, R, A) the pixel engine writes. The
//! GL core reads a texture's bytes as B, G, R, A once the texture has taken
//! the pixel engine's order (`GlTexture::pe_order`, `texture::take_pe_order`),
//! which the clear's emission does (`resolve_target`). glBlitFramebuffer
//! (`gl::blit::blit_framebuffer`) took its colour images, and with them that
//! order, before the flush that sends out a clear still pending
//! (`framebuffer::gpu_idle_for_cpu`): the first blit of a texture whose
//! first clear was still pending read it as R, G, B, A, red from the blue
//! byte. The images are now taken again after the flush. dEQP's first cell
//! is that blit: an R8 or RG8 copy lost its red to the blue byte, which
//! `narrow_rt` keeps at 0; an RGB8 or RGBA8 copy swapped red and blue in
//! that cell, which dEQP's fuzzy compare (0.05) let pass for its first
//! colour (red 196, blue 208 of 255).
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps host memory and carries out the resolve
//! engine's fills of each submitted stream (the only GPU work the
//! sequence needs: every clear here is a whole clear). No GPU runs; the
//! board's answer is the X2's run of the cases.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_narrow_blit
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::es3::glClearBufferfv;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBlitFramebuffer, glCheckFramebufferStatus, glFramebufferTexture2D, glGenFramebuffers,
    glReadPixels,
};
use yakogl::gl::state::{glFinish, glGetError, glViewport};
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexStorage2D};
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

/// Run `case` on the real Vivante back end over the stand-in OSAL and a
/// fresh 64x64 context.
fn with_backend<R>(case: impl FnOnce() -> R) -> R {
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
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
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

/// A `size` x `size` texture of `format` (glTexStorage2D, one level) at
/// colour 0 of a new framebuffer object, which is left bound.
fn tex_fbo(format: GLenum, size: GLsizei) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let mut tex: GLuint = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, format, size, size);
        let mut fb: GLuint = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        no_error("the framebuffer object");
        fb
    }
}

const CELL: GLint = 16;
const CELLS: GLint = 4;

/// Cell (x, y)'s colour: distinct red, green and blue bytes in each cell.
fn cell_colour(x: GLint, y: GLint) -> [f32; 4] {
    let n = (y * CELLS + x) as f32;
    [(16.0 + 14.0 * n) / 255.0, (240.0 - 13.0 * n) / 255.0, (100.0 + 7.0 * n) / 255.0, 0.5]
}

/// dEQP's FboRepeatedClearBlitTex2DCase on `format`: the 64x64 target is
/// cleared to 0, then for each 16x16 cell the small framebuffer is cleared
/// to the cell's colour and blitted into it; the target is read back as
/// RGBA bytes (GL_RGBA / GL_UNSIGNED_BYTE, its rows bottom-up).
fn repeated_clear_blit(format: GLenum) -> Vec<[u8; 4]> {
    let small = tex_fbo(format, CELL);
    let big = tex_fbo(format, CELL * CELLS);
    let mut out = vec![[0u8; 4]; (CELL * CELLS * CELL * CELLS) as usize];
    // SAFETY: plain GL calls; `out` holds 64 x 64 RGBA texels.
    unsafe {
        glViewport(0, 0, CELL * CELLS, CELL * CELLS);
        glClearBufferfv(GL_COLOR, 0, [0.0f32; 4].as_ptr());
        for y in 0..CELLS {
            for x in 0..CELLS {
                glBindFramebuffer(GL_FRAMEBUFFER, small);
                glClearBufferfv(GL_COLOR, 0, cell_colour(x, y).as_ptr());
                glBindFramebuffer(GL_DRAW_FRAMEBUFFER, big);
                glBlitFramebuffer(
                    0,
                    0,
                    CELL,
                    CELL,
                    x * CELL,
                    y * CELL,
                    (x + 1) * CELL,
                    (y + 1) * CELL,
                    GL_COLOR_BUFFER_BIT,
                    GL_NEAREST,
                );
                no_error("the blit");
            }
        }
        glBindFramebuffer(GL_FRAMEBUFFER, big);
        glReadPixels(0, 0, CELL * CELLS, CELL * CELLS, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        glFinish();
    }
    no_error("the read-back");
    out
}

/// The byte a unorm channel `v` is stored as.
fn byte(v: f32) -> u8 {
    (v * 255.0 + 0.5) as u8
}

/// Run the sequence on `format` and compare every cell with what the GL
/// gives: the channels `keep` of the cell's colour, 0 in the other colour
/// channels, alpha 1. Every clear must have been a resolve-engine fill.
fn check(format: GLenum, keep: [bool; 3]) {
    with_backend(|| {
        let px = repeated_clear_blit(format);
        let fills = with_platform(|p| p.fills);
        assert!(fills > (CELLS * CELLS) as usize, "{fills} fills: a clear did not go to the resolve engine");
        let mut wrong = Vec::new();
        for y in 0..CELLS {
            for x in 0..CELLS {
                let c = cell_colour(x, y);
                let want: [u8; 4] = core::array::from_fn(|ch| match ch {
                    3 => 0xff,
                    _ if keep[ch] => byte(c[ch]),
                    _ => 0,
                });
                /* the cell's middle pixel */
                let (px_x, px_y) = (x * CELL + CELL / 2, y * CELL + CELL / 2);
                let got = px[(px_y * CELL * CELLS + px_x) as usize];
                if got != want {
                    wrong.push(format!("cell ({x}, {y}): {got:02x?}, want {want:02x?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "format 0x{format:x}:\n{}", wrong.join("\n"));
    });
}

#[test]
fn repeated_clear_blit_of_r8_keeps_red() {
    check(GL_R8, [true, false, false]);
}

#[test]
fn repeated_clear_blit_of_rg8_keeps_red_and_green() {
    check(GL_RG8, [true, true, false]);
}

/// RGB8 had red and blue swapped in the first cell (within dEQP's fuzzy
/// compare on the X2, not within this exact one).
#[test]
fn repeated_clear_blit_of_rgb8_keeps_its_colour() {
    check(GL_RGB8, [true, true, true]);
}
