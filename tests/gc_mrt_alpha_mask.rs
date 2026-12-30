// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): a colour attachment without alpha at draw buffer 1 or
//! later keeps an alpha of 1 in its four-channel store, as attachment 0 does
//! (issue #24).
//!
//! The GL core holds GL_RGB8, GL_RGB565 and a GL_RGB texture as RGBA8888
//! (RG16F as RGBA16F); such a buffer reads alpha 1 (ES 2.0 4.3.1), and a
//! look-up of the texture reads the stored byte. `emit_pe_state` took the
//! alpha out of slot 0's mask alone, so a draw stored the fragment's alpha
//! in every later one. The mask now follows
//! `GlesDraw::target_alpha_bits_rt`, which is in the PE group's key too. A
//! clear has one value for all its targets: where one of them has alpha and
//! another has none, the absent alphas are written 1 by a pass of their own.
//!
//! The stand-in GPU stores each DRAW's colour (the clear quad's constant, or
//! the constants this file's shader writes) over every pixel of each
//! hardware target, under its COMPONENTS mask; the stored alpha is then read
//! from memory, since glReadPixels fills in the channels a format lacks.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_mrt_alpha_mask
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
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

/// A clear: formats, colour mask, clear alpha, passes, stored alphas.
type ClearCase = (&'static [GLenum], [GLboolean; 4], f32, usize, &'static [u32]);

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The register state, as every stream so far has written it.
    state: HashMap<u32, u32>,
    /// Every DRAW so far.
    runs: Vec<Run>,
    /// `target_alpha_bits_rt[1]` forced on the draws handed over.
    force_bits: Option<u8>,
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

unsafe extern "C" fn t_draw(d: *const GlesDraw) -> i32 {
    let real = yakogl::vivante::backend::yakogl_backend_vivante.draw.expect("the GC7000 back end draws");
    // SAFETY: the GL core's draw, copied for the call.
    let mut own = unsafe { *d };
    if let Some(b) = with_platform(|p| p.force_bits) {
        own.target_alpha_bits_rt[1] = b;
    }
    // SAFETY: a live draw for the length of the call.
    unsafe { real(&own) }
}

/// A copy of the Vivante table whose `draw` is [`t_draw`].
fn table() -> *const YakoglBackend {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *TABLE.get_or_init(|| {
        // SAFETY: the table is plain data (pointers, function pointers and
        // integers, no Drop); the copy is a second table of the same entries.
        let mut t: YakoglBackend = unsafe { core::ptr::read(&yakogl::vivante::backend::yakogl_backend_vivante) };
        t.name = c"gc-mrt-alpha-mask".as_ptr() as *const c_char;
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
        p.force_bits = None;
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

/// Draw DRAWN into every attachment of `formats`, `n` times.
fn draw(formats: &[GLenum], n: usize, mut before: impl FnMut(usize)) {
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    let mut body = String::new();
    for (k, &f) in formats.iter().enumerate() {
        let (ty, v) = if f == GL_RG16UI { ("highp uvec4", "uvec4(7u)") } else { ("vec4", "vec4(0.5, 0.5, 0.5, 0.25)") };
        fs += &format!("layout(location = {k}) out {ty} o{k};\n");
        body += &format!("o{k} = {v};\n");
    }
    let prog = link(
        "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }\n",
        &format!("{fs}void main() {{\n{body}}}\n"),
    );
    let tri: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: plain GL calls; the client array outlives the draws.
    unsafe {
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, tri.as_ptr() as *const c_void);
        for i in 0..n {
            before(i);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        glFinish();
        assert_eq!(err(), GL_NO_ERROR, "{formats:x?}");
    }
}

fn clear(mask: [GLboolean; 4], rgba: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glColorMask(mask[0], mask[1], mask[2], mask[3]);
        glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
        glColorMask(1, 1, 1, 1);
        assert_eq!(err(), GL_NO_ERROR);
    }
}

/// The DRAWs stored since the last call.
fn runs() -> Vec<Run> {
    with_platform(|p| core::mem::take(&mut p.runs))
}

fn masks(s: &[Stored]) -> Vec<u32> {
    s.iter().map(|s| s.mask).collect()
}

fn alphas(s: &[Stored]) -> Vec<u32> {
    s.iter().map(|s| s.alpha).collect()
}

/// A draw writes the alpha of the attachments that have one and leaves the
/// clear's 1 in the others, wherever they are.
#[test]
fn a_draw_leaves_the_alpha_of_every_attachment_without_one() {
    /* (formats, the draw's masks, the stored alphas) */
    let cases: [(&[GLenum], &[u32], &[u32]); 5] = [
        (&[GL_RGBA8, GL_RGB8], &[0xf, 0x7], &[0x40, 0xff]),
        (&[GL_RGBA8, GL_RGB, GL_RGBA8, GL_RGB565], &[0xf, 0x7, 0xf, 0x7], &[0x40, 0xff, 0x40, 0xff]),
        (&[GL_RGB8, GL_RGBA8, GL_RGB8], &[0x7, 0xf, 0x7], &[0xff, 0x40, 0xff]),
        (&[GL_RGB8, GL_RGB8], &[0x7, 0x7], &[0xff, 0xff]),
        /* halves; RG16F also leaves out the blue it lacks (narrow_rt.rs) */
        (&[GL_RGBA16F, GL_RG16F], &[0xf, 0x3], &[0x3400, 0x3c00]),
    ];
    for (formats, want_masks, want_alphas) in cases {
        on_gc7000(|| {
            framebuffer(formats);
            clear([1; 4], [0.0, 0.0, 0.0, 1.0]);
            draw(formats, 1, |_| {});
            let r = runs();
            let (is_clear, last) = r.last().expect("a draw");
            assert!(!is_clear);
            assert_eq!(masks(last), want_masks, "{formats:x?}: masks");
            assert_eq!(alphas(last), want_alphas, "{formats:x?}: stored alpha");
            for s in last {
                assert_eq!(s.overwrite, s.mask == 0xf, "{formats:x?}: OVERWRITE is for whole pixels");
            }
        });
    }
}

/// A surface that stores no alpha has none to protect: RG16UI keeps the whole
/// mask and OVERWRITE.
#[test]
fn a_surface_without_an_alpha_channel_keeps_the_whole_mask() {
    on_gc7000(|| {
        let formats = [GL_RGBA8, GL_RG16UI];
        framebuffer(&formats);
        draw(&formats, 1, |_| {});
        let (_, last) = runs().pop().expect("a draw");
        assert_eq!((last[1].mask, last[1].overwrite), (0xf, true));
    });
}

/// A clear stores 1 in the alpha of an attachment without one, whatever its
/// value and mask are, and its own alpha in the others.
#[test]
fn a_clear_stores_one_in_the_alpha_of_every_attachment_without_one() {
    const RGB: [GLboolean; 4] = [1, 1, 1, 0];
    let cases: [ClearCase; 6] = [
        (&[GL_RGBA8, GL_RGB8], [1; 4], 1.0, 1, &[0xff, 0xff]),
        (&[GL_RGBA8, GL_RGB8], [1; 4], 0.25, 2, &[0x40, 0xff]),
        (&[GL_RGBA8, GL_RGB, GL_RGBA8, GL_RGB565], [1; 4], 0.0, 2, &[0, 0xff, 0, 0xff]),
        (&[GL_RGB8, GL_RGB8], [1; 4], 0.25, 1, &[0xff, 0xff]),
        (&[GL_RGBA8, GL_RGB8], RGB, 0.25, 2, &[0, 0xff]),
        (&[GL_RGBA16F, GL_RG16F], [1; 4], 0.25, 2, &[0x3400, 0x3c00]),
    ];
    for (formats, mask, alpha, passes, want) in cases {
        on_gc7000(|| {
            framebuffer(formats);
            clear(mask, [0.5, 0.5, 0.5, alpha]);
            let r = runs();
            assert!(r.iter().all(|(c, _)| *c), "clears alone");
            assert_eq!(r.len(), passes, "{formats:x?} alpha {alpha}: passes");
            assert_eq!(alphas(&r[r.len() - 1].1), want, "{formats:x?} alpha {alpha}: stored alpha");
        });
    }
}

/// glClearBufferfv of the RGB draw buffer alone stores its colour and alpha 1
/// in one pass, and nothing in the other.
#[test]
fn a_clear_of_the_rgb_draw_buffer_alone_is_one_pass() {
    on_gc7000(|| {
        framebuffer(&[GL_RGBA8, GL_RGB8]);
        // SAFETY: plain GL calls; the value is four floats.
        unsafe {
            glClearBufferfv(GL_COLOR, 1, [0.5f32, 0.5, 0.5, 0.0].as_ptr());
            glFinish();
        }
        assert_eq!(err(), GL_NO_ERROR);
        let r = runs();
        assert_eq!(r.len(), 1);
        assert_eq!((masks(&r[0].1), alphas(&r[0].1)), (vec![0, 0xf], vec![0, 0xff]));
    });
}

/// Two draws of one stream that differ in draw buffer 1's alpha width alone
/// each get their own mask: the width is in the PE group's key.
#[test]
fn the_alpha_width_is_part_of_the_pe_state_key() {
    on_gc7000(|| {
        let formats = [GL_RGBA8, GL_RGBA8];
        framebuffer(&formats);
        draw(&formats, 4, |i| with_platform(|p| p.force_bits = Some([8, 0, 0, 8][i])));
        let got: Vec<u32> = runs().iter().map(|(_, s)| s[1].mask).collect();
        assert_eq!(got, [0xf, 0x7, 0x7, 0xf]);
    });
}
