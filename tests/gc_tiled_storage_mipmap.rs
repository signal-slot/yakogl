// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): glGenerateMipmap
//! of a texture whose storage the back end owns writes the levels of its one
//! TILED resource in place (`src/vivante/mipmap.rs` `gc_generate_mipmap`,
//! the owned arm; issue #24, docs/notes/gc-tiled-storage.md section 2 row 7
//! and section 5 row 4).
//!
//! The GL core asks the back end for a chain (`YakoglBackend::generate_mipmap`)
//! with the binding `GlesTextureBind::owned` marks; this file hands
//! `gc_generate_mipmap` such a binding of a resource laid out by
//! `owned::owned_layout` and checks
//!
//! - an RGBA8 cube and 2D array: the answer is 1, one draw a level above 0
//!   and a layer, each rendering TILED into that level and layer of the
//!   resource with the layout's pitch and sampling the level before it there
//!   TILED; no RS operation (no tile-in, no untile), and the second chain
//!   (the back end's caches warm) allocates nothing: no copy is made.
//!   `gc_return_mipmap_chain` of the binding then submits nothing, kicks no
//!   RS and allocates nothing (the wait alone); level 0 is as uploaded;
//! - a narrow cube (L8) and an LA8 array, which the GPU chain refuses: the
//!   answer is 0 with no draw, no allocation and no level written. After
//!   glGenerateMipmap of such textures every level of every layer read back
//!   through `read_texels` is the 2x2 box (round half up) of the level before
//!   it, filtered by the GL core;
//! - through the GL core, with GL_TEXTURE_BASE_LEVEL 2 (ES 3.0.6 3.8.10.5): the
//!   back end is not asked, levels 0 to 2 of every layer keep the uploaded
//!   texels and the levels after follow level 2 (2D, cube, 2D array, 3D).
//!
//! The host OSAL renders nothing, so the GPU chain's pixels are the board's
//! to say (x2-deqp-tex, x2-glmark2-terrain).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_mipmap
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, write_texels, GlesTextureBind, TexelRect, GLES_TEXFMT_L8, GLES_TEXFMT_LA8, GLES_TEXFMT_RGBA8,
    GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_CUBE,
};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::mipmap::{gc_backend_mip_chains, gc_generate_mipmap, gc_return_mipmap_chain};
use yakogl::vivante::owned::{self, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

/// One draw of a submitted stream: every register the stream had written
/// when the draw command came, and slot 0's descriptor, copied at submit.
#[derive(Clone)]
struct Draw {
    state: BTreeMap<u32, u32>,
    desc0: Option<Vec<u32>>,
}

/// One submitted stream: its draws and how many times it kicked the RS.
#[derive(Default)]
struct Kick {
    draws: Vec<Draw>,
    rs_kicks: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    alloc_calls: usize,
    fence: i64,
    kicks: Vec<Kick>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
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
        p.alloc_calls += 1;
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

impl Platform {
    /// `n` bytes at GPU address `gpu`, if one live allocation holds them all.
    fn bytes(&self, gpu: u64, n: usize) -> Option<Vec<u8>> {
        let (base, a) = self.allocs.range(..=gpu).next_back()?;
        let off = (gpu - base) as usize;
        if off + n > a.size {
            return None;
        }
        // SAFETY: inside the allocation (checked just above).
        Some(unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec())
    }
}

fn dwords(b: &[u8]) -> Vec<u32> {
    b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
}

/// The draws and RS kicks of one stream: LOAD_STATE writes accumulate, each
/// DRAW_INSTANCED takes a copy and slot 0's descriptor, read now, before the
/// frame arena that holds it is reused; each write of GC_RS_KICKER counts.
fn kick_of(p: &Platform, words: &[u32]) -> Kick {
    let mut state = BTreeMap::new();
    let mut k = Kick::default();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for n in 0..count {
                    if let Some(v) = words.get(i + 1 + n) {
                        let reg = base + 4 * n as u32;
                        if reg == GC_RS_KICKER {
                            k.rs_kicks += 1;
                        }
                        state.insert(reg, *v);
                    }
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                let desc0 = state
                    .get(&nte_descriptor_addr(0))
                    .and_then(|&a| p.bytes(u64::from(a), GC_TEXDESC_BYTES))
                    .map(|b| dwords(&b));
                k.draws.push(Draw { state: state.clone(), desc0 });
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    k
}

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
        let Some(b) = p.bytes(k.stream_gpu, k.stream_bytes as usize) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        let kick = kick_of(p, &dwords(&b));
        p.kicks.push(kick);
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

/// A heap of its own for the owned resources, above the back end's.
const OWNED_HEAP: u64 = 0xc000_0000;

/// A fresh back end and OSAL per case, the owned layouts on.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage */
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
        /* leaked, not freed: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        p.kicks.clear();
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/// One owned texture: its binding as the GL core gives it, and its layout.
struct Tex {
    bind: GlesTextureBind,
    layout: Layout,
    bpp: usize,
}

/// An owned texture of `type_` and `texfmt`, `w x h`, `layers` (an array's),
/// `levels` levels, in a resource of its own, with level 0 of every layer
/// written through `write_texels` (texel bytes from `seed`).
fn owned_tex(type_: u8, texfmt: u8, w: u32, h: u32, layers: u16, levels: u8, seed: u32) -> Tex {
    let layout = owned::layout_of(type_, texfmt, w, h, u32::from(layers), levels).expect("an owned class");
    let mut m = OsalGpuMem::ZERO;
    // SAFETY: a writable descriptor.
    let r = unsafe { p_gpu_alloc(OWNED_HEAP, layout.bytes as usize, 0, &mut m) };
    assert_eq!(r, 0, "the resource's allocation");
    assert_eq!(m.gpu % u64::from(layout.align), 0, "the resource's base is on its alignment");
    let bind = GlesTextureBind {
        format: texfmt,
        type_,
        layers: if type_ == GLES_TEXTYPE_CUBE { 6 } else { layers },
        owned: 1,
        base_gpu: m.gpu,
        cpu: m.cpu as *const c_void,
        width: w,
        height: h,
        bytes: layout.bytes,
        mip_levels: levels,
        ..GlesTextureBind::ZERO
    };
    let bpp = layout.bpp as usize;
    let t = Tex { bind, layout, bpp };
    for layer in 0..t.layout.level[0].layers {
        let texels: Vec<u8> = (0..(w * h) as usize * bpp)
            .map(|i| ((i as u32).wrapping_mul(2654435761).wrapping_add(seed.wrapping_mul(97) + layer * 31) >> 13) as u8)
            .collect();
        let r = TexelRect { level: 0, layer, x: 0, y: 0, w, h, ..Default::default() };
        // SAFETY: `texels` holds the rectangle's rows; the binding's CPU view is the resource.
        unsafe { write_texels(&t.bind, &r, texels.as_ptr(), w * bpp as u32) };
    }
    t
}

impl Tex {
    /// Level `l` of `layer` read back through `read_texels`, rows packed.
    fn read(&self, l: usize, layer: u32) -> Vec<u8> {
        let lv = &self.layout.level[l];
        let mut out = vec![0u8; (lv.width * lv.height) as usize * self.bpp];
        let r = TexelRect { level: l as u8, layer, x: 0, y: 0, w: lv.width, h: lv.height, ..Default::default() };
        // SAFETY: `out` holds the rectangle's rows; the binding's CPU view is the resource.
        unsafe { read_texels(&self.bind, &r, out.as_mut_ptr(), lv.width * self.bpp as u32) };
        out
    }

    fn layers(&self) -> u32 {
        self.layout.level[0].layers
    }

    fn levels(&self) -> u32 {
        u32::from(self.layout.levels)
    }

    /// Level `l` of `layer` in the resource.
    fn level_addr(&self, l: usize, layer: u32) -> u32 {
        (self.bind.base_gpu + self.layout.layer_offset(l as u8, layer) as u64) as u32
    }
}

/// The GL core's 2x2 box of a level (round half up; a side already 1 long
/// is not halved), `bpp` one-byte channels a texel.
#[cfg(not(feature = "report-es2"))]
fn box_down(src: &[u8], w: u32, h: u32, bpp: usize) -> Vec<u8> {
    let (dw, dh) = ((w / 2).max(1), (h / 2).max(1));
    let (sx, sy) = (if w > 1 { 2 } else { 1 }, if h > 1 { 2 } else { 1 });
    let mut out = vec![0u8; (dw * dh) as usize * bpp];
    for y in 0..dh {
        for x in 0..dw {
            for ch in 0..bpp {
                let mut sum = 0u32;
                for j in 0..sy {
                    for i in 0..sx {
                        sum += u32::from(src[(((y * sy + j) * w + x * sx + i) as usize) * bpp + ch]);
                    }
                }
                let n = sx * sy;
                out[((y * dw + x) as usize) * bpp + ch] = ((sum + n / 2) / n) as u8;
            }
        }
    }
    out
}

/// What one call recorded: its answer, its draws, the RS kicks and
/// submits of its streams and the GPU allocations made meanwhile.
struct Recorded {
    answer: i32,
    draws: Vec<Draw>,
    submits: usize,
    rs_kicks: usize,
    allocs: usize,
}

fn recorded(f: impl FnOnce() -> i32) -> Recorded {
    let (k0, a0) = with_platform(|p| (p.kicks.len(), p.alloc_calls));
    let answer = f();
    with_platform(|p| Recorded {
        answer,
        draws: p.kicks[k0..].iter().flat_map(|k| k.draws.iter().cloned()).collect(),
        submits: p.kicks.len() - k0,
        rs_kicks: p.kicks[k0..].iter().map(|k| k.rs_kicks).sum(),
        allocs: p.alloc_calls - a0,
    })
}

fn generate(t: &Tex) -> Recorded {
    // SAFETY: a live binding.
    recorded(|| unsafe { gc_generate_mipmap(&t.bind, t.levels()) })
}

impl Draw {
    fn reg(&self, reg: u32, name: &str) -> u32 {
        *self.state.get(&reg).unwrap_or_else(|| panic!("{name} (0x{reg:x}) was never written"))
    }
    fn desc(&self) -> &[u32] {
        self.desc0.as_deref().expect("slot 0's descriptor is in no allocation")
    }
}

fn word(desc: &[u32], off: u32) -> u32 {
    desc[off as usize / 4]
}

/// The GPU chain of every layer of `t`, in layer order: one draw a level
/// above 0, into level l of the layer TILED with the layout's pitch,
/// sampling level l - 1 of the layer TILED; no RS operation.
fn check_gpu_chain(t: &Tex, r: &Recorded) {
    assert_eq!(r.answer, 1, "the back end made the chain");
    let per_layer = t.levels() as usize - 1;
    assert_eq!(r.draws.len(), per_layer * t.layers() as usize, "one draw a level above 0 and a layer");
    assert_eq!(r.rs_kicks, 0, "no RS tile-in or untile");
    for (i, d) in r.draws.iter().enumerate() {
        let (layer, l) = ((i / per_layer) as u32, i % per_layer + 1);
        let at = format!("level {l} of layer {layer}");
        let dst = t.level_addr(l, layer);
        assert_eq!(d.reg(pe_pipe_color_addr(0), "PE_PIPE_COLOR_ADDR(0)"), dst, "{at}: target");
        assert_eq!(d.reg(pe_pipe_color_addr(1), "PE_PIPE_COLOR_ADDR(1)"), dst, "{at}: target, pipe 1");
        assert_eq!(d.reg(GC_PE_COLOR_STRIDE, "PE_COLOR_STRIDE"), t.layout.level[l].pitch, "{at}: target pitch");
        let logic = d.reg(GC_PE_LOGIC_OP, "PE_LOGIC_OP");
        assert_eq!((logic >> 8) & 3, 2, "{at}: PE_LOGIC_OP 0x{logic:08x} SINGLE_BUFFER of a tiled target");
        let desc = d.desc();
        assert_eq!(word(desc, texdesc_lod_addr(0)), t.level_addr(l - 1, layer), "{at}: source");
        let config0 = word(desc, GC_TEXDESC_CONFIG0);
        assert_eq!((config0 >> 20) & 3, GC_TEX_ADDRESSING_TILED, "{at}: CONFIG0 0x{config0:08x} ADDRESSING");
        let config1 = word(desc, GC_TEXDESC_CONFIG1);
        assert_eq!(config1 & texdesc_halign(7), texdesc_halign(GC_TEXTURE_HALIGN_SIXTEEN), "{at}: CONFIG1 HALIGN");
        assert_eq!(word(desc, GC_TEXDESC_LINEAR_STRIDE), t.layout.level[l - 1].pitch, "{at}: source pitch");
        assert_eq!(word(desc, GC_TEXDESC_SLICE), t.layout.level[l - 1].layer_stride, "{at}: source layer stride");
    }
}

fn mip_chains() -> (u32, u32) {
    let (mut made, mut refused) = (0u32, 0u32);
    // SAFETY: two writable counters.
    unsafe { gc_backend_mip_chains(&mut made, &mut refused) };
    (made, refused)
}

/// An RGBA8 cube's and an RGBA8 2D array's chains are drawn in place, and
/// the hand-back is the wait alone.
#[test]
fn an_owned_rgba8_chain_is_drawn_into_the_resource_with_no_copy() {
    on_gc7000(|| {
        let cube = owned_tex(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA8, 16, 16, 1, 5, 1);
        let array = owned_tex(GLES_TEXTYPE_2D_ARRAY, GLES_TEXFMT_RGBA8, 32, 8, 3, 6, 2);
        for t in [&cube, &array] {
            let level0: Vec<Vec<u8>> = (0..t.layers()).map(|layer| t.read(0, layer)).collect();
            let before = mip_chains();
            let first = generate(t);
            check_gpu_chain(t, &first);
            let again = generate(t);
            check_gpu_chain(t, &again);
            assert_eq!(again.allocs, 0, "no GPU allocation: no copy of the texture is made");
            assert_eq!(mip_chains(), (before.0 + 2, before.1), "counted as GPU chains");
            // SAFETY: a live binding.
            let back = recorded(|| unsafe {
                gc_return_mipmap_chain(&t.bind, t.levels());
                0
            });
            assert_eq!(
                (back.submits, back.rs_kicks, back.allocs),
                (0, 0, 0),
                "return_mipmap_chain is the wait: no stream, no untile, no allocation"
            );
            for (layer, l0) in level0.iter().enumerate() {
                assert_eq!(&t.read(0, layer as u32), l0, "level 0 of layer {layer} is as uploaded");
            }
        }
    });
}

/// A narrow cube and an LA8 array, which the GPU chain does not draw, are left
/// to the GL core: answer 0, nothing recorded and nothing written.
#[test]
fn an_owned_chain_the_gpu_refuses_is_left_to_the_gl_core() {
    on_gc7000(|| {
        let cube = owned_tex(GLES_TEXTYPE_CUBE, GLES_TEXFMT_L8, 8, 8, 1, 4, 3);
        let array = owned_tex(GLES_TEXTYPE_2D_ARRAY, GLES_TEXFMT_LA8, 20, 6, 2, 5, 4);
        for t in [&cube, &array] {
            let all = || (0..t.levels() as usize).flat_map(|l| (0..t.layers()).map(move |k| t.read(l, k)));
            let (before, texels) = (mip_chains(), all().collect::<Vec<_>>());
            let r = generate(t);
            assert_eq!(r.answer, 0, "the GL core filters the chain");
            assert!(r.draws.is_empty() && r.rs_kicks == 0, "no draw and no RS operation");
            assert_eq!(r.allocs, 0, "no GPU allocation");
            assert_eq!(mip_chains(), (before.0, before.1 + 1), "counted as a refused GPU chain");
            assert!(all().eq(texels), "no level is written");
        }
    });
}

/// The current context's texture `name` as [`Tex`]: a binding that spans its
/// `levels` levels.
#[cfg(not(feature = "report-es2"))]
fn gl_tex(name: u32, type_: u8, levels: u8) -> Tex {
    let c = yakogl::gl::context::current().expect("the context");
    let t = &c.objs_ref().textures[name as usize];
    let layout =
        owned::layout_of(type_, t.texfmt, t.width, t.height, u32::from(t.layers), levels).expect("an owned class");
    let bind = GlesTextureBind {
        type_,
        layers: t.layers,
        mip_levels: levels,
        bytes: layout.bytes,
        ..yakogl::gl::draw::texture_bind_2d(t)
    };
    assert_eq!(bind.owned, 1, "the back end owns the storage");
    Tex { bind, layout, bpp: layout.bpp as usize }
}

/// glGenerateMipmap of a narrow cube and narrow arrays: every level reads back
/// through `read_texels` as the box of the level before it.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_narrow_owned_chain_is_filtered_by_the_gl_core() {
    use yakogl::gl::{consts::*, state::*, texture::*, types::*};
    on_gc7000(|| {
        for (target, type_, format, bpp, (w, h, layers), levels) in [
            (GL_TEXTURE_CUBE_MAP, GLES_TEXTYPE_CUBE, GL_LUMINANCE, 1usize, (8, 8, 6), 4),
            (GL_TEXTURE_2D_ARRAY, GLES_TEXTYPE_2D_ARRAY, GL_LUMINANCE_ALPHA, 2, (20, 6, 2), 5),
            (GL_TEXTURE_2D_ARRAY, GLES_TEXTYPE_2D_ARRAY, GL_LUMINANCE, 1, (320, 4, 1), 9),
        ] {
            let image = (w * h) as usize * bpp;
            let texels: Vec<u8> =
                (0..image as u32 * layers).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
            let mut name: GLuint = 0;
            // SAFETY: plain GL calls; `texels` holds every layer's image.
            unsafe {
                glGenTextures(1, &mut name);
                glBindTexture(target, name);
                glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
                let ifmt = format as GLint;
                if target == GL_TEXTURE_CUBE_MAP {
                    for (f, face) in texels.chunks(image).enumerate() {
                        let face_target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f as GLenum;
                        glTexImage2D(face_target, 0, ifmt, w, h, 0, format, GL_UNSIGNED_BYTE, face.as_ptr().cast());
                    }
                } else {
                    let (d, p) = (layers as GLsizei, texels.as_ptr().cast());
                    glTexImage3D(target, 0, ifmt, w, h, d, 0, format, GL_UNSIGNED_BYTE, p);
                }
            }
            let r = recorded(|| {
                // SAFETY: plain GL calls.
                unsafe {
                    glGenerateMipmap(target);
                    glGetError() as i32
                }
            });
            assert_eq!(r.answer, GL_NO_ERROR as i32, "{target:#x}");
            assert!(r.draws.is_empty() && r.rs_kicks == 0, "no draw and no RS operation");
            let t = gl_tex(name, type_, levels);
            assert_eq!((t.layers(), t.bpp), (layers, bpp));
            for layer in 0..layers {
                assert_eq!(t.read(0, layer), texels[layer as usize * image..][..image], "level 0 of layer {layer}");
                for l in 1..usize::from(levels) {
                    let s = &t.layout.level[l - 1];
                    let want = box_down(&t.read(l - 1, layer), s.width, s.height, bpp);
                    assert_eq!(t.read(l, layer), want, "level {l} of layer {layer} is the box of level {}", l - 1);
                }
            }
        }
    });
}

/// glGenerateMipmap at base level 2 of a 16x16 texture with one colour a
/// level: the levels up to the base level stay as uploaded, those after it
/// follow it, and no draw or RS operation is recorded (the GPU chain starts
/// from level 0).
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_base_level_above_0_keeps_the_levels_up_to_it() {
    use yakogl::backend::{GLES_TEXTYPE_2D, GLES_TEXTYPE_3D};
    use yakogl::gl::{consts::*, state::glGetError, texture::*, types::*};
    const LEVELS: usize = 5;
    const BASE: usize = 2;
    let texel = |l: usize| [40 + 40 * l as u8, 7, 200 - 30 * l as u8, 255];
    on_gc7000(|| {
        for (target, type_, depth) in [
            (GL_TEXTURE_2D, GLES_TEXTYPE_2D, 1u32),
            (GL_TEXTURE_CUBE_MAP, GLES_TEXTYPE_CUBE, 1),
            (GL_TEXTURE_2D_ARRAY, GLES_TEXTYPE_2D_ARRAY, 3),
            (GL_TEXTURE_3D, GLES_TEXTYPE_3D, 4),
        ] {
            let mut name: GLuint = 0;
            // SAFETY: plain GL calls; each upload's texels outlive it.
            unsafe {
                glGenTextures(1, &mut name);
                glBindTexture(target, name);
                for l in 0..LEVELS {
                    let w = (16 >> l) as GLsizei;
                    let d = if target == GL_TEXTURE_3D { (depth >> l).max(1) } else { depth };
                    let texels = texel(l).repeat((w * w) as usize * d as usize);
                    let (l, p) = (l as GLint, texels.as_ptr() as *const c_void);
                    let (ifmt, fmt, ty) = (GL_RGBA as GLint, GL_RGBA, GL_UNSIGNED_BYTE);
                    match target {
                        GL_TEXTURE_2D => glTexImage2D(target, l, ifmt, w, w, 0, fmt, ty, p),
                        GL_TEXTURE_CUBE_MAP => (0..6).for_each(|f| {
                            glTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, l, ifmt, w, w, 0, fmt, ty, p);
                        }),
                        _ => glTexImage3D(target, l, ifmt, w, w, d as GLsizei, 0, fmt, ty, p),
                    }
                }
                glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, BASE as GLint);
            }
            let r = recorded(|| {
                // SAFETY: plain GL calls.
                unsafe {
                    glGenerateMipmap(target);
                    glGetError() as i32
                }
            });
            assert_eq!(r.answer, GL_NO_ERROR as i32, "{target:#x}");
            assert!(r.draws.is_empty() && r.rs_kicks == 0, "{target:#x}: the back end made no chain");
            let tex = gl_tex(name, type_, LEVELS as u8);
            for l in 0..LEVELS {
                let from = l.min(BASE);
                for layer in 0..tex.layout.level[l].layers {
                    let got = tex.read(l, layer);
                    assert!(
                        got.as_chunks::<4>().0.iter().all(|p| *p == texel(from)),
                        "{target:#x} level {l} layer {layer}: {:?}, not level {from}'s {:?}",
                        &got[..4],
                        texel(from)
                    );
                }
            }
            // SAFETY: a plain GL call.
            unsafe { glDeleteTextures(1, &name) };
        }
    });
}
