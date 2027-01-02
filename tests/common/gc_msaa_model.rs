// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The software model of the GC7000UL's pixel engine (PE) and resolve engine
//! (RS) behind the 4x framebuffer tests, tests/es3_msaa_gc*.rs.
//!
//! The real `yakogl_backend_vivante` runs on a stand-in OSAL (host memory,
//! every kick kept), as `tests/es3_mrt4_gc.rs`; its table is copied with
//! `draw` and `attachment_gone` replaced by recorders that forward to the
//! real ones ([`SEEN`], [`GONE`]). The stand-in hands a freed allocation's
//! address out again to the next allocation of the same size, as a real pool
//! may, so a respecified renderbuffer comes back at its old address.
//!
//! **The GPU model** (the kick is not executed here). At each submit the
//! stand-in walks the stream: a draw into a SUPER_TILED colour surface (an
//! image of 4x samples: a 4x colour renderbuffer's own storage, which the GL
//! core allocates as its samples, or the scratch the back end keeps for a 4x
//! surface in linear rows) takes the next of the test's queued [`Layer`]s
//! and writes it into the image's samples, at `PE_PIPE_COLOR_ADDR` with
//! `PE_COLOR_STRIDE` as the padded row (`vivante::layout::offset`,
//! SUPER_TILED); an RS job with `DOWNSAMPLE_X`/`_Y` averages each 2x2 of
//! samples of its supertiled source (its `RS_SOURCE_STRIDE` without the
//! tiling bits, over 4) into the destination (`RS_DEST_STRIDE`: linear rows,
//! or 4x4 tiles under `RS_CONFIG`'s DEST_TILED, its stride then over 4),
//! rounding to nearest: for a renderbuffer the temporary of a colour
//! glBlitFramebuffer out of it (`vivante::storage`) or the blit's own
//! destination (`vivante::hooks`, `hook_resolve_direct`), the one event that
//! averages its samples; for a scratch the surface's rows. What the PE rasterises
//! is the test's to say (each layer is the coverage the GL draw has at 4x).
//! How the hardware averages and which sample pattern it uses is a board fact
//! (docs/notes/es3-msaa-renderbuffers.md (f3)). RS jobs without the downsample
//! are not modelled.
//!
//! **Several colour targets.** `PS_CONTROL` RT_COUNT says how many targets a
//! draw has; target 0 is read from the `PE_COLOR_*` registers, target k from
//! entry k - 1 of the 8-target bank ([`colour_targets`]), each with its own
//! address, stride, layout and format. Each target the draw writes takes one
//! layer, in target order. With several targets, one whose colour mask is 0
//! takes none and is left alone (a glClearBuffer of one draw buffer masks the
//! others); a draw's only target always takes one. Any other mask, blending
//! and the sRGB encode are the layer's to say: it gives the bytes stored.
//! `GL_MULTI_SAMPLE_CONFIG` says whether a layer is in samples or in pixels.
//! A draw with no SUPER_TILED target is skipped unless the test sets
//! [`Platform::single_sampled`]: such a draw then takes layers like the others.
//!
//! A test file takes it with `#[path = "common/gc_msaa_model.rs"] mod
//! gc_msaa_model;` under a `#![cfg]` of at least `host-test`, `gpu-vivante`
//! and `shaderc-online`, and runs each case in [`on_gc7000`]. What a case
//! varies is set on the [`Platform`] ([`with_platform`]): `layers`, `extent`,
//! `pad_garbage`; `on_gc7000` puts them back after it.

/* each test file uses part of the model */
#![allow(dead_code)]

use core::ffi::c_void;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use yakogl::backend::*;
use yakogl::gl::state::glFinish;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_attachment_gone, gc_draw, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL and the GPU model ----------------------------------- */

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/// What the PE writes into one target of one draw, in sample coordinates
/// (`sx`, `sy` in `[0, 2 * SIZE)`; pixel `(x, y)` holds samples
/// `(2x..2x+1, 2y..2y+1)`); in pixels for a single-sampled draw.
pub enum Layer {
    /// The draw's colour where its coverage is, as GL R,G,B,A (the PE stores
    /// an RGBA8888 target as B,G,R,A, `rt_rgba8888_is_bgra`; [`texel`]).
    Paint(Box<dyn Fn(u32, u32) -> Option<[u8; 4]> + Send>),
    /// The reload draw of a surface's scratch (no renderbuffer has one):
    /// each pixel's texel of the storage at `src` (rows of `SIZE` pixels)
    /// written into its four samples, bytes as they lie.
    Broadcast { src: u64 },
}

#[derive(Default)]
pub struct Platform {
    pub allocs: BTreeMap<u64, Box<[u64]>>,
    /// Each live allocation's heap and size.
    pub sizes: BTreeMap<u64, (u64, usize)>,
    /// Freed allocations, handed out again to the same heap and size.
    pub free: Vec<(u64, u64, usize)>,
    pub bump: BTreeMap<u64, u64>,
    pub fence: i64,
    pub kicks: Vec<Vec<u32>>,
    /// The layers the next draws into an image of 4x samples take, in order.
    pub layers: VecDeque<Layer>,
    /// Target 0's address of every draw into an image of 4x samples, in
    /// order: a 4x renderbuffer's own storage, or a surface's scratch.
    pub ms_draws: Vec<u64>,
    /// The enabled targets of every draw the model made, in order.
    pub target_draws: Vec<Vec<Target>>,
    /// Also model the draws that have no SUPER_TILED target (module doc).
    pub single_sampled: bool,
    /// Every 2x2 RS resolve: (source, destination).
    pub resolves: Vec<(u64, u64)>,
    /// What the model could not do (a panic inside the OSAL's `submit`
    /// would abort the process): checked by the test after the case.
    pub model_errors: Vec<String>,
    /// The 4x target's size in pixels, when it is not `SIZE` x `SIZE`: the
    /// samples a layer paints and the storage pitch a reload reads.
    pub extent: Option<(u32, u32)>,
    /// When set, every draw into a 4x scratch also writes this into the
    /// scratch's padding (the samples past the target's `2w` x `2h`): what
    /// the padding of a real scratch may hold, which no resolve may carry
    /// into the target.
    pub pad_garbage: Option<[u8; 4]>,
    /// The test resolves an XRGB8888 surface: the RS format may be X8R8G8B8
    /// as well (the average is the same, byte by byte).
    pub xrgb_resolves: bool,
    /// When set, every allocation of exactly this many bytes is refused (no
    /// memory), and counted in `refused`: a resolve's temporary, which is
    /// the one allocation a blit out of a 4x renderbuffer makes on the GPU's
    /// heap.
    pub refuse_bytes: Option<usize>,
    pub refused: usize,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

pub fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        if p.refuse_bytes == Some(size) {
            p.refused += 1;
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = match p.free.iter().rposition(|&(h, _, s)| h == heap_base && s == size) {
            Some(i) => p.free.remove(i).1,
            None => {
                let at = p.bump.entry(heap_base).or_insert(0);
                let gpu = heap_base + 0x1000 + *at;
                *at += (size as u64).div_ceil(4096) * 4096;
                gpu
            }
        };
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        p.sizes.insert(gpu, (heap_base, size));
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| {
            /* leaked, not dropped: the back end may still hold a CPU view */
            if let Some(a) = p.allocs.remove(&m.gpu) {
                core::mem::forget(a);
            }
            if let Some((heap, size)) = p.sizes.remove(&m.gpu) {
                p.free.push((heap, m.gpu, size));
            }
        });
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
pub fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    walk(words, |reg, v| out.push((reg, v)), || ());
    out
}

/// Walk a stream: `state` for every register write, `draw` for every
/// DRAW_INSTANCED, in order.
pub fn walk(words: &[u32], mut state: impl FnMut(u32, u32), mut draw: impl FnMut()) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    state(base + 4 * k as u32, *v);
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => {
                draw();
                4
            }
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
}

/// The bytes `[gpu, gpu + len)` of the allocation holding them.
pub fn bytes(p: &mut Platform, gpu: u64, len: usize) -> &mut [u8] {
    let (&base, a) = p.allocs.range_mut(..=gpu).next_back().expect("an address in no allocation");
    // SAFETY: the allocation's own bytes.
    let all = unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) };
    let off = (gpu - base) as usize;
    &mut all[off..off + len]
}

/// `RT_CONFIG_SUPER_TILED` and `RT_CONFIG_SUPER_TILED_NEW` of a target past the
/// first (Mesa 26.2.1 src/etnaviv/hw/state_3d.xml.h:147-149; etnaviv_state.c
/// sets both for a super-tiled target on this part). Target 0 has the same
/// two in `PE_COLOR_FORMAT`.
pub const RT_SUPER_TILED: u32 = 0x1000_0000;
pub const RT_SUPER_TILED_NEW: u32 = 0x0400_0000;

/// One enabled colour target of a draw, as the registers describe it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub addr: u64,
    /// Bytes of one padded row of samples.
    pub stride: u32,
    pub layout: Layout,
    /// `GC_PE_FORMAT_*`.
    pub format: u32,
    /// The colour mask, R in bit 0.
    pub mask: u32,
}

/// The colour targets a draw under the registers `m` has, target 0 first.
/// Panics on words no driver should write.
pub fn colour_targets(m: &BTreeMap<u32, u32>) -> Vec<Target> {
    let r = |reg: u32| m.get(&reg).copied().unwrap_or(0);
    /* the config words say super-tiled or not; PE_LOGIC_OP's SINGLE_BUFFER, one
     * value for the draw, tells linear (1) from tiled (2, or 3 with a target
     * of 16 bits a pixel or fewer) */
    let layout = |rt: u32, tiled: bool, new: bool| {
        assert_eq!(tiled, new, "target {rt}: SUPER_TILED and SUPER_TILED_NEW go together");
        match (tiled, (r(GC_PE_LOGIC_OP) >> 8) & 3) {
            (true, _) => Layout::SuperTiled,
            (false, 2 | 3) => Layout::Tiled,
            (false, _) => Layout::Linear,
        }
    };
    let c = r(GC_PE_COLOR_FORMAT);
    let mut out = vec![Target {
        addr: u64::from(r(pe_pipe_color_addr(0))),
        stride: r(GC_PE_COLOR_STRIDE),
        layout: layout(0, c & GC_PE_COLOR_FORMAT_SUPER_TILED != 0, c & GC_PE_COLOR_FORMAT_SUPER_TILED_NEW != 0),
        format: if c & GC_PE_COLOR_FORMAT_FORMAT_MASK != 0 { (c >> 24) & 0x7f } else { c & 0xf },
        mask: (c >> 8) & 0xf,
    }];
    for rt in 1..=(r(GC_PS_CONTROL) >> 8) & 7 {
        let must = |reg: u32| *m.get(&reg).unwrap_or_else(|| panic!("target {rt}: register {reg:#x} was not written"));
        let c = must(pe_rt_config_8(rt));
        out.push(Target {
            addr: u64::from(must(pe_rt_addr_8_pipe(rt, 0))),
            stride: c & 0xffff,
            layout: layout(rt, c & RT_SUPER_TILED != 0, c & RT_SUPER_TILED_NEW != 0),
            format: (c >> 20) & 0x3f,
            mask: (must(pe_halti5_rt_colormask(rt)) >> 4) & 0xf,
        });
    }
    out
}

/// Bytes a sample of a `GC_PE_FORMAT_*` takes; only the formats [`texel`] knows.
fn bytes_per_sample(format: u32) -> u32 {
    match format {
        GC_PE_FORMAT_R5G6B5 => 2,
        GC_PE_FORMAT_X8R8G8B8 | GC_PE_FORMAT_A8R8G8B8 | GC_PE_FORMAT_A8B8G8R8I => 4,
        f => panic!("the model has no texel of PE format {f:#x}"),
    }
}

/// The bytes the PE stores for GL R,G,B,A in `format`; the first
/// [`bytes_per_sample`] count.
fn texel(format: u32, [r, g, b, a]: [u8; 4]) -> [u8; 4] {
    match format {
        GC_PE_FORMAT_R5G6B5 => {
            let [lo, hi] = ((u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3)).to_le_bytes();
            [lo, hi, 0, 0]
        }
        GC_PE_FORMAT_A8B8G8R8I => [r, g, b, a],
        _ => [b, g, r, a],
    }
}

/// Write `layer` into target `t` of a draw with `scale` x `scale` samples a
/// pixel, and the test's garbage into the padding of a super-tiled one.
fn draw_target(p: &mut Platform, t: Target, scale: u32, layer: &Layer) {
    let bpp = bytes_per_sample(t.format);
    let n = bpp as usize;
    let (tw, th) = p.extent.unwrap_or((SIZE, SIZE));
    let (nx, ny) = (scale * tw, scale * th);
    /* the storage's row in pixels: whole pixel pairs (gl/context.rs `tex_pitch`) */
    let storage_px = (tw + 1) & !1;
    let garbage = p.pad_garbage.filter(|_| t.layout == Layout::SuperTiled);
    let (gx, gy) = match garbage {
        Some(_) => (t.stride / bpp, layout::aligned_height(t.layout, ny, true)),
        None => (nx, ny),
    };
    for sy in 0..gy {
        for sx in 0..gx {
            let px: [u8; 4] = if sx >= nx || sy >= ny {
                garbage.unwrap()
            } else {
                match layer {
                    Layer::Paint(f) => match f(sx, sy) {
                        Some(rgba) => texel(t.format, rgba),
                        None => continue,
                    },
                    Layer::Broadcast { src } => {
                        let at = *src + u64::from(((sy / scale) * storage_px + sx / scale) * bpp);
                        let mut px = [0; 4];
                        px[..n].copy_from_slice(bytes(p, at, n));
                        px
                    }
                }
            };
            let off = layout::offset(t.layout, sx, sy, bpp, t.stride) as u64;
            bytes(p, t.addr + off, n).copy_from_slice(&px[..n]);
        }
    }
}

/// The GPU model of the module doc, over one submitted stream.
pub fn run_model(words: &[u32], p: &mut Platform) {
    let regs: std::cell::RefCell<BTreeMap<u32, u32>> = Default::default();
    let jobs: std::cell::RefCell<Vec<Job>> = Default::default();
    enum Job {
        Draw(BTreeMap<u32, u32>),
        Rs(BTreeMap<u32, u32>),
    }
    walk(
        words,
        |reg, v| {
            regs.borrow_mut().insert(reg, v);
            if reg == GC_RS_KICKER {
                jobs.borrow_mut().push(Job::Rs(regs.borrow().clone()));
            }
        },
        || jobs.borrow_mut().push(Job::Draw(regs.borrow().clone())),
    );
    let r = |m: &BTreeMap<u32, u32>, reg: u32| m.get(&reg).copied().unwrap_or(0);
    for job in jobs.into_inner() {
        match job {
            Job::Draw(m) => {
                let targets = colour_targets(&m);
                let super_tiled = targets.iter().any(|t| t.layout == Layout::SuperTiled);
                if !super_tiled && !p.single_sampled {
                    continue; /* a single-sampled draw the test did not ask for */
                }
                let scale = match r(&m, GC_GL_MULTI_SAMPLE_CONFIG) & 3 {
                    GC_MSAA_SAMPLES_NONE => 1,
                    GC_MSAA_SAMPLES_4X => 2,
                    s => panic!("MSAA_SAMPLES {s}: neither one sample nor four"),
                };
                if targets[0].layout == Layout::SuperTiled {
                    p.ms_draws.push(targets[0].addr);
                }
                p.target_draws.push(targets.clone());
                for t in &targets {
                    if targets.len() > 1 && t.mask == 0 {
                        continue; /* not written: no layer */
                    }
                    let layer = p.layers.pop_front().expect("a 4x draw the test did not expect");
                    draw_target(p, *t, scale, &layer);
                }
            }
            Job::Rs(m) => {
                let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
                let config = r(&m, GC_RS_CONFIG);
                if config & both != both {
                    continue; /* not a resolve: not modelled */
                }
                assert_ne!(config & GC_RS_SOURCE_TILED, 0, "a resolve reads a supertiled image of samples");
                let format = config & 0x1f;
                assert!(
                    format == GC_RS_FORMAT_A8R8G8B8 || p.xrgb_resolves && format == GC_RS_FORMAT_X8R8G8B8,
                    "RGBA8 and sRGB resolve as A8R8G8B8 (format {format:#x})"
                );
                let src = u64::from(r(&m, rs_pipe_source_addr(0)));
                let dst = u64::from(r(&m, rs_pipe_dest_addr(0)));
                let sstride = (r(&m, GC_RS_SOURCE_STRIDE) & !(0x8000_0000 | 0x0800_0000)) >> 2;
                let dstride = r(&m, GC_RS_DEST_STRIDE);
                let win = r(&m, GC_RS_WINDOW_SIZE);
                let (w, h) = (win & 0xffff, win >> 16);
                p.resolves.push((src, dst));
                for y in 0..h / 2 {
                    for x in 0..w / 2 {
                        let mut sum = [0u32; 4];
                        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let off = layout::offset(Layout::SuperTiled, 2 * x + i, 2 * y + j, 4, sstride) as u64;
                            for (s, b) in sum.iter_mut().zip(bytes(p, src + off, 4).iter()) {
                                *s += u32::from(*b);
                            }
                        }
                        let px = sum.map(|s| ((s + 2) / 4) as u8);
                        /* a 4x4 TILED destination: the stride is written
                         * times four (etnaviv_rs.c:76-78) */
                        let to = if config & GC_RS_DEST_TILED != 0 {
                            layout::offset(Layout::Tiled, x, y, 4, dstride >> 2) as u64
                        } else {
                            u64::from(y * dstride + x * 4)
                        };
                        bytes(p, dst + to, 4).copy_from_slice(&px);
                    }
                }
            }
        }
    }
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else { return -22 };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_model(&words, p))) {
            let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
            p.model_errors.push(why.unwrap_or_else(|| "the GPU model failed".into()));
        }
        p.kicks.push(words);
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

/* ---- the recorders: what the GL core hands the back end -------------------- */

/// One draw as the back end got it.
#[derive(Clone, Debug)]
pub struct Seen {
    /// An application draw (vertices), not a clear alone.
    pub draws: bool,
    /// `GlesDraw::samples`.
    pub samples: u8,
    /// `targets[..num_targets]`: (gpu, format).
    pub targets: Vec<(u64, u8)>,
    /// `GlesDraw::target_w`, `target_h`.
    pub size: (u32, u32),
    /// `GlesDraw::target_id`, `target_gen`.
    pub ident: (u32, u32),
    /// `GlesDraw::depth_id`, `depth_gen`, `stencil_id`, `stencil_gen`.
    pub ds: (u32, u32, u32, u32),
    /// `GlesDraw::ds_w`, `ds_h`: the depth/stencil plane's own size.
    pub ds_size: (u32, u32),
    /// `GlesDraw::target_ids[..num_targets]`.
    pub ident_all: Vec<u32>,
    /// `GlesDraw::sample_mask`.
    pub mask: u8,
    /// `GlesDraw::alpha_to_coverage`.
    pub a2c: bool,
    /// `GlesDraw::target_tiled` bit 0: the target is in the back end's own
    /// (TILED) layout, not in linear rows.
    pub tiled: bool,
    /// `GlesDraw::target_pitch`: the target's row in pixels, 0 for the packed
    /// one (whole pixel pairs).
    pub pitch: u32,
}

/// The draws the back end got, in order.
pub static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// The ids `attachment_gone` was called with.
pub static GONE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

unsafe extern "C" fn rec_draw(d: *const GlesDraw) -> i32 {
    let g = &*d;
    let n = (g.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    SEEN.lock().unwrap().push(Seen {
        draws: g.index_count != 0,
        samples: g.samples,
        targets: g.targets[..n].iter().map(|t| (t.gpu, t.format)).collect(),
        size: (g.target_w, g.target_h),
        ident: (g.target_id, g.target_gen),
        ds: (g.depth_id, g.depth_gen, g.stencil_id, g.stencil_gen),
        ds_size: (g.ds_w, g.ds_h),
        ident_all: g.target_ids[..n].to_vec(),
        mask: g.sample_mask,
        a2c: g.alpha_to_coverage,
        tiled: g.target_tiled & 1 != 0,
        pitch: g.target_pitch,
    });
    gc_draw(d)
}

unsafe extern "C" fn rec_gone(id: u32) {
    GONE.lock().unwrap().push(id);
    gc_attachment_gone(id)
}

/// The Vivante table with the two recorders in; built once, from the real
/// table, so a field added to `YakoglBackend` needs no change here.
fn table() -> &'static YakoglBackend {
    static T: OnceLock<usize> = OnceLock::new();
    let p = *T.get_or_init(|| {
        // SAFETY: a bitwise copy of a static table of plain data (pointers and
        // function pointers); the copy is leaked and never mutated again.
        let mut t = unsafe { core::ptr::read(&yakogl_backend_vivante) };
        t.draw = Some(rec_draw);
        t.attachment_gone = Some(rec_gone);
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    });
    // SAFETY: the leaked table above.
    unsafe { &*(p as *const YakoglBackend) }
}

/// A multiple of 16 wide and of 4 high: the RS can resolve it (`ms_resolvable`).
pub const SIZE: u32 = 16;

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context; the lock serialises the tests.
pub fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    SEEN.lock().unwrap().clear();
    GONE.lock().unwrap().clear();
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = table();
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    let model_errors = with_platform(|p| core::mem::take(&mut p.model_errors));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    HOST_DRAW_TARGETS.store(0, Ordering::Relaxed);
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_mrt4_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
        p.sizes.clear();
        p.free.clear();
        p.layers.clear();
        p.ms_draws.clear();
        p.target_draws.clear();
        p.single_sampled = false;
        p.resolves.clear();
        p.extent = None;
        p.pad_garbage = None;
        p.xrgb_resolves = false;
        p.refuse_bytes = None;
        p.refused = 0;
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(model_errors.is_empty(), "the GPU model: {model_errors:?}");
}

/* ---- what a test queues, and what the model did ---------------------------- */

/// NDC x of the right edge of the quad that half-covers pixel column 8: the
/// edge runs through the middle of the pixel, so two of its four samples (any
/// of the 4x patterns split a pixel evenly on a vertical line) are inside.
pub const HALF_EDGE_X: f32 = 8.5 / SIZE as f32 * 2.0 - 1.0;

/// Queue the layers the next 4x draws write (module doc, the GPU model).
pub fn expect_layers(layers: impl IntoIterator<Item = Layer>) {
    with_platform(|p| p.layers.extend(layers));
}

/// Every sample in `rgba`.
pub fn all(rgba: [u8; 4]) -> Layer {
    Layer::Paint(Box::new(move |_, _| Some(rgba)))
}

/// The samples of the quad `[-1, HALF_EDGE_X]`: sample columns 0..=16, pixel
/// 8's left two samples (the edge at pixel 8.5 puts sample column 16, centre
/// 8.25, inside and column 17, centre 8.75, outside).
pub fn left_half_edge(rgba: [u8; 4]) -> Layer {
    Layer::Paint(Box::new(move |sx, _| (sx <= 16).then_some(rgba)))
}

/// The samples of the quad `[HALF_EDGE_X, 1]`: sample columns 17 and on.
pub fn right_half_edge(rgba: [u8; 4]) -> Layer {
    Layer::Paint(Box::new(move |sx, _| (sx >= 17).then_some(rgba)))
}

pub fn ms_draws() -> usize {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.ms_draws.len())
}

/// The draws into an image of 4x samples since `mark` (the image's address:
/// a 4x renderbuffer's own storage, or a scratch), and whether every queued
/// layer was taken.
pub fn ms_draws_since(mark: usize) -> Vec<u64> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| {
        assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors);
        assert!(p.layers.is_empty(), "{} queued 4x draws were not made", p.layers.len());
        p.ms_draws[mark..].to_vec()
    })
}

/// Finish, and the number of 2x2 resolves the resolve engine made so far.
pub fn resolves() -> usize {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.resolves.len())
}

/// The (source, destination) of the 2x2 resolves since `mark`, after a finish.
pub fn resolves_since(mark: usize) -> Vec<(u64, u64)> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.resolves[mark..].to_vec())
}

/// The allocations that are live now: what a renderbuffer's storage, a
/// resolve's temporary or a kept scratch each count one of.
pub fn live_allocations() -> usize {
    with_platform(|p| p.sizes.len())
}

/// The live allocations of exactly `bytes` bytes: those of a 4x
/// renderbuffer's samples when `bytes` is its layout's size.
pub fn live_allocations_of(bytes: usize) -> usize {
    with_platform(|p| p.sizes.values().filter(|(_, size)| *size == bytes).count())
}

/// Is `gpu` the start of a live allocation?
pub fn allocation_live(gpu: u64) -> bool {
    with_platform(|p| p.sizes.contains_key(&gpu))
}

/// Finish, and the number of streams kicked so far.
pub fn kicked() -> usize {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.kicks.len())
}

/// The register writes of the streams kicked since `mark`, after a finish.
pub fn kicks_since(mark: usize) -> Vec<(u32, u32)> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.kicks[mark..].iter().flat_map(|k| writes(k)).collect())
}

/// Does a write of RS_CONFIG ask for the 2x2 downsample?
pub fn downsamples(w: &[(u32, u32)]) -> bool {
    let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
    w.iter().any(|(r, v)| *r == GC_RS_CONFIG && v & both == both)
}

/// The (source, dest, source stride, dest stride, window) of the RS resolves
/// in the streams kicked since `mark`.
pub fn resolve_words(mark: usize) -> Vec<(u32, u32, u32, u32, u32)> {
    let w = kicks_since(mark);
    let mut cur = BTreeMap::new();
    let mut out = Vec::new();
    for (reg, v) in w {
        cur.insert(reg, v);
        if reg == GC_RS_KICKER && cur.get(&GC_RS_CONFIG).is_some_and(|c| c & GC_RS_DOWNSAMPLE_X != 0) {
            let g = |r: u32| cur.get(&r).copied().unwrap_or(0);
            out.push((
                g(rs_pipe_source_addr(0)),
                g(rs_pipe_dest_addr(0)),
                g(GC_RS_SOURCE_STRIDE),
                g(GC_RS_DEST_STRIDE),
                g(GC_RS_WINDOW_SIZE),
            ));
        }
    }
    out
}
