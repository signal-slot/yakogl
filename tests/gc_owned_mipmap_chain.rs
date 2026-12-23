// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP, measured nowhere: host only): the GPU mip chain drawn in
//! place into a caller-given TILED level table (`src/vivante/mipmap.rs`
//! `gc_owned_chain`; issue #24, docs/notes/gc-tiled-storage.md section 2
//! row 7 and section 5 row 4), on the host back end with a stand-in OSAL
//! that keeps every submitted stream.
//!
//! What it pins, for a 2D RGBA8 texture and one face of a cube, laid out by
//! `owned::owned_layout` with 16x4 padding:
//! - one draw a level above 0, in order;
//! - each draw renders TILED (PE_LOGIC_OP SINGLE_BUFFER 2, the value of a
//!   tiled target) at `base + off_l` (plus the face's layer stride) with the
//!   layout's pitch as PE_COLOR_STRIDE;
//! - each draw samples the level before as one TILED level: slot 0's
//!   descriptor has ADDRESSING TILED, HALIGN SIXTEEN, LINEAR_STRIDE the level
//!   before's pitch, SLICE its layer stride and level 0's address its place;
//! - no RS operation (GC_RS_KICKER is never written: no tile-in, no untile)
//!   and no GPU allocation while the chain is made. The first draw of a
//!   size makes the back end's shared depth-surface cache entry
//!   (`ds_cache::select_in`, the linear chain's draws make it too), so the
//!   chain is made twice and the second, the same stream, is the one that
//!   must allocate nothing;
//! - a layout this path does not draw (4x4 padding, a 3D texture) is refused
//!   with nothing recorded.
//!
//! HOST-ONLY: the recorded stream, never pixels and not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_mipmap_chain
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::mipmap::gc_owned_chain;
use yakogl::vivante::owned::{owned_layout, Kind, Layout};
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

/// A fresh back end and OSAL per case.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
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

/// The owned resource of `layout`: an allocation of its own, on its alignment.
fn resource(layout: &Layout) -> u64 {
    let mut m = OsalGpuMem::ZERO;
    // SAFETY: a writable descriptor.
    let r = unsafe { p_gpu_alloc(OWNED_HEAP, layout.bytes as usize, 0, &mut m) };
    assert_eq!(r, 0, "the resource's allocation");
    assert_eq!(m.gpu % u64::from(layout.align), 0, "the resource's base is on its alignment");
    m.gpu
}

/// What one `gc_owned_chain` call recorded: its draws, the RS kicks of its
/// streams and the GPU allocations made meanwhile.
struct Recorded {
    result: Result<(), &'static str>,
    draws: Vec<Draw>,
    rs_kicks: usize,
    allocs: usize,
}

fn chain(base: u64, layout: &Layout, layer: u32, levels: u32) -> Recorded {
    let (k0, a0) = with_platform(|p| (p.kicks.len(), p.alloc_calls));
    let result = gc_owned_chain(base, layout, layer, levels);
    with_platform(|p| Recorded {
        result,
        draws: p.kicks[k0..].iter().flat_map(|k| k.draws.iter().cloned()).collect(),
        rs_kicks: p.kicks[k0..].iter().map(|k| k.rs_kicks).sum(),
        allocs: p.alloc_calls - a0,
    })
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

/// Level `l` of `layer` in the resource at `base`.
fn level_addr(base: u64, layout: &Layout, l: usize, layer: u32) -> u32 {
    (base + layout.layer_offset(l as u8, layer) as u64) as u32
}

/// The checks every chain of the file shares: one draw a level, each into
/// level l TILED at its place with the layout's pitch, each sampling level
/// l - 1 TILED, no RS operation, no allocation.
fn check_chain(r: &Recorded, base: u64, layout: &Layout, layer: u32, levels: u32) {
    assert_eq!(r.result, Ok(()), "the chain is drawn");
    assert_eq!(r.draws.len(), levels as usize - 1, "one draw a level above 0");
    assert_eq!(r.rs_kicks, 0, "no RS tile-in or untile");
    for (i, d) in r.draws.iter().enumerate() {
        let l = i + 1;
        let (dst, src) = (&layout.level[l], &layout.level[l - 1]);
        let at = format!("level {l} of layer {layer}");
        /* the target: level l in place, TILED, the layout's pitch */
        let dst_addr = level_addr(base, layout, l, layer);
        assert_eq!(d.reg(pe_pipe_color_addr(0), "PE_PIPE_COLOR_ADDR(0)"), dst_addr, "{at}: target");
        assert_eq!(d.reg(pe_pipe_color_addr(1), "PE_PIPE_COLOR_ADDR(1)"), dst_addr, "{at}: target, pipe 1");
        assert_eq!(d.reg(GC_PE_COLOR_STRIDE, "PE_COLOR_STRIDE"), dst.pitch, "{at}: target pitch");
        let logic = d.reg(GC_PE_LOGIC_OP, "PE_LOGIC_OP");
        assert_eq!((logic >> 8) & 3, 2, "{at}: PE_LOGIC_OP 0x{logic:08x} SINGLE_BUFFER of a tiled target");
        /* the source: level l - 1, one TILED level */
        let desc = d.desc();
        let src_addr = level_addr(base, layout, l - 1, layer);
        assert_eq!(word(desc, texdesc_lod_addr(0)), src_addr, "{at}: source");
        let config0 = word(desc, GC_TEXDESC_CONFIG0);
        assert_eq!((config0 >> 20) & 3, GC_TEX_ADDRESSING_TILED, "{at}: CONFIG0 0x{config0:08x} ADDRESSING");
        let config1 = word(desc, GC_TEXDESC_CONFIG1);
        assert_eq!(config1 & texdesc_halign(7), texdesc_halign(GC_TEXTURE_HALIGN_SIXTEEN), "{at}: CONFIG1 HALIGN");
        assert_eq!(word(desc, GC_TEXDESC_LINEAR_STRIDE), src.pitch, "{at}: source pitch");
        assert_eq!(word(desc, GC_TEXDESC_SLICE), src.layer_stride, "{at}: source layer stride");
        let lod = word(desc, GC_TEXDESC_BASELOD);
        assert_eq!(lod, texdesc_baselod_base(0) | texdesc_baselod_max(0), "{at}: one level sampled");
    }
}

/// The chain of `layer` made twice: both streams checked, the same targets
/// and sources, and the second (the back end's caches warm) allocates
/// nothing.
fn check_twice(layout: &Layout, layer: u32, levels: u32) {
    let base = resource(layout);
    let first = chain(base, layout, layer, levels);
    check_chain(&first, base, layout, layer, levels);
    let again = chain(base, layout, layer, levels);
    check_chain(&again, base, layout, layer, levels);
    assert_eq!(again.allocs, 0, "no GPU allocation");
}

/// A 2D 256x64 RGBA8 texture's whole nine-level chain.
#[test]
fn a_2d_chain_is_drawn_tiled_in_place() {
    on_gc7000(|| {
        let layout = owned_layout(Kind::Tex2D, 4, 256, 64, 1, 9, 16).unwrap();
        check_twice(&layout, 0, 9);
    });
}

/// A NPOT 2D texture, whose levels pad to 16x4 (100x37: level 1 is 50x18,
/// pitch 64 texels).
#[test]
fn a_npot_2d_chain_takes_the_padded_pitches() {
    on_gc7000(|| {
        let layout = owned_layout(Kind::Tex2D, 4, 100, 37, 1, 7, 16).unwrap();
        assert_eq!(layout.level[1].pitch, 64 * 4);
        check_twice(&layout, 0, 7);
    });
}

/// Face 3 of a 64x64 cube: every level's draw at the face's layer of that
/// level.
#[test]
fn a_cube_face_chain_is_drawn_at_its_layer() {
    on_gc7000(|| {
        let layout = owned_layout(Kind::Cube, 4, 64, 64, 6, 7, 16).unwrap();
        check_twice(&layout, 3, 7);
    });
}

/// Layouts this path does not draw are refused, with nothing recorded.
#[test]
fn other_layouts_are_refused_with_nothing_recorded() {
    on_gc7000(|| {
        let cases = [
            (owned_layout(Kind::Tex2D, 4, 64, 64, 1, 7, 4).unwrap(), 0, 7),
            (owned_layout(Kind::Tex3D, 4, 64, 64, 8, 7, 16).unwrap(), 0, 7),
            (owned_layout(Kind::Tex2D, 8, 64, 64, 1, 7, 16).unwrap(), 0, 7),
            (owned_layout(Kind::Tex2D, 4, 64, 64, 1, 7, 16).unwrap(), 0, 8),
            (owned_layout(Kind::Cube, 4, 64, 64, 6, 7, 16).unwrap(), 6, 7),
        ];
        for (layout, layer, levels) in cases {
            let base = resource(&layout);
            let r = chain(base, &layout, layer, levels);
            assert!(r.result.is_err(), "{layout:?} layer {layer}, {levels} levels: refused");
            assert!(r.draws.is_empty() && r.rs_kicks == 0 && r.allocs == 0, "{layout:?}: nothing recorded");
        }
    });
}
