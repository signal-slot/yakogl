// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): a 4x colour image that holds
//! its samples in its own storage can be laid out and read back averaged
//! (issue #24). The GL core does not ask for such an image yet, so the two
//! hooks are called here as it will call them:
//!
//! - `owned_layout` with `GLES_TEXTYPE_2D_MS` answers
//!   `vivante::ms_colour::layout_of`'s layout;
//! - `read_texels` of a `GLES_TEXBIND_OWNED_MS` binding gives averaged
//!   pixels, for a whole image and for a rectangle away from the origin, and
//!   writes nothing around the rectangle;
//! - with no memory for the resolve's temporary, a refused kick or a failed
//!   wait it says false and leaves the destination as it was;
//! - `write_texels` refuses the binding.
//!
//! And the GL core acts on a read that failed: glReadPixels and
//! glBlitFramebuffer raise GL_OUT_OF_MEMORY and write nothing.
//!
//! How it runs: the real back end on a stand-in OSAL whose GPU memory is one
//! block. At a submit every resolve job in the stream is run by the model of
//! `common/gc_ms_resolve_model.rs`. What it writes reaches the CPU's view
//! only when its fence has been waited for and the CPU then invalidates the
//! bytes, so a read that leaves out either gets the block's old contents.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ms_inplace_read
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

#[path = "common/gc_ms_resolve_model.rs"]
mod gc_ms_resolve_model;

use core::ffi::c_void;
use gc_ms_resolve_model::{decode, run, super_index, Job, SuperOrder, Tiling};
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::ms_colour::{self, ResolveWords};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL and its GPU --------------------------------------- */

/// The one block of GPU memory and its address. Every allocation is a piece
/// of it, whatever heap it names, so the model sees all of memory.
const POOL: usize = 24 << 20;
const BASE: u32 = 0x4000_0000;
/// What fresh memory holds: no averaged colour has this byte everywhere.
const STALE: u8 = 0xa5;

/// Bytes a job wrote, not yet in the CPU's view.
struct Landing {
    fence: i64,
    at: usize,
    bytes: Vec<u8>,
}

struct Platform {
    pool: Vec<u64>,
    used: usize,
    /// Address and size of every live allocation.
    live: Vec<(u64, usize)>,
    order: SuperOrder,
    jobs: Vec<Job>,
    landing: Vec<Landing>,
    fence: i64,
    done: i64,
    submits: usize,
    /// Refuse the next allocations of the back end.
    no_memory: bool,
    refuse_submit: bool,
    /// Waits that still succeed; `None`: all of them.
    good_waits: Option<usize>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL, the back end and `g_backend` are
/// process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.as_mut().expect("a platform"))
}

impl Platform {
    fn new(order: SuperOrder) -> Platform {
        Platform {
            pool: vec![u64::from_ne_bytes([STALE; 8]); POOL / 8],
            used: 0,
            live: Vec::new(),
            order,
            jobs: Vec::new(),
            landing: Vec::new(),
            fence: 0,
            done: 0,
            submits: 0,
            no_memory: false,
            refuse_submit: false,
            good_waits: None,
            faults: Vec::new(),
        }
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the pool's own bytes; u8 has no alignment or validity rule.
        unsafe { core::slice::from_raw_parts_mut(self.pool.as_mut_ptr().cast(), POOL) }
    }

    fn alloc(&mut self, size: usize, align: usize) -> OsalGpuMem {
        let at = self.used.next_multiple_of(align.max(4096));
        assert!(at + size <= POOL, "the pool is too small for the test");
        self.used = at + size;
        let gpu = u64::from(BASE) + at as u64;
        self.live.push((gpu, size));
        let cpu: *mut c_void = self.bytes()[at..].as_mut_ptr().cast();
        OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu }
    }

    /// Run the resolve jobs of a stream; the other commands draw nothing.
    fn execute(&mut self, kick: &GcKick, fence: i64) {
        let at = (kick.stream_gpu - u64::from(BASE)) as usize;
        let words: Vec<u32> = self.bytes()[at..at + kick.stream_bytes as usize]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|w| u32::from_le_bytes(*w))
            .collect();
        let mut w = ResolveWords { config: 0, src: 0, src_stride: 0, dst: 0, dst_stride: 0, window: 0 };
        let mut i = 0;
        while i < words.len() {
            /* a LOAD_STATE is its header, its values and a pad to 64 bits;
             * any other command is stepped over 64 bits at a time */
            let head = words[i];
            if head >> 27 != 1 {
                i += 2;
                continue;
            }
            let (reg, count) = ((head & 0xffff) * 4, ((head >> 16) & 0x3ff) as usize);
            for (k, &v) in words[i + 1..i + 1 + count].iter().enumerate() {
                let r = reg + 4 * k as u32;
                if r == GC_RS_CONFIG {
                    w.config = v;
                } else if r == rs_pipe_source_addr(0) {
                    w.src = v;
                } else if r == GC_RS_SOURCE_STRIDE {
                    w.src_stride = v;
                } else if r == rs_pipe_dest_addr(0) {
                    w.dst = v;
                } else if r == GC_RS_DEST_STRIDE {
                    w.dst_stride = v;
                } else if r == GC_RS_WINDOW_SIZE {
                    w.window = v;
                } else if r == GC_RS_KICKER && w.config & GC_RS_DOWNSAMPLE_X != 0 {
                    self.resolve(&w, fence);
                }
            }
            i += (1 + count).next_multiple_of(2);
        }
    }

    fn resolve(&mut self, w: &ResolveWords, fence: i64) {
        let job = decode(w).expect("a job the model knows");
        assert_eq!(job.dest.tiling, Tiling::Linear);
        let (at, n) = ((job.dest.gpu - BASE) as usize, job.dest.pitch * job.pixels.1);
        let whole = self.live.iter().any(|&(gpu, size)| {
            u64::from(job.dest.gpu) >= gpu && u64::from(job.dest.gpu) + n as u64 <= gpu + size as u64
        });
        if !whole {
            self.faults.push(format!("a resolve writes outside one live allocation: {job:x?}"));
        }
        let order = self.order;
        let mut memory = self.bytes().to_vec();
        run(w, order, BASE, &mut memory).expect("a job inside the memory");
        self.landing.push(Landing { fence, at, bytes: memory[at..at + n].to_vec() });
        self.jobs.push(job);
    }
}

unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        if p.no_memory || size == 0 {
            return -12;
        }
        let align = 1usize << (flags >> yakogl::osal::OSAL_MEM_ALIGN_SHIFT & 0x1f);
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = p.alloc(size, align) };
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; a freed one is cleared.
    let m = unsafe { core::mem::replace(&mut *mem, OsalGpuMem::ZERO) };
    with_platform(|p| {
        if !m.impl_.is_null() {
            match p.live.iter().position(|&(gpu, _)| gpu == m.gpu) {
                Some(i) => drop(p.live.swap_remove(i)),
                None => p.faults.push(format!("a free of 0x{:x}, which is not allocated", m.gpu)),
            }
        }
    });
    0
}

unsafe extern "C" fn p_flush(_: *mut c_void, _: usize) {}

/// What completed jobs wrote inside the range is now what the CPU reads.
unsafe extern "C" fn p_invd(cpu: *mut c_void, n: usize) {
    with_platform(|p| {
        let Some(from) = (cpu as usize).checked_sub(p.pool.as_ptr() as usize).filter(|&a| a < POOL) else { return };
        let done = p.done;
        for l in core::mem::take(&mut p.landing) {
            if l.fence <= done && from <= l.at && l.at + l.bytes.len() <= from + n {
                p.bytes()[l.at..l.at + l.bytes.len()].copy_from_slice(&l.bytes);
            } else {
                p.landing.push(l);
            }
        }
    });
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<GcKick>());
    // SAFETY: the back end passes a live GcKick of that size.
    let kick = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if kick.magic != GC_KICK_MAGIC {
            p.faults.push(format!("a submit with magic 0x{:x}", kick.magic));
        }
        if p.refuse_submit {
            return -5;
        }
        p.submits += 1;
        p.fence += 1;
        p.execute(&kick, p.fence);
        p.fence
    })
}

/// A wait past `good_waits` fails, and its kick does not complete.
unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        match &mut p.good_waits {
            Some(0) => return -110,
            Some(n) => *n -= 1,
            None => p.done = p.done.max(fence),
        }
        0
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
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
    cache_flush: Some(p_flush),
    cache_invd: Some(p_invd),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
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

/// Run `case` with the back end up on a fresh platform and a 64x64 context,
/// once for each order the texels of a super-tile may have.
fn on_gc7000(case: impl Fn()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for order in [SuperOrder::Drm, SuperOrder::Interleaved] {
        *PLATFORM.lock().unwrap_or_else(|e| e.into_inner()) = Some(Platform::new(order));
        // SAFETY: the guard serialises the tests; the tables are statics.
        let ctx = unsafe {
            osal_set_ops(&OSAL);
            g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
            yakogl::gl::context::gl_context_create(64, 64)
        };
        assert!(!ctx.is_null(), "a context");
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&case));
        with_platform(|p| (p.no_memory, p.refuse_submit, p.good_waits) = (false, false, None));
        // SAFETY: the context made above.
        unsafe {
            yakogl::gl::context::gl_context_destroy(ctx);
            yakogl::vivante::backend::gc_shutdown();
        }
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
        let faults = with_platform(|p| core::mem::take(&mut p.faults));
        assert!(faults.is_empty(), "{faults:?}");
    }
}

/* ---- a 4x image ---------------------------------------------------------- */

/// The colour of pixel (x, y): each channel 20 to 219, so never `STALE` in
/// all four and room for the samples' offsets.
fn colour(x: u32, y: u32) -> [u8; 4] {
    [x % 200, y % 200, (x * 31 + y * 17) % 200, (x * 7 + y * 53) % 200].map(|v| (v + 20) as u8)
}

/// Sample (sx, sy): its pixel's colour and one of four offsets that sum to 0,
/// so that the average is the colour with no rounding.
fn sample(sx: u32, sy: u32) -> [u8; 4] {
    let d = [-13i32, -4, 1, 16][(sx % 2 + 2 * (sy % 2)) as usize];
    colour(sx / 2, sy / 2).map(|c| (i32::from(c) + d) as u8)
}

/// A `w` x `h` image laid out as the hook answers, every sample of it and of
/// its padding written. The binding has no CPU view: nothing needs one.
fn image(w: u32, h: u32) -> GlesTextureBind {
    let l = owned_layout(GLES_TEXTYPE_2D_MS, GLES_TEXFMT_RGBA8, w, h, 1, 1).expect("a layout");
    let gpu = with_platform(|p| {
        let order = p.order;
        let mem = p.alloc(l.bytes as usize, l.align as usize);
        let at = (mem.gpu - u64::from(BASE)) as usize;
        /* from the size, not from the layout's pitch */
        let (pw, ph) = ((2 * w).next_multiple_of(64), (2 * h).next_multiple_of(64));
        assert_eq!(l.bytes, pw * ph * 4);
        for (sx, sy) in (0..ph).flat_map(|y| (0..pw).map(move |x| (x, y))) {
            let tile = (sy / 64 * (pw / 64) + sx / 64) as usize;
            let i = at + (tile * 4096 + super_index(order, sx as usize % 64, sy as usize % 64)) * 4;
            p.bytes()[i..i + 4].copy_from_slice(&sample(sx, sy));
        }
        mem.gpu
    });
    GlesTextureBind {
        format: GLES_TEXFMT_RGBA8,
        type_: GLES_TEXTYPE_2D_MS,
        layers: 1,
        mip_levels: 1,
        base_gpu: gpu,
        width: w,
        height: h,
        bytes: l.bytes,
        owned: GLES_TEXBIND_OWNED_MS,
        ..GlesTextureBind::ZERO
    }
}

fn rect(x: u32, y: u32, w: u32, h: u32) -> TexelRect {
    TexelRect { x, y, w, h, ..Default::default() }
}

const UNTOUCHED: u8 = 0xee;

/// Read `r` into rows `extra` bytes longer than it, between two guards.
fn read(b: &GlesTextureBind, r: &TexelRect, extra: u32) -> (bool, Vec<u8>) {
    let pitch = r.w * 4 + extra;
    let mut out = vec![UNTOUCHED; 64 + (pitch * r.h) as usize + 64];
    // SAFETY: `r.h` rows `pitch` bytes apart from byte 64 on.
    let ok = unsafe { read_texels(b, r, out.as_mut_ptr().add(64), pitch) };
    (ok, out)
}

/// What [`read`] must give: the averaged pixels of `r`, nothing else changed.
fn averaged(r: &TexelRect, extra: u32) -> Vec<u8> {
    let pitch = r.w * 4 + extra;
    let mut out = vec![UNTOUCHED; 64 + (pitch * r.h) as usize + 64];
    for (x, y) in (0..r.h).flat_map(|y| (0..r.w).map(move |x| (x, y))) {
        let at = 64 + (y * pitch + x * 4) as usize;
        out[at..at + 4].copy_from_slice(&colour(r.x + x, r.y + y));
    }
    out
}

/// The live allocations and the pool's bytes that belong to the image.
fn state(b: &GlesTextureBind) -> (usize, Vec<u8>) {
    with_platform(|p| {
        let at = (b.base_gpu - u64::from(BASE)) as usize;
        (p.live.len(), p.bytes()[at..at + b.bytes as usize].to_vec())
    })
}

/* ---- the back end -------------------------------------------------------- */

#[test]
fn the_layout_question_is_answered_from_ms_colour() {
    on_gc7000(|| {
        for (texfmt, surface) in [(GLES_TEXFMT_RGBA8, GLES_SURF_RGBA8888), (GLES_TEXFMT_SRGB8_A8, GLES_SURF_SRGB8_A8)] {
            for (w, h) in [(1, 1), (64, 64), (119, 131), (1280, 800)] {
                let want = ms_colour::layout_of(w, h, surface).expect("a layout");
                let got = owned_layout(GLES_TEXTYPE_2D_MS, texfmt, w, h, 1, 1).expect("an answer");
                assert_eq!((got.bytes, got.align, got.levels), (want.bytes, want.align, 1), "{w}x{h}");
                let level = OwnedLevel { off: 0, pitch: want.pitch, layer_stride: want.bytes };
                assert_eq!(got.level[0], level, "{w}x{h}");
            }
        }
        let ask = |texfmt, w, h, layers, levels| owned_layout(GLES_TEXTYPE_2D_MS, texfmt, w, h, layers, levels);
        for texfmt in [GLES_TEXFMT_RGBA16F, GLES_TEXFMT_R16F, GLES_TEXFMT_RGB10A2, GLES_TEXFMT_RGB565] {
            assert_eq!(ask(texfmt, 64, 64, 1, 1), None, "format {texfmt}");
        }
        assert_eq!(ask(GLES_TEXFMT_RGBA8, 0, 64, 1, 1), None, "empty");
        assert_eq!(ask(GLES_TEXFMT_RGBA8, 1 << 16, 64, 1, 1), None, "wider than the resolve engine's window");
        assert_eq!(ask(GLES_TEXFMT_RGBA8, 64, 64, 2, 1), None, "two layers");
        assert_eq!(ask(GLES_TEXFMT_RGBA8, 64, 64, 1, 2), None, "two levels");
    });
}

#[test]
fn a_whole_image_is_read_averaged() {
    on_gc7000(|| {
        /* its own window, and one that ends in the padding */
        for (w, h) in [(64, 64), (119, 131)] {
            let b = image(w, h);
            let before = state(&b);
            for extra in [0, 20] {
                let r = rect(0, 0, w, h);
                let (ok, got) = read(&b, &r, extra);
                assert!(ok);
                assert!(got == averaged(&r, extra), "{w}x{h}, rows {extra} bytes longer");
            }
            assert!(state(&b) == before, "the samples are as they were and the temporary is freed");
        }
    });
}

#[test]
fn a_rectangle_off_the_origin_is_read_and_nothing_around_it() {
    on_gc7000(|| {
        let b = image(119, 131);
        /* the rectangle and the size of the window the engine writes for it */
        for (r, window) in [
            (rect(37, 41, 20, 9), (32, 20)),
            (rect(31, 31, 2, 2), (48, 36)),
            (rect(118, 130, 1, 1), (32, 4)),
            (rect(64, 96, 16, 4), (16, 4)),
        ] {
            with_platform(|p| p.jobs.clear());
            let (ok, got) = read(&b, &r, 12);
            assert!(ok);
            assert!(got == averaged(&r, 12), "{r:?}");
            let sizes: Vec<_> = with_platform(|p| p.jobs.iter().map(|j| j.pixels).collect());
            assert_eq!(sizes, [window], "{r:?}: one job");
        }
    });
}

/// Every way the read can fail is said, leaves the destination as it was and
/// keeps no memory; the next read is right.
#[test]
fn a_read_that_fails_says_so_and_writes_nothing() {
    on_gc7000(|| {
        let b = image(119, 131);
        let r = rect(37, 41, 20, 9);
        let before = state(&b);
        let fails = |what: &str| {
            let (ok, got) = read(&b, &r, 0);
            assert!(!ok, "{what}");
            assert!(got.iter().all(|&v| v == UNTOUCHED), "{what}: the destination is untouched");
            with_platform(|p| (p.no_memory, p.refuse_submit, p.good_waits) = (false, false, None));
            assert!(state(&b) == before, "{what}: nothing kept, nothing written");
            let (ok, got) = read(&b, &r, 0);
            assert!(ok && got == averaged(&r, 0), "{what}: the read after it");
        };
        let submits = with_platform(|p| {
            p.no_memory = true;
            p.submits
        });
        let (ok, _) = read(&b, &r, 0);
        assert!(!ok && with_platform(|p| p.submits) == submits, "no kick without a temporary");
        fails("no memory for the temporary");
        with_platform(|p| p.refuse_submit = true);
        fails("a refused kick");
        with_platform(|p| p.good_waits = Some(0));
        fails("a failed wait");
    });
}

#[test]
fn what_is_outside_the_image_is_not_read_and_no_sample_is_written() {
    on_gc7000(|| {
        let b = image(40, 20);
        let before = state(&b);
        /* in pixels: the storage has twice as many samples each way */
        for r in [
            rect(40, 0, 1, 1),
            rect(0, 20, 1, 1),
            rect(39, 0, 2, 1),
            rect(0, 0, 40, 21),
            rect(u32::MAX, 0, 2, 1),
            TexelRect { level: 1, ..rect(0, 0, 1, 1) },
            TexelRect { layer: 1, ..rect(0, 0, 1, 1) },
        ] {
            let mut out = [UNTOUCHED; 40 * 21 * 4];
            // SAFETY: room for the largest of the rectangles.
            assert!(!unsafe { read_texels(&b, &r, out.as_mut_ptr(), 160) }, "{r:?}");
            assert!(out.iter().all(|&v| v == UNTOUCHED), "{r:?}");
        }
        let short = GlesTextureBind { bytes: b.bytes - 1, ..b };
        assert!(!read(&short, &rect(0, 0, 1, 1), 0).0, "storage shorter than the layout");
        assert!(read(&b, &rect(3, 3, 0, 5), 0).0, "nothing asked for is no failure");

        /* a CPU view does not make the samples writable */
        let cpu = with_platform(|p| p.bytes()[(b.base_gpu - u64::from(BASE)) as usize..].as_ptr());
        let mapped = GlesTextureBind { cpu: cpu.cast(), ..b };
        let texels = [0u8; 16 * 16 * 4];
        // SAFETY: 16 rows of 16 pixels; the view is the image's memory.
        unsafe { write_texels(&mapped, &rect(0, 0, 16, 16), texels.as_ptr(), 64) };
        assert!(state(&b) == before, "no sample is written");
    });
}

/* ---- the GL core --------------------------------------------------------- */

/// A 16x16 RGBA8 texture whose texels are all `value`, in a framebuffer.
fn target(value: u8) -> GLuint {
    let (mut tex, mut fb) = (0, 0);
    let texels = [value; 16 * 16 * 4];
    // SAFETY: plain GL calls; the texels outlive the upload.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 16, 16);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 16, 16, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    fb
}

fn pixels(fb: GLuint) -> (GLenum, Vec<u8>) {
    let mut out = vec![UNTOUCHED; 16 * 16 * 4];
    // SAFETY: plain GL calls; `out` holds the 16x16 pixels.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glReadPixels(0, 0, 16, 16, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
        (glGetError(), out)
    }
}

/// The GL core's own wait goes through and the hook's does not: the hook
/// says false, and the commands that needed the texels fail as GL has it.
#[test]
fn a_gl_command_whose_read_fails_raises_out_of_memory() {
    on_gc7000(|| {
        let (from, to) = (target(0x31), target(0x52));
        // SAFETY: plain GL calls: a render into `from` the read waits for.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, from);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        with_platform(|p| p.good_waits = Some(1));
        let (error, got) = pixels(from);
        assert_eq!(error, GL_OUT_OF_MEMORY, "glReadPixels");
        assert!(got.iter().all(|&v| v == UNTOUCHED), "glReadPixels writes nothing");

        /* the hook counted the render as lost GPU work: the next read is
         * withheld, with no error (tests/gc_internal_loss_counted.rs) */
        with_platform(|p| p.good_waits = None);
        let (error, got) = pixels(from);
        assert_eq!(error, GL_NO_ERROR, "the read after the loss");
        assert!(got.iter().all(|&v| v == UNTOUCHED), "the read after the loss is withheld");

        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, from);
            glClear(GL_COLOR_BUFFER_BIT);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, to);
            assert_eq!(glGetError(), GL_NO_ERROR);
            with_platform(|p| p.good_waits = Some(1));
            glBlitFramebuffer(0, 0, 16, 16, 0, 0, 16, 16, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            assert_eq!(glGetError(), GL_OUT_OF_MEMORY, "glBlitFramebuffer");
            with_platform(|p| p.good_waits = None);
        }
        let (_, got) = pixels(to);
        assert!(got.iter().all(|&v| v == UNTOUCHED), "withheld too: the blit's read lost its render");
        let (error, got) = pixels(to);
        assert_eq!(error, GL_NO_ERROR);
        assert!(got.iter().all(|&v| v == 0x52), "the blit's destination is as it was");
    });
}
