// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the dEQP-GLES3 `fragment_out.random`
//! cases that failed on the X2 at 622b54b4 (issue #24, slice
//! `tools/cts/log/2026-12-28-x2-gles3-622b54b4-rows19-21/`, "Image
//! comparison failed" in the a6ce30fe slices): random.0, 11, 17, 27, 31, 33,
//! 41, 43, 64, 71 and 72, each replayed through the GL core as
//! es3fFragmentOutputTests.cpp `FragmentOutputCase` issues it (its program,
//! its 128x64 renderbuffers, `glDrawBuffers`, client-array attributes,
//! `glDrawElements`, one `glReadPixels` an attachment with dEQP's transfer
//! format).
//!
//! The cause: `emit_pe_state` (src/vivante/backend.rs) took the draw's
//! colour mask without alpha when the frame target -- draw slot 0 -- has no
//! alpha (`GlesDraw::target_alpha_bits` 0: R32UI, RG32I, R16I, RG8I, RG8UI,
//! RGB8, RG16F, RG16I) and gave that mask to **every** hardware target. So
//! the alpha of each other attachment, and the A lane of an RGBA32I/UI
//! target's B,A plane, was never written. Every one of the 11 cases has an
//! alpha-less attachment 0 and a later attachment whose alpha dEQP compares
//! (a four-component output into RGBA8I/UI, RGBA16I/UI, RGBA32I/UI,
//! RGB10_A2 or SRGB8_ALPHA8). The mask without alpha is now slot 0's alone.
//!
//! random.33 (RGB8, RG16UI, RGB5_A1, RGBA16UI) is in the list for its
//! masks: its RT1-3 lost alpha the same way, but the one alpha dEQP reads
//! there is RGB5_A1's 1-bit channel, compared at a threshold of 1.0, so the
//! lost alpha alone cannot fail it; what the board's PE does with those
//! masked (non-OVERWRITE) stores is the X2 rerun's to show.
//!
//! The stand-in GPU: at the GL core's draw the vertex program runs for
//! vertex 0 and the fragment program on what `link()` paired, in the
//! lane-faithful interpreter of `tests/common` (every attribute here is the
//! same at every vertex, so a smooth and a flat varying hold the same
//! value); at each DRAW of a submitted stream every hardware target RT_COUNT
//! enables stores the register PS_OUTPUT_REG(2) names, converted to its PE
//! format, under its COMPONENTS mask, linear or 4x4-tiled as PE_LOGIC_OP's
//! SINGLE_BUFFER says. The back end untiles the shadows when the kick
//! retires and the GL core reads each attachment back. What the board's PE
//! stores is the X2 rerun's to show; this pins what the back end asks of it.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_fragout_random
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run, Run};
use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::{ShcShader, ShcVivIo, SHC_VIV_CONST_LITERAL, SHC_VIV_NO_REG};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store and the back end are process-global.
static STORE: Mutex<()> = Mutex::new(());

/// dEQP's attachment size for every random case.
const W: u32 = 128;
const H: u32 = 64;

/* ---- the stand-in OSAL: host memory and a pixel engine that stores ------- */

/// One hardware target a DRAW stored: its PE format, COMPONENTS mask and the
/// register word the mask came in (PE_COLOR_FORMAT for target 0,
/// PE_HALTI5_RT_COLORMASK for the others), OVERWRITE bit included.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stored {
    format: u32,
    mask: u32,
    word: u32,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The register state, as every stream so far has written it.
    state: HashMap<u32, u32>,
    /// The fragment register file of the draw the GL core handed over last.
    frag: Option<Vec<[u32; 4]>>,
    /// Per DRAW: the hardware targets it stored.
    runs: Vec<Vec<Stored>>,
    /// What the model could not do.
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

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
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The bytes of the allocation holding `gpu`, and `gpu`'s offset in them.
fn bytes_at(p: &mut Platform, gpu: u64) -> Option<(&mut [u8], usize)> {
    let (base, mem) = p.allocs.range_mut(..=gpu).next_back()?;
    let off = (gpu - *base) as usize;
    // SAFETY: the allocation is `mem.len() * 8` bytes.
    let bytes = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, mem.len() * 8) };
    (off < bytes.len()).then_some((bytes, off))
}

/// IEEE binary16 of `v`, round to nearest even (normal values only here).
fn half_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let man = b & 0x7f_ffff;
    if v == 0.0 || exp <= 0 {
        return sign;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    let mut h = ((exp as u32) << 10) | (man >> 13);
    let rest = man & 0x1fff;
    if rest > 0x1000 || (rest == 0x1000 && h & 1 == 1) {
        h += 1;
    }
    sign | h as u16
}

/// A float register lane as an unsigned normalised value of `bits` bits.
fn unorm(v: u32, bits: u32) -> u32 {
    (f32::from_bits(v).clamp(0.0, 1.0) * ((1u32 << bits) - 1) as f32).round() as u32
}

/// The sRGB encoding of a linear float lane, as float bits.
fn srgb_encode(v: u32) -> u32 {
    let l = f32::from_bits(v).clamp(0.0, 1.0);
    (if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }).to_bits()
}

/// The bytes the PE stores for register value `v` in `format`, and per byte
/// the bits each channel (bit 0 R .. bit 3 A) of the COMPONENTS mask owns.
fn pe_pixel(format: u32, srgb: bool, v: [u32; 4]) -> Option<(Vec<u8>, Vec<[u8; 4]>)> {
    let lanes = |n: usize, bytes: usize| -> Vec<[u8; 4]> {
        (0..n * bytes).map(|b| core::array::from_fn(|c| if c == b / bytes { 0xff } else { 0 })).collect()
    };
    let word = |w: u32, fields: [u32; 4]| -> (Vec<u8>, Vec<[u8; 4]>) {
        let own = (0..4).map(|b| core::array::from_fn(|c| (fields[c] >> (8 * b)) as u8)).collect();
        (w.to_le_bytes().to_vec(), own)
    };
    const A2: [u32; 4] = [0x3ff, 0x3ff << 10, 0x3ff << 20, 3 << 30];
    Some(match format {
        GC_PE_FORMAT_G32R32F => (v[..2].iter().flat_map(|x| x.to_le_bytes()).collect(), lanes(2, 4)),
        GC_PE_FORMAT_R32F => (v[0].to_le_bytes().to_vec(), lanes(1, 4)),
        GC_PE_FORMAT_A16B16G16R16I => (v.iter().flat_map(|x| (*x as u16).to_le_bytes()).collect(), lanes(4, 2)),
        GC_PE_FORMAT_G16R16I => (v[..2].iter().flat_map(|x| (*x as u16).to_le_bytes()).collect(), lanes(2, 2)),
        GC_PE_FORMAT_R16I => ((v[0] as u16).to_le_bytes().to_vec(), lanes(1, 2)),
        GC_PE_FORMAT_A8B8G8R8I => (v.iter().map(|x| *x as u8).collect(), lanes(4, 1)),
        GC_PE_FORMAT_G8R8I => (v[..2].iter().map(|x| *x as u8).collect(), lanes(2, 1)),
        GC_PE_FORMAT_R8I => (vec![v[0] as u8], lanes(1, 1)),
        GC_PE_FORMAT_A2B10G10R10UI => {
            word((v[0] & 0x3ff) | (v[1] & 0x3ff) << 10 | (v[2] & 0x3ff) << 20 | (v[3] & 3) << 30, A2)
        }
        GC_PE_FORMAT_A2B10G10R10 => {
            word(unorm(v[0], 10) | unorm(v[1], 10) << 10 | unorm(v[2], 10) << 20 | unorm(v[3], 2) << 30, A2)
        }
        GC_PE_FORMAT_A8R8G8B8 | GC_PE_FORMAT_X8R8G8B8 => {
            let c = |i: usize| if srgb && i < 3 { srgb_encode(v[i]) } else { v[i] };
            /* B, G, R, A in memory */
            let px = vec![unorm(c(2), 8) as u8, unorm(c(1), 8) as u8, unorm(c(0), 8) as u8, unorm(c(3), 8) as u8];
            let own =
                [2usize, 1, 0, 3].iter().map(|&ch| core::array::from_fn(|c| if c == ch { 0xff } else { 0 })).collect();
            (px, own)
        }
        GC_PE_FORMAT_A16B16G16R16F => {
            (v.iter().flat_map(|x| half_bits(f32::from_bits(*x)).to_le_bytes()).collect(), lanes(4, 2))
        }
        GC_PE_FORMAT_R16F => (half_bits(f32::from_bits(v[0])).to_le_bytes().to_vec(), lanes(1, 2)),
        _ => return None,
    })
}

/// Store every hardware target of the DRAW the state describes over W x H.
fn run_draw(p: &mut Platform) {
    let s = p.state.clone();
    let get = |r: u32| s.get(&r).copied();
    let Some(regs) = p.frag.clone() else {
        p.faults.push("a draw with no interpreted fragment program".into());
        return;
    };
    let count = ((get(GC_PS_CONTROL).unwrap_or(0) >> 8) & 7) + 1;
    let out_reg = [get(GC_PS_OUTPUT_REG).unwrap_or(0), get(GC_PS_OUTPUT_REG2).unwrap_or(0)];
    let logic = get(GC_PE_LOGIC_OP).unwrap_or(0);
    let tiled = (logic >> 8) & 3 != 1;
    let mut stored = Vec::new();
    for rt in 0..count {
        let reg = (out_reg[rt as usize / 4] >> (8 * (rt % 4))) & 0x7f;
        let (addr, stride, format, srgb, mask, word) = if rt == 0 {
            let f = get(GC_PE_COLOR_FORMAT).unwrap_or(0);
            let fmt = if f & GC_PE_COLOR_FORMAT_FORMAT_MASK != 0 { (f >> 24) & 0x7f } else { f & 0xf };
            (
                get(pe_pipe_color_addr(0)),
                get(GC_PE_COLOR_STRIDE),
                fmt,
                logic & GC_PE_LOGIC_OP_SRGB != 0,
                (f >> 8) & 0xf,
                f,
            )
        } else {
            let c = get(pe_rt_config_8(rt)).unwrap_or(0);
            let m = get(pe_halti5_rt_colormask(rt)).unwrap_or(0);
            (
                get(pe_rt_addr_8_pipe(rt, 0)),
                Some(c & 0xffff),
                (c >> 20) & 0x3f,
                c & GC_RT_CONFIG_SRGB != 0,
                (m >> 4) & 0xf,
                m,
            )
        };
        let (Some(addr), Some(stride)) = (addr, stride) else {
            p.faults.push(format!("RT{rt}: no address or stride"));
            return;
        };
        let Some((px, own)) = pe_pixel(format, srgb, regs[reg as usize]) else {
            p.faults.push(format!("RT{rt}: PE format {format:#x} not modelled"));
            return;
        };
        let write: Vec<u8> =
            own.iter().map(|o| (0..4).filter(|c| mask & (1 << c) != 0).fold(0, |m, c| m | o[c])).collect();
        let bpp = px.len() as u32;
        let Some((bytes, off)) = bytes_at(p, u64::from(addr)) else {
            p.faults.push(format!("RT{rt}: address {addr:#x} is not memory"));
            return;
        };
        for y in 0..H {
            for x in 0..W {
                let at = if tiled {
                    let tw = stride / bpp;
                    off + (((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) as usize * bpp as usize
                } else {
                    off + (y * stride + x * bpp) as usize
                };
                if at + px.len() > bytes.len() {
                    continue;
                }
                for (b, (&v, &m)) in px.iter().zip(&write).enumerate() {
                    bytes[at + b] = (bytes[at + b] & !m) | (v & m);
                }
            }
        }
        stored.push(Stored { format, mask, word });
    }
    p.runs.push(stored);
}

/// Walk one stream: every LOAD_STATE into the state, every DRAW stored.
fn execute(p: &mut Platform, words: &[u32]) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for (k, &v) in words.iter().skip(i + 1).take(count).enumerate() {
                    p.state.insert(base + 4 * k as u32, v);
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                run_draw(p);
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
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
        execute(p, &words);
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

/* ---- the interpreter, on the programs the draw was handed ------------------ */

/// Vertex 0's attribute registers by attribute name, set for the draw.
static VERTEX0: Mutex<Option<BTreeMap<String, [u32; 4]>>> = Mutex::new(None);

fn io_name(io: &ShcVivIo) -> String {
    io.name().iter().map(|c| *c as u8 as char).collect()
}

/// One stage's code, decoded, and its constant file (literals only).
fn decoded(s: &ShcShader) -> Result<(Vec<Instr>, Vec<[u32; 4]>), String> {
    // SAFETY: the record's code, `usc_dw` dwords, alive during the draw.
    let words = unsafe { core::slice::from_raw_parts(s.usc, s.usc_dw as usize) };
    let code = words
        .chunks(4)
        .map(|c| decode::decode_instr(&c.try_into().unwrap()).map_err(|e| format!("decode: {e:?}")))
        .collect::<Result<_, _>>()?;
    let mut consts = vec![[0u32; 4]; 512];
    for (k, (&kind, &data)) in s.viv.const_contents().iter().zip(s.viv.const_data()).enumerate() {
        if kind != SHC_VIV_CONST_LITERAL {
            return Err(format!("constant {k} is not a literal ({kind})"));
        }
        consts[k / 4][k % 4] = data;
    }
    Ok((code, consts))
}

fn interpret(code: &[Instr], init: &[[u32; 4]], consts: &[[u32; 4]]) -> Result<Vec<[u32; 4]>, String> {
    match run(code, init, consts) {
        Run::Done { regs, killed: false } => Ok(regs),
        Run::Done { .. } => Err("the fragment was killed".into()),
        Run::Unsupported(why) => Err(format!("the interpreter cannot run it: {why}")),
    }
}

/// The vertex program for vertex 0, then the fragment program with each
/// input register the vertex output `link()` paired it with.
fn model(vs: &ShcShader, fs: &ShcShader, v0: &BTreeMap<String, [u32; 4]>) -> Result<Vec<[u32; 4]>, String> {
    let (vcode, vconsts) = decoded(vs)?;
    let mut init = vec![[0u32; 4]; 128];
    for row in &vs.viv.in_[..vs.viv.num_in as usize] {
        let name = io_name(row);
        init[row.reg as usize] = *v0.get(&name).ok_or_else(|| format!("vertex input {name} not drawn"))?;
    }
    let vregs = interpret(&vcode, &init, &vconsts)?;
    let (fcode, fconsts) = decoded(fs)?;
    let mut init = vec![[0u32; 4]; 128];
    init[0] = [0.5f32, 0.5, 0.5, 1.0].map(f32::to_bits);
    for (i, row) in fs.viv.in_[..fs.viv.num_in as usize].iter().enumerate() {
        if row.is_pad() {
            continue;
        }
        let vr = fs.viv.vs_reg_of_in[i];
        if vr == SHC_VIV_NO_REG {
            return Err(format!("fragment input {} has no vertex output", io_name(row)));
        }
        init[row.reg as usize] = vregs[vr as usize];
    }
    interpret(&fcode, &init, &fconsts)
}

unsafe extern "C" fn t_draw(d: *const GlesDraw) -> i32 {
    let real = yakogl::vivante::backend::yakogl_backend_vivante.draw.expect("the GC7000 back end draws");
    let v0 = VERTEX0.lock().unwrap().clone();
    // SAFETY: the GL core's draw; the records live for the call.
    let dr = unsafe { &*d };
    if let (Some(v0), false, false) = (v0, dr.vs.is_null(), dr.fs.is_null()) {
        // SAFETY: non-null records of the program drawn.
        let (vs, fs) = unsafe { (&*dr.vs, &*dr.fs) };
        match model(vs, fs, &v0) {
            Ok(regs) => with_platform(|p| p.frag = Some(regs)),
            Err(e) => with_platform(|p| p.faults.push(e)),
        }
    }
    // SAFETY: the GL core's draw, handed on as it came.
    unsafe { real(d) }
}

/// A copy of the Vivante table whose `draw` runs the interpreter first.
fn table() -> *const YakoglBackend {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *TABLE.get_or_init(|| {
        // SAFETY: the table is plain data (pointers, function pointers and
        // integers, no Drop); the copy is a second table of the same entries.
        let mut t: YakoglBackend = unsafe { core::ptr::read(&yakogl::vivante::backend::yakogl_backend_vivante) };
        t.name = c"gc-fragout-random".as_ptr() as *const c_char;
        t.draw = Some(t_draw);
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    }) as *const YakoglBackend
}

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        p.state.clear();
        p.runs.clear();
        p.faults.clear();
        p.frag = None;
    });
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
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/* ---- dEQP's FragmentOutputCase -------------------------------------------- */

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    F,
    I,
    U,
}

/// One output: GLSL type, precision, location, array length (0: no array).
struct Out(&'static str, &'static str, u32, u32);

/// A case: its outputs and its attachments' formats (createRandomCase's
/// draws for the seed; the host dEQP log of the case names the same).
struct Case {
    name: &'static str,
    outs: &'static [Out],
    formats: &'static [GLenum],
}

fn kind(ty: &str) -> Kind {
    match ty.as_bytes()[0] {
        b'i' => Kind::I,
        b'u' => Kind::U,
        _ => Kind::F,
    }
}

fn comps(ty: &str) -> usize {
    match ty.as_bytes().last() {
        Some(c @ b'2'..=b'4') => (c - b'0') as usize,
        _ => 1,
    }
}

/// The value lane `c` of the output at location `loc` writes: small, in
/// every format's range, different in every lane and location, negative
/// in the odd lanes of a signed one.
fn value(k: Kind, loc: u32, c: usize) -> u32 {
    let n = (loc * 4 + c as u32 + 1) * 3;
    match k {
        Kind::F => (n as f32 / 64.0).to_bits(),
        Kind::I => (if c % 2 == 1 { -(n as i32) } else { n as i32 }) as u32,
        Kind::U => n,
    }
}

/// es3fFragmentOutputTests.cpp `createProgram`, character for character.
fn shaders(outs: &[Out]) -> (String, String) {
    let mut vtx = String::from("#version 300 es\nin highp vec4 a_position;\n");
    let mut frag = String::from("#version 300 es\n");
    for (o, Out(ty, prec, loc, len)) in outs.iter().enumerate() {
        let isf = kind(ty) == Kind::F;
        let interp = if isf { "smooth" } else { "flat" };
        let ip = if isf { "highp" } else { prec };
        if *len > 0 {
            for e in 0..*len {
                vtx += &format!("in {ip} {ty} in{o}_{e};\n{interp} out {ip} {ty} var{o}_{e};\n");
                frag += &format!("{interp} in {ip} {ty} var{o}_{e};\n");
            }
            frag += &format!("layout(location = {loc}) out {prec} {ty} out{o}[{len}];\n");
        } else {
            vtx += &format!("in {ip} {ty} in{o};\n{interp} out {ip} {ty} var{o};\n");
            frag += &format!("{interp} in {ip} {ty} var{o};\nlayout(location = {loc}) out {prec} {ty} out{o};\n");
        }
    }
    vtx += "\nvoid main()\n{\n    gl_Position = a_position;\n";
    frag += "\nvoid main()\n{\n";
    for (o, Out(_, _, _, len)) in outs.iter().enumerate() {
        if *len > 0 {
            for e in 0..*len {
                vtx += &format!("\tvar{o}_{e} = in{o}_{e};\n");
                frag += &format!("\tout{o}[{e}] = var{o}_{e};\n");
            }
        } else {
            vtx += &format!("\tvar{o} = in{o};\n");
            frag += &format!("\tout{o} = var{o};\n");
        }
    }
    (vtx + "}\n", frag + "}\n")
}

fn link(vs: &str, fs: &str) -> GLuint {
    let compile = |ty: GLenum, src: &str| -> GLuint {
        let text = CString::new(src).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "compile failed:\n{src}");
            s
        }
    };
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, compile(GL_VERTEX_SHADER, vs));
        glAttachShader(p, compile(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed:\n{vs}\n{fs}");
        p
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Class {
    Sint,
    Uint,
    Unorm,
    Srgb,
    Float,
}

/// A colour format's class and its channels' bits (0: no such channel).
fn fmt_info(f: GLenum) -> (Class, [u32; 4]) {
    use Class::*;
    match f {
        GL_R32I => (Sint, [32, 0, 0, 0]),
        GL_RG32I => (Sint, [32, 32, 0, 0]),
        GL_RGBA32I => (Sint, [32; 4]),
        GL_R16I => (Sint, [16, 0, 0, 0]),
        GL_RG16I => (Sint, [16, 16, 0, 0]),
        GL_RGBA16I => (Sint, [16; 4]),
        GL_RG8I => (Sint, [8, 8, 0, 0]),
        GL_RGBA8I => (Sint, [8; 4]),
        GL_R32UI => (Uint, [32, 0, 0, 0]),
        GL_RG32UI => (Uint, [32, 32, 0, 0]),
        GL_RGBA32UI => (Uint, [32; 4]),
        GL_RG16UI => (Uint, [16, 16, 0, 0]),
        GL_RGBA16UI => (Uint, [16; 4]),
        GL_RG8UI => (Uint, [8, 8, 0, 0]),
        GL_RGBA8UI => (Uint, [8; 4]),
        GL_RGB8 => (Unorm, [8, 8, 8, 0]),
        GL_RGB5_A1 => (Unorm, [5, 5, 5, 1]),
        GL_RGB10_A2 => (Unorm, [10, 10, 10, 2]),
        GL_SRGB8_ALPHA8 => (Srgb, [8; 4]),
        GL_RG16F => (Float, [16, 16, 0, 0]),
        GL_R16F => (Float, [16, 0, 0, 0]),
        f => panic!("format 0x{f:x} is in no case here"),
    }
}

/// Lane `v` as a channel of `bits` bits of `class` reads back
/// (sign-extended for a signed one).
fn trunc(class: Class, bits: u32, v: u32) -> u32 {
    if bits >= 32 {
        return v;
    }
    let m = (1u32 << bits) - 1;
    if class == Class::Sint && v & (1 << (bits - 1)) != 0 {
        v | !m
    } else {
        v & m
    }
}

/// Read attachment `k` back as dEQP does (`getFramebufferReadFormat`: RGBA
/// INT32 / UINT32 / UNORM_INT8 / FLOAT) and compare the channels the output
/// writes that the format has with `v` (the location's value); a
/// description of the first wrong pixel, if any.
fn check(k: usize, f: GLenum, c: usize, v: [u32; 4]) -> Option<String> {
    let (class, bits) = fmt_info(f);
    let n = bits.iter().filter(|b| **b > 0).count().min(c);
    let px = (W * H) as usize;
    let (w, h) = (W as GLsizei, H as GLsizei);
    // SAFETY: plain GL calls; every buffer holds W * H pixels of its type.
    let wrong = unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + k as u32);
        match class {
            Class::Sint | Class::Uint => {
                let mut got = vec![[0u32; 4]; px];
                let ty = if class == Class::Sint { GL_INT } else { GL_UNSIGNED_INT };
                glReadPixels(0, 0, w, h, GL_RGBA_INTEGER, ty, got.as_mut_ptr() as *mut c_void);
                let want: Vec<u32> = (0..n).map(|i| trunc(class, bits[i], v[i])).collect();
                got.iter().position(|q| q[..n] != want[..]).map(|i| format!("pixel {i}: {:x?}, want {want:x?}", got[i]))
            }
            Class::Unorm | Class::Srgb => {
                let mut got = vec![[0u8; 4]; px];
                glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, got.as_mut_ptr() as *mut c_void);
                let enc = |i: usize| if class == Class::Srgb && i < 3 { srgb_encode(v[i]) } else { v[i] };
                let want: Vec<f32> = (0..n).map(|i| f32::from_bits(enc(i)) * 255.0).collect();
                /* the format's step, as 8 bits read it, and one for rounding */
                let tol: Vec<f32> = (0..n).map(|i| 255.0 / ((1u32 << bits[i].min(8)) - 1) as f32 + 1.0).collect();
                got.iter()
                    .position(|q| (0..n).any(|i| (f32::from(q[i]) - want[i]).abs() > tol[i]))
                    .map(|i| format!("pixel {i}: {:?}, want {want:?}", got[i]))
            }
            Class::Float => {
                let mut got = vec![[0f32; 4]; px];
                glReadPixels(0, 0, w, h, GL_RGBA, GL_FLOAT, got.as_mut_ptr() as *mut c_void);
                let want: Vec<f32> = (0..n).map(|i| f32::from_bits(v[i])).collect();
                got.iter()
                    .position(|q| (0..n).any(|i| (q[i] - want[i]).abs() > 1e-3))
                    .map(|i| format!("pixel {i}: {:?}, want {want:?}", got[i]))
            }
        }
    };
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels of attachment {k}");
    wrong.map(|s| format!("attachment {k} (0x{f:x}): {s}"))
}

/// Draw `case` as dEQP does, then read every attachment back: the wrong
/// attachments, and the hardware targets the draw stored.
fn replay(case: &Case) -> (Vec<String>, Vec<Stored>) {
    let (vs, fs) = shaders(case.outs);
    let prog = link(&vs, &fs);
    let n = case.formats.len();
    /* every attribute the same at every vertex: (name, kind, components,
     * lanes); the value each location gets */
    let mut attribs: Vec<(String, Kind, usize, [u32; 4])> = Vec::new();
    let mut at_loc: Vec<(usize, [u32; 4])> = vec![(0, [0; 4]); n];
    let mut v0: BTreeMap<String, [u32; 4]> = BTreeMap::new();
    v0.insert("a_position".into(), [-1.0f32, -1.0, 0.0, 1.0].map(f32::to_bits));
    for (o, Out(ty, _, loc, len)) in case.outs.iter().enumerate() {
        let (k, c) = (kind(ty), comps(ty));
        for e in 0..(*len).max(1) {
            let l = loc + e;
            let v: [u32; 4] = core::array::from_fn(|i| if i < c { value(k, l, i) } else { 0 });
            let name = if *len > 0 { format!("in{o}_{e}") } else { format!("in{o}") };
            /* the register the front end fills: the missing lanes 0, 0, 1 */
            let one = if k == Kind::F { 1.0f32.to_bits() } else { 1 };
            v0.insert(
                name.clone(),
                core::array::from_fn(|i| {
                    if i < c {
                        v[i]
                    } else if i == 3 {
                        one
                    } else {
                        0
                    }
                }),
            );
            attribs.push((name, k, c, v));
            at_loc[l as usize] = (c, v);
        }
    }
    *VERTEX0.lock().unwrap() = Some(v0);
    let positions: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    let indices: [u16; 6] = [0, 2, 1, 2, 3, 1];
    let arrays: Vec<Vec<u32>> =
        attribs.iter().map(|(_, _, c, v)| (0..4).flat_map(|_| v[..*c].to_vec()).collect()).collect();
    let runs0 = with_platform(|p| p.runs.len());
    // SAFETY: plain GL calls; the client arrays outlive the draw (glFinish).
    unsafe {
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let mut rbs = vec![0u32; n];
        glGenRenderbuffers(n as GLsizei, rbs.as_mut_ptr());
        for (k, rb) in rbs.iter().enumerate() {
            glBindRenderbuffer(GL_RENDERBUFFER, *rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, case.formats[k], W as GLsizei, H as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k as u32, GL_RENDERBUFFER, *rb);
        }
        assert_eq!(err(), GL_NO_ERROR, "{}: After framebuffer setup", case.name);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{}", case.name);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);

        glUseProgram(prog);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        let bufs: Vec<GLenum> = (0..n as u32).map(|k| GL_COLOR_ATTACHMENT0 + k).collect();
        glDrawBuffers(n as GLsizei, bufs.as_ptr());
        glDisable(GL_DITHER);
        assert_eq!(err(), GL_NO_ERROR, "{}: After program setup", case.name);
        for (i, (name, k, c, _)) in attribs.iter().enumerate() {
            let cn = CString::new(name.as_str()).unwrap();
            let loc = glGetAttribLocation(prog, cn.as_ptr());
            assert!(loc >= 0, "{}: {name}", case.name);
            glEnableVertexAttribArray(loc as GLuint);
            let p = arrays[i].as_ptr() as *const c_void;
            match k {
                Kind::F => glVertexAttribPointer(loc as GLuint, *c as GLint, GL_FLOAT, 0, 0, p),
                Kind::I => glVertexAttribIPointer(loc as GLuint, *c as GLint, GL_INT, 0, p),
                Kind::U => glVertexAttribIPointer(loc as GLuint, *c as GLint, GL_UNSIGNED_INT, 0, p),
            }
        }
        let pos = glGetAttribLocation(prog, c"a_position".as_ptr());
        assert!(pos >= 0, "{}: a_position", case.name);
        glEnableVertexAttribArray(pos as GLuint);
        glVertexAttribPointer(pos as GLuint, 4, GL_FLOAT, 0, 0, positions.as_ptr() as *const c_void);
        assert_eq!(err(), GL_NO_ERROR, "{}: After attribute setup", case.name);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, indices.as_ptr() as *const c_void);
        assert_eq!(err(), GL_NO_ERROR, "{}: glDrawElements", case.name);
        glFinish();
    }
    *VERTEX0.lock().unwrap() = None;
    let wrong: Vec<String> =
        case.formats.iter().enumerate().filter_map(|(k, &f)| check(k, f, at_loc[k].0, at_loc[k].1)).collect();
    let (faults, runs) = with_platform(|p| (core::mem::take(&mut p.faults), p.runs[runs0..].to_vec()));
    assert!(faults.is_empty(), "{}: the stand-in GPU: {faults:?}", case.name);
    assert_eq!(runs.len(), 1, "{}: one DRAW reached the GPU", case.name);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glUseProgram(0);
        glDeleteProgram(prog);
    }
    (wrong, runs[0].clone())
}

macro_rules! o {
    ($t:literal, $p:literal, $l:literal) => {
        Out($t, $p, $l, 0)
    };
    ($t:literal, $p:literal, $l:literal, $n:literal) => {
        Out($t, $p, $l, $n)
    };
}

/// The 11 cases, as createRandomCase(context, 2, 4, seed) makes them.
const CASES: &[Case] = &[
    Case {
        name: "random.0",
        outs: &[o!("uvec4", "mediump", 0), o!("ivec4", "lowp", 1, 2), o!("vec4", "lowp", 3, 1)],
        formats: &[GL_R32UI, GL_RGBA32I, GL_RGBA8I, GL_RGB10_A2],
    },
    Case {
        name: "random.11",
        outs: &[o!("int", "lowp", 0), o!("ivec4", "mediump", 1)],
        formats: &[GL_RG32I, GL_RGBA32I],
    },
    Case {
        name: "random.17",
        outs: &[o!("ivec3", "mediump", 0), o!("vec3", "lowp", 1), o!("uvec4", "lowp", 2), o!("uvec4", "lowp", 3)],
        formats: &[GL_R16I, GL_SRGB8_ALPHA8, GL_RG32UI, GL_RGBA8UI],
    },
    Case {
        name: "random.27",
        outs: &[o!("ivec4", "mediump", 0, 1), o!("vec4", "lowp", 1), o!("ivec3", "mediump", 2)],
        formats: &[GL_RG8I, GL_RGB10_A2, GL_RG32I],
    },
    Case {
        name: "random.31",
        outs: &[o!("uvec4", "lowp", 0, 2), o!("int", "lowp", 2, 1)],
        formats: &[GL_RG8UI, GL_RGBA32UI, GL_RG32I],
    },
    Case {
        name: "random.33",
        outs: &[
            o!("float", "lowp", 0),
            o!("uvec3", "mediump", 1, 1),
            o!("vec4", "highp", 2),
            o!("uvec2", "mediump", 3),
        ],
        formats: &[GL_RGB8, GL_RG16UI, GL_RGB5_A1, GL_RGBA16UI],
    },
    Case {
        name: "random.41",
        outs: &[o!("uvec2", "highp", 0), o!("uvec4", "lowp", 1), o!("ivec3", "highp", 2), o!("int", "lowp", 3)],
        formats: &[GL_RG8UI, GL_RGBA8UI, GL_RGBA16I, GL_R32I],
    },
    Case {
        name: "random.43",
        outs: &[o!("ivec3", "mediump", 0), o!("ivec2", "mediump", 1), o!("uvec4", "mediump", 2, 1)],
        formats: &[GL_RG32I, GL_RG32I, GL_RGBA16UI],
    },
    Case {
        name: "random.64",
        outs: &[o!("ivec3", "lowp", 0, 1), o!("vec4", "highp", 1, 1)],
        formats: &[GL_RG8I, GL_SRGB8_ALPHA8],
    },
    Case {
        name: "random.71",
        outs: &[o!("vec3", "lowp", 0), o!("ivec4", "highp", 1), o!("vec3", "mediump", 2), o!("vec4", "mediump", 3, 1)],
        formats: &[GL_RG16F, GL_RGBA16I, GL_RG16F, GL_R16F],
    },
    Case {
        name: "random.72",
        outs: &[o!("ivec2", "lowp", 0), o!("ivec4", "lowp", 1, 3)],
        formats: &[GL_RG16I, GL_RGBA16I, GL_RG32I, GL_R16I],
    },
];

/// Every case is taken without a GL error and every channel its outputs
/// write reads back, the alphas of attachments 1.. included.
#[test]
fn the_x2_fragment_out_random_failures_read_back_every_written_channel() {
    on_gc7000(|| {
        let wrong: Vec<String> =
            CASES.iter().flat_map(|c| replay(c).0.into_iter().map(move |w| format!("{}: {w}", c.name))).collect();
        assert!(wrong.is_empty(), "wrong read-back:\n{}", wrong.join("\n"));
    });
}

/// The masks themselves: hardware target 0 keeps the alpha-less mask of an
/// attachment 0 without alpha (its storage's alpha byte stays what the clear
/// wrote, dEQP fbo.render.depth.tex2d_rgb_*), and every other target writes
/// all four channels -- an RGBA32I/UI attachment's R,G and B,A planes both
/// of theirs -- whatever attachment 0 is. An RG16F attachment, held in an
/// RGBA16F store, leaves out the blue (src/vivante/narrow_rt.rs) and the
/// alpha (tests/gc_mrt_alpha_mask.rs) it lacks on any target.
#[test]
fn only_target_0_drops_the_alpha_of_an_alpha_less_attachment_0() {
    on_gc7000(|| {
        for case in CASES {
            let (_, stored) = replay(case);
            /* the blue and alpha an RG16F attachment's RGBA16F store has and it lacks */
            let absent = |rt: usize| if case.formats.get(rt) == Some(&GL_RG16F) { 0xc } else { 0 };
            assert_eq!(stored[0].mask, 0x7 & !absent(0), "{}: RT0 ({:#x}) mask", case.name, case.formats[0]);
            let planes = case.formats.iter().filter(|f| matches!(**f, GL_RGBA32I | GL_RGBA32UI)).count();
            assert_eq!(stored.len(), case.formats.len() + planes, "{}: hardware targets", case.name);
            for (rt, s) in stored.iter().enumerate().skip(1) {
                let want = if s.format == GC_PE_FORMAT_G32R32F && rt < case.formats.len() {
                    /* an RG32I/UI attachment's two channels, or a 128-bit
                     * attachment's R,G plane */
                    if matches!(case.formats[rt], GL_RGBA32I | GL_RGBA32UI) {
                        0x3
                    } else {
                        0xf
                    }
                } else if rt >= case.formats.len() {
                    0x3 /* a B,A plane: B and A in its x and y */
                } else {
                    0xf & !absent(rt)
                };
                assert_eq!(s.mask, want, "{}: RT{rt} mask ({stored:x?})", case.name);
            }
        }
    });
}

/// The words random.33 (RGB8, RG16UI, RGB5_A1, RGBA16UI) is drawn with: draw
/// buffers 1 to 3 write all four channels with OVERWRITE (bit 8), 0x1f0 in
/// each PE_HALTI5_RT_COLORMASK; draw buffer 0, whose mask leaves out alpha,
/// has no OVERWRITE in PE_COLOR_FORMAT. The case began to pass on the X2 with
/// f38bd6747, whose only effect on this draw is that those three words went
/// from 0x070 to 0x1f0. That register change is known; why it changed the
/// picture on the board is not known.
#[test]
fn random_33_draw_buffers_1_to_3_are_written_with_overwrite() {
    on_gc7000(|| {
        let case = CASES.iter().find(|c| c.name == "random.33").expect("random.33 is a case here");
        let (_, stored) = replay(case);
        assert_eq!(stored.len(), 4, "{}: hardware targets ({stored:x?})", case.name);
        assert_eq!(
            stored[0].word & GC_PE_COLOR_FORMAT_OVERWRITE,
            0,
            "{}: RT0 PE_COLOR_FORMAT has OVERWRITE ({stored:x?})",
            case.name
        );
        for (rt, s) in stored.iter().enumerate().skip(1) {
            assert_eq!(s.word, 0x1f0, "{}: RT{rt} PE_HALTI5_RT_COLORMASK ({stored:x?})", case.name);
        }
    });
}
