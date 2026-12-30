// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): glClear gives every colour attachment the clear alpha
//! as that attachment's own format holds it (issue #24).
//!
//! A clear handed to a back end has one value for all its targets
//! (`GlesDraw::clear_rgba`), and the GL core rounded its alpha to draw buffer
//! 0's width: beside an RGB8 attachment 0 an RGBA8 one was cleared to alpha 1
//! instead of 0.25 (ES 3.0 4.2.3 converts the value for each buffer). Targets
//! whose formats hold different alphas are now cleared a pass each
//! (`gl::draw::clear_channel_groups`; an RGB8 one past draw buffer 0 is the
//! back end's, tests/gc_mrt_alpha_mask.rs); a clear of one attachment, or of
//! several that agree, stays the one pass it was.
//!
//! The stand-in GPU stores each DRAW's colour (the clear quad's constant, or
//! the constant this file's shader writes) over every pixel of each hardware
//! target, under its COMPONENTS mask, as in tests/gc_mrt_alpha_mask.rs.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_mrt_clear_alpha
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::sync::Mutex;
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
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store and the back end are process-global.
static STORE: Mutex<()> = Mutex::new(());

const W: u32 = 64;
const H: u32 = 64;

/// What this file's fragment shader writes to every output.
const DRAWN: [f32; 4] = [0.5, 0.5, 0.5, 0.25];

/* ---- the stand-in OSAL: host memory and a pixel engine that stores ------- */

/// One hardware target a DRAW stored.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stored {
    mask: u32,
    overwrite: bool,
    /// The last pixel's alpha after the store, as its format's bits
    /// (8 or 16); 0 for a format without one.
    alpha: u32,
}

/// One DRAW: is it the clear quad, and the hardware targets it stored.
type Run = (bool, Vec<Stored>);

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The register state, as every stream so far has written it.
    state: HashMap<u32, u32>,
    /// Every DRAW so far.
    runs: Vec<Run>,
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

/// Store every hardware target of the DRAW the state describes. Every pixel
/// takes the same colour, so the order of the pixels (linear, tiled) is moot.
fn run_draw(p: &mut Platform, clear: bool) {
    let s = p.state.clone();
    let get = |r: u32| s.get(&r).copied().unwrap_or(0);
    let color: [f32; 4] = if clear {
        core::array::from_fn(|i| f32::from_bits(get(GC_SH_HALTI5_UNIFORMS_PS + 4 * i as u32)))
    } else {
        DRAWN
    };
    let mut stored = Vec::new();
    for rt in 0..((get(GC_PS_CONTROL) >> 8) & 7) + 1 {
        let (addr, format, mask, overwrite) = if rt == 0 {
            let f = get(GC_PE_COLOR_FORMAT);
            let fmt = if f & GC_PE_COLOR_FORMAT_FORMAT_MASK != 0 { (f >> 24) & 0x7f } else { f & 0xf };
            (get(pe_pipe_color_addr(0)), fmt, (f >> 8) & 0xf, f & GC_PE_COLOR_FORMAT_OVERWRITE != 0)
        } else {
            let m = get(pe_halti5_rt_colormask(rt));
            let fmt = (get(pe_rt_config_8(rt)) >> 20) & 0x3f;
            (get(pe_rt_addr_8_pipe(rt, 0)), fmt, (m >> 4) & 0xf, m & GC_PE_HALTI5_RT_COLORMASK_OVERWRITE != 0)
        };
        /* (bytes a channel, the channel of each lane in memory) */
        let (size, lanes): (usize, &[usize]) = match format {
            GC_PE_FORMAT_A8R8G8B8 => (1, &[2, 1, 0, 3]),
            GC_PE_FORMAT_A16B16G16R16F => (2, &[0, 1, 2, 3]),
            GC_PE_FORMAT_G16R16I => {
                stored.push(Stored { mask, overwrite, alpha: 0 });
                continue;
            }
            f => panic!("RT{rt}: PE format {f:#x} is not modelled"),
        };
        let (bytes, off) = bytes_at(p, u64::from(addr)).expect("a target in memory");
        let mut alpha = 0;
        for px in bytes[off..].chunks_exact_mut(4 * size).take((W * H) as usize) {
            for (lane, &c) in px.chunks_exact_mut(size).zip(lanes) {
                if mask & (1 << c) != 0 {
                    match size {
                        1 => lane[0] = (color[c].clamp(0.0, 1.0) * 255.0).round() as u8,
                        _ => lane.copy_from_slice(&half_bits(color[c]).to_le_bytes()),
                    }
                }
            }
            alpha = px[3 * size..].iter().rev().fold(0, |a, &b| a << 8 | u32::from(b));
        }
        stored.push(Stored { mask, overwrite, alpha });
    }
    p.runs.push((clear, stored));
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
                run_draw(p, words[i] >> 16 & 0xf == GC_PRIM_TRIANGLE_STRIP);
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        p.state.clear();
        p.runs.clear();
    });
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* the resolve engine's fill is no DRAW: the quad clears here */
        yakogl::vivante::backend::gc_debug_rs_clear(false);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_debug_rs_clear(true);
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

/// A framebuffer of W x H images of `formats` (GL_RGB: a texture, any other a
/// renderbuffer), bound, every attachment a draw buffer.
fn framebuffer(formats: &[GLenum]) {
    // SAFETY: plain GL calls.
    unsafe {
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (k, &f) in formats.iter().enumerate() {
            let at = GL_COLOR_ATTACHMENT0 + k as u32;
            let (w, h) = (W as GLsizei, H as GLsizei);
            let mut o = 0;
            if f == GL_RGB {
                glGenTextures(1, &mut o);
                glBindTexture(GL_TEXTURE_2D, o);
                glTexImage2D(GL_TEXTURE_2D, 0, f as GLint, w, h, 0, f, GL_UNSIGNED_BYTE, core::ptr::null());
                glFramebufferTexture2D(GL_FRAMEBUFFER, at, GL_TEXTURE_2D, o, 0);
            } else {
                glGenRenderbuffers(1, &mut o);
                glBindRenderbuffer(GL_RENDERBUFFER, o);
                glRenderbufferStorage(GL_RENDERBUFFER, f, w, h);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, o);
            }
        }
        let bufs: Vec<GLenum> = (0..formats.len() as u32).map(|k| GL_COLOR_ATTACHMENT0 + k).collect();
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        assert_eq!(err(), GL_NO_ERROR, "{formats:x?}");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{formats:x?}");
    }
}

fn clear_alpha(alpha: f32) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.5, 0.5, 0.5, alpha);
        glClear(GL_COLOR_BUFFER_BIT);
    }
}

/// The DRAWs stored since the last call.
fn runs() -> Vec<Run> {
    with_platform(|p| core::mem::take(&mut p.runs))
}

/// The alpha byte stored in each attachment after the last DRAW.
fn alphas(r: &[Run]) -> Vec<u32> {
    r.last().expect("a DRAW").1.iter().map(|s| s.alpha).collect()
}

/// The first pixel of attachment `k`, through glReadPixels.
fn read(k: usize) -> [u8; 4] {
    let mut px = vec![0u8; (W * H * 4) as usize];
    // SAFETY: plain GL calls; the buffer holds W x H RGBA8 pixels.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + k as u32);
        glReadPixels(0, 0, W as GLsizei, H as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    [px[0], px[1], px[2], px[3]]
}

/// (formats, clear alpha, the alpha each attachment holds)
type Case = (&'static [GLenum], f32, &'static [u32]);

/// 0.25 is 0x40 in eight bits, 0x44 in four, 0 in one and 1 in none.
const SEVERAL: [Case; 11] = [
    (&[GL_RGB8, GL_RGBA8], 0.25, &[0xff, 0x40]),
    (&[GL_RGB, GL_RGBA8], 0.25, &[0xff, 0x40]),
    (&[GL_RGB8, GL_RGBA8], 0.0, &[0xff, 0]),
    (&[GL_RGBA8, GL_RGB8], 0.25, &[0x40, 0xff]),
    (&[GL_RGB8, GL_RGB8, GL_RGBA8], 0.25, &[0xff, 0xff, 0x40]),
    (&[GL_RGBA4, GL_RGB8, GL_RGBA8], 0.25, &[0x44, 0xff, 0x40]),
    (&[GL_RGBA4, GL_RGBA8], 0.25, &[0x44, 0x40]),
    (&[GL_RGB5_A1, GL_RGBA8], 0.25, &[0, 0x40]),
    (&[GL_RGB5_A1, GL_RGBA8], 0.75, &[0xff, 0xbf]),
    (&[GL_RGBA8, GL_RGBA4], 0.25, &[0x40, 0x44]),
    (&[GL_RGB565, GL_RGBA8, GL_RGB5_A1, GL_RGBA4], 0.25, &[0xff, 0x40, 0, 0x44]),
];

/// A clear nothing follows: the memory and glReadPixels agree.
#[test]
fn each_attachment_holds_the_clear_alpha_of_its_own_format() {
    for (formats, alpha, want) in SEVERAL {
        on_gc7000(|| {
            framebuffer(formats);
            clear_alpha(alpha);
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            let r = runs();
            assert!(r.iter().all(|(c, _)| *c), "clears alone");
            assert_eq!(alphas(&r), want, "{formats:x?} alpha {alpha}: stored");
            for (k, &a) in want.iter().enumerate() {
                let px = read(k);
                assert_eq!(u32::from(px[3]), a, "{formats:x?} alpha {alpha}: attachment {k} read back");
                assert!(px[..3].iter().all(|c| c.abs_diff(0x80) <= 8), "{formats:x?}: attachment {k} colour {px:x?}");
            }
        });
    }
}

/// The clear goes out before the draw that follows it, with the same values:
/// the draw writes red alone.
#[test]
fn a_clear_a_draw_follows_stores_the_same_alphas() {
    for (formats, alpha, want) in SEVERAL {
        on_gc7000(|| {
            framebuffer(formats);
            let outs: String = (0..formats.len()).map(|k| format!("layout(location = {k}) out vec4 o{k};\n")).collect();
            let body: String = (0..formats.len()).map(|k| format!("o{k} = vec4(0.5, 0.5, 0.5, 0.25);\n")).collect();
            let prog = link(
                "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }\n",
                &format!("#version 300 es\nprecision highp float;\n{outs}void main() {{\n{body}}}\n"),
            );
            let tri: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
            clear_alpha(alpha);
            // SAFETY: plain GL calls; the client array outlives the draw.
            unsafe {
                glUseProgram(prog);
                glEnableVertexAttribArray(0);
                glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, tri.as_ptr() as *const c_void);
                glColorMask(1, 0, 0, 0);
                glDrawArrays(GL_TRIANGLES, 0, 3);
                glColorMask(1, 1, 1, 1);
                glFinish();
            }
            assert_eq!(err(), GL_NO_ERROR, "{formats:x?}");
            let r = runs();
            assert!(!r.last().expect("a DRAW").0, "the draw is last");
            assert_eq!(alphas(&r), want, "{formats:x?} alpha {alpha}: stored");
        });
    }
}

/// One attachment, or several that hold the same alpha: one pass, as before.
#[test]
fn a_clear_whose_attachments_agree_is_one_pass() {
    let cases: [Case; 8] = [
        (&[GL_RGB8], 0.25, &[0xff]),
        (&[GL_RGB565], 0.25, &[0xff]),
        (&[GL_RGBA4], 0.25, &[0x44]),
        (&[GL_RGB5_A1], 0.25, &[0]),
        (&[GL_RGBA8], 0.25, &[0x40]),
        (&[GL_RGBA8, GL_RGBA8], 0.25, &[0x40, 0x40]),
        (&[GL_RGB8, GL_RGBA8, GL_RGBA4], 1.0, &[0xff, 0xff, 0xff]),
        (&[GL_RGB5_A1, GL_RGBA8], 0.0, &[0, 0]),
    ];
    for (formats, alpha, want) in cases {
        on_gc7000(|| {
            framebuffer(formats);
            clear_alpha(alpha);
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            let r = runs();
            assert_eq!(r.len(), 1, "{formats:x?} alpha {alpha}: passes");
            assert_eq!(alphas(&r), want, "{formats:x?} alpha {alpha}: stored");
        });
    }
}
