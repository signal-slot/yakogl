// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): the tiled render targets and early depth of
//! docs/notes/gc-tiled-wire.md W1-W5 (`src/vivante/tiled_rt.rs`, behind the
//! `gc_tiled_rt` test knob, `gc_debug_set_tiled_rt`), seen through the GL
//! API. The lib tests (`src/vivante/backend_tests_tiled_rt.rs`) hand the back
//! end a `GlesDraw`; these make the GL calls an application makes and read
//! the streams the back end submits.
//!
//! The scene is a depth-tested quad into a framebuffer object: an RGBA8
//! texture with a DEPTH_COMPONENT16 renderbuffer, the shape glmark2's
//! shadow and refract draw into. With the knob off it is the stream of
//! before W4; with it on the draw goes to a TILED shadow under
//! SINGLE_BUFFER(2) with early depth, and the same stream holds the resolve
//! engine's tile-in and copy back.
//!
//! How it runs: the real GL core and Vivante back end over a stand-in OSAL,
//! as `gc_tiled_copy_reuse.rs` does. The stand-in also runs a small model of
//! the GPU over each submitted stream, in stream order: the resolve engine's
//! copies and fills (each side linear or 4x4-tiled as RS_CONFIG says, a tiled
//! side's stride times four, Mesa's `etna_compile_rs_state`) and, at each
//! DRAW_INSTANCED, a pixel engine that paints every pixel of the colour
//! surface with a value made from its position, in the layout the PE words
//! name (linear under SINGLE_BUFFER(1), 4x4-tiled under 2). So glReadPixels
//! returns the pattern only when the PE words, the RS jobs and their order
//! agree. It shows the words agree with each other; it does not show what
//! the hardware does (that is the X2's session A).
//!
//! The stand-in hands out the same addresses in every run (the bump
//! allocator restarts with each context, after one warm-up run in the
//! process), so two runs of one scene can be compared word for word.
//!
//! Built without `report-es2` (the library reports ES 3.0); nothing here
//! depends on the report.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_tiled_rt
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::GLES_SURF_RGB565;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_debug_set_tiled_rt;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, the streams, and a model of the GPU -----------
 *
 * The allocator and submit of tests/gc_tiled_copy_reuse.rs, with the model
 * of the RS and the PE run over each stream in `p_submit`.
 */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
    /// Run the model over each stream; the PE paints a `w` x `h` window.
    paint: Option<(u32, u32)>,
    /// Hand out memory filled with 0xa5, not zero (W7: the back end zeroes
    /// a shadow's TS buffer itself).
    poison: bool,
    /// W8: the model's PE paints only the columns left of this one (a draw
    /// that does not cover the target), `None` every column.
    paint_cols: Option<u32>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end, the knob and
/// `g_backend` are process-global. Holds whether the warm-up ran.
static SERIAL: Mutex<bool> = Mutex::new(false);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let fill = if p.poison { 0xa5a5_a5a5_a5a5_a5a5 } else { 0 };
        let mut mem = vec![fill; size.div_ceil(8)].into_boxed_slice();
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
        if let Some(size) = p.paint {
            run_model(p, &words, size);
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

/* ---- the stream ---------------------------------------------------------------------- */

/// Every LOAD_STATE write of the stream, `(register, value, word index)`, and
/// each DRAW_INSTANCED as `(u32::MAX, 0, word index)`, in order. The part of
/// `backend_tests.rs`'s `walk` this file needs.
fn events(words: &[u32]) -> Vec<(u32, u32, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v, i));
                }
            }
            i += 1 + count;
            continue;
        }
        if w & 0xf800_0000 == GC_OP_DRAW_INSTANCED {
            out.push((DRAW, 0, i));
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1, /* NOP and the pad words */
        };
    }
    out
}

/// [`events`]' marker of a DRAW_INSTANCED.
const DRAW: u32 = u32::MAX;

/// The value `reg` had at the stream's first draw.
fn at_first_draw(words: &[u32], reg: u32) -> Option<u32> {
    let ev = events(words);
    let d = ev.iter().position(|(r, _, _)| *r == DRAW).expect("a draw");
    ev[..d].iter().rev().find(|(r, _, _)| *r == reg).map(|(_, v, _)| *v)
}

/// Word index of each DRAW_INSTANCED.
fn draws_at(words: &[u32]) -> Vec<usize> {
    events(words).iter().filter(|(r, _, _)| *r == DRAW).map(|(_, _, i)| *i).collect()
}

/// What the resolve engine was told at one RS_KICKER write, and where.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RsJob {
    config: u32,
    src: u32,
    src_stride: u32,
    dst: u32,
    dst_stride: u32,
    window: u32,
    clear_control: u32,
    fill: u32,
    at: usize,
}

impl RsJob {
    fn note(&mut self, reg: u32, v: u32) {
        match reg {
            GC_RS_CONFIG => self.config = v,
            GC_RS_SOURCE_STRIDE => self.src_stride = v,
            GC_RS_DEST_STRIDE => self.dst_stride = v,
            GC_RS_WINDOW_SIZE => self.window = v,
            GC_RS_CLEAR_CONTROL => self.clear_control = v,
            r if r == rs_fill_value(0) => self.fill = v,
            r if r == rs_pipe_source_addr(0) => self.src = v,
            r if r == rs_pipe_dest_addr(0) => self.dst = v,
            _ => {}
        }
    }
}

/// Every RS kick of the stream, in order.
fn rs_jobs(words: &[u32]) -> Vec<RsJob> {
    let mut cur = RsJob::default();
    let mut out = Vec::new();
    for (reg, v, i) in events(words) {
        cur.note(reg, v);
        if reg == GC_RS_KICKER {
            out.push(RsJob { at: i, ..cur });
        }
    }
    out
}

/* ---- the model of the GPU ---------------------------------------------------------- */

/// Byte offset of 32-bit pixel (x, y) in a surface of `stride`-byte pixel
/// rows: linear, or 4x4 tiles row-major with the pixels row-major inside a
/// tile (etnaviv's TILED; `layout.rs`'s `Layout::Tiled`).
fn offset(tiled: bool, x: u32, y: u32, stride: u32) -> usize {
    if tiled {
        let tile = (y / 4) * (stride / 16) + x / 4;
        (tile * 64 + ((y % 4) * 4 + x % 4) * 4) as usize
    } else {
        (y * stride + x * 4) as usize
    }
}

/// The value the model's PE writes at (x, y): different at every pixel of a
/// target up to 1024x1024, alpha 0xff.
fn paint(x: u32, y: u32) -> u32 {
    0xff00_0000 | (y & 0x3ff) << 10 | (x & 0x3ff)
}

/// The 4 bytes at GPU address `gpu + off` of the stand-in's memory.
fn word_at(p: &mut Platform, gpu: u64, off: usize) -> Option<&mut [u8; 4]> {
    let at = gpu + off as u64;
    let (base, a) = p.allocs.range_mut(..=at).next_back()?;
    let o = (at - base) as usize;
    if o + 4 > a.size {
        return None;
    }
    // SAFETY: inside the allocation (checked just above); any alignment.
    Some(unsafe { &mut *((a.mem.as_mut_ptr() as *mut u8).add(o) as *mut [u8; 4]) })
}

fn run_model(p: &mut Platform, words: &[u32], (w, h): (u32, u32)) {
    let mut regs: BTreeMap<u32, u32> = BTreeMap::new();
    let mut rs = RsJob::default();
    for (reg, v, _) in events(words) {
        if reg == DRAW {
            let reg = |r: u32| regs.get(&r).copied().unwrap_or(0);
            let (addr, stride) = (u64::from(reg(pe_pipe_color_addr(0))), reg(GC_PE_COLOR_STRIDE));
            if reg(GC_PE_COLOR_FORMAT) & (GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW) != 0 {
                p.faults.push("the model paints no super-tiled colour surface".into());
                continue;
            }
            let tiled = (reg(GC_PE_LOGIC_OP) >> 8) & 3 != 1;
            /* W8: a valid colour TS of this surface (fast clear on) */
            let ts = ts_of(&regs).filter(|t| t.surface == addr && tiled);
            for y in 0..h {
                for x in 0..p.paint_cols.unwrap_or(w).min(w) {
                    let off = offset(tiled, x, y, stride);
                    if let Some(t) = ts {
                        pe_ts_touch(p, &t, off);
                    }
                    match word_at(p, addr, off) {
                        Some(px) => *px = paint(x, y).to_ne_bytes(),
                        None => {
                            p.faults.push(format!("the PE painted ({x},{y}) past its surface at 0x{addr:x}"));
                            return;
                        }
                    }
                }
            }
            pe_depth_model(p, &regs, (w, h));
            continue;
        }
        regs.insert(reg, v);
        rs.note(reg, v);
        if reg == GC_RS_KICKER {
            rs_model(p, &rs, ts_of(&regs));
        }
        if reg == GC_RS_KICKER_INPLACE {
            inplace_model(p, &rs, ds_ts_of(&regs), v);
        }
    }
}

/// W9: the depth tile status the registers name while `TS_MEM_CONFIG` has
/// `DEPTH_FAST_CLEAR` (the colour's semantics, [`TsModel`]).
fn ds_ts_of(regs: &BTreeMap<u32, u32>) -> Option<TsModel> {
    let reg = |r: u32| regs.get(&r).copied().unwrap_or(0);
    (reg(GC_TS_MEM_CONFIG) & GC_TS_MEM_CONFIG_DEPTH_FAST_CLEAR != 0).then(|| TsModel {
        status: u64::from(reg(GC_TS_DEPTH_STATUS_BASE)),
        surface: u64::from(reg(GC_TS_DEPTH_SURFACE_BASE)),
        clear: reg(GC_TS_DEPTH_CLEAR_VALUE),
    })
}

/// The depth word the model's PE writes where it paints, while the depth TS
/// is valid (W9).
const DEPTH_DRAWN: u32 = 0x1234_5600;

/// W9: the model's PE and the depth surface. Only while a valid depth TS
/// names the draw's super-tiled depth surface (nothing else of the model
/// reads or writes depth) and `PE_DEPTH_CONFIG` has `WRITE_ENABLE`: each
/// pixel it paints touches the depth TS ([`pe_ts_touch`]) at the pixel's
/// super-tiled place (`layout::depth_offset`, the Interleaved order;
/// `PE_DEPTH_STRIDE` bytes a row) and
/// writes [`DEPTH_DRAWN`] there.
fn pe_depth_model(p: &mut Platform, regs: &BTreeMap<u32, u32>, (w, h): (u32, u32)) {
    use yakogl::vivante::layout::{self, Layout};
    let reg = |r: u32| regs.get(&r).copied().unwrap_or(0);
    let addr = u64::from(reg(pe_pipe_depth_addr(0)));
    let Some(t) = ds_ts_of(regs).filter(|t| t.surface == addr) else {
        return;
    };
    if reg(GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_SUPER_TILED == 0 {
        p.faults.push("a valid depth TS on a depth surface that is not super-tiled".into());
        return;
    }
    if reg(GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_WRITE_ENABLE == 0 {
        return;
    }
    let stride = reg(GC_PE_DEPTH_STRIDE);
    for y in 0..h {
        for x in 0..p.paint_cols.unwrap_or(w).min(w) {
            let off = layout::depth_offset(Layout::SuperTiled, x, y, 4, stride);
            pe_ts_touch(p, &t, off);
            match word_at(p, addr, off) {
                Some(d) => *d = DEPTH_DRAWN.to_ne_bytes(),
                None => {
                    p.faults.push(format!("the PE wrote depth ({x},{y}) past its surface at 0x{addr:x}"));
                    return;
                }
            }
        }
    }
}

/// W9: the RS in-place resolve (`RS_KICKER_INPLACE`, `tiles` its value): the
/// source is the destination and the surface of the valid depth TS `ts`;
/// every 128-byte tile of the job's window (bytes, 32-bit pixels) that the
/// TS marks cleared gets the clear word, the others are left.
fn inplace_model(p: &mut Platform, j: &RsJob, ts: Option<TsModel>, tiles: u32) {
    let Some(t) = ts.filter(|t| t.surface == u64::from(j.src) && j.src == j.dst) else {
        p.faults.push(format!("an in-place resolve of 0x{:x} without a valid depth TS of it", j.src));
        return;
    };
    let bytes = (j.window & 0xffff) as usize * (j.window >> 16) as usize * 4;
    if tiles as usize * TS_TILE != bytes {
        p.faults.push(format!("RS_KICKER_INPLACE {tiles}: not the {} tiles of the window", bytes / TS_TILE));
    }
    for base in (0..bytes).step_by(TS_TILE) {
        if ts_entry(p, &t, base).is_some_and(|(code, _, _)| code == TS_CLEARED) {
            for o in (base..base + TS_TILE).step_by(4) {
                if let Some(d) = word_at(p, t.surface, o) {
                    *d = t.clear.to_ne_bytes();
                }
            }
        }
    }
}

/// W8: the colour tile status the registers name while `TS_MEM_CONFIG` has
/// `COLOR_FAST_CLEAR`: Mesa's semantics as `rs_interp.rs` models them (entry
/// `n` covers bytes `[128 n, 128 (n + 1))` of the surface, nibble `n % 2`,
/// low first, of status byte `n / 2`; the code 1 reads the clear value, any
/// other code the surface's memory).
#[derive(Clone, Copy)]
struct TsModel {
    status: u64,
    surface: u64,
    clear: u32,
}

fn ts_of(regs: &BTreeMap<u32, u32>) -> Option<TsModel> {
    let reg = |r: u32| regs.get(&r).copied().unwrap_or(0);
    (reg(GC_TS_MEM_CONFIG) & GC_TS_MEM_CONFIG_COLOR_FAST_CLEAR != 0).then(|| TsModel {
        status: u64::from(reg(GC_TS_COLOR_STATUS_BASE)),
        surface: u64::from(reg(GC_TS_COLOR_SURFACE_BASE)),
        clear: reg(GC_TS_COLOR_CLEAR_VALUE),
    })
}

/// The cleared code of a TS entry (`rs_interp::TS_CLEAR_CODE`).
const TS_CLEARED: u8 = 1;
/// Bytes of the surface one TS entry covers (the 128B mode).
const TS_TILE: usize = 128;

/// The TS entry of surface byte `off`, and where its nibble is.
fn ts_entry(p: &mut Platform, t: &TsModel, off: usize) -> Option<(u8, u64, u32)> {
    let n = off / TS_TILE;
    let at = t.status + (n / 2) as u64;
    let shift = 4 * (n % 2) as u32;
    let byte = word_at(p, at & !3, 0)?[(at & 3) as usize];
    Some(((byte >> shift) & 0xf, at, shift))
}

/// The PE writes surface byte `off` with a valid TS: a tile still marked
/// cleared is first filled with the clear value (the PE writes whole tiles)
/// and then marked written (0).
fn pe_ts_touch(p: &mut Platform, t: &TsModel, off: usize) {
    let Some((code, at, shift)) = ts_entry(p, t, off) else {
        p.faults.push(format!("the PE's TS entry of byte {off} is past memory"));
        return;
    };
    if code != TS_CLEARED {
        return;
    }
    let base = off / TS_TILE * TS_TILE;
    for o in (base..base + TS_TILE).step_by(4) {
        if let Some(px) = word_at(p, t.surface, o) {
            *px = t.clear.to_ne_bytes();
        }
    }
    if let Some(w) = word_at(p, at & !3, 0) {
        let b = &mut w[(at & 3) as usize];
        *b &= !(0xf << shift);
    }
}

/// The resolve engine: a 32-bit copy or fill of a window, each side linear
/// or tiled as the job says (the stride times 4 for a tiled side). W8: a
/// copy whose source is the surface of a valid colour TS (`ts`) reads a
/// cleared tile as the clear value.
fn rs_model(p: &mut Platform, j: &RsJob, ts: Option<TsModel>) {
    let ts = ts.filter(|t| t.surface == u64::from(j.src));
    let (w, h) = (j.window & 0xffff, j.window >> 16);
    let (st, dt) = (j.config & GC_RS_SOURCE_TILED != 0, j.config & GC_RS_DEST_TILED != 0);
    let side = |tiled: bool, stride: u32| if tiled { stride >> 2 } else { stride };
    let (ss, ds) = (side(st, j.src_stride), side(dt, j.dst_stride));
    let fill = j.clear_control & GC_RS_CLEAR_CONTROL_MODE_ENABLED1 != 0;
    for y in 0..h {
        for x in 0..w {
            let cleared = ts
                .is_some_and(|t| ts_entry(p, &t, offset(st, x, y, ss)).is_some_and(|(code, _, _)| code == TS_CLEARED));
            let v = if fill {
                j.fill.to_ne_bytes()
            } else if cleared {
                ts.map_or(0, |t| t.clear).to_ne_bytes()
            } else {
                match word_at(p, u64::from(j.src), offset(st, x, y, ss)) {
                    Some(v) => *v,
                    None => {
                        p.faults.push(format!("the RS read ({x},{y}) past its source 0x{:x}", j.src));
                        return;
                    }
                }
            };
            match word_at(p, u64::from(j.dst), offset(dt, x, y, ds)) {
                Some(d) => *d = v,
                None => {
                    p.faults.push(format!("the RS wrote ({x},{y}) past its destination 0x{:x}", j.dst));
                    return;
                }
            }
        }
    }
}

/* ---- the rig ------------------------------------------------------------------------ */

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// `w` x `h` context, the allocator restarted: its window RGBA8888, or
/// RGB565 in a surface this function allocates when `rgb565`. The knob is
/// put back to off at the end.
fn on_gc7000<R>(w: u32, h: u32, paint: bool, rgb565: bool, case: impl FnOnce() -> R) -> R {
    with_platform(|p| {
        p.bump.clear();
        p.kicks.clear();
        p.paint = paint.then_some((w, h));
    });
    // SAFETY: the caller holds SERIAL; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* this file models the tiled render-target copy of linear textures:
         * the table is installed under another name, which the back end's
         * owned storage (issue #24, `vivante::hooks`) does not answer for */
        let mut linear = core::ptr::read(yakogl::backend::g_backend);
        linear.name = c"GC7000 rig, linear storage".as_ptr();
        yakogl::backend::g_backend = Box::leak(Box::new(linear));
        let c = if rgb565 {
            let mut surface = OsalGpuMem::ZERO;
            assert_eq!(p_gpu_alloc(WINDOW_HEAP, (w * h * 2) as usize, 0, &mut surface), 0);
            let group = yakogl::gl::context::GROUP_NONE;
            yakogl::gl::context::gl_context_create_for_surface(&mut surface, w, h, GLES_SURF_RGB565, 1, group)
        } else {
            yakogl::gl::context::gl_context_create(w, h)
        };
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    gc_debug_set_tiled_rt(0);
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: nothing still pointing
         * at the memory of a run reads freed memory */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        p.paint = None;
        p.poison = false;
        p.paint_cols = None;
        core::mem::take(&mut p.faults)
    });
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    r
}

/// The lock of [`SERIAL`], after one warm-up scene in the process: the back
/// end's first run makes a page it keeps for the life of the process, so
/// only the runs after it hand out the same addresses.
/// Where the RGB565 window surface is allocated: apart from the back end's
/// heaps.
const WINDOW_HEAP: u64 = 0x7000_0000;

fn serial() -> std::sync::MutexGuard<'static, bool> {
    let mut g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    if !*g {
        draw_scene(64, 64, SCENE);
        *g = true;
    }
    g
}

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

fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.5, 0.25, 0.125, 1.0); }\n";

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// Where the scene draws.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    /// An RGBA8 texture with a DEPTH_COMPONENT16 renderbuffer: the draw W4
    /// takes.
    Rgba8,
    /// The window (the context's own colour and depth), RGBA8888.
    Window,
    /// An RGB565 window: 16 bits a pixel. The GL core makes no other 16-bit
    /// colour target: an RGB565 texture or colour renderbuffer is stored as
    /// X8R8G8B8 (and takes the shadow), and an RGB565 EGLImage texture is no
    /// complete attachment.
    Window565,
}

/// One scene: the knob (`None`: never set by this run), the target, the
/// depth test, and how many frames (a glFinish after each).
#[derive(Clone, Copy, Debug)]
struct Scene {
    knob: Option<bool>,
    target: Target,
    depth_test: bool,
    frames: u32,
    /// The knob set to this before frame `.0`.
    knob_at: Option<(u32, bool)>,
    /// The depth test set to this before frame `.0`.
    depth_test_at: Option<(u32, bool)>,
    /// W8: each frame's clear clears the colour to this too.
    colour: Option<[f32; 4]>,
    /// W8: the scissor test on (its box the whole target) for the clear and
    /// the draw.
    scissor: bool,
    /// W9: the framebuffer object's depth is a DEPTH24_STENCIL8
    /// renderbuffer attached as depth and stencil (not DEPTH_COMPONENT16).
    stencil: bool,
    /// W9: each frame's clear clears the stencil to this too.
    clear_stencil: Option<i32>,
}

const SCENE: Scene = Scene {
    knob: None,
    target: Target::Rgba8,
    depth_test: true,
    frames: 1,
    knob_at: None,
    depth_test_at: None,
    colour: None,
    scissor: false,
    stencil: false,
    clear_stencil: None,
};

/// What a scene left: each frame's kicks, and the target's pixels read back
/// after the last frame.
struct Run {
    frames: Vec<Vec<Vec<u32>>>,
    pixels: Vec<u8>,
    /// W7: the bytes of the colour TS buffer the last frame's first draw
    /// names (`TS_COLOR_STATUS_BASE`), read after that frame; empty when it
    /// names none.
    ts: Vec<u8>,
    /// W7: that TS buffer lies whole in the allocation of the colour surface
    /// the same draw names (`PE_PIPE_COLOR_ADDR[0]`, the shadow).
    ts_in_shadow: bool,
    /// W9: the words of the super-tiled depth surface the last frame's first
    /// draw names (`PE_DEPTH_STRIDE` x the 64-aligned height), read after
    /// that frame; empty when the draw's depth is not super-tiled.
    depth: Vec<u32>,
}

impl Run {
    /// The one kick of frame `n`.
    fn kick(&self, n: usize) -> &[u32] {
        assert_eq!(self.frames[n].len(), 1, "frame {n} is one kick");
        &self.frames[n][0]
    }
}

/// Draw `s` into a fresh `w` x `h` context: per frame, a depth clear, then
/// the quad with the depth test as asked, then glFinish.
fn draw_scene(w: u32, h: u32, s: Scene) -> Run {
    on_gc7000(w, h, s.target == Target::Rgba8, s.target == Target::Window565, || {
        if let Some(on) = s.knob {
            gc_debug_set_tiled_rt(on as i32);
        }
        // SAFETY: plain GL calls; null texel data; QUAD is a static.
        unsafe {
            if s.target == Target::Rgba8 {
                let (mut t, mut rb, mut fb) = (0, 0, 0);
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glGenTextures(1, &mut t);
                glBindTexture(GL_TEXTURE_2D, t);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                let (fw, fh) = (w as GLsizei, h as GLsizei);
                glTexImage2D(
                    GL_TEXTURE_2D,
                    0,
                    GL_RGBA as GLint,
                    fw,
                    fh,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    core::ptr::null(),
                );
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
                glGenRenderbuffers(1, &mut rb);
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                let format = if s.stencil { GL_DEPTH24_STENCIL8 } else { GL_DEPTH_COMPONENT16 };
                glRenderbufferStorage(GL_RENDERBUFFER, format, w as GLsizei, h as GLsizei);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
                if s.stencil {
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
                }
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            }
            glViewport(0, 0, w as GLsizei, h as GLsizei);
            let p = program(VS, FS);
            glUseProgram(p);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            if s.depth_test {
                glEnable(GL_DEPTH_TEST);
                glDepthFunc(GL_LEQUAL);
            }
            if let Some([r, g, b, a]) = s.colour {
                glClearColor(r, g, b, a);
            }
            if s.scissor {
                glEnable(GL_SCISSOR_TEST);
                glScissor(0, 0, w as GLsizei, h as GLsizei);
            }
            if let Some(v) = s.clear_stencil {
                glClearStencil(v);
            }
        }
        no_error("setup");
        let mut frames = Vec::new();
        for f in 0..s.frames {
            if let Some((n, on)) = s.knob_at {
                if n == f {
                    gc_debug_set_tiled_rt(on as i32);
                }
            }
            if let Some((n, on)) = s.depth_test_at {
                if n == f {
                    // SAFETY: plain GL calls.
                    unsafe {
                        if on {
                            glEnable(GL_DEPTH_TEST)
                        } else {
                            glDisable(GL_DEPTH_TEST)
                        }
                    }
                }
            }
            let k0 = with_platform(|p| p.kicks.len());
            // SAFETY: plain GL calls.
            unsafe {
                glClear(
                    GL_DEPTH_BUFFER_BIT
                        | if s.colour.is_some() { GL_COLOR_BUFFER_BIT } else { 0 }
                        | if s.clear_stencil.is_some() { GL_STENCIL_BUFFER_BIT } else { 0 },
                );
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                glFinish();
            }
            no_error(&format!("frame {f}"));
            frames.push(with_platform(|p| p.kicks[k0..].to_vec()));
        }
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        if s.target == Target::Rgba8 {
            // SAFETY: room for w x h RGBA8 pixels.
            unsafe {
                glPixelStorei(GL_PACK_ALIGNMENT, 1);
                glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, pixels.as_mut_ptr().cast());
            }
            no_error("glReadPixels");
        }
        let last = frames.last().and_then(|f| f.first()).cloned().unwrap_or_default();
        let at_draw = |reg| draws_at(&last).first().and_then(|_| at_first_draw(&last, reg));
        let (ts, ts_in_shadow) = match (at_draw(GC_TS_COLOR_STATUS_BASE), at_draw(pe_pipe_color_addr(0))) {
            (Some(base), Some(colour)) => with_platform(|p| {
                let len = ts_len(w, h);
                let holder = |a: u64| p.allocs.range(..=a).next_back().map(|(b, al)| (*b, al.size));
                let inside = match (holder(u64::from(base)), holder(u64::from(colour))) {
                    (Some((b, size)), Some((c, _))) => b == c && u64::from(base) + len as u64 <= b + size as u64,
                    _ => false,
                };
                let bytes = (0..len)
                    .step_by(4)
                    .flat_map(|o| *word_at(p, u64::from(base), o).expect("the TS buffer is memory"))
                    .collect();
                (bytes, inside)
            }),
            _ => (Vec::new(), false),
        };
        let depth = match (at_draw(pe_pipe_depth_addr(0)), at_draw(GC_PE_DEPTH_CONFIG), at_draw(GC_PE_DEPTH_STRIDE)) {
            (Some(addr), Some(cfg), Some(stride)) if cfg & GC_PE_DEPTH_SUPER_TILED != 0 => with_platform(|p| {
                let bytes = stride as usize * h.next_multiple_of(64) as usize;
                (0..bytes)
                    .step_by(4)
                    .map(|o| u32::from_ne_bytes(*word_at(p, u64::from(addr), o).expect("the depth surface is memory")))
                    .collect()
            }),
            _ => Vec::new(),
        };
        Run { frames, pixels, ts, ts_in_shadow, depth }
    })
}

/// Bytes of the colour TS buffer of a `w` x `h` RGBA8 shadow: one 4-bit
/// entry per 128 bytes of the TILED surface, aligned to 0x100 (Mesa's
/// `etna_screen_resource_alloc_ts` with CACHE128B256BPERLINE, one pipe).
fn ts_len(w: u32, h: u32) -> usize {
    ((w * h * 4 / 128 / 2) as usize).div_ceil(0x100) * 0x100
}

/* ---- what the tests read ------------------------------------------------------------ */

/// The resolve engine's copies of a stream (its fills left out: the depth
/// clear is one).
fn rs_copies(words: &[u32]) -> Vec<RsJob> {
    rs_jobs(words).into_iter().filter(|j| j.clear_control & GC_RS_CLEAR_CONTROL_MODE_ENABLED1 == 0).collect()
}

/// PE_LOGIC_OP's SINGLE_BUFFER at the stream's first draw.
fn single_buffer(words: &[u32]) -> u32 {
    (reg_at_draw(words, GC_PE_LOGIC_OP) >> 8) & 3
}

fn reg_at_draw(words: &[u32], reg: u32) -> u32 {
    at_first_draw(words, reg).unwrap_or_else(|| panic!("register 0x{reg:x} was not written before the draw"))
}

const SUPER: u32 = GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW;
const RGBA8: u32 = GC_RS_FORMAT_A8R8G8B8;

/// `gc_debug_tiled_rt` as it is now.
fn knob() -> i32 {
    // SAFETY: a plain read of an int; every caller holds SERIAL.
    unsafe { core::ptr::addr_of!(yakogl::vivante::backend::gc_debug_tiled_rt).read() }
}

/// Every pixel read back is a different one of the model's: none was lost
/// or written twice on the way.
fn all_different(pixels: &[u8], n: usize) {
    let set: std::collections::BTreeSet<&[u8]> = pixels.chunks(4).collect();
    assert_eq!(set.len(), n, "the pixels read back are not the {n} the model painted");
}

/* ---- the cases ---------------------------------------------------------------------- */

/// (1) Knob off: the depth-tested RGBA8 draw records the stream a run that
/// never touched the knob records, word for word, after a run with the knob
/// on (which took the shadow). The stream of before W4: the storage under
/// SINGLE_BUFFER(1), a linear depth, late depth, no RS copy.
#[test]
fn knob_off_records_the_stream_of_a_knob_never_set() {
    let _g = serial();
    assert_eq!(knob(), 0, "the knob's default");
    let never = draw_scene(64, 64, SCENE);
    let on = draw_scene(64, 64, Scene { knob: Some(true), ..SCENE });
    assert_eq!(single_buffer(on.kick(0)), 2, "the knob-on run took the shadow");
    let off = draw_scene(64, 64, Scene { knob: Some(false), ..SCENE });
    assert_eq!(off.kick(0), never.kick(0), "knob off and knob never set record different words");
    assert_eq!(off.pixels, never.pixels);

    let k = never.kick(0);
    assert_eq!(single_buffer(k), 1, "a linear target: SINGLE_BUFFER(1)");
    assert_eq!(reg_at_draw(k, GC_PE_COLOR_FORMAT) & SUPER, 0);
    assert_eq!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & (GC_PE_DEPTH_SUPER_TILED | GC_PE_DEPTH_EARLY_Z), 0);
    assert!(rs_copies(k).is_empty(), "no RS copy: {:x?}", rs_copies(k));
    all_different(&never.pixels, 64 * 64);
}

/// (2) Knob on: the same draw renders into a TILED shadow (not the storage,
/// page-aligned, SINGLE_BUFFER(2), no super-tiled bit), and the same kick
/// holds the RS tile-in of the storage before the draw and the RS copy back
/// into the storage after it, at Mesa's strides (a tiled side's is its row
/// stride times four, etnaviv_rs.c:84-132). glReadPixels returns what the
/// model's PE painted into the shadow: the pixels of the knob-off run.
///
/// Deliberate break: drop the copy back (`frame_submit`'s untile) and the
/// pixels read back are the tile-in's, all zero.
#[test]
fn knob_on_draws_into_a_tiled_shadow_the_rs_tiles_in_and_copies_back() {
    let _g = serial();
    let off = draw_scene(64, 64, SCENE);
    let storage = reg_at_draw(off.kick(0), pe_pipe_color_addr(0));
    let on = draw_scene(64, 64, Scene { knob: Some(true), ..SCENE });
    let k = on.kick(0);

    let shadow = reg_at_draw(k, pe_pipe_color_addr(0));
    assert_ne!(shadow, storage, "the draw goes to the shadow");
    assert_eq!(shadow & 0xfff, 0, "a page");
    assert_eq!(reg_at_draw(k, pe_pipe_color_addr(1)), shadow, "both pixel pipes");
    assert_eq!(single_buffer(k), 2, "SINGLE_BUFFER(2)");
    assert_eq!(reg_at_draw(k, GC_PE_COLOR_FORMAT) & SUPER, 0, "TILED, not super-tiled");
    assert_eq!(reg_at_draw(k, GC_PE_COLOR_STRIDE), 64 * 4);
    assert_ne!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_SUPER_TILED, 0, "a super-tiled depth surface");

    let jobs = rs_copies(k);
    assert_eq!(jobs.len(), 2, "the tile-in and the copy back: {jobs:x?}");
    let (tile_in, back) = (jobs[0], jobs[1]);
    let draws = draws_at(k);
    assert_eq!(draws.len(), 1);
    assert!(tile_in.at < draws[0] && back.at > draws[0], "tile in, draw, copy back");
    assert_eq!((tile_in.src, tile_in.dst), (storage, shadow));
    assert_eq!(tile_in.config, rs_source_format(RGBA8) | rs_dest_format(RGBA8) | GC_RS_DEST_TILED);
    assert_eq!((tile_in.src_stride, tile_in.dst_stride), (64 * 4, (64 * 4) << 2));
    assert_eq!((back.src, back.dst), (shadow, storage));
    assert_eq!(back.config, rs_source_format(RGBA8) | rs_dest_format(RGBA8) | GC_RS_SOURCE_TILED);
    assert_eq!((back.src_stride, back.dst_stride), ((64 * 4) << 2, 64 * 4));
    for j in [tile_in, back] {
        assert_eq!(j.window, rs_window_width(64) | rs_window_height(64));
    }

    all_different(&on.pixels, 64 * 64);
    assert!(on.pixels == off.pixels, "glReadPixels after the shadow draw differs from the linear draw's");
}

/// (3) Knob on: the shadow draw takes early depth, Mesa's words for a
/// depth-tested, depth-writing draw into a tiled target (golden mode 8,
/// tools/vivante/README.md "early Z"): RA_EARLY_DEPTH 0x05000031 (TEST_ENABLE,
/// no WRITE_DISABLE) and PE_DEPTH_CONFIG with EARLY_Z and DISABLE_ZS
/// (0x05051311, the golden of docs/notes/gc-slow-stream-diff.md row 4).
/// Knob off it is late: 0x15000030, and the PE tests.
#[test]
fn knob_on_the_shadow_draw_takes_early_depth() {
    let _g = serial();
    let off = draw_scene(64, 64, SCENE);
    let on = draw_scene(64, 64, Scene { knob: Some(true), ..SCENE });
    let (pe_off, pe_on) = (reg_at_draw(off.kick(0), GC_PE_DEPTH_CONFIG), reg_at_draw(on.kick(0), GC_PE_DEPTH_CONFIG));
    let (ra_off, ra_on) = (reg_at_draw(off.kick(0), GC_RA_EARLY_DEPTH), reg_at_draw(on.kick(0), GC_RA_EARLY_DEPTH));

    assert_eq!(ra_off, 0x1500_0030, "knob off: late depth, the RA writes nothing");
    assert_eq!(pe_off & (GC_PE_DEPTH_EARLY_Z | GC_PE_DEPTH_DISABLE_ZS), 0);
    assert_eq!(ra_on, 0x0500_0031, "Mesa's RA_EARLY_DEPTH");
    assert_ne!(ra_on & GC_RA_EARLY_DEPTH_TEST_ENABLE, 0);
    assert_eq!(ra_on & GC_RA_EARLY_DEPTH_WRITE_DISABLE, 0);
    assert_eq!(pe_on, pe_off | GC_PE_DEPTH_EARLY_Z | GC_PE_DEPTH_DISABLE_ZS | GC_PE_DEPTH_SUPER_TILED);
    assert_eq!(pe_on, 0x0505_1311);
}

/// (4) Knob on: a draw that does not qualify records the knob-off stream word
/// for word: a 16-bit target (an RGB565 window, the one the GL API makes), no
/// depth test, and the RGBA8888 window.
#[test]
fn draws_that_do_not_qualify_are_recorded_as_with_the_knob_off() {
    let _g = serial();
    for (what, s) in [
        ("an RGB565 window", Scene { target: Target::Window565, ..SCENE }),
        ("no depth test", Scene { depth_test: false, ..SCENE }),
        ("the window", Scene { target: Target::Window, ..SCENE }),
    ] {
        let off = draw_scene(64, 64, Scene { knob: Some(false), ..s });
        let on = draw_scene(64, 64, Scene { knob: Some(true), ..s });
        assert_eq!(on.kick(0), off.kick(0), "{what}: the knob changed the stream");
        assert!(rs_copies(on.kick(0)).is_empty(), "{what}: an RS copy");
        assert_ne!(single_buffer(on.kick(0)), 2, "{what}");
        assert_eq!(on.pixels, off.pixels, "{what}");
    }
    let w = draw_scene(64, 64, Scene { knob: Some(true), target: Target::Window565, ..SCENE });
    assert_eq!(reg_at_draw(w.kick(0), GC_PE_COLOR_FORMAT) & 0xf, GC_PE_FORMAT_R5G6B5, "a 16-bit target in the PE");
}

/// (5) The depth surface keeps its layout. Knob on, three frames: one
/// super-tiled depth surface at one address in every frame, and every
/// frame's kick tiles the storage in and copies it back (nothing carries
/// over a kick, tiled_rt.rs). Knob on only from the second frame: the
/// renderbuffer's depth, drawn linear and live, stays linear, behind a whole
/// depth clear too, so the frames record the knob-off run's words (ds_cache.rs, W3: a live
/// plane is never remapped).
#[test]
fn the_depth_surface_keeps_its_layout() {
    let _g = serial();
    let on = draw_scene(64, 64, Scene { knob: Some(true), frames: 3, ..SCENE });
    let depth = reg_at_draw(on.kick(0), pe_pipe_depth_addr(0));
    for f in 0..3 {
        let k = on.kick(f);
        assert_eq!(reg_at_draw(k, pe_pipe_depth_addr(0)), depth, "frame {f}: the same depth surface");
        assert_ne!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_SUPER_TILED, 0, "frame {f}: super-tiled");
        assert_eq!(single_buffer(k), 2, "frame {f}");
        let jobs = rs_copies(k);
        assert_eq!(jobs.len(), 2, "frame {f}: tile in, copy back: {jobs:x?}");
        assert_ne!(jobs[0].config & GC_RS_DEST_TILED, 0);
        assert_ne!(jobs[1].config & GC_RS_SOURCE_TILED, 0);
    }
    all_different(&on.pixels, 64 * 64);

    let late = draw_scene(64, 64, Scene { knob: Some(false), frames: 3, knob_at: Some((1, true)), ..SCENE });
    let depth = reg_at_draw(late.kick(0), pe_pipe_depth_addr(0));
    for f in 0..3 {
        let k = late.kick(f);
        assert_eq!(reg_at_draw(k, pe_pipe_depth_addr(0)), depth, "frame {f}: the same depth surface");
        assert_eq!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_SUPER_TILED, 0, "frame {f}: still linear");
        assert_eq!(single_buffer(k), 1, "frame {f}: no shadow without a super-tiled depth");
        assert!(rs_copies(k).is_empty(), "frame {f}");
    }
    let off = draw_scene(64, 64, Scene { knob: Some(false), frames: 3, ..SCENE });
    for f in 1..3 {
        assert_eq!(late.kick(f), off.kick(f), "frame {f}: the knob changed the stream");
    }
}

/// Mesa's PE words for a TILED 800x600 RGBA8 target, single-sampled, no
/// blend, all channels written (Mesa 26.2.1, src/gallium/drivers/etnaviv):
///
/// - PE_COLOR_FORMAT = FORMAT(A8R8G8B8): R8G8B8A8_UNORM's PE format is
///   A8B8G8R8 (etnaviv_format.c:155), A8R8G8B8 | RB_SWAP (:55), and
///   `translate_pe_format` keeps PE_FORMAT_MASK of it (:51, :397); with
///   COMPONENTS__MASK (etnaviv_state.c:287-288), no SUPER_TILED (:247, :289,
///   :295-296: the layout is not super-tiled) and OVERWRITE for one sample
///   (:292-293), merged with the blend state's COMPONENTS(0xf) | OVERWRITE
///   (etnaviv_blend.c:168-169): 0x00010f06, the super-tiled golden's
///   0x00112f06 (tools/vivante/README.md, the PE's view) without its two
///   super-tiled bits.
/// - PE_COLOR_STRIDE = level->stride (etnaviv_state.c:302): the padded width
///   (16 for an RS-aligned TILED layout, etnaviv_resource.c:384-385) times 4
///   bytes (:327-329): 3200.
/// - PE_LOGIC_OP's SINGLE_BUFFER = 2 for a 32-bit target that is not linear
///   (etnaviv_state.c:536-539).
///
/// So pe_overwrite.rs (which owns OVERWRITE and COMPONENTS) and pe_zs.rs need
/// no change for this target: the words are Mesa's. Knob off the same target
/// differs in SINGLE_BUFFER only.
#[test]
fn a_tiled_800x600_rgba8_target_has_mesas_pe_words() {
    let _g = serial();
    let on = draw_scene(800, 600, Scene { knob: Some(true), ..SCENE });
    let k = on.kick(0);
    assert_eq!(reg_at_draw(k, GC_PE_COLOR_FORMAT), 0x0001_0f06);
    assert_eq!(
        reg_at_draw(k, GC_PE_COLOR_FORMAT),
        pe_color_format_format(GC_PE_FORMAT_A8R8G8B8) | pe_color_format_components(0xf) | GC_PE_COLOR_FORMAT_OVERWRITE
    );
    assert_eq!(reg_at_draw(k, GC_PE_COLOR_STRIDE), 3200);
    assert_eq!(single_buffer(k), 2);
    assert_eq!(rs_copies(k).len(), 2, "the tile-in and the copy back");
    all_different(&on.pixels, 800 * 600);

    let off = draw_scene(800, 600, Scene { knob: Some(false), ..SCENE });
    let o = off.kick(0);
    assert_eq!(reg_at_draw(o, GC_PE_COLOR_FORMAT), reg_at_draw(k, GC_PE_COLOR_FORMAT));
    assert_eq!(reg_at_draw(o, GC_PE_COLOR_STRIDE), 3200);
    assert_eq!(
        reg_at_draw(o, GC_PE_LOGIC_OP) ^ reg_at_draw(k, GC_PE_LOGIC_OP),
        pe_logic_op_single_buffer(1) ^ pe_logic_op_single_buffer(2),
        "PE_LOGIC_OP differs in SINGLE_BUFFER only"
    );
    assert!(on.pixels == off.pixels);
}

/// (6) Knob on, a frame with the depth test off into the framebuffer whose
/// depth a shadow frame drew super-tiled. Drawn linear it would ask for the
/// linear layout of a live super-tiled surface, which `ds_cache` refuses
/// (GL_INVALID_OPERATION, nothing recorded, its depth clear lost too); so it
/// keeps the shadow and the surface's layout, with late depth (no test).
///
/// Deliberate break: drop `depth_super` from `tiled_rt_spec`'s condition and
/// the second frame is refused.
#[test]
fn a_draw_without_the_depth_test_after_a_shadow_frame_is_drawn() {
    let _g = serial();
    let r = draw_scene(64, 64, Scene { knob: Some(true), frames: 2, depth_test_at: Some((1, false)), ..SCENE });
    assert_eq!(r.frames[1].len(), 1, "the second frame was drawn");
    let k = r.kick(1);
    assert_eq!(draws_at(k).len(), 1);
    assert_eq!(single_buffer(k), 2, "the shadow is kept");
    assert_eq!(reg_at_draw(k, pe_pipe_depth_addr(0)), reg_at_draw(r.kick(0), pe_pipe_depth_addr(0)));
    assert_ne!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_SUPER_TILED, 0, "the depth stays super-tiled");
    assert_eq!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_EARLY_Z, 0, "no early depth without the test");
    assert_eq!(rs_copies(k).len(), 2, "tile in, copy back");
    all_different(&r.pixels, 64 * 64);
}

/* ---- W7: the shadow's colour tile status, programmed but never valid ---------------- */

/// The colour tile-status registers W7 writes (gc-tiled-wire.md W7).
const TS_COLOUR: [u32; 4] =
    [GC_TS_COLOR_STATUS_BASE, GC_TS_COLOR_SURFACE_BASE, GC_TS_COLOR_CLEAR_VALUE, GC_TS_COLOR_CLEAR_VALUE_EXT];

/// Every write to one of [`TS_COLOUR`] in `words`, `(register, value, word index)`.
fn ts_writes(words: &[u32]) -> Vec<(u32, u32, usize)> {
    events(words).into_iter().filter(|(r, _, _)| TS_COLOUR.contains(r)).collect()
}

/// `TS_MEM_CONFIG`'s depth bits (W9: `DEPTH_FAST_CLEAR`, `DEPTH_16BPP`,
/// `DEPTH_AUTO_DISABLE`, and 0x40 `DEPTH_COMPRESSION`, which `regs.rs` does
/// not name). The W7 and W8 scenes clear
/// their DEPTH_COMPONENT16 renderbuffer, which W9 turns into a depth fast
/// clear; the W7 and W8 cases read the colour bits only (`colour_bits`), and
/// the `w9_` cases the depth ones.
const TS_DEPTH_BITS: u32 =
    GC_TS_MEM_CONFIG_DEPTH_FAST_CLEAR | GC_TS_MEM_CONFIG_DEPTH_16BPP | GC_TS_MEM_CONFIG_DEPTH_AUTO_DISABLE | 0x40;

/// The colour TS's (and any other non-depth) bits of a `TS_MEM_CONFIG` value.
fn colour_bits(v: u32) -> u32 {
    v & !TS_DEPTH_BITS
}

/// [`draw_scene`] with the stand-in's memory poisoned (0xa5 bytes, not zero).
fn draw_scene_poisoned(w: u32, h: u32, s: Scene) -> Run {
    with_platform(|p| p.poison = true);
    draw_scene(w, h, s)
}

/// (W7) Knob on: the draw into the tiled shadow programs the shadow's colour
/// tile status in the 128B mode with no compression, never valid: the TS
/// buffer starts right after the shadow's pixels, 0x100-aligned, in the
/// shadow's own allocation; TS_COLOR_SURFACE_BASE names the shadow; the clear
/// value and its `_EXT` half are 0; PE_MEM_CONFIG (COLOR_TS_MODE 0, the 128B
/// mode) and TS_MEM_CONFIG (no fast clear, no compression) stay 0. The words
/// come in Mesa's order (etnaviv_emit.c:586-597): TS_MEM_CONFIG, then the
/// colour TS, with a TS_FLUSH_CACHE before any of them. The back end zeroes
/// the TS buffer itself (every tile "not cleared"), so the stand-in's
/// poisoned memory does not reach it, and the pixels read back are the
/// knob-off run's.
///
/// Deliberate break: drop the CPU zeroing in `tiled_rt::shadow_of` and the
/// TS buffer reads 0xa5.
#[test]
fn w7_the_shadow_draw_programs_its_colour_tile_status_never_valid() {
    let _g = serial();
    for (w, h) in [(64, 64), (800, 600)] {
        let off = draw_scene(w, h, Scene { knob: Some(false), ..SCENE });
        let on = draw_scene_poisoned(w, h, Scene { knob: Some(true), ..SCENE });
        let k = on.kick(0);
        let shadow = reg_at_draw(k, pe_pipe_color_addr(0));
        assert_eq!(single_buffer(k), 2, "{w}x{h}: the draw took the shadow");
        let status = reg_at_draw(k, GC_TS_COLOR_STATUS_BASE);
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_SURFACE_BASE), shadow, "{w}x{h}: the TS covers the shadow");
        assert_eq!(status, shadow + w * h * 4, "{w}x{h}: the TS buffer follows the shadow's pixels");
        assert_eq!(status % 0x100, 0, "{w}x{h}: 0x100-aligned");
        assert!(on.ts_in_shadow, "{w}x{h}: the TS buffer is not inside the shadow's allocation");
        assert_eq!(on.ts.len(), ts_len(w, h));
        assert_eq!(yakogl::vivante::ts::ts_size(w, h, 4, false) as usize, ts_len(w, h), "{w}x{h}: ts.rs's size");
        assert!(on.ts.iter().all(|&b| b == 0), "{w}x{h}: a TS entry is not 'not cleared'");
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_CLEAR_VALUE), 0);
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_CLEAR_VALUE_EXT), 0);
        assert_eq!(
            colour_bits(reg_at_draw(k, GC_TS_MEM_CONFIG)),
            0,
            "{w}x{h}: the TS is never valid, nothing compressed"
        );
        assert_eq!(reg_at_draw(k, GC_PE_MEM_CONFIG), 0, "{w}x{h}: COLOR_TS_MODE(0), the 128B mode");

        let ev = events(k);
        let draw = draws_at(k)[0];
        let ts = ts_writes(k);
        assert_eq!(ts.iter().map(|t| t.0).collect::<Vec<_>>(), TS_COLOUR, "{w}x{h}: one write each, in order");
        let first = ts[0].2;
        assert!(ts.iter().all(|t| t.2 < draw), "{w}x{h}: before the draw");
        let mem_config = ev.iter().rev().find(|e| e.0 == GC_TS_MEM_CONFIG && e.2 < first).expect("TS_MEM_CONFIG");
        let flush = ev.iter().rev().find(|e| e.0 == GC_TS_FLUSH_CACHE && e.2 < first).expect("a TS flush");
        assert!(flush.2 < mem_config.2, "{w}x{h}: TS_FLUSH_CACHE, TS_MEM_CONFIG, then the colour TS");
        assert!(
            ev.iter().all(|e| e.0 != GC_TS_MEM_CONFIG || colour_bits(e.1) == 0),
            "{w}x{h}: TS_MEM_CONFIG's colour bits are always 0"
        );

        all_different(&on.pixels, (w * h) as usize);
        assert!(on.pixels == off.pixels, "{w}x{h}: the pixels differ from the knob-off run's");
    }
}

/// (W7) No other draw gets a tile status: with the knob off the scene's
/// kicks write none of the colour TS registers (and TS_MEM_CONFIG and
/// PE_MEM_CONFIG are 0 at every draw), and with it on neither do the draws
/// that do not take a shadow (a 16-bit window, no depth test, the window),
/// whose streams stay the knob-off ones word for word (test (4)).
#[test]
fn w7_no_tile_status_without_a_shadow() {
    let _g = serial();
    for (what, s) in [
        ("knob off", Scene { knob: Some(false), ..SCENE }),
        ("knob off, three frames", Scene { knob: Some(false), frames: 3, ..SCENE }),
        ("an RGB565 window", Scene { knob: Some(true), target: Target::Window565, ..SCENE }),
        ("no depth test", Scene { knob: Some(true), depth_test: false, ..SCENE }),
        ("the window", Scene { knob: Some(true), target: Target::Window, ..SCENE }),
    ] {
        let r = draw_scene(64, 64, s);
        for (f, frame) in r.frames.iter().enumerate() {
            for k in frame {
                assert!(ts_writes(k).is_empty(), "{what}, frame {f}: a colour TS write: {:x?}", ts_writes(k));
                if !draws_at(k).is_empty() {
                    assert_eq!(reg_at_draw(k, GC_TS_MEM_CONFIG), 0, "{what}");
                    assert_eq!(reg_at_draw(k, GC_PE_MEM_CONFIG), 0, "{what}");
                }
            }
        }
        assert!(r.ts.is_empty(), "{what}");
    }
}

/// (W7) Knob on, three frames: the shadow is kept, so every frame's draw
/// names the same TS buffer, and every frame's kick writes the colour TS
/// words again (a kick starts with the PE group unknown, `dedup`). Knob on
/// only from the second frame (the depth stays linear, test (5)): no shadow,
/// no TS words in any frame.
#[test]
fn w7_the_tile_status_follows_the_shadow_across_frames() {
    let _g = serial();
    let on = draw_scene(64, 64, Scene { knob: Some(true), frames: 3, ..SCENE });
    let status = reg_at_draw(on.kick(0), GC_TS_COLOR_STATUS_BASE);
    for f in 0..3 {
        let k = on.kick(f);
        assert_eq!(ts_writes(k).len(), TS_COLOUR.len(), "frame {f}: the colour TS words");
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_STATUS_BASE), status, "frame {f}: the same TS buffer");
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_SURFACE_BASE), reg_at_draw(k, pe_pipe_color_addr(0)), "frame {f}");
    }
    assert!(on.ts.iter().all(|&b| b == 0), "the TS stays 'not cleared': nothing makes it valid");
    let late = draw_scene(64, 64, Scene { knob: Some(false), frames: 3, knob_at: Some((1, true)), ..SCENE });
    for f in 0..3 {
        assert!(ts_writes(late.kick(f)).is_empty(), "frame {f}: no shadow, no TS");
    }
}

/* ---- W8: the fast colour clear of the shadow, the PE updating its TS, the TS resolve ---- */

/// The clear colour of the W8 scenes.
const RED: [f32; 4] = [1.0, 0.5, 0.25, 1.0];

/// The scene W8 takes: a colour and depth clear, then the quad.
const W8: Scene = Scene { colour: Some(RED), ..SCENE };

/// Where `needle` stands in `hay` as a run of words, if it does.
fn find_run(hay: &[u32], needle: &[u32]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// [`draw_scene`] (poisoned when `poison`) with the model's PE painting only
/// the left half of the target, as a draw that does not cover it.
fn draw_half(w: u32, h: u32, s: Scene, poison: bool) -> Run {
    with_platform(|p| {
        p.paint_cols = Some(w / 2);
        p.poison = poison;
    });
    draw_scene(w, h, s)
}

/// The values every `TS_MEM_CONFIG` write of `words` carries.
fn ts_mem_configs(words: &[u32]) -> Vec<u32> {
    events(words).into_iter().filter(|e| e.0 == GC_TS_MEM_CONFIG).map(|e| e.1).collect()
}

/// (W8) Knob on, a whole colour clear of the shadow and a draw that covers
/// the left half only: the clear is the fast clear of the shadow's colour TS,
/// the words of `tiled_rt::fast_clear` (`rs_clear::colour_fast_clear`, whose
/// TS fill and TS register run tests/gc_ts_fast_clear.rs checks against
/// Mesa's ts-clear golden): one RS fill of the TS buffer with the "cleared"
/// code instead of the shadow's pixels, then TS_MEM_CONFIG COLOR_FAST_CLEAR |
/// COLOR_AUTO_DISABLE, the TS bases, the clear value (the knob-off fill's
/// pixel) and TS_COLOR_AUTO_DISABLE_COUNT. The draw carries the same
/// TS_MEM_CONFIG and clear value, so the PE updates the TS of the tiles it
/// writes: after the frame the TS marks the left half's tiles written and
/// the right half's still cleared. The copy back is the TS-sourced resolve
/// (`tiled_rt::ts_resolve`) behind the flush and the RA-PE stall: the right
/// half reads the clear value from the TS, though the shadow's pixels there
/// were never written (the stand-in's memory is poisoned). glReadPixels
/// returns the knob-off run's pixels.
///
/// Deliberate breaks: leave the draw's TS_MEM_CONFIG 0 (the PE does not
/// update the TS) and the copy back reads the left half as cleared too, so
/// the pixels differ; make `tiled_rt_untile` always the plain copy back and
/// the resolve's words are missing (the model's RS reads the TS whenever
/// TS_MEM_CONFIG names the source, as the draw left it, so the pixels alone
/// do not catch that one); drop the fast clear (`emit_ts_fast_clear`) and the
/// stream fills the shadow's pixels again.
#[test]
fn w8_a_whole_colour_clear_is_the_ts_fast_clear_and_the_copy_back_reads_the_ts() {
    let _g = serial();
    for (w, h) in [(64, 64), (800, 600)] {
        let off = draw_half(w, h, Scene { knob: Some(false), ..W8 }, false);
        let on = draw_half(w, h, Scene { knob: Some(true), ..W8 }, true);
        let (k, ko) = (on.kick(0), off.kick(0));
        let shadow = reg_at_draw(k, pe_pipe_color_addr(0));
        let storage = reg_at_draw(ko, pe_pipe_color_addr(0));
        let ts = reg_at_draw(k, GC_TS_COLOR_STATUS_BASE);
        assert_eq!(single_buffer(k), 2, "{w}x{h}: the draw took the shadow");

        /* the knob-off fill of the storage gives the clear's pixel */
        let fill = rs_jobs(ko).into_iter().find(|j| j.dst == storage).expect("the knob-off colour fill");
        let value = fill.fill;
        let spec = yakogl::vivante::tiled_rt::Spec { gpu: u64::from(storage), w, h, pitch: w * 4 };
        assert_eq!(ts, shadow + yakogl::vivante::tiled_rt::ts_offset(&spec));

        let clear = yakogl::vivante::tiled_rt::fast_clear(&spec, u64::from(shadow), u64::from(ts), value);
        let at = find_run(k, clear.as_slice()).expect("the fast clear's words in the stream");
        let draw = draws_at(k)[0];
        assert!(at < draw, "{w}x{h}: the fast clear before the draw");
        let jobs = rs_jobs(k);
        assert!(jobs.iter().all(|j| j.dst != shadow), "{w}x{h}: nothing fills or tiles in the shadow's pixels");
        let ts_fill = jobs.iter().find(|j| j.dst == ts).expect("the TS fill");
        assert_eq!(ts_fill.fill, yakogl::vivante::ts::TS_CLEAR_VALUE);
        assert_eq!(
            (ts_fill.window & 0xffff) * (ts_fill.window >> 16) * 4,
            ts_len(w, h) as u32,
            "{w}x{h}: the fill writes the TS buffer, not the {} bytes of pixels",
            w * h * 4
        );

        let valid = yakogl::vivante::tiled_rt::TS_MEM_CONFIG_VALID;
        assert_eq!(valid, GC_TS_MEM_CONFIG_COLOR_FAST_CLEAR | GC_TS_MEM_CONFIG_COLOR_AUTO_DISABLE);
        assert_eq!(colour_bits(reg_at_draw(k, GC_TS_MEM_CONFIG)), valid, "{w}x{h}: the PE reads and updates the TS");
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_CLEAR_VALUE), value);
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_CLEAR_VALUE_EXT), value);
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_SURFACE_BASE), shadow);
        assert_eq!(reg_at_draw(k, GC_PE_MEM_CONFIG), 0, "{w}x{h}: the 128B mode");
        let ev = events(k);
        let count = ev.iter().rev().find(|e| e.0 == GC_TS_COLOR_AUTO_DISABLE_COUNT && e.2 < draw);
        assert_eq!(count.map(|e| e.1), Some(yakogl::vivante::ts::auto_disable_count(w, h)), "{w}x{h}");

        let resolve = yakogl::vivante::tiled_rt::ts_resolve(&spec, u64::from(shadow), u64::from(ts), value);
        let r = find_run(k, resolve.as_slice()).expect("the TS-sourced resolve's words in the stream");
        assert!(r > draw, "{w}x{h}: the copy back after the draw");
        let flush = ev.iter().rev().find(|e| e.2 < r && e.0 == GC_GL_FLUSH_CACHE).expect("a flush");
        assert_eq!(flush.1 & (GC_FLUSH_COLOR | GC_FLUSH_DEPTH), GC_FLUSH_COLOR | GC_FLUSH_DEPTH);
        let copies = rs_copies(k);
        assert_eq!(copies.len(), 1, "{w}x{h}: the copy back only, no tile-in: {copies:x?}");
        assert_eq!((copies[0].src, copies[0].dst), (shadow, storage));

        /* the PE updated the TS: the left half's tiles written, the right half's cleared */
        let row_tiles = (w / 4) as usize; /* 4x4 tiles a row of tiles */
        for (n, entry) in on.ts.iter().flat_map(|b| [b & 0xf, b >> 4]).enumerate() {
            let tile = n * 2; /* the first 4x4 tile of the 128-byte entry */
            if tile >= row_tiles * (h / 4) as usize {
                break;
            }
            let x = (tile % row_tiles) as u32 * 4;
            let want = if x < w / 2 { 0 } else { 1 };
            assert_eq!(entry, want, "{w}x{h}: TS entry {n} (x {x})");
        }

        assert!(on.pixels == off.pixels, "{w}x{h}: the pixels differ from the knob-off run's");
        let right = &on.pixels[((w / 2) * 4) as usize..(w * 4) as usize];
        assert!(right.chunks(4).all(|p| p == &on.pixels[(w * 4 - 4) as usize..(w * 4) as usize]));
        assert!(right.iter().all(|&b| b != 0xa5) || value == 0xa5a5_a5a5, "{w}x{h}: the poison reached the storage");
    }
}

/// (W8) The TS is valid only after a fast clear: a scissored clear stays the
/// quad (Mesa's state tracker does too), so the shadow is tiled in, the TS is
/// never made valid, every TS_MEM_CONFIG is 0 and the copy back is the plain
/// one; and with the RS clear off (`gc_debug_rs_clear`) the clear is the
/// quad as well. The pixels are the knob-off run's either way.
#[test]
fn w8_no_fast_clear_no_valid_ts() {
    let _g = serial();
    for (what, s, rs_clear) in [
        ("a scissored clear", Scene { scissor: true, ..W8 }, true),
        ("the RS clear off", W8, false),
        ("a depth-only clear", SCENE, true),
    ] {
        yakogl::vivante::backend::gc_debug_rs_clear(rs_clear);
        let off = draw_scene(64, 64, Scene { knob: Some(false), ..s });
        let on = draw_scene(64, 64, Scene { knob: Some(true), ..s });
        yakogl::vivante::backend::gc_debug_rs_clear(true);
        let k = on.kick(0);
        assert_eq!(single_buffer(k), 2, "{what}: the draw took the shadow");
        assert!(
            ts_mem_configs(k).iter().all(|&v| colour_bits(v) == 0),
            "{what}: a colour TS made valid: {:x?}",
            ts_mem_configs(k)
        );
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_CLEAR_VALUE), 0, "{what}");
        let ts = reg_at_draw(k, GC_TS_COLOR_STATUS_BASE);
        assert!(rs_jobs(k).iter().all(|j| j.dst != ts), "{what}: a TS fill");
        assert!(on.ts.iter().all(|&b| b == 0), "{what}: the TS stays 'not cleared'");
        assert!(on.pixels == off.pixels, "{what}: the pixels differ from the knob-off run's");
    }
}

/// (W8) Knob off, the colour-clearing scene records the stream of a run that
/// never set the knob, after a knob-on run that fast-cleared: no TS register
/// written, no TS_MEM_CONFIG other than 0, the colour clear an RS fill of the
/// storage.
#[test]
fn w8_knob_off_the_colour_clear_is_the_stream_of_a_knob_never_set() {
    let _g = serial();
    let never = draw_scene(64, 64, W8);
    let on = draw_scene(64, 64, Scene { knob: Some(true), ..W8 });
    assert!(ts_mem_configs(on.kick(0)).iter().any(|&v| v != 0), "the knob-on run made its TS valid");
    let off = draw_scene(64, 64, Scene { knob: Some(false), frames: 2, ..W8 });
    assert_eq!(off.kick(0), never.kick(0), "knob off and knob never set record different words");
    for f in 0..2 {
        let k = off.kick(f);
        assert!(ts_writes(k).is_empty(), "frame {f}: a colour TS write");
        assert!(ts_mem_configs(k).iter().all(|&v| v == 0), "frame {f}");
        let storage = reg_at_draw(k, pe_pipe_color_addr(0));
        assert!(rs_jobs(k).iter().any(|j| j.dst == storage), "frame {f}: the storage's fill");
    }
}

/// (W8) Knob on, three frames: every frame opens with a whole colour clear,
/// so every frame fast-clears the same TS again (nothing of its validity
/// carries over a kick: the copy back ends each one), tiles nothing in and
/// copies back through the TS.
#[test]
fn w8_every_frame_fast_clears_again() {
    let _g = serial();
    let on = draw_half(64, 64, Scene { knob: Some(true), frames: 3, ..W8 }, false);
    let off = draw_half(64, 64, Scene { knob: Some(false), frames: 3, ..W8 }, false);
    let ts = reg_at_draw(on.kick(0), GC_TS_COLOR_STATUS_BASE);
    for f in 0..3 {
        let k = on.kick(f);
        assert_eq!(reg_at_draw(k, GC_TS_COLOR_STATUS_BASE), ts, "frame {f}: the same TS");
        assert_eq!(
            colour_bits(reg_at_draw(k, GC_TS_MEM_CONFIG)),
            yakogl::vivante::tiled_rt::TS_MEM_CONFIG_VALID,
            "frame {f}"
        );
        let fills = rs_jobs(k).into_iter().filter(|j| j.dst == ts).count();
        assert_eq!(fills, 1, "frame {f}: one TS fill");
        assert_eq!(rs_copies(k).len(), 1, "frame {f}: the copy back only");
    }
    assert!(on.pixels == off.pixels);
}

/* ---- W9: the fast depth clear of the shadow draw's depth surface, its in-place resolve ---- */

use yakogl::vivante::tiled_rt::{self as trt, DepthTs};

/// The W9 scenes: what each clears, and the D24S8 word of its depth clear
/// (depth 1.0; the stencil byte 0 with no stencil object, `glClearStencil`'s
/// value with one).
const W9_SCENES: [(&str, Scene, u32); 3] = [
    ("a depth clear", Scene { ..SCENE }, 0xffff_ff00),
    ("a colour and depth clear", Scene { ..W8 }, 0xffff_ff00),
    ("a depth and stencil clear", Scene { stencil: true, clear_stencil: Some(0x5a), ..SCENE }, 0xffff_ff5a),
];

/// Write indices of `reg` in `words`.
fn writes_of(words: &[u32], reg: u32) -> Vec<usize> {
    events(words).into_iter().filter(|e| e.0 == reg).map(|e| e.2).collect()
}

/// The depth TS of the stream's first draw, as `tiled_rt` names it.
fn depth_ts_at_draw(k: &[u32], h: u32) -> DepthTs {
    DepthTs {
        surface: reg_at_draw(k, pe_pipe_depth_addr(0)),
        ts: u64::from(reg_at_draw(k, GC_TS_DEPTH_STATUS_BASE)),
        stride: reg_at_draw(k, GC_PE_DEPTH_STRIDE),
        rows: h.next_multiple_of(64),
        clear: reg_at_draw(k, GC_TS_DEPTH_CLEAR_VALUE),
    }
}

/// (W9) Knob on, a whole-word depth clear of the shadow draw's super-tiled,
/// PE-private depth surface (a DEPTH_COMPONENT16 renderbuffer, no stencil
/// object; or a DEPTH24_STENCIL8 one cleared with its stencil), and a draw
/// that covers the left half only:
///
/// - the clear is the fast clear of the surface's depth TS, the words of
///   `tiled_rt::depth_fast_clear` (`rs_clear::depth_fast_clear`, checked
///   against Mesa's golden below): one RS fill of the TS buffer (one byte
///   per 256 of surface, 0x100-aligned) with the "cleared" code, nothing
///   written to the surface, then TS_MEM_CONFIG DEPTH_FAST_CLEAR |
///   DEPTH_AUTO_DISABLE (with the colour TS's bits when the same clear made
///   that valid, W8), the depth TS bases and the D24S8 clear word;
/// - the draw carries the same TS_MEM_CONFIG bits and depth TS words, so the
///   PE reads and updates the depth TS;
/// - the stream's end resolves the surface in place through the TS
///   (`tiled_rt::depth_resolve`, RS_KICKER_INPLACE) behind the colour and
///   depth flush, before the colour copy back: after the frame every pixel
///   the model's PE wrote holds its depth and every other pixel of the
///   padded surface the clear word, though the stand-in's memory was
///   poisoned and nothing filled the surface;
/// - the pixels read back are the knob-off run's, and the knob-off stream
///   has no depth TS word and no in-place resolve.
///
/// Deliberate breaks: drop `ds_ts_settle` from `frame_submit` and the right
/// half keeps the poison; leave the depth bits out of the draw's
/// TS_MEM_CONFIG and the resolve fills the left half's tiles with the clear
/// word as well.
#[test]
fn w9_a_whole_depth_clear_is_the_depth_ts_fast_clear_and_the_stream_resolves_it() {
    use yakogl::vivante::layout::{self, Layout};
    let _g = serial();
    for (w, h) in [(64, 64), (800, 600)] {
        for (what, s, word) in W9_SCENES {
            let off = draw_half(w, h, Scene { knob: Some(false), ..s }, false);
            let on = draw_half(w, h, Scene { knob: Some(true), ..s }, true);
            let (k, ko) = (on.kick(0), off.kick(0));
            let draw = draws_at(k)[0];
            assert_eq!(single_buffer(k), 2, "{w}x{h}, {what}: the draw took the shadow");
            let d = depth_ts_at_draw(k, h);
            assert_eq!(d.clear, word, "{w}x{h}, {what}: the clear word");
            assert_eq!(d.stride, w.next_multiple_of(64) * 4, "{w}x{h}, {what}: the super-tiled stride");
            assert_eq!(d.ts % 0x100, 0, "{w}x{h}, {what}: the TS buffer 0x100-aligned");
            assert_eq!(reg_at_draw(k, GC_TS_DEPTH_SURFACE_BASE), d.surface, "{w}x{h}, {what}");
            let colour = if s.colour.is_some() { trt::TS_MEM_CONFIG_VALID } else { 0 };
            assert_eq!(
                reg_at_draw(k, GC_TS_MEM_CONFIG),
                colour | trt::TS_MEM_CONFIG_DEPTH_VALID,
                "{w}x{h}, {what}: the PE reads and updates the depth TS"
            );
            assert_eq!(reg_at_draw(k, GC_PE_MEM_CONFIG), 0, "{w}x{h}, {what}: DEPTH_TS_MODE(0), the 128B mode");

            let clear = trt::depth_fast_clear(&d, colour);
            let at = find_run(k, clear.as_slice()).expect("the depth fast clear's words in the stream");
            assert!(at < draw, "{w}x{h}, {what}: the fast clear before the draw");
            let jobs = rs_jobs(k);
            assert!(jobs.iter().all(|j| j.dst != d.surface), "{w}x{h}, {what}: an RS job writes the depth surface");
            let fill = jobs.iter().find(|j| u64::from(j.dst) == d.ts).expect("the depth TS fill");
            assert_eq!(fill.fill, yakogl::vivante::ts::TS_CLEAR_VALUE);
            assert_eq!(
                (fill.window & 0xffff) * (fill.window >> 16) * 4,
                trt::depth_ts_bytes(d.stride, d.rows),
                "{w}x{h}, {what}: the fill writes the TS buffer, not the {} bytes of the surface",
                d.stride * d.rows
            );

            let resolve = trt::depth_resolve(&d, colour);
            let r = find_run(k, resolve.as_slice()).expect("the depth TS's in-place resolve in the stream");
            assert!(r > draw, "{w}x{h}, {what}: the resolve after the draw");
            let ev = events(k);
            let flush = ev.iter().rev().find(|e| e.2 < r && e.0 == GC_GL_FLUSH_CACHE).expect("a flush");
            assert_eq!(flush.1 & (GC_FLUSH_COLOR | GC_FLUSH_DEPTH), GC_FLUSH_COLOR | GC_FLUSH_DEPTH);
            assert_eq!(writes_of(k, GC_RS_KICKER_INPLACE).len(), 1, "{w}x{h}, {what}: one in-place resolve");
            let copy_back = rs_copies(k).last().expect("the copy back").at;
            assert!(r < copy_back, "{w}x{h}, {what}: the depth resolved before the colour copy back");

            /* the surface after the frame: the PE's depth where it drew, the
             * clear word everywhere else of the padded surface */
            assert_eq!(on.depth.len() as u32, d.stride * d.rows / 4);
            for y in 0..d.rows {
                for x in 0..d.stride / 4 {
                    let at = layout::depth_offset(Layout::SuperTiled, x, y, 4, d.stride) / 4;
                    let want = if x < w / 2 && y < h { DEPTH_DRAWN } else { word };
                    assert_eq!(on.depth[at], want, "{w}x{h}, {what}: depth ({x},{y})");
                }
            }

            assert!(on.pixels == off.pixels, "{w}x{h}, {what}: the pixels differ from the knob-off run's");
            for reg in
                [GC_TS_DEPTH_STATUS_BASE, GC_TS_DEPTH_SURFACE_BASE, GC_TS_DEPTH_CLEAR_VALUE, GC_RS_KICKER_INPLACE]
            {
                assert!(writes_of(ko, reg).is_empty(), "{w}x{h}, {what}: knob off writes 0x{reg:x}");
            }
            assert!(ts_mem_configs(ko).iter().all(|&v| v == 0), "{w}x{h}, {what}: knob off");
        }
    }
}

/// (W9) No depth TS is made valid where the clear does not cover the whole
/// D24S8 word, or does not go to the RS: a depth-only clear of a
/// DEPTH24_STENCIL8 object (bits 0xeeee: the TS cannot keep the stencil
/// byte, `ts::depth_clear_uses_ts`, as Mesa) stays the plain RS fill of the
/// surface; a scissored clear and a clear with the RS clear off stay the
/// quad. No depth TS word, no TS_MEM_CONFIG depth bit, no in-place resolve;
/// the draw still takes the shadow, and the pixels are the knob-off run's.
#[test]
fn w9_no_depth_fast_clear_no_valid_depth_ts() {
    let _g = serial();
    for (what, s, rs_clear) in [
        ("a depth-only clear of a depth/stencil object", Scene { stencil: true, ..SCENE }, true),
        ("a scissored clear", Scene { scissor: true, ..SCENE }, true),
        ("the RS clear off", SCENE, false),
    ] {
        yakogl::vivante::backend::gc_debug_rs_clear(rs_clear);
        let off = draw_scene(64, 64, Scene { knob: Some(false), ..s });
        let on = draw_scene(64, 64, Scene { knob: Some(true), ..s });
        yakogl::vivante::backend::gc_debug_rs_clear(true);
        let k = on.kick(0);
        assert_eq!(single_buffer(k), 2, "{what}: the draw took the shadow");
        assert!(
            ts_mem_configs(k).iter().all(|&v| v & TS_DEPTH_BITS == 0),
            "{what}: a depth TS made valid: {:x?}",
            ts_mem_configs(k)
        );
        for reg in [GC_TS_DEPTH_STATUS_BASE, GC_TS_DEPTH_AUTO_DISABLE_COUNT, GC_RS_KICKER_INPLACE] {
            assert!(writes_of(k, reg).is_empty(), "{what}: 0x{reg:x} written");
        }
        assert!(on.pixels == off.pixels, "{what}: the pixels differ from the knob-off run's");
    }
    /* the depth-only clear of the depth/stencil object: the plain fill, depth bytes only */
    let on = draw_scene(64, 64, Scene { knob: Some(true), stencil: true, ..SCENE });
    let k = on.kick(0);
    let depth = reg_at_draw(k, pe_pipe_depth_addr(0));
    let fill = rs_jobs(k).into_iter().find(|j| j.dst == depth).expect("the depth surface's RS fill");
    assert_eq!(fill.clear_control & 0xffff, 0xeeee, "depth bytes only");
}

/// (W9) Knob on, three frames: every frame clears the depth again, so every
/// frame's kick fast-clears the same depth TS buffer once and resolves it in
/// place once (nothing of its validity carries over a kick).
#[test]
fn w9_every_frame_fast_clears_and_resolves_its_depth_again() {
    let _g = serial();
    let on = draw_scene(64, 64, Scene { knob: Some(true), frames: 3, ..SCENE });
    let ts = reg_at_draw(on.kick(0), GC_TS_DEPTH_STATUS_BASE);
    for f in 0..3 {
        let k = on.kick(f);
        assert_eq!(reg_at_draw(k, GC_TS_DEPTH_STATUS_BASE), ts, "frame {f}: the same depth TS");
        assert_eq!(writes_of(k, GC_TS_DEPTH_AUTO_DISABLE_COUNT).len(), 1, "frame {f}: one depth fast clear");
        assert_eq!(writes_of(k, GC_RS_KICKER_INPLACE).len(), 1, "frame {f}: one in-place resolve");
    }
    assert!(on.depth.iter().all(|&v| v == DEPTH_DRAWN), "the whole 64x64 target drawn");
}

/// (W9) The depth surface wanted linear after its fast clear: a depth clear
/// and a depth-tested draw that writes no depth (`glDepthMask` off) into the
/// shadow (the TS made valid, the plane still only the clear's value), then
/// a draw into the same framebuffer object with the depth test off. That
/// draw takes no shadow, and its depth surface changes layout in place
/// (`ds_cache::select_in`); so the depth TS is resolved in place first
/// (`backend::ds_ts_before_select`): one in-place resolve between the two
/// draws, the second writes no depth TS bit, and the stream's end resolves
/// nothing more. The surface holds the clear word everywhere though the
/// stand-in's memory was poisoned, which is what the plane's "whole clear"
/// state promises the linear draws after it.
///
/// Deliberate break: drop the call of `ds_ts_before_select` and the linear
/// draw is given the still valid depth TS (the model faults it).
#[test]
fn w9_a_depth_surface_wanted_linear_is_resolved_first() {
    let _g = serial();
    with_platform(|p| p.poison = true);
    let (k, depth) = on_gc7000(64, 64, true, false, || {
        gc_debug_set_tiled_rt(1);
        // SAFETY: plain GL calls; null texel data; QUAD is a static.
        unsafe {
            let (mut t, mut rb, mut fb) = (0, 0, 0);
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 64, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, 64, 64);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
            glViewport(0, 0, 64, 64);
            glUseProgram(program(VS, FS));
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glEnable(GL_DEPTH_TEST);
            glClear(GL_DEPTH_BUFFER_BIT);
            glDepthMask(0);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            glDisable(GL_DEPTH_TEST);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            glFinish();
        }
        no_error("the clear and the draw");
        let k = with_platform(|p| p.kicks.last().cloned().expect("a kick"));
        assert_eq!(with_platform(|p| p.kicks.len()), 1, "one kick");
        let addr = reg_at_draw(&k, pe_pipe_depth_addr(0));
        let bytes = 64 * 4 * 64;
        let depth: Vec<u32> = with_platform(|p| {
            (0..bytes)
                .step_by(4)
                .map(|o| u32::from_ne_bytes(*word_at(p, u64::from(addr), o).expect("memory")))
                .collect()
        });
        (k, depth)
    });
    let clears = writes_of(&k, GC_TS_DEPTH_AUTO_DISABLE_COUNT);
    let resolves = writes_of(&k, GC_RS_KICKER_INPLACE);
    let draws = draws_at(&k);
    assert_eq!((clears.len(), resolves.len(), draws.len()), (1, 1, 2), "one fast clear, one resolve, two draws");
    assert!(clears[0] < draws[0] && draws[0] < resolves[0] && resolves[0] < draws[1], "clear, draw, resolve, draw");
    let ev = events(&k);
    let at = |reg: u32, before: usize| ev.iter().rev().find(|e| e.0 == reg && e.2 < before).map(|e| e.1).unwrap();
    assert_eq!(at(GC_TS_MEM_CONFIG, draws[0]) & TS_DEPTH_BITS, trt::TS_MEM_CONFIG_DEPTH_VALID, "the first reads it");
    assert_eq!(at(GC_TS_MEM_CONFIG, draws[1]) & TS_DEPTH_BITS, 0, "the second draw reads no depth TS");
    assert_eq!(at(GC_PE_DEPTH_CONFIG, draws[1]) & GC_PE_DEPTH_SUPER_TILED, 0, "the depth surface linear now");
    assert!(depth.iter().all(|&v| v == 0xffff_ff00), "the clear word everywhere: {:x?}", &depth[..8]);
}

/// Mesa's words for a 64x64 RGBA8 target and a 64x64 D24S8 one, both TS
/// backed, cleared in one glClear (cs_golden mode 29, `ts-clear.golden`;
/// tests/gc_ts_fast_clear.rs reads the same file).
const TS_CLEAR_GOLDEN: &str = include_str!("../tools/vivante/testdata/ts-clear.golden");

/// The golden's `(register, values)` records.
fn golden_records() -> Vec<(u32, Vec<u32>)> {
    TS_CLEAR_GOLDEN
        .lines()
        .filter(|l| l.starts_with("LOAD_STATE"))
        .map(|l| {
            let mut it = l.split_whitespace().skip(1);
            let reg = u32::from_str_radix(it.next().unwrap().trim_start_matches("0x"), 16).unwrap();
            let vals = it
                .skip_while(|t| !t.starts_with("count="))
                .skip(1)
                .filter(|t| t.starts_with("0x"))
                .map(|t| u32::from_str_radix(&t[2..], 16).unwrap())
                .collect();
            (reg, vals)
        })
        .collect()
}

/// (W9) The depth fast clear the back end records (`tiled_rt::depth_fast_clear`)
/// against Mesa's, for the golden's 64x64 D24S8 target (TS at 0xffff1000,
/// surface at 0xffff2000, depth 0.75, stencil 0x5a): the RS fill of the
/// depth TS is the golden's second fill register for register; the depth TS
/// bases and clear word are the golden's; TS_MEM_CONFIG is the golden's
/// 0x43c3 without the compression bits (the compression open point of
/// gc-tiled-wire.md W8: 0x40, 0x80, 0xf00, 0x4000 masked) and with the
/// core's AUTO_DISABLE bit, which the golden's core lacks (as its
/// TS_DEPTH_AUTO_DISABLE_COUNT: probe arm 1 is that half's board answer).
#[test]
fn w9_the_depth_fast_clear_is_mesas_ts_clear_golden() {
    const COMPRESSION_BITS: u32 = 0x40 | 0x80 | 0xf00 | 0x4000;
    let g = golden_records();
    let golden_reg = |reg: u32| {
        g.iter()
            .flat_map(|(r, v)| v.iter().enumerate().map(move |(i, x)| (r + 4 * i as u32, *x)))
            .find(|(r, _)| *r == reg)
            .unwrap_or_else(|| panic!("the golden lacks 0x{reg:x}"))
            .1
    };
    let d = DepthTs {
        surface: 0xffff_2000,
        ts: 0xffff_1000,
        stride: 64 * 4,
        rows: 64,
        clear: yakogl::vivante::ts::depth_clear_word(yakogl::vivante::ts::DepthFormat::S8Z24, 0.75, 0x5a),
    };
    let words = trt::depth_fast_clear(&d, GC_TS_MEM_CONFIG_COLOR_FAST_CLEAR);
    let mine = events(words.as_slice());

    /* the golden's second RS fill: from its RS_CONFIG after the GL_FLUSH_CACHE between the fills */
    let fills: Vec<usize> = g.iter().enumerate().filter(|(_, r)| r.0 == GC_RS_CONFIG).map(|(i, _)| i).collect();
    let end = fills[1] + g[fills[1]..].iter().position(|(r, v)| *r == GC_RS_SINGLE_BUFFER && v[0] == 0).unwrap();
    let golden_fill: Vec<(u32, u32)> = g[fills[1]..=end]
        .iter()
        .flat_map(|(r, v)| v.iter().enumerate().map(move |(i, x)| (r + 4 * i as u32, *x)))
        .collect();
    assert_eq!(golden_fill[3], (rs_pipe_dest_addr(0), 0xffff_1000), "the golden's depth TS fill");
    let start = mine.iter().position(|e| e.0 == GC_RS_CONFIG).expect("an RS fill");
    let my_fill: Vec<(u32, u32)> = mine[start..start + golden_fill.len()].iter().map(|e| (e.0, e.1)).collect();
    assert_eq!(my_fill, golden_fill, "the depth TS fill");

    let last = |reg: u32| mine.iter().rev().find(|e| e.0 == reg).map(|e| e.1);
    for reg in [GC_TS_DEPTH_STATUS_BASE, GC_TS_DEPTH_SURFACE_BASE, GC_TS_DEPTH_CLEAR_VALUE] {
        assert_eq!(last(reg), Some(golden_reg(reg)), "0x{reg:x}");
    }
    assert_eq!(last(GC_TS_DEPTH_CLEAR_VALUE), Some(0xbfff_ff5a));
    assert_eq!(
        last(GC_TS_MEM_CONFIG).map(|v| v & !GC_TS_MEM_CONFIG_DEPTH_AUTO_DISABLE),
        Some(golden_reg(GC_TS_MEM_CONFIG) & !COMPRESSION_BITS)
    );
    assert_eq!(last(GC_TS_DEPTH_AUTO_DISABLE_COUNT), Some(64 * 64 / 16));
}

/* ---- W12a's no-colour arm: a depth-only pass ---------------------------------------- */

const SAMPLE_FS: &str =
    "precision mediump float;\nuniform sampler2D s;\nvoid main() { gl_FragColor = texture2D(s, vec2(0.5)); }\n";

/// What a depth-only scene left: per frame, the depth pass's kicks and the
/// sampling pass's, and the texture descriptor unit 0 was given in the last
/// sampling pass (read before the run's memory goes).
struct DepthRun {
    depth: Vec<Vec<Vec<u32>>>,
    sample: Vec<Vec<Vec<u32>>>,
    desc: Vec<u32>,
}

impl DepthRun {
    /// The one kick of frame `n`'s depth pass.
    fn depth_kick(&self, n: usize) -> &[u32] {
        assert_eq!(self.depth[n].len(), 1, "frame {n}'s depth pass is one kick");
        &self.depth[n][0]
    }
}

/// `n` words of GPU memory at `gpu`, from the stand-in's allocations.
fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an allocation holds the address");
        let off = (gpu - base) as usize;
        assert!(off + 4 * n <= a.size, "0x{gpu:x}: {n} words past the allocation");
        // SAFETY: the allocation holds `size` bytes.
        let bytes = unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, a.size) };
        bytes[off..off + 4 * n].chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    })
}

/// glmark2 shadow's shape at `w` x `h`: per frame, a depth-only pass (a
/// framebuffer with only a depth texture attached, colour writes off, a depth
/// clear and a depth-tested quad), then a quad into the window that samples
/// the depth texture, each followed by glFinish. `knob` as [`Scene::knob`];
/// `dtpu` the depth-sample mode for the run (`None`: the product default).
fn draw_depth_only(w: u32, h: u32, knob: Option<bool>, dtpu: Option<i32>, frames: u32) -> DepthRun {
    use yakogl::vivante::depth_sample::{gc_debug_set_depth_tpu, DEPTH_TPU_DEFAULT};
    on_gc7000(w, h, false, false, || {
        if let Some(on) = knob {
            gc_debug_set_tiled_rt(on as i32);
        }
        if let Some(m) = dtpu {
            gc_debug_set_depth_tpu(m);
        }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (mut tex, mut fb) = (0, 0);
            // SAFETY: plain GL calls; null texel data; QUAD is a static.
            let (depth_prog, sample_prog) = unsafe {
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                glTexImage2D(
                    GL_TEXTURE_2D,
                    0,
                    GL_DEPTH_COMPONENT24 as GLint,
                    w as GLsizei,
                    h as GLsizei,
                    0,
                    GL_DEPTH_COMPONENT,
                    GL_UNSIGNED_INT,
                    core::ptr::null(),
                );
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glEnableVertexAttribArray(0);
                glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
                (program(VS, FS), program(VS, SAMPLE_FS))
            };
            no_error("setup");
            let (mut depth, mut sample, mut desc) = (Vec::new(), Vec::new(), Vec::new());
            for f in 0..frames {
                let k0 = with_platform(|p| p.kicks.len());
                // SAFETY: plain GL calls.
                unsafe {
                    glBindFramebuffer(GL_FRAMEBUFFER, fb);
                    glViewport(0, 0, w as GLsizei, h as GLsizei);
                    glColorMask(0, 0, 0, 0);
                    glEnable(GL_DEPTH_TEST);
                    glDepthFunc(GL_LEQUAL);
                    glUseProgram(depth_prog);
                    glClear(GL_DEPTH_BUFFER_BIT);
                    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                    glFinish();
                }
                no_error(&format!("frame {f}: the depth pass"));
                let k1 = with_platform(|p| p.kicks.len());
                // SAFETY: plain GL calls.
                unsafe {
                    glBindFramebuffer(GL_FRAMEBUFFER, 0);
                    glColorMask(1, 1, 1, 1);
                    glDisable(GL_DEPTH_TEST);
                    glUseProgram(sample_prog);
                    glActiveTexture(GL_TEXTURE0);
                    glBindTexture(GL_TEXTURE_2D, tex);
                    glUniform1i(glGetUniformLocation(sample_prog, c"s".as_ptr()), 0);
                    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                    glFinish();
                }
                no_error(&format!("frame {f}: the sampling pass"));
                let (d, s) = with_platform(|p| (p.kicks[k0..k1].to_vec(), p.kicks[k1..].to_vec()));
                let last = s.last().expect("the sampling pass made a kick");
                let addr = events(last)
                    .iter()
                    .rev()
                    .find(|(r, _, _)| *r == nte_descriptor_addr(0))
                    .map(|(_, v, _)| *v)
                    .expect("unit 0's descriptor address");
                desc = words_at(u64::from(addr), GC_TEXDESC_BYTES / 4);
                depth.push(d);
                sample.push(s);
            }
            DepthRun { depth, sample, desc }
        }));
        gc_debug_set_depth_tpu(DEPTH_TPU_DEFAULT);
        r.unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// The descriptor word at register offset `reg` (`GC_TEXDESC_*`).
fn desc_word(d: &[u32], reg: u32) -> u32 {
    d[reg as usize / 4]
}

/// (7) A depth-only pass (no colour target; glmark2 shadow's into a depth
/// texture), knob off: the stream of a run that never set the knob, word for
/// word, with its depth surface row-linear under SINGLE_BUFFER(1) and late
/// depth (`ds_cache::pe_private` refuses a depth texture, and nothing else
/// asks for a layout). Knob on (W12a's no-colour arm,
/// `backend::depth_only_tiled`): the same writes in the same places, except
/// three words: PE_DEPTH_CONFIG gains SUPER_TILED, EARLY_Z and DISABLE_ZS,
/// RA_EARLY_DEPTH is Mesa's early-depth word (0x05000031, as the shadow
/// draw's of case (3): Mesa allows early depth with no colour buffer,
/// etnaviv_state.c:1005-1023), and PE_LOGIC_OP's SINGLE_BUFFER is 2 (Mesa's
/// for its dummy target, :536-539). The same depth surface, the same dummy
/// colour surface, no RS copy and no shadow.
///
/// Deliberate break: drop `depth_only` from `draw_one`'s `ds_layout` and the
/// knob-on depth pass is the knob-off one.
#[test]
fn a_depth_only_pass_takes_a_super_tiled_depth_and_early_depth() {
    let _g = serial();
    let never = draw_depth_only(64, 64, None, None, 1);
    let off = draw_depth_only(64, 64, Some(false), None, 1);
    let on = draw_depth_only(64, 64, Some(true), None, 1);
    assert_eq!(off.depth, never.depth, "knob off and knob never set: the depth passes differ");
    assert_eq!(off.sample, never.sample, "knob off and knob never set: the sampling passes differ");

    let (k_off, k_on) = (off.depth_kick(0), on.depth_kick(0));
    assert_eq!(draws_at(k_off).len(), 1);
    assert_eq!(single_buffer(k_off), 1);
    assert_eq!(reg_at_draw(k_off, GC_PE_DEPTH_CONFIG) & (GC_PE_DEPTH_SUPER_TILED | GC_PE_DEPTH_EARLY_Z), 0);
    assert_eq!(reg_at_draw(k_off, GC_RA_EARLY_DEPTH), 0x1500_0030, "knob off: late depth");

    assert_eq!(single_buffer(k_on), 2, "SINGLE_BUFFER(2), Mesa's for its dummy target");
    let pe_on = reg_at_draw(k_on, GC_PE_DEPTH_CONFIG);
    let pe_off = reg_at_draw(k_off, GC_PE_DEPTH_CONFIG);
    assert_eq!(pe_on, pe_off | GC_PE_DEPTH_SUPER_TILED | GC_PE_DEPTH_EARLY_Z | GC_PE_DEPTH_DISABLE_ZS);
    assert_eq!(reg_at_draw(k_on, GC_RA_EARLY_DEPTH), 0x0500_0031, "Mesa's RA_EARLY_DEPTH");
    for reg in [pe_pipe_color_addr(0), pe_pipe_depth_addr(0), GC_PE_COLOR_STRIDE, GC_PE_DEPTH_STRIDE] {
        assert_eq!(reg_at_draw(k_on, reg), reg_at_draw(k_off, reg), "register 0x{reg:x}");
    }
    assert_eq!(reg_at_draw(k_on, GC_PE_COLOR_STRIDE), 0, "the dummy colour surface, never written");
    assert!(rs_copies(k_on).is_empty(), "no RS copy: {:x?}", rs_copies(k_on));

    /* the same writes at the same places but those three words */
    let (e_off, e_on) = (events(k_off), events(k_on));
    assert_eq!(e_off.len(), e_on.len(), "the knob changed the depth pass's shape");
    let changed: std::collections::BTreeSet<u32> = e_off
        .iter()
        .zip(&e_on)
        .inspect(|(a, b)| assert_eq!((a.0, a.2), (b.0, b.2), "the knob moved a write"))
        .filter(|(a, b)| a.1 != b.1)
        .map(|(a, _)| a.0)
        .collect();
    let want: std::collections::BTreeSet<u32> =
        [GC_PE_DEPTH_CONFIG, GC_RA_EARLY_DEPTH, GC_PE_LOGIC_OP].into_iter().collect();
    assert_eq!(changed, want, "the registers the knob changed");
}

/// (8) The pass after it samples the depth texture straight from the
/// super-tiled surface, under the depth-sample product default (dtpu mode 4):
/// D24X8 with TILED addressing and HALIGN SUPER_TILED at the depth surface's
/// own address (`depth_sample::tiled_view_binding`), where knob off it
/// samples the row-linear surface (LINEAR addressing, no HALIGN). The
/// sampling pass's kicks are as many as knob off's: no CPU depth resolve and
/// no RS copy. Three frames: the surface keeps its layout and address.
///
/// Deliberate break: drop the `tiled_view` arm of `depth_sample::binding`
/// and the knob-on sampling pass is refused (GL_INVALID_OPERATION).
#[test]
fn the_super_tiled_depth_is_sampled_in_place() {
    let _g = serial();
    let off = draw_depth_only(64, 64, Some(false), None, 3);
    let on = draw_depth_only(64, 64, Some(true), None, 3);
    let depth = reg_at_draw(on.depth_kick(0), pe_pipe_depth_addr(0));
    for f in 0..3 {
        let k = on.depth_kick(f);
        assert_eq!(reg_at_draw(k, pe_pipe_depth_addr(0)), depth, "frame {f}: the same depth surface");
        assert_ne!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_SUPER_TILED, 0, "frame {f}: super-tiled");
        assert_ne!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_EARLY_Z, 0, "frame {f}: early depth");
        assert_eq!(on.sample[f].len(), off.sample[f].len(), "frame {f}: the sampling pass's kicks");
        for s in &on.sample[f] {
            assert!(rs_copies(s).is_empty(), "frame {f}: an RS copy in the sampling pass");
        }
    }

    let c0 = desc_word(&on.desc, GC_TEXDESC_CONFIG0);
    let c1 = desc_word(&on.desc, GC_TEXDESC_CONFIG1);
    assert_eq!((c0 >> 20) & 3, GC_TEX_ADDRESSING_TILED, "TILED addressing");
    assert_eq!((c1 >> 26) & 7, GC_TEXTURE_HALIGN_SUPER_TILED, "HALIGN SUPER_TILED");
    assert_eq!(c0 & texdesc_format(0x1f), texdesc_format(0x11), "TEXTURE_FORMAT_D24X8");
    assert_eq!(desc_word(&on.desc, texdesc_lod_addr(0)), depth, "level 0 is the depth surface itself");
    assert_eq!(desc_word(&on.desc, GC_TEXDESC_LINEAR_STRIDE), 64 * 4);
    assert_eq!(desc_word(&on.desc, GC_TEXDESC_SLICE), 64 * 4 * 64, "a 64x64-padded level");

    let o0 = desc_word(&off.desc, GC_TEXDESC_CONFIG0);
    assert_eq!((o0 >> 20) & 3, GC_TEX_ADDRESSING_LINEAR, "knob off: the row-linear view");
    assert_eq!(desc_word(&off.desc, texdesc_lod_addr(0)), depth, "knob off: the same surface");
}

/// (9) The depth-sample modes that do not sample a super-tiled surface in
/// place: mode 0 and mode 2 (the raw row-linear bytes) leave it to the CPU
/// resolve, which reads that layout (`ds_cache::resolve_depth`), and mode 3's
/// RS copy takes a linear surface only, so it falls back the same way. Each
/// still draws (no GL error, `draw_depth_only` checks) with the depth pass
/// super-tiled, and its sampling pass reads the GL core's resolved texels,
/// not the surface (level 0 elsewhere).
#[test]
fn other_depth_sample_modes_fall_back_to_the_cpu_resolve() {
    use yakogl::vivante::depth_sample::{DEPTH_TPU_OFF, DEPTH_TPU_RAW8888, DEPTH_TPU_RSCOPY};
    let _g = serial();
    for mode in [DEPTH_TPU_OFF, DEPTH_TPU_RAW8888, DEPTH_TPU_RSCOPY] {
        let on = draw_depth_only(64, 64, Some(true), Some(mode), 2);
        for f in 0..2 {
            let k = on.depth_kick(f);
            assert_ne!(reg_at_draw(k, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_SUPER_TILED, 0, "mode {mode}, frame {f}");
        }
        let depth = reg_at_draw(on.depth_kick(1), pe_pipe_depth_addr(0));
        assert_ne!(
            desc_word(&on.desc, texdesc_lod_addr(0)),
            depth,
            "mode {mode}: the resolved texels, not the surface"
        );
    }
}

/// (10) `ds_cache::depth_only_tiled_ok`, the predicate of the arm: no colour
/// surface, scale 1, a depth plane, no window plane, no stencil but the depth
/// object's own. A depth texture (bit 30) qualifies, unlike
/// `ds_cache::pe_private`, which stays as it was.
#[test]
fn the_depth_only_predicate() {
    use yakogl::backend::GlesDraw;
    use yakogl::vivante::ds_cache::{depth_only_tiled_ok, pe_private};
    const TEX: u32 = 1 << 30;
    const WIN: u32 = 1 << 31;
    let d = GlesDraw { depth_id: TEX | 5, ..GlesDraw::ZERO };
    assert!(depth_only_tiled_ok(&d, 1), "a depth texture with no colour target");
    assert!(!pe_private(&d, 1), "pe_private still refuses a depth texture");
    assert!(depth_only_tiled_ok(&GlesDraw { depth_id: 5, ..d }, 1), "a depth renderbuffer");
    assert!(depth_only_tiled_ok(&GlesDraw { stencil_id: TEX | 5, ..d }, 1), "its own stencil");
    assert!(!depth_only_tiled_ok(&d, 2), "the 4x scratch");
    assert!(!depth_only_tiled_ok(&GlesDraw { target_gpu: 0x1000, ..d }, 1), "a colour target");
    assert!(!depth_only_tiled_ok(&GlesDraw { depth_id: 0, ..d }, 1), "no depth");
    assert!(!depth_only_tiled_ok(&GlesDraw { depth_id: WIN | 1, stencil_id: WIN | 1, ..d }, 1), "the window");
    assert!(!depth_only_tiled_ok(&GlesDraw { stencil_id: 6, ..d }, 1), "another stencil object");
}

/* ---- W12a's shadow arm: a depth texture under a tiled colour shadow ----------------- */

/// What a [`draw_shadow_depth_texture`] run left: per frame, the colour
/// pass's kicks and the sampling pass's; the last sampling pass's texture
/// descriptor of unit 0 and the first `w` x `h` words of its level 0; and
/// the colour pass's depth surface (its address, `PE_DEPTH_CONFIG`,
/// `PE_DEPTH_STRIDE` and its words, the 64-aligned rows), all read before
/// the run's memory goes.
struct ShadowDepthRun {
    pass: Vec<Vec<Vec<u32>>>,
    sample: Vec<Vec<Vec<u32>>>,
    desc: Vec<u32>,
    level0: Vec<u32>,
    depth_addr: u32,
    depth_config: u32,
    depth_stride: u32,
    depth: Vec<u32>,
}

impl ShadowDepthRun {
    /// The one kick of frame `n`'s colour pass.
    fn pass_kick(&self, n: usize) -> &[u32] {
        assert_eq!(self.pass[n].len(), 1, "frame {n}'s colour pass is one kick");
        &self.pass[n][0]
    }
}

/// The depth texel `(x, y)` of [`draw_shadow_depth_texture`]'s upload: a
/// different 24-bit depth (in the top bits of the 32-bit word) at every
/// texel of a 64x64 texture.
fn seed_texel(x: u32, y: u32) -> u32 {
    ((y * 64 + x) * 4093 + 7) << 8
}

/// glmark2 refract's shape at `w` x `h`: a framebuffer with an RGBA8 colour
/// texture and a depth texture (DEPTH_COMPONENT24, its texels uploaded by the
/// CPU, [`seed_texel`]); per frame, a depth-tested quad into it (no clear,
/// so the depth surface holds the uploaded texels: the model's PE writes no
/// depth without a depth TS), then a quad into the window that samples the
/// depth texture, each followed by glFinish. `knob` as [`Scene::knob`];
/// `dtpu` the depth-sample mode.
fn draw_shadow_depth_texture(w: u32, h: u32, knob: bool, dtpu: i32, frames: u32) -> ShadowDepthRun {
    use yakogl::vivante::depth_sample::{gc_debug_set_depth_tpu, DEPTH_TPU_DEFAULT};
    on_gc7000(w, h, true, false, || {
        gc_debug_set_tiled_rt(knob as i32);
        gc_debug_set_depth_tpu(dtpu);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let texels: Vec<u32> = (0..h).flat_map(|y| (0..w).map(move |x| seed_texel(x, y))).collect();
            let (mut colour, mut tex, mut fb) = (0, 0, 0);
            // SAFETY: plain GL calls; `texels` holds w x h words; QUAD is a static.
            let (pass_prog, sample_prog) = unsafe {
                glGenTextures(1, &mut colour);
                glBindTexture(GL_TEXTURE_2D, colour);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                let (fw, fh) = (w as GLsizei, h as GLsizei);
                glTexImage2D(
                    GL_TEXTURE_2D,
                    0,
                    GL_RGBA as GLint,
                    fw,
                    fh,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    core::ptr::null(),
                );
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                glTexImage2D(
                    GL_TEXTURE_2D,
                    0,
                    GL_DEPTH_COMPONENT24 as GLint,
                    fw,
                    fh,
                    0,
                    GL_DEPTH_COMPONENT,
                    GL_UNSIGNED_INT,
                    texels.as_ptr().cast(),
                );
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glEnableVertexAttribArray(0);
                glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
                (program(VS, FS), program(VS, SAMPLE_FS))
            };
            no_error("setup");
            let (mut pass, mut sample, mut desc, mut level0) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for f in 0..frames {
                let k0 = with_platform(|p| p.kicks.len());
                // SAFETY: plain GL calls.
                unsafe {
                    glBindFramebuffer(GL_FRAMEBUFFER, fb);
                    glViewport(0, 0, w as GLsizei, h as GLsizei);
                    glEnable(GL_DEPTH_TEST);
                    glDepthFunc(GL_LEQUAL);
                    glUseProgram(pass_prog);
                    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                    glFinish();
                }
                no_error(&format!("frame {f}: the colour pass"));
                let k1 = with_platform(|p| p.kicks.len());
                // SAFETY: plain GL calls.
                unsafe {
                    glBindFramebuffer(GL_FRAMEBUFFER, 0);
                    glDisable(GL_DEPTH_TEST);
                    glUseProgram(sample_prog);
                    glActiveTexture(GL_TEXTURE0);
                    glBindTexture(GL_TEXTURE_2D, tex);
                    glUniform1i(glGetUniformLocation(sample_prog, c"s".as_ptr()), 0);
                    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                    glFinish();
                }
                no_error(&format!("frame {f}: the sampling pass"));
                let (d, s) = with_platform(|p| (p.kicks[k0..k1].to_vec(), p.kicks[k1..].to_vec()));
                let last = s.last().expect("the sampling pass made a kick");
                let addr = events(last)
                    .iter()
                    .rev()
                    .find(|(r, _, _)| *r == nte_descriptor_addr(0))
                    .map(|(_, v, _)| *v)
                    .expect("unit 0's descriptor address");
                desc = words_at(u64::from(addr), GC_TEXDESC_BYTES / 4);
                level0 = words_at(u64::from(desc_word(&desc, texdesc_lod_addr(0))), (w * h) as usize);
                pass.push(d);
                sample.push(s);
            }
            let k = pass.last().and_then(|p: &Vec<Vec<u32>>| p.first()).expect("a colour pass kick").clone();
            let (depth_addr, depth_config, depth_stride) = (
                reg_at_draw(&k, pe_pipe_depth_addr(0)),
                reg_at_draw(&k, GC_PE_DEPTH_CONFIG),
                reg_at_draw(&k, GC_PE_DEPTH_STRIDE),
            );
            let depth = words_at(u64::from(depth_addr), (depth_stride / 4 * h.next_multiple_of(64)) as usize);
            ShadowDepthRun { pass, sample, desc, level0, depth_addr, depth_config, depth_stride, depth }
        }));
        gc_debug_set_depth_tpu(DEPTH_TPU_DEFAULT);
        r.unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// (11) W12a's shadow arm (`ds_cache::shadow_depth_tiled_ok`, in
/// `backend::tiled_rt_spec`): a depth-tested draw into an RGBA8 texture with
/// a depth texture, glmark2 refract's 1600x1200 pass. Knob off: no shadow,
/// the depth surface row-linear. Knob on: the draw takes the TILED shadow
/// (SINGLE_BUFFER(2), an RS copy back) with early depth and a super-tiled
/// depth surface, which gets no depth tile status (W12b's, after W9's board
/// check: `backend::ds_fast_clear_of`). The CPU wrote the depth texels, and
/// the surface holds each one at its `layout::depth_offset` (the PE's
/// `Interleaved` order, case 247 mode 1) where knob off holds it in its row:
/// texel for texel the same depth.
///
/// Resolved: under dtpu mode 0 (the CPU resolve) the sampling pass's level 0
/// holds the same texels knob off and on, every one different. Sampled: under
/// the product default (dtpu mode 4) the sampling pass reads the super-tiled
/// surface itself (D24X8, TILED addressing, HALIGN SUPER_TILED at the
/// surface's address, `depth_sample::tiled_view_binding`), as many kicks as
/// knob off and no RS copy in it. Whether the texture unit walks that surface
/// in the `Interleaved` order is a board question (gc-tiled-wire.md W12).
///
/// Deliberate break: put `pe_private` back for `shadow_depth_tiled_ok` in
/// `tiled_rt_spec` and the knob-on pass takes no shadow.
#[test]
fn w12a_a_depth_texture_under_a_tiled_shadow_is_super_tiled_resolved_and_sampled_as_linear() {
    use yakogl::vivante::depth_sample::{DEPTH_TPU_D24X8_FLUSH, DEPTH_TPU_OFF};
    use yakogl::vivante::layout::{depth_offset, Layout};
    let _g = serial();
    let (w, h) = (64, 64);
    for mode in [DEPTH_TPU_OFF, DEPTH_TPU_D24X8_FLUSH] {
        let off = draw_shadow_depth_texture(w, h, false, mode, 2);
        let on = draw_shadow_depth_texture(w, h, true, mode, 2);
        for f in 0..2 {
            let (k_off, k_on) = (off.pass_kick(f), on.pass_kick(f));
            assert_eq!(single_buffer(k_off), 1, "mode {mode}, frame {f}: knob off, no shadow");
            assert!(rs_copies(k_off).is_empty(), "mode {mode}, frame {f}: knob off, no RS copy");
            assert_eq!(single_buffer(k_on), 2, "mode {mode}, frame {f}: the tiled shadow");
            let copies = rs_copies(k_on);
            assert!(
                copies.last().is_some_and(|j| j.config & GC_RS_SOURCE_TILED != 0),
                "mode {mode}, frame {f}: the shadow's copy back: {copies:x?}"
            );
            let pe = reg_at_draw(k_on, GC_PE_DEPTH_CONFIG);
            assert_ne!(pe & GC_PE_DEPTH_SUPER_TILED, 0, "mode {mode}, frame {f}: super-tiled depth");
            assert_ne!(pe & GC_PE_DEPTH_EARLY_Z, 0, "mode {mode}, frame {f}: early depth");
            assert!(
                writes_of(k_on, GC_TS_DEPTH_STATUS_BASE).is_empty(),
                "mode {mode}, frame {f}: a depth texture gets no depth TS"
            );
            assert_eq!(on.sample[f].len(), off.sample[f].len(), "mode {mode}, frame {f}: the sampling pass's kicks");
        }
        assert_eq!(off.depth_config & GC_PE_DEPTH_SUPER_TILED, 0, "mode {mode}: knob off, row-linear depth");
        assert_eq!(on.depth_stride, off.depth_stride, "mode {mode}");
        for y in 0..h {
            for x in 0..w {
                let lin = ((y * off.depth_stride) / 4 + x) as usize;
                let sup = depth_offset(Layout::SuperTiled, x, y, 4, on.depth_stride) / 4;
                assert_eq!(on.depth[sup], off.depth[lin], "mode {mode}: depth ({x},{y})");
                /* through the GL core's float texels: within one step of 24 bits */
                let d = (off.depth[lin] >> 8).abs_diff(seed_texel(x, y) >> 8);
                assert!(d <= 1, "mode {mode}: ({x},{y}) is the upload: {:x}", off.depth[lin]);
            }
        }
        if mode == DEPTH_TPU_OFF {
            assert_eq!(on.level0, off.level0, "the CPU resolve's texels, knob off and on");
            let set: std::collections::BTreeSet<u32> = on.level0.iter().copied().collect();
            assert_eq!(set.len(), (w * h) as usize, "every resolved texel is a different depth");
            assert_ne!(desc_word(&on.desc, texdesc_lod_addr(0)), on.depth_addr, "the resolved texels, not the surface");
        } else {
            for s in on.sample.iter().flatten() {
                assert!(rs_copies(s).is_empty(), "an RS copy in the sampling pass");
            }
            let c0 = desc_word(&on.desc, GC_TEXDESC_CONFIG0);
            let c1 = desc_word(&on.desc, GC_TEXDESC_CONFIG1);
            assert_eq!((c0 >> 20) & 3, GC_TEX_ADDRESSING_TILED, "TILED addressing");
            assert_eq!((c1 >> 26) & 7, GC_TEXTURE_HALIGN_SUPER_TILED, "HALIGN SUPER_TILED");
            assert_eq!(desc_word(&on.desc, texdesc_lod_addr(0)), on.depth_addr, "level 0 is the depth surface");
            let o0 = desc_word(&off.desc, GC_TEXDESC_CONFIG0);
            assert_eq!((o0 >> 20) & 3, GC_TEX_ADDRESSING_LINEAR, "knob off: the row-linear view");
            assert_eq!(desc_word(&off.desc, texdesc_lod_addr(0)), off.depth_addr, "knob off: the surface");
        }
    }
}

/// (12) The knob off, the shadow arm's draw records the stream of a run
/// that never set the knob: W12a changes nothing with it off.
#[test]
fn w12a_knob_off_a_depth_texture_pass_is_the_stream_of_before() {
    use yakogl::vivante::depth_sample::DEPTH_TPU_DEFAULT;
    let _g = serial();
    let a = draw_shadow_depth_texture(64, 64, false, DEPTH_TPU_DEFAULT, 1);
    let b = draw_shadow_depth_texture(64, 64, false, DEPTH_TPU_DEFAULT, 1);
    assert_eq!(a.pass, b.pass, "the knob-off colour pass is not stable");
    assert_eq!(a.sample, b.sample);
    assert_eq!(single_buffer(a.pass_kick(0)), 1);
    assert_eq!(reg_at_draw(a.pass_kick(0), GC_PE_DEPTH_CONFIG) & (GC_PE_DEPTH_SUPER_TILED | GC_PE_DEPTH_EARLY_Z), 0);
}

/// (13) `ds_cache::shadow_depth_tiled_ok`, the shadow arm's predicate: what
/// `pe_private` takes, and also a depth texture (bit 30) at scale 1 with its
/// own stencil or none; never the window's planes, the 4x scratch, no depth
/// or another stencil object beside a depth texture.
#[test]
fn the_shadow_depth_predicate() {
    use yakogl::backend::GlesDraw;
    use yakogl::vivante::ds_cache::{pe_private, shadow_depth_tiled_ok};
    const TEX: u32 = 1 << 30;
    const WIN: u32 = 1 << 31;
    let d = GlesDraw { target_gpu: 0x1000, depth_id: TEX | 5, ..GlesDraw::ZERO };
    assert!(shadow_depth_tiled_ok(&d, 1), "a depth texture beside a colour target");
    assert!(!pe_private(&d, 1));
    let rb = GlesDraw { depth_id: 5, stencil_id: 6, ..d };
    assert!(pe_private(&rb, 1) && shadow_depth_tiled_ok(&rb, 1), "renderbuffers, as pe_private");
    assert!(shadow_depth_tiled_ok(&GlesDraw { stencil_id: TEX | 5, ..d }, 1), "its own stencil");
    assert!(!shadow_depth_tiled_ok(&d, 2), "the 4x scratch");
    assert!(!shadow_depth_tiled_ok(&GlesDraw { depth_id: 0, ..d }, 1), "no depth");
    assert!(!shadow_depth_tiled_ok(&GlesDraw { depth_id: WIN | 1, stencil_id: WIN | 1, ..d }, 1), "the window");
    assert!(!shadow_depth_tiled_ok(&GlesDraw { stencil_id: 6, ..d }, 1), "another stencil object");
}
