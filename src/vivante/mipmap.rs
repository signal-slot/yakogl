// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGenerateMipmap on the GPU: the levels of a 2D RGBA8 chain drawn one
//! quad each, into the GL core's own storage.
//!
//! The GL core box-filters a chain on the CPU (gl/texture.rs
//! glGenerateMipmap) unless the backend makes it
//! (`YakoglBackend::generate_mipmap`). Here each level above 0 is one draw
//! into that level -- a linear RGBA8 render target at the level's address
//! and the chain's pitch, the pixel engine's own write -- holding one
//! full-screen quad whose fragment program
//! (tools/shaders/internal/es/mipgen.frag, our compiler's, row
//! `GC_INTERNAL_MIPGEN_PS` of `internal.rs`) samples the level above through
//! a one-level bilinear CLAMP_TO_EDGE sampler at the centre of each texel:
//! the 2x2 box average where the level is half the one above (every level
//! of a power-of-two chain), the bilinear sample between the nearest four on
//! a NPOT chain's odd steps (glmark2's 800x600 terrain: 75 -> 37, 25 -> 12;
//! ES 3.0.6 3.8.9 leaves the filter open). The PowerVR's path
//! (src/pvr/backend.rs `pvr_generate_mipmap`) is the model; the V3D's TFU
//! path was the first.
//!
//! The levels are written where the texture unit walks them from level 0's
//! address (`texture.rs` `build_descriptor`: every level at the chain's one
//! LINEAR_STRIDE, each starting on a 64-byte boundary, the layout the GL
//! core keeps for this backend through `mip_level_align`), so the GL core
//! asks nothing back but a wait ([`gc_return_mipmap_chain`]) before it
//! reads or writes them on the CPU. Each level's draw goes through
//! `super::backend::draw_one`. The frame still open (the one that rendered
//! level 0) is submitted first; the levels then share one stream, one kick
//! for the chain, each level's draw behind the flushes and the front end's
//! stall a kick boundary made (`backend::emit_target_boundary`), so it reads
//! the level before as the GPU wrote it. Nothing is waited for. (One kick a
//! level made glmark2's terrain 52 kicks a frame through the four stream
//! slots: docs/notes/gc-slow-terrain.md, rank 2.)
//!
//! The channel order in memory does not matter to the filter and is kept
//! as it is: the pixel engine writes B,G,R,A (`rt_rgba8888_is_bgra`), and
//! the level above is always bound as B,G,R,A too (`bgra` 1, the
//! A8R8G8B8 descriptor). A texture a draw rendered into holds B,G,R,A
//! texels (`pe_order`) and is sampled right; an uploaded R,G,B,A texture is
//! sampled with red and blue swapped and written back swapped again, which
//! puts every byte where it was read from, since the filter is the same on
//! every channel. One fragment program serves both.
//!
//! Why: glmark2's terrain (800x600, ten levels, five chains a frame) and
//! refract (1600x1200, eleven levels) ask for their chains every frame, and
//! the CPU filter was 8.3 of terrain's 9.0 ms and 10.3 of refract's 12.4 ms
//! of GL-call time a frame on the host, more on the board, whose carve-out
//! is non-cacheable (docs/notes/imx8mp-glmark2-cpu.md, fix item 1).

use core::ffi::c_void;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::backend::{
    gles_texfmt_bytes, GlesAttrib, GlesDraw, GlesDrawTarget, GlesTextureBind, GLES_ATTRIBF_FLOAT32, GLES_CMP_ALWAYS,
    GLES_CULL_NONE, GLES_PRIM_TRI_STRIP, GLES_SURF_RGBA8888, GLES_TEXFMT_A8, GLES_TEXFMT_L8, GLES_TEXFMT_LA8,
    GLES_TEXFMT_R8, GLES_TEXFMT_RG8, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D, GLES_WRAP_CLAMP_TO_EDGE,
};
use crate::gl::context::CAP_MIP_LEVELS;
use crate::util::Global;

use super::backend::{self, g};
use super::internal::{GC_INTERNAL_MIPGEN_PS, GC_INTERNAL_TABLE};
use super::owned::{self, Layout as OwnedLayout};
use super::regs::{texdesc_halign, GC_TEXDESC_LOD_ALIGN, GC_TEXTURE_HALIGN_SIXTEEN};
use super::tex_layout::{self, Chain, Layout, MAX_LEVELS};
use super::tiled_rt::{self, Spec, Track};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};

/// Bytes per RGBA8 texel.
const RGBA8_BYTES: u32 = 4;

/// One level of a chain as the texture unit walks it from level 0's address
/// (`texture.rs` `build_descriptor`): `off` bytes from level 0, on a
/// [`GC_TEXDESC_LOD_ALIGN`] boundary, the GL extent `w` x `h` in rows of
/// the chain's pitch.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct MipLevel {
    pub off: u32,
    pub w: u32,
    pub h: u32,
}

/// The first `levels` levels of the chain of a `w` x `h` RGBA8 2D texture
/// whose rows are `stride` texels apart, as the texture unit walks them and
/// as the GL core lays them out for this backend (gl/texture.rs
/// `chain_layout_npot` with `mip_level_align` 64: level l is max(w >> l, 1)
/// x max(h >> l, 1), `stride` x its height x 4 bytes, starting on a 64-byte
/// boundary after the level before). Returns how many levels were written,
/// and the first byte past the last one. `None` for a size of 0, fewer than
/// two levels, more than `out` holds, a stride narrower than the image, or
/// offsets past u32.
pub(super) fn chain_layout(w: u32, h: u32, stride: u32, levels: u32, out: &mut [MipLevel]) -> Option<(usize, u32)> {
    if w == 0 || h == 0 || stride < w || levels < 2 || levels as usize > out.len() {
        return None;
    }
    let align = GC_TEXDESC_LOD_ALIGN as u32;
    let (mut lw, mut lh) = (w, h);
    let mut off: u32 = 0;
    for l in 0..levels as usize {
        off = off.checked_add(align - 1)? & !(align - 1);
        out[l] = MipLevel { off, w: lw, h: lh };
        off = off.checked_add(stride.checked_mul(lh)?.checked_mul(RGBA8_BYTES)?)?;
        lw = if lw > 1 { lw / 2 } else { 1 };
        lh = if lh > 1 { lh / 2 } else { 1 };
    }
    Some((levels as usize, off))
}

/// The quad's four corners in clip space (x, y, z, w), a triangle strip
/// over the whole target, as the clear quad's ([`backend`] `emit_clear`).
static QUAD: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// [`record_level`]'s draw: all-zero is a valid `GlesDraw` (integers,
/// floats, bools, null pointers). A static rather than a stack frame, as
/// the PowerVR keeps its (`MIP_DRAW`): [`backend::draw_one`] mutates the
/// backend while it reads the draw, and `GlesDraw` is large.
static MIP_DRAW: Global<GlesDraw> = Global::zeroed();

/// The fragment program's uniform block, `u_scale` = 1 / the level's size:
/// read by `draw_one` through `fs_uniform_cpu` while the draw records.
static MIP_SCALE: Global<[f32; 2]> = Global::zeroed();

/// The GPU mipmap quad's fragment program (internal/es/mipgen.frag): one
/// texture, the two-float block `u_scale`, the colour from gl_FragCoord.
pub(super) fn mipgen_ps() -> &'static crate::shaderc::ShcShader {
    &GC_INTERNAL_TABLE[GC_INTERNAL_MIPGEN_PS].shader
}

/// One level a [`record_level`] draw writes or samples: its GPU address, row
/// pitch in texels, GL extent and the bytes it spans.
#[derive(Clone, Copy)]
struct LevelSurf {
    gpu: u64,
    stride: u32,
    w: u32,
    h: u32,
    bytes: u32,
}

impl LevelSurf {
    /// Level `l` of the linear chain at `base`, rows `stride` texels apart.
    fn linear(base: u64, stride: u32, l: &MipLevel) -> LevelSurf {
        LevelSurf {
            gpu: base.wrapping_add(u64::from(l.off)),
            stride,
            w: l.w,
            h: l.h,
            bytes: stride.wrapping_mul(l.h).wrapping_mul(RGBA8_BYTES),
        }
    }
}

/// The draw of level `dst` from level `src`: a RGBA8888 target at the
/// level's address and pitch (the pixel engine's B,G,R,A write; linear, or
/// a level of a tiled chain, which `backend::trt_takes` renders tiled), one
/// quad over the level's extent, no depth or stencil, no blend, every
/// channel, the quad vertex program and [`mipgen_ps`] with `src` bound as a
/// one-level linear-filtered CLAMP_TO_EDGE B,G,R,A texture (a tiled level is
/// sampled with its chain's words, [`tiled_sample`]) and 1 / the level's
/// size as the block. Through [`backend::draw_one`], into the chain's stream
/// ([`chain_gpu`]). 0, or the draw's error.
fn record_level(src: &LevelSurf, dst: &LevelSurf) -> i32 {
    let g = g();
    // SAFETY: single-threaded by contract; `d` and the block are read by
    // draw_one alone until it returns, and nothing else refers to the
    // statics meanwhile.
    let (d, scale) = unsafe { (MIP_DRAW.get(), MIP_SCALE.get()) };
    *scale = [1.0 / dst.w as f32, 1.0 / dst.h as f32];
    let vs = backend::clear_vs();

    *d = GlesDraw::ZERO;
    d.target_gpu = dst.gpu;
    d.target_w = dst.w;
    d.target_h = dst.h;
    d.target_format = GLES_SURF_RGBA8888;
    d.target_alpha_bits = 8; /* the sampled alpha, as the CPU filter averages it */
    /* the chain's one pitch, wider than the level (`draw_pitch`) */
    d.target_pitch = dst.stride;
    d.targets[0] = GlesDrawTarget { gpu: d.target_gpu, w: dst.w, h: dst.h, format: GLES_SURF_RGBA8888, out_shift: 0 };
    d.num_targets = 1;
    d.samples = 1;
    d.prim = GLES_PRIM_TRI_STRIP;
    d.index_count = 4;
    d.instance_count = 1;
    d.vs = vs;
    d.fs = mipgen_ps();
    d.vs_usc_gpu = g.clear_vs_code.gpu;
    d.fs_usc_gpu = g.mipgen_ps_code.gpu;
    /* the quad as a client array: `draw_one` copies it into the frame arena
     * with the draw, as it does the GL core's staged arrays */
    d.attribs[0] = GlesAttrib {
        vi_reg: vs.viv.in_[0].reg,
        components: 4,
        format: GLES_ATTRIBF_FLOAT32,
        normalized: 0,
        stride: 16,
        offset: 0,
        buffer_gpu: 0,
        cpu: QUAD.as_ptr() as *const c_void,
        cpu_bytes: core::mem::size_of_val(&QUAD) as u32,
        per_instance: 0,
        divisor: 0,
        buffer_bytes: 0,
    };
    d.num_attribs = 1;
    d.fs_uniform_cpu = scale.as_ptr() as *const c_void;
    d.fs_uniform_dwords = 2;
    d.textures[0] = GlesTextureBind {
        unit: 0,
        format: GLES_TEXFMT_RGBA8,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: src.gpu,
        width: src.w,
        height: src.h,
        stride_texels: src.stride,
        bytes: src.bytes,
        linear_filter: 1,
        min_linear: 1,
        mip_filter: 0,
        mip_levels: 1,
        wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
        wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
        /* B,G,R,A, whatever the storage holds: see the module's note */
        bgra: 1,
        ..GlesTextureBind::ZERO
    };
    d.num_textures = 1;
    d.viewport = [0, 0, dst.w as i32, dst.h as i32];
    d.depth_range = [0.0, 1.0];
    d.depth_func = GLES_CMP_ALWAYS;
    d.cull = GLES_CULL_NONE;
    d.color_mask = 0xf;
    d.color_write = true;
    d.line_width = 1.0;
    // SAFETY: `d` is a live draw for the length of the call; its client
    // array and uniform block are statics.
    unsafe { backend::draw_one(d) }
}

/// Chains made lately: the storage's base and the kick that drew its last
/// level, for [`chain_kick_pending`]. A ring of the newest; a texture whose
/// entry was pushed out has had this many chains made after it, so its
/// kicks are long complete.
const RECENT_CHAINS: usize = 8;
static RECENT: Global<[(u64, u32); RECENT_CHAINS]> = Global::zeroed();

fn note_chain(base: u64, kick: u32) {
    // SAFETY: single-threaded by contract; no caller holds RECENT.
    let r = unsafe { RECENT.get() };
    if let Some(e) = r.iter_mut().find(|e| e.0 == base) {
        e.1 = kick;
        return;
    }
    r.rotate_right(1);
    r[0] = (base, kick);
}

/// Is a kick that draws a level of the chain at `base` still to complete?
/// The GL core's stamps do not know the chain's kicks (nothing it stamps
/// moved), so a CPU reader of the storage inside this backend (the tiled
/// copies, `tiled_copy.rs` `refresh`) asks here before it reads.
pub(super) fn chain_kick_pending(base: u64, kick_pending: &impl Fn(u32) -> bool) -> bool {
    // SAFETY: as above.
    let r = unsafe { RECENT.get() };
    r.iter().any(|e| e.0 == base && e.1 != 0 && kick_pending(e.1))
}

/// Forget every chain ([`backend::gc_shutdown`]), and free every tiled one.
pub(super) fn reset() {
    // SAFETY: as above.
    unsafe { *RECENT.get() = [(0, 0); RECENT_CHAINS] };
    for i in 0..TILED_CHAINS {
        tiled_drop(i);
    }
}

/* ---- tiled chains (W11, `gc_tiled_chain`) --------------------------------- */
//
// docs/notes/gc-tiled-wire.md W11: a texture whose level 0 a tiled shadow
// renders (`tiled_rt.rs`, W4) keeps its GPU-made chain TILED, laid out by
// `tex_layout::tiled_chain` (16x4 padding, HALIGN SIXTEEN, each level on 64
// bytes) in memory of its own, and its level 0 *is* the storage's shadow from
// then on (`tiled_chain_shadow`). While the entry exists the chain holds the
// texture's newest texels, every level, and the linear storage is stale:
//
// - the shadow's span ends with no RS copy back (`chain_backed`: `frame_submit`
//   and `tiled_rt_enter`), and a draw into the storage that opens without a
//   whole clear needs no tile-in;
// - the levels are drawn tiled (`record_level` into `LevelSurf`s of the chain,
//   rendered tiled through `backend::trt_takes`), each sampling the one
//   before tiled;
// - a draw that samples the texture whole reads the chain ([`tiled_sample`]);
// - anything else that reads or writes the storage -- a draw that binds it
//   otherwise, a vertex-stage binding, a draw into it that is not the shadow's,
//   a CPU reader or writer (`gc_storage_current`, `gc_return_mipmap_chain`) --
//   makes it current first: every kick waited for, every level untiled on the
//   CPU through `layout::offset` (`Chain::untile_level`), and the entry freed
//   ([`tiled_to_linear`]). The next chain made of it starts over.
//
// An entry is made only at a glGenerateMipmap whose texture's shadow the open
// stream tracks: its level 0 is copied back to the storage as before and the
// RS tiles it into the chain's level 0 (one copy back and one tile-in, once).
// With the knob off no entry exists and every function here answers "none".

/// Tiled chains kept at once.
const TILED_CHAINS: usize = 4;
/// Where a chain starts: a page, as a shadow does (`tiled_rt.rs`).
const TILED_BASE_ALIGN: u64 = 4096;

struct TiledChain {
    /// The linear storage's GPU address and CPU view.
    base: u64,
    cpu: usize,
    /// Level 0's size and the storage's pitch in texels.
    w: u32,
    h: u32,
    stride: u32,
    /// The linear chain's levels (`chain_layout`) and its end.
    lin: [MipLevel; MAX_LEVELS],
    lin_end: u32,
    /// The tiled chain: offsets from `gpu`, level 0 at `gpu`.
    chain: Chain,
    gpu: u64,
    mem: OsalGpuMem,
}

impl TiledChain {
    /// Level `l` of the tiled chain, for [`record_level`].
    fn surf(&self, l: usize) -> LevelSurf {
        let c = &self.chain.level[l];
        LevelSurf {
            gpu: self.gpu + c.offset,
            stride: c.stride / RGBA8_BYTES,
            w: c.width,
            h: c.height,
            bytes: c.bytes as u32,
        }
    }

    /// Does `t` sample this texture whole, as the GL core binds it: then
    /// [`tiled_sample`] reads the chain for it.
    fn samples_whole(&self, t: &GlesTextureBind) -> bool {
        t.base_gpu == self.base
            && t.type_ == GLES_TEXTYPE_2D
            && t.format == GLES_TEXFMT_RGBA8
            && t.layers <= 1
            && t.base_level == 0
            && t.depth_id == 0
            && t.incomplete == 0
            && (t.width, t.height, t.stride_texels) == (self.w, self.h, self.stride)
            && u32::from(t.mip_levels) <= self.chain.levels
    }

    /// Does `t`'s storage overlap the linear chain?
    fn overlaps(&self, t: &GlesTextureBind) -> bool {
        t.base_gpu != 0
            && t.base_gpu < self.base + u64::from(self.lin_end)
            && self.base < t.base_gpu.saturating_add(u64::from(t.bytes.max(1)))
    }

    /// Is `gpu` inside the linear chain?
    fn holds(&self, gpu: u64) -> bool {
        gpu != 0 && gpu >= self.base && gpu < self.base + u64::from(self.lin_end)
    }
}

static TILED: Global<[Option<TiledChain>; TILED_CHAINS]> = Global::new([const { None }; TILED_CHAINS]);

fn tiled() -> &'static mut [Option<TiledChain>; TILED_CHAINS] {
    // SAFETY: single-threaded by contract; each caller takes it for one step
    // and holds no reference across a call that takes it again.
    unsafe { TILED.get() }
}

/// Free entry `i`, nothing untiled.
fn tiled_drop(i: usize) {
    if let Some(mut e) = tiled()[i].take() {
        osal::gpu_free(&mut e.mem);
    }
}

/// The entry of `t`'s chain for [`chain_gpu`], and the spec of the shadow
/// its level 0 comes from when it is new; `None`: the linear chain as before.
/// An entry that no longer fits the chain asked for (another size or level
/// count, or the knob off since) is made current and dropped first.
fn tiled_plan(t: &GlesTextureBind, levels: u32, lin_end: u32) -> Option<(usize, Option<Spec>)> {
    let on = backend::tiled_chain_on();
    if let Some(i) = tiled().iter().position(|e| e.as_ref().is_some_and(|e| e.base == t.base_gpu)) {
        let fits = tiled()[i]
            .as_ref()
            .is_some_and(|e| (e.w, e.h, e.stride, e.chain.levels) == (t.width, t.height, t.stride_texels, levels));
        if on && fits {
            return Some((i, None));
        }
        tiled_to_linear(i);
    }
    if !on
        || !t.width.is_multiple_of(16)
        || !t.height.is_multiple_of(4)
        || levels as usize > MAX_LEVELS
        || t.cpu.is_null()
    {
        return None;
    }
    /* level 0 is rendered by a tiled shadow in the open stream */
    let spec = Spec { gpu: t.base_gpu, w: t.width, h: t.height, pitch: t.stride_texels * RGBA8_BYTES };
    let trt = backend::tiled_rt_track();
    if trt.phase == tiled_rt::Phase::None || trt.spec != spec {
        return None;
    }
    let chain = tex_layout::tiled_chain(&tex_layout::Input {
        width: t.width,
        height: t.height,
        levels,
        bpp: RGBA8_BYTES,
        layout: Layout::Tiled,
        ts: tex_layout::Ts::None,
        rs_align: true,
        stride_texels: 0,
        base: 0,
    })
    .ok()?;
    /* level 0 is a shadow's size, which the RS tiles in */
    if chain.level[0].stride != tiled_rt::stride(t.width)
        || chain.level[0].bytes != u64::from(spec.pitch) * u64::from(t.height)
    {
        return None;
    }
    let mut lin = [MipLevel::default(); MAX_LEVELS];
    chain_layout(t.width, t.height, t.stride_texels, levels, &mut lin)?;
    let slot = tiled().iter().position(Option::is_none)?;
    let mut mem = OsalGpuMem::ZERO;
    let bytes = chain.words.size as usize + TILED_BASE_ALIGN as usize - 1;
    if osal::gpu_alloc(backend::heap_data(), bytes, OSAL_MEM_DATA, &mut mem) != 0 || mem.cpu.is_null() {
        if !mem.impl_.is_null() {
            osal::gpu_free(&mut mem);
        }
        glog_once!("yakogl/vivante: no GPU memory for a {}-byte tiled mip chain", chain.words.size);
        return None;
    }
    let gpu = mem.gpu + (mem.gpu.wrapping_neg() & (TILED_BASE_ALIGN - 1));
    if gpu + chain.words.size > u64::from(u32::MAX) + 1 {
        osal::gpu_free(&mut mem);
        return None;
    }
    tiled()[slot] = Some(TiledChain {
        base: t.base_gpu,
        cpu: t.cpu as usize,
        w: t.width,
        h: t.height,
        stride: t.stride_texels,
        lin,
        lin_end,
        chain,
        gpu,
        mem,
    });
    Some((slot, Some(spec)))
}

/// Make entry `i`'s storage current and drop it: every kick waited for, then
/// every level untiled on the CPU through `layout::offset` into the linear
/// chain, the bytes counted as the CPU's over the carve-out.
fn tiled_to_linear(i: usize) {
    if tiled()[i].is_none() {
        return;
    }
    /* the submit inside finds the shadow chain-backed: no copy back */
    if backend::gc_finish() != 0 {
        glog_once!(
            "yakogl/vivante: the kicks that drew a tiled mip chain did not complete: the CPU untiles what they left"
        );
    }
    let Some(e) = tiled()[i].take() else { return };
    let mut moved = 0u64;
    let row = e.stride * RGBA8_BYTES;
    // SAFETY: `mem` is live until freed below and spans the chain's `size`
    // bytes from `gpu` (allocated so); the storage's CPU view spans the
    // linear chain, `lin_end` bytes (the GL core's storage for these levels,
    // `chain_layout`), and nothing else touches either meanwhile.
    unsafe {
        let chain_cpu = (e.mem.cpu as *const u8).add((e.gpu - e.mem.gpu) as usize);
        let chain = core::slice::from_raw_parts(chain_cpu, e.chain.words.size as usize);
        let lin = core::slice::from_raw_parts_mut(e.cpu as *mut u8, e.lin_end as usize);
        for l in 0..e.chain.levels {
            let m = &e.lin[l as usize];
            let start = m.off as usize;
            let len = (row * (m.h - 1) + m.w * RGBA8_BYTES) as usize;
            e.chain.untile_level(l, chain, &mut lin[start..start + len], row);
            moved += u64::from(m.w) * u64::from(m.h) * u64::from(RGBA8_BYTES);
        }
    }
    FALLBACK.carveout_cpu_bytes.fetch_add(moved * 2, Ordering::Relaxed);
    let mut mem = e.mem;
    osal::gpu_free(&mut mem);
}

/// The storage at `base` has a tiled chain: made current and dropped
/// ([`tiled_to_linear`]); true when there was one. For the GL core's CPU
/// readers and writers (`storage.rs` `gc_storage_current`,
/// [`gc_return_mipmap_chain`]).
pub(super) fn tiled_to_linear_of(base: u64) -> bool {
    match tiled().iter().position(|e| e.as_ref().is_some_and(|e| e.base == base)) {
        Some(i) => {
            tiled_to_linear(i);
            true
        }
        None => false,
    }
}

/// The GL core drops the storage `[base, base + bytes)`: a tiled chain of
/// it goes, nothing untiled.
pub(super) fn tiled_released(base: u64, bytes: u64) {
    for i in 0..TILED_CHAINS {
        if tiled()[i].as_ref().is_some_and(|e| e.base >= base && e.base < base.wrapping_add(bytes)) {
            tiled_drop(i);
        }
    }
}

/// The shadow of `spec` when it is level 0 of its storage's tiled chain.
pub(super) fn tiled_chain_shadow(spec: &Spec) -> Option<u64> {
    tiled()
        .iter()
        .flatten()
        .find(|e| e.base == spec.gpu && (e.w, e.h, e.stride * RGBA8_BYTES) == (spec.w, spec.h, spec.pitch))
        .map(|e| e.gpu)
}

/// Is the shadow `t` tracks level 0 of a tiled chain (no copy back, no tile-in)?
pub(super) fn chain_backed(t: &Track) -> bool {
    t.shadow != 0 && tiled().iter().flatten().any(|e| e.base == t.spec.gpu && e.gpu == t.shadow)
}

/// Is `target` a level above 0 of a tiled chain (a [`record_level`] draw)?
pub(super) fn tiled_level_target(target: u64) -> bool {
    owned_level_target(target)
        || tiled()
            .iter()
            .flatten()
            .any(|e| (1..e.chain.levels).any(|l| e.gpu + e.chain.level[l as usize].offset == target))
}

/// The descriptor words [`tiled_sample`] gives: CONFIG1's HALIGN bits, the
/// LINEAR_STRIDE and SLICE words, the levels and each level's address.
#[derive(Clone, Copy, Debug)]
pub(super) struct TiledWords {
    pub config1_halign: u32,
    pub linear_stride: u32,
    pub slice: u32,
    pub levels: u32,
    pub lod: [u64; MAX_LEVELS],
}

/// The words that read binding `t` from a tiled chain: the texture sampled
/// whole (its chain's `tex_layout::tiled_chain` words, as many levels as it
/// binds), or one level of a chain (a [`record_level`] draw's source: that
/// level alone, its own pitch). `None`: no chain holds it.
pub(super) fn tiled_sample(t: &GlesTextureBind) -> Option<TiledWords> {
    if let Some(w) = owned_sample(t) {
        return Some(w);
    }
    for e in tiled().iter().flatten() {
        let w = &e.chain.words;
        if e.samples_whole(t) {
            let levels = u32::from(t.mip_levels).clamp(1, e.chain.levels);
            let mut lod = [0u64; MAX_LEVELS];
            for (l, a) in lod.iter_mut().enumerate().take(levels as usize) {
                *a = e.gpu + w.level_offset[l];
            }
            return Some(TiledWords {
                config1_halign: w.config1_halign,
                linear_stride: w.linear_stride,
                slice: w.slice,
                levels,
                lod,
            });
        }
        for l in 0..e.chain.levels as usize {
            let c = &e.chain.level[l];
            if t.base_gpu == e.gpu + c.offset && (t.width, t.height) == (c.width, c.height) && t.mip_levels <= 1 {
                let mut lod = [0u64; MAX_LEVELS];
                lod[0] = t.base_gpu;
                return Some(TiledWords {
                    config1_halign: w.config1_halign,
                    linear_stride: c.stride,
                    slice: c.bytes as u32,
                    levels: 1,
                    lod,
                });
            }
        }
    }
    None
}

/// Before draw `gl` is recorded: a tiled chain it reads or writes other than
/// through [`tiled_sample`]'s words or its level-0 shadow (`shadow`, the one
/// the draw renders into, if any) is made current ([`tiled_to_linear`]).
pub(super) fn tiled_settle(gl: &GlesDraw, shadow: Option<u64>) {
    for i in 0..TILED_CHAINS {
        let Some(e) = tiled()[i].as_ref() else { continue };
        let n = (gl.num_targets as usize).min(gl.targets.len());
        let via_shadow = shadow == Some(e.gpu) && gl.target_gpu == e.base;
        let writes = !via_shadow && (e.holds(gl.target_gpu) || gl.targets[..n].iter().any(|t| e.holds(t.gpu)));
        let fs = &gl.textures[..(gl.num_textures as usize).min(gl.textures.len())];
        let vs = &gl.vs_textures[..(gl.num_vs_textures as usize).min(gl.vs_textures.len())];
        let reads = vs.iter().any(|t| e.overlaps(t)) || fs.iter().any(|t| e.overlaps(t) && !e.samples_whole(t));
        if writes || reads {
            tiled_to_linear(i);
        }
    }
}

/// [`gc_generate_mipmap`]: the chain, or why it is left to the GL core.
fn chain_gpu(t: &GlesTextureBind, levels: u32) -> Result<(), &'static str> {
    if t.format != GLES_TEXFMT_RGBA8 {
        return Err("not an RGBA8 texture");
    }
    if t.type_ != GLES_TEXTYPE_2D || t.layers > 1 {
        return Err("not a 2D texture");
    }
    if g().mipgen_ps_code.impl_.is_null() {
        return Err("no mipmap program");
    }
    let mut lv = [MipLevel::default(); CAP_MIP_LEVELS];
    let (n, end) = chain_layout(t.width, t.height, t.stride_texels, levels, &mut lv)
        .ok_or("a chain layout this backend does not walk")?;
    /* the MMU addresses 32 bits: every level inside them */
    match t.base_gpu.checked_add(u64::from(end)) {
        Some(e) if e <= u64::from(u32::MAX) + 1 => {}
        _ => return Err("an image address past the 32-bit address space"),
    }
    /* the copies the texture unit samples instead of this storage (a
     * texture the vertex stage reads) hold the old levels: none of them is
     * current once the kicks below have run, and the GL core's stamps,
     * which the copies are keyed by, do not move for a GPU-made chain */
    super::tiled_copy::storage_rewritten(t.base_gpu, backend::kick_pending_retired);
    /* The frame still open (the one that rendered level 0, or anything
     * else) is submitted first, as a level's new target did before the
     * chain shared a stream; then every level is recorded into one stream,
     * each behind the flushes a kick boundary makes
     * (`backend::emit_target_boundary`). A level that does not fit the
     * stream starts the next kick (`draw_one`), so a chain is as few kicks
     * as its draws fit. The chain's stream starts with every state group
     * unknown; forgetting them here as well keeps that true.
     *
     * With `gc_chain_open_kick` on (docs/notes/gc-kick-continue.md C5) the
     * chain stays in the open kick instead: nothing is submitted before or
     * after it, and no state group is forgotten (the words are compared
     * anyway; a level's new target still makes its kick boundary). */
    let open_kick = backend::chain_open_kick_on();
    /* W11 (`gc_tiled_chain`): the levels drawn into the texture's tiled
     * chain instead, chosen before the submit below ends the shadow's span
     * ([`tiled_plan`]); with a spec when the chain is new, and its level 0
     * is tiled in from the storage after the shadow's copy back */
    let plan = tiled_plan(t, n as u32, end);
    chain_open(open_kick);
    if let Some((i, Some(spec))) = plan {
        let l0 = tiled()[i].as_ref().map_or(0, |e| e.gpu);
        if backend::tiled_chain_tile_in(&spec, l0) != 0 {
            tiled_drop(i);
            let _ = backend::gc_finish();
            return Err("the tiled chain's level 0 could not be tiled in");
        }
    }
    g().chain_stream = true;
    for l in 1..n {
        let (src, dst) = match plan.and_then(|(i, _)| tiled()[i].as_ref()) {
            Some(e) => (e.surf(l - 1), e.surf(l)),
            None => (
                LevelSurf::linear(t.base_gpu, t.stride_texels, &lv[l - 1]),
                LevelSurf::linear(t.base_gpu, t.stride_texels, &lv[l]),
            ),
        };
        if record_level(&src, &dst) != 0 {
            g().chain_stream = false;
            /* the levels recorded so far may be in flight, and the CPU
             * filter is about to rewrite them: wait them out first (a tiled
             * chain's level 0 is untiled into the storage for it) */
            match plan {
                Some((i, _)) => tiled_to_linear(i),
                None => {
                    let _ = backend::gc_finish();
                }
            }
            return Err("a level's draw was refused");
        }
    }
    g().chain_stream = false;
    chain_close(open_kick, t.base_gpu)
}

/// Before a chain's levels are recorded ([`chain_gpu`], [`gc_owned_chain`]):
/// the frame still open is submitted and every state group forgotten,
/// unless the chain stays in the open kick (`gc_chain_open_kick`).
fn chain_open(open_kick: bool) {
    if !open_kick {
        let _ = backend::gc_flush();
        super::dedup::invalidate();
    }
}

/// After a chain's last level is recorded: the kick that holds it noted for
/// [`gc_return_mipmap_chain`] (the open kick's id with `gc_chain_open_kick`
/// on; else the chain's last kick submitted and its fence), and the chain of
/// the storage at `base` for [`chain_kick_pending`].
fn chain_close(open_kick: bool, base: u64) -> Result<(), &'static str> {
    if open_kick {
        /* the open kick holds the chain's last level; a chain before it,
         * by kick or by fence, is in this kick or an earlier one */
        let g = g();
        g.mip_kick = backend::gc_kick_id();
        g.mip_fence = 0;
        note_chain(base, backend::gc_kick_id());
        return Ok(());
    }
    if backend::gc_flush() != 0 {
        let _ = backend::gc_finish();
        return Err("the chain's last kick did not submit");
    }
    super::dedup::invalidate();
    let g = g();
    g.mip_fence = backend::last_submitted_fence();
    g.mip_kick = 0;
    note_chain(base, backend::gc_kick_id().wrapping_sub(1));
    Ok(())
}

/* ---- owned chains (issue #24) ---------------------------------------------- */
//
// docs/notes/gc-tiled-storage.md section 2 row 7 and section 5 row 4: a
// texture this back end owns (`owned.rs`) is one TILED resource with no
// linear copy, so its chain is drawn in place: level `l` of one layer is
// rendered TILED into the resource at `base + off_l + layer * layer_stride_l`
// with the level's pitch, sampling level `l - 1` of the same layer TILED (one
// level, HALIGN SIXTEEN, its own pitch and layer stride). No tile-in, no
// untile, no `tiled_copy::storage_rewritten` (an owned texture has no tiled
// copy) and no allocation; level 0 is already in the resource.
// `gc_return_mipmap_chain` is then the wait alone (no W11 entry holds the
// storage). The table is known to the draw path only while the chain is
// recorded ([`OWNED`]): `backend::trt_takes` asks [`tiled_level_target`],
// `texture.rs` `build_descriptor` asks [`tiled_sample`].

/// The owned table a chain is being recorded into: base, layout, layer and
/// levels drawn. `None` outside [`gc_owned_chain`].
#[derive(Clone, Copy)]
struct OwnedChain {
    base: u64,
    layout: OwnedLayout,
    layer: u32,
    levels: u32,
}

impl OwnedChain {
    /// Level `l` of the chain's layer, for [`record_level`].
    fn surf(&self, l: usize) -> LevelSurf {
        let lv = &self.layout.level[l];
        LevelSurf {
            gpu: self.base + self.layout.layer_offset(l as u8, self.layer) as u64,
            stride: lv.pitch / RGBA8_BYTES,
            w: lv.width,
            h: lv.height,
            bytes: lv.layer_stride,
        }
    }
}

static OWNED: Global<Option<OwnedChain>> = Global::new(None);

fn owned_chain() -> &'static mut Option<OwnedChain> {
    // SAFETY: single-threaded by contract; each caller takes it for one step.
    unsafe { OWNED.get() }
}

/// Is `target` a level above 0 of the owned chain being recorded?
fn owned_level_target(target: u64) -> bool {
    owned_chain().is_some_and(|c| (1..c.levels as usize).any(|l| c.surf(l).gpu == target))
}

/// The words that read a level of the owned chain being recorded, as a
/// [`record_level`] draw binds it: that level alone, TILED, HALIGN SIXTEEN,
/// its pitch and layer stride.
fn owned_sample(t: &GlesTextureBind) -> Option<TiledWords> {
    let c = owned_chain().as_ref()?;
    (0..c.levels as usize).map(|l| c.surf(l)).find_map(|s| {
        (t.base_gpu == s.gpu && (t.width, t.height) == (s.w, s.h) && t.mip_levels <= 1).then(|| {
            let mut lod = [0u64; MAX_LEVELS];
            lod[0] = s.gpu;
            TiledWords {
                config1_halign: texdesc_halign(GC_TEXTURE_HALIGN_SIXTEEN),
                linear_stride: s.stride * RGBA8_BYTES,
                slice: s.bytes,
                levels: 1,
                lod,
            }
        })
    })
}

/// glGenerateMipmap of one layer of a texture this back end owns: levels 1
/// to `levels - 1` of layer `layer` (0 for a 2D texture, the face of a cube,
/// the layer of a 2D array) drawn on the GPU in place into the TILED
/// resource at GPU address `base` laid out by `layout`
/// ([`owned::owned_layout`], 16x4 padding), whose level 0 holds the texels
/// already. One [`record_level`] draw a level, each rendering level `l`
/// TILED at `base + off_l` (plus the layer) with the level's pitch and
/// sampling level `l - 1` TILED; the kicks as [`chain_gpu`]'s (one stream,
/// submitted before this returns, or left in the open kick with
/// `gc_chain_open_kick` on), so [`gc_return_mipmap_chain`] is the wait. No
/// tile-in, no untile, no allocation. Err with the reason, nothing drawn,
/// for a layout this path does not draw (not RGBA8, the 4x4 padding, a 3D
/// texture, a layer or level count outside it), a base off its alignment or
/// past 32 bits, or a back end not running; Err after a level's draw or the
/// last kick was refused, the kicks recorded so far waited for.
///
/// Called from [`gc_generate_mipmap`] for an owned binding, once a layer
/// ([`chain_owned`]).
pub fn gc_owned_chain(base: u64, layout: &OwnedLayout, layer: u32, levels: u32) -> Result<(), &'static str> {
    if !g().inited {
        return Err("the back end is not running");
    }
    if layout.bpp != RGBA8_BYTES {
        return Err("not an RGBA8 texture");
    }
    if layout.kind == owned::Kind::Tex3D {
        return Err("a 3D texture");
    }
    if layout.pad_x != 16 {
        return Err("not the 16x4 padding the pixel engine renders tiled");
    }
    if levels < 2 || levels > u32::from(layout.levels) {
        return Err("a level count outside the layout");
    }
    if layer >= layout.level[0].layers {
        return Err("a layer outside the layout");
    }
    /* the PE renders a tiled level at `tiled_rt::stride` of its width */
    if (1..levels as usize).any(|l| layout.level[l].pitch != tiled_rt::stride(layout.level[l].width)) {
        return Err("a level pitch the pixel engine does not render tiled");
    }
    if base == 0 || !base.is_multiple_of(u64::from(layout.align)) {
        return Err("a base off the layout's alignment");
    }
    match base.checked_add(u64::from(layout.bytes)) {
        Some(e) if e <= u64::from(u32::MAX) + 1 => {}
        _ => return Err("an image address past the 32-bit address space"),
    }
    if g().mipgen_ps_code.impl_.is_null() {
        return Err("no mipmap program");
    }
    let chain = OwnedChain { base, layout: *layout, layer, levels };
    let open_kick = backend::chain_open_kick_on();
    chain_open(open_kick);
    *owned_chain() = Some(chain);
    g().chain_stream = true;
    for l in 1..levels as usize {
        if record_level(&chain.surf(l - 1), &chain.surf(l)) != 0 {
            g().chain_stream = false;
            *owned_chain() = None;
            /* the levels recorded so far may be in flight */
            let _ = backend::gc_finish();
            return Err("a level's draw was refused");
        }
    }
    g().chain_stream = false;
    *owned_chain() = None;
    chain_close(open_kick, base)
}

/// How [`chain_owned`] made the chain of an owned binding.
enum OwnedMade {
    /// On the GPU, one [`gc_owned_chain`] a layer.
    Gpu,
    /// By [`owned_cpu_chain`], after the GPU refused it for this reason.
    Cpu(&'static str),
}

/// [`gc_generate_mipmap`] of a binding the GL core says is owned
/// (`GlesTextureBind::owned`): its layout is [`owned::bind_layout`]'s, and
/// the chain is drawn in place, one [`gc_owned_chain`] a layer (2D: one; a
/// cube: six faces; an array: each layer), with no tile-in, no
/// `tiled_to_linear`, no `tiled_copy::storage_rewritten` and no allocation.
/// It relies on no `settle_texture`, `stamp_texels` or `target_kick` before
/// the call (the GL core runs none of them): a render of level 0 still in
/// flight is before the chain in kick order, as for the linear chain.
///
/// When the GPU refuses (another format, no mipmap program, a pitch or base
/// it does not render, a level's draw refused) the GL core's CPU filter
/// cannot take over, since it reads the storage as a linear chain
/// (docs/notes/gc-tiled-storage.md section 2 row 8): [`owned_cpu_chain`]
/// filters the levels in the resource itself. Err only when neither can
/// (a 3D texture, a format that filter does not average, no CPU view of
/// the whole resource): the GL core then filters as before, which for an
/// owned texture is wrong, and the log says so.
fn chain_owned(t: &GlesTextureBind, levels: u32) -> Result<OwnedMade, &'static str> {
    let n = u8::try_from(levels).ok().filter(|&n| n >= 2).ok_or("a level count outside the layout")?;
    let layout = owned::bind_layout(t, n).ok_or("an owned binding no owned layout describes")?;
    if layout.kind == owned::Kind::Tex3D {
        return Err("an owned 3D texture (its slices halve: no per-layer chain)");
    }
    let mut refused = None;
    for layer in 0..layout.level[0].layers {
        if let Err(why) = gc_owned_chain(t.base_gpu, &layout, layer, levels) {
            refused = Some(why);
            break;
        }
    }
    let Some(why) = refused else { return Ok(OwnedMade::Gpu) };
    owned_cpu_chain(t, &layout, levels).map(|()| OwnedMade::Cpu(why))
}

/// Formats [`owned_cpu_chain`] averages: one unsigned normalised byte a
/// channel, the GL core's `csize == 1` box (not sRGB, not integer or snorm).
fn owned_box_format(texfmt: u8) -> bool {
    matches!(
        texfmt,
        GLES_TEXFMT_RGBA8 | GLES_TEXFMT_L8 | GLES_TEXFMT_A8 | GLES_TEXFMT_LA8 | GLES_TEXFMT_R8 | GLES_TEXFMT_RG8
    )
}

/// Destination texels [`owned_cpu_chain`] filters at a time: the source
/// rows of a span fit a stack buffer (no heap on the bare-metal build).
const OWNED_SPAN: u32 = 64;

/// The CPU chain of an owned 2D, cube or array texture, in the resource:
/// every kick waited for first (a render of level 0 or a refused GPU
/// chain's levels may still be in flight), then for each layer and level
/// `l`, spans of a row of level `l` filtered from level `l - 1` untiled
/// ([`owned::read_rect`]) with the GL core's 2x2 box (round half up; a side
/// already 1 long is not halved) and tiled back ([`owned::write_rect`]),
/// the whole resource invalidated before and flushed after. The GL core's
/// single-layer NPOT odd step samples bilinearly instead
/// (`mip_step_gpu_sample`); this fallback keeps the box there.
fn owned_cpu_chain(t: &GlesTextureBind, layout: &OwnedLayout, levels: u32) -> Result<(), &'static str> {
    if !owned_box_format(t.format) || layout.bpp > 4 {
        return Err("a format the owned CPU filter does not average");
    }
    if t.cpu.is_null() || t.bytes < layout.bytes {
        return Err("no CPU view of the whole owned resource");
    }
    let _ = backend::gc_finish();
    let bytes = layout.bytes as usize;
    let bpp = layout.bpp as usize;
    // SAFETY: the binding's CPU view holds `t.bytes` (checked above to cover
    // the layout) of the texture's storage, which no kick uses any more
    // (`gc_finish`) and nothing else refers to during the call.
    let storage = unsafe { core::slice::from_raw_parts_mut(t.cpu as *mut u8, bytes) };
    // SAFETY: the storage's CPU view, whole.
    unsafe { osal::cache_invd(storage.as_mut_ptr() as *mut c_void, bytes) };
    let mut src = [0u8; (OWNED_SPAN as usize * 2) * 2 * 4];
    let mut dst = [0u8; OWNED_SPAN as usize * 4];
    for layer in 0..layout.level[0].layers {
        for l in 1..levels as u8 {
            let (s, d) = (layout.level[usize::from(l) - 1], layout.level[usize::from(l)]);
            let (sx, sy) = (if s.width > 1 { 2 } else { 1 }, if s.height > 1 { 2 } else { 1 });
            for y in 0..d.height {
                let mut x0 = 0;
                while x0 < d.width {
                    let n = OWNED_SPAN.min(d.width - x0);
                    let sw = n * sx;
                    let spitch = sw as usize * bpp;
                    owned::read_rect(layout, storage, l - 1, layer, x0 * sx, y * sy, sw, sy, &mut src, spitch);
                    for x in 0..n as usize {
                        for ch in 0..bpp {
                            let mut sum = 0u32;
                            for j in 0..sy as usize {
                                for i in 0..sx as usize {
                                    sum += u32::from(src[j * spitch + (x * sx as usize + i) * bpp + ch]);
                                }
                            }
                            let k = sx * sy;
                            dst[x * bpp + ch] = ((sum + k / 2) / k) as u8;
                        }
                    }
                    owned::write_rect(layout, storage, l, layer, x0, y, n, 1, &dst, n as usize * bpp);
                    x0 += n;
                }
            }
        }
    }
    // SAFETY: as above.
    unsafe { osal::cache_flush(storage.as_mut_ptr() as *mut c_void, bytes) };
    Ok(())
}

/// glGenerateMipmap on the 2D texture `b` describes, whose storage holds a
/// chain of `levels` levels (`YakoglBackend::generate_mipmap`): a 2D RGBA8
/// texture, in either channel order, gets its levels 1.. drawn on the GPU
/// (`chain_gpu`: one kick for the chain, or as few as its draws fit,
/// submitted before this returns; with `gc_chain_open_kick` on, recorded
/// into the open kick and not submitted) and the answer is 1: the GL core
/// filters nothing. 0 -- the GL core's CPU box filter, as before -- for any other
/// texture (another format, a cube or array stack), a chain whose layout
/// this backend does not walk (`chain_layout`), a chain past the 32-bit
/// address space, a level's draw or the last kick refused (the kicks
/// recorded so far are waited for, since the CPU filter rewrites their
/// levels), or a backend that is not running. Logged once with the reason,
/// and counted ([`gc_backend_mip_chains`]). A binding whose storage this
/// back end owns (`GlesTextureBind::owned`) takes [`chain_owned`] instead:
/// the levels drawn in place into the TILED resource, or filtered there by
/// the CPU when the GPU refuses, and 1.
///
/// # Safety
/// `b` is null or points at a binding that outlives the call.
pub unsafe extern "C" fn gc_generate_mipmap(b: *const GlesTextureBind, levels: u32) -> i32 {
    // SAFETY: the caller's contract.
    let Some(t) = (unsafe { b.as_ref() }) else { return 0 };
    if !g().inited {
        return 0;
    }
    if t.owned != 0 {
        return generate_owned(t, levels);
    }
    match chain_gpu(t, levels) {
        Ok(()) => {
            FALLBACK.gpu_mip_chains.fetch_add(1, Ordering::Relaxed);
            let g = g();
            g.mip_chains = g.mip_chains.wrapping_add(1);
            if g.mip_chains == 1 {
                glog!(
                    "yakogl/vivante: the GPU made the {}-level chain of a {}x{} texture: glGenerateMipmap filters nothing",
                    levels,
                    t.width,
                    t.height
                );
            }
            1
        }
        Err(why) => {
            FALLBACK.cpu_mip_calls.fetch_add(1, Ordering::Relaxed);
            FALLBACK.carveout_cpu_bytes.fetch_add(cpu_filter_bytes(t, levels), Ordering::Relaxed);
            let g = g();
            g.mip_chains_refused = g.mip_chains_refused.wrapping_add(1);
            if g.mip_chains_refused == 1 {
                glog!(
                    "yakogl/vivante: the {}-level chain of a {}x{} texture (format {}) is left to the CPU: {}",
                    levels,
                    t.width,
                    t.height,
                    t.format,
                    why
                );
            }
            0
        }
    }
}

/// [`gc_generate_mipmap`] of an owned binding: [`chain_owned`], counted as
/// the linear arm counts. A GPU chain is a made chain; the back end's CPU
/// filter is a refused one and a CPU call, and both answer 1 (the GL core
/// must not filter tiled storage as linear); 0 only when neither ran.
fn generate_owned(t: &GlesTextureBind, levels: u32) -> i32 {
    let g = g();
    match chain_owned(t, levels) {
        Ok(OwnedMade::Gpu) => {
            FALLBACK.gpu_mip_chains.fetch_add(1, Ordering::Relaxed);
            g.mip_chains = g.mip_chains.wrapping_add(1);
            if g.mip_chains == 1 {
                glog!(
                    "yakogl/vivante: the GPU made the {}-level chain of a {}x{} owned texture in place",
                    levels,
                    t.width,
                    t.height
                );
            }
            1
        }
        Ok(OwnedMade::Cpu(why)) => {
            FALLBACK.cpu_mip_calls.fetch_add(1, Ordering::Relaxed);
            FALLBACK.carveout_cpu_bytes.fetch_add(cpu_filter_bytes(t, levels), Ordering::Relaxed);
            g.mip_chains_refused = g.mip_chains_refused.wrapping_add(1);
            if g.mip_chains_refused == 1 {
                glog!(
                    "yakogl/vivante: the {}-level chain of a {}x{} owned texture (format {}) is filtered by the CPU in place: {}",
                    levels,
                    t.width,
                    t.height,
                    t.format,
                    why
                );
            }
            1
        }
        Err(why) => {
            FALLBACK.cpu_mip_calls.fetch_add(1, Ordering::Relaxed);
            FALLBACK.carveout_cpu_bytes.fetch_add(cpu_filter_bytes(t, levels), Ordering::Relaxed);
            g.mip_chains_refused = g.mip_chains_refused.wrapping_add(1);
            glog_once!(
                "yakogl/vivante: the chain of an owned texture is left to the GL core, which filters it as linear: {}",
                why
            );
            0
        }
    }
}

/// The GL core is about to read or write the texels of a texture whose last
/// glGenerateMipmap this backend made (`YakoglBackend::return_mipmap_chain`;
/// the GL core asks before every CPU write of a texture's texels and before
/// a level above 0 is attached): the levels are in the storage already,
/// written by the chain's kicks, so the wait for the last of them is all
/// there is. The fences are ordered, so the newest chain's fence covers
/// every chain before it. With `gc_chain_open_kick` on the chain is known
/// by its kick id instead, and waited for through `kick::wait_kick`, which
/// submits the kick first when it is still the open one; kicks complete in
/// order, so that covers every chain before it too.
///
/// # Safety
/// `b` is null or points at a binding that outlives the call.
pub unsafe extern "C" fn gc_return_mipmap_chain(b: *const GlesTextureBind, _levels: u32) {
    if !g().inited {
        return;
    }
    /* a chain held tiled (W11): every kick waited for, and untiled; an
     * owned texture's chain is in its resource already, so the wait below
     * is all there is (no W11 entry is asked) */
    // SAFETY: the caller's contract.
    if unsafe { b.as_ref() }.is_some_and(|t| t.owned == 0 && tiled_to_linear_of(t.base_gpu)) {
        return;
    }
    let g = g();
    if g.mip_kick != 0 {
        /* `gc_chain_open_kick`: the chain's kick by its id (submitted first
         * when it is still the open one) */
        let kick = g.mip_kick;
        if !backend::kick_pending_retired(kick) {
            return;
        }
        g.waits += 1;
        if super::kick::wait_kick(kick) != 0 {
            glog_once!(
                "yakogl/vivante: the kicks that made a mipmap chain did not complete: the CPU reads what they left"
            );
        }
        return;
    }
    if g.mip_fence <= 0 {
        return;
    }
    let fence = g.mip_fence;
    if backend::completed_fence() >= fence {
        return;
    }
    g.waits += 1;
    if backend::wait_fence(fence) != 0 {
        glog_once!("yakogl/vivante: the kicks that made a mipmap chain did not complete: the CPU reads what they left");
    }
}

/// The GPU mipmap chains made, and asked for but left to the CPU, since the
/// backend started ([`gc_generate_mipmap`]); the PowerVR's
/// `pvr_backend_mip_chains`. For a harness's record.
///
/// # Safety
/// `made` and `refused` must each be null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn gc_backend_mip_chains(made: *mut u32, refused: *mut u32) {
    let g = g();
    // SAFETY: null or valid, per the contract above.
    unsafe {
        if !made.is_null() {
            *made = g.mip_chains;
        }
        if !refused.is_null() {
            *refused = g.mip_chains_refused;
        }
    }
}

/// The back end's fallback and wait counters since boot, behind
/// [`yakogl_gc_fallback_stats`]: never reset, unlike `mip_chains` and
/// `mip_chains_refused`, which [`gc_backend_mip_chains`] reads and
/// `gc_init` clears. Each field is one of `struct yakogl_gc_fallback_stats`'s
/// (driver/samples/zephyr/glmark2/src/gm_gc_fallback.h).
pub(crate) struct FallbackCounters {
    /// glGenerateMipmap chains drawn on the GPU ([`gc_generate_mipmap`] 1).
    pub gpu_mip_chains: AtomicU64,
    /// glGenerateMipmap calls left to the GL core's CPU filter
    /// ([`gc_generate_mipmap`] 0 with the backend running), and those of an
    /// owned texture the back end filtered on the CPU itself
    /// ([`owned_cpu_chain`]).
    pub cpu_mip_calls: AtomicU64,
    /// CPU waits for the GPU outside the swap. Nothing adds to it yet: 0.
    pub gpu_waits: AtomicU64,
    /// Bytes the CPU read or wrote over the carve-out: the CPU mipmap filter
    /// ([`cpu_filter_bytes`]) and the CPU tiled copy (`tiled_copy.rs`
    /// `refresh`) and the CPU depth resolve (ds_cache.rs `resolve_depth`,
    /// the D24S8 bytes it reads, 4 a texel).
    pub carveout_cpu_bytes: AtomicU64,
}

static FALLBACK: FallbackCounters = FallbackCounters {
    gpu_mip_chains: AtomicU64::new(0),
    cpu_mip_calls: AtomicU64::new(0),
    gpu_waits: AtomicU64::new(0),
    carveout_cpu_bytes: AtomicU64::new(0),
};

/// The since-boot counters, for the other CPU fallbacks of this backend to
/// add to (`fetch_add`, `Relaxed`): the tiled copy's bytes today; the waits
/// and the depth resolve's bytes (ds_cache.rs, backend.rs) later.
pub(crate) fn fallback_counters() -> &'static FallbackCounters {
    &FALLBACK
}

/// The bytes the GL core's CPU box filter reads and writes for a chain of
/// `levels` levels of `t` that [`gc_generate_mipmap`] left to it: level
/// l - 1 read and level l written for every l in 1..`levels`, each image's
/// texels (the row padding of the chain's pitch is not touched), every
/// layer.
fn cpu_filter_bytes(t: &GlesTextureBind, levels: u32) -> u64 {
    let texel = u64::from(gles_texfmt_bytes(t.format)) * u64::from(t.layers.max(1));
    let (mut w, mut h) = (u64::from(t.width), u64::from(t.height));
    let mut bytes = 0u64;
    for _ in 1..levels {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        bytes += (w * h + nw * nh) * texel;
        (w, h) = (nw, nh);
    }
    bytes
}

/// `struct yakogl_gc_fallback_stats` (driver/samples/zephyr/glmark2/src/
/// gm_gc_fallback.h), field for field: every count since boot.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct YakoglGcFallbackStats {
    pub gpu_mip_chains: u64,
    pub cpu_mip_calls: u64,
    pub gpu_waits: u64,
    pub carveout_cpu_bytes: u64,
}

/// The GC7000 back end's fallback counters since boot ([`FallbackCounters`]),
/// for glmark2's PERF page 4: the strong definition of the sample's `__weak`
/// one, which answers -ENOTSUP. `gpu_waits` is 0 until it is counted
/// (backend.rs); `carveout_cpu_bytes` includes the depth resolve's reads. 0, or -EINVAL (-22) for a null `out`.
///
/// # Safety
/// `out` must be null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn yakogl_gc_fallback_stats(out: *mut YakoglGcFallbackStats) -> i32 {
    // SAFETY: null or valid, per the contract above.
    let Some(out) = (unsafe { out.as_mut() }) else { return -22 };
    let f = &FALLBACK;
    *out = YakoglGcFallbackStats {
        gpu_mip_chains: f.gpu_mip_chains.load(Ordering::Relaxed),
        cpu_mip_calls: f.cpu_mip_calls.load(Ordering::Relaxed),
        gpu_waits: f.gpu_waits.load(Ordering::Relaxed),
        carveout_cpu_bytes: f.carveout_cpu_bytes.load(Ordering::Relaxed),
    };
    0
}
