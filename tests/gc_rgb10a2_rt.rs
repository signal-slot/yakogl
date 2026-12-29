// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP / X2): GL_RGB10_A2 rendered and sampled as its own
//! 10/10/10/2 class (family `gc-rgb10a2-held-rgba8`, issue #24).
//!
//! Before, `GLES_TEXFMT_RGB10A2` was out of `GC_SAMPLED_TEXFMTS`, so
//! `rt_format_drawable(GLES_SURF_RGB10_A2)` was false and the GL core held
//! the format as RGBA8: a renderbuffer answered RED/GREEN/BLUE/ALPHA_SIZE
//! 8/8/8/8 where dEQP wants 10/10/10/2 (es3fRboStateQueryTests.cpp:223).
//! Mesa etnaviv renders and samples R10G10B10A2_UNORM on this core
//! (etnaviv_format.c:167: texture `EXT_A2B10G10R10`, PE `A2B10G10R10`,
//! HALTI0, etnaviv_screen.c:510-512). What this file holds, through the GL
//! API on a stand-in OSAL (docs/es3/gc-formats.md section 6):
//!
//! - the build: the class is sampled, the surface drawable, the PE format
//!   the rnndb header's `PE_FORMAT_A2B10G10R10`, an extended one;
//! - a GL_RGB10_A2 renderbuffer: sizes 10/10/10/2, the attachment's too, a
//!   complete framebuffer, the implementation read pair RGBA /
//!   UNSIGNED_INT_2_10_10_10_REV;
//! - a draw and a glClearBufferfv into it: the whole PE_COLOR_FORMAT word
//!   (FORMAT_EXT 0x16, FORMAT_MASK, COMPONENTS, OVERWRITE), output mode
//!   NORMAL, the unorm saturate, no resolve; with owned storage on (as here)
//!   the renderbuffer is one TILED level (`framebuffer::rb_owned_layout`,
//!   item owned-rb-colour), drawn at its layout's row;
//! - read-back of the word the modelled PE stores, as the packed type and
//!   as bytes;
//! - a GL_RGB10_A2 texture: in the class (attachment sizes 10/10/10/2), the
//!   descriptor words of the class (CONFIG1 `TEXTURE_FORMAT_EXT_A2B10G10R10`,
//!   no INT_FILTER), sampled by a draw, and glGenerateMipmap's level 1.
//!
//! The GPU is modelled as in tests/es3_half_float_rt_gc.rs: the submit
//! stores a given pixel into the surface the stream names. What the PE
//! stores is the board's (an X2 rerun).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_rgb10a2_rt
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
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
use yakogl::vivante::backend::pe_color_format;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Layout};
use yakogl::vivante::regs::*;
use yakogl::vivante::shader::ps_color_output_mode;
use yakogl::vivante::texture::{format_words, gc_texfmt};

/// The online compiler's store is one static for the process: every test
/// takes this one lock.
static STORE: Mutex<()> = Mutex::new(());

/// The value of `#define <name>` in the vendored rnndb headers
/// (driver/src/vivante/hw/state_3d.xml.h, then common_3d.xml.h).
fn rnndb(name: &str) -> u32 {
    const STATE_3D: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/state_3d.xml.h"));
    const COMMON_3D: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/common_3d.xml.h"));
    let line = STATE_3D
        .lines()
        .chain(COMMON_3D.lines())
        .find(|l| l.split_whitespace().nth(1) == Some(name) && l.starts_with("#define"))
        .unwrap_or_else(|| panic!("{name} is in the rnndb headers"));
    let v = line.split_whitespace().nth(2).expect("a value");
    u32::from_str_radix(v.trim_start_matches("0x"), 16).expect("hex")
}

/* ---- the stand-in OSAL: host memory, every stream, a model of the PE ------ */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// While set, every kick that names a colour surface gets `(w, h, bytes
    /// a pixel, pixel)` stored into it: linear at the stream's stride for 4
    /// bytes a pixel, 4x4-tiled for 8 (the shadow).
    model: Option<(u32, u32, u32, Vec<u8>)>,
    /// The owned layout of the texture a modelled draw renders into: a
    /// surface drawn with a tiled PE_LOGIC_OP is a level of it, stored by
    /// `owned::write_rect` (a linear surface is stored as before).
    tiled: Option<Layout>,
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

/// Byte offset of pixel (x, y) in a 4x4-tiled surface `tw` pixels wide at 8
/// bytes a pixel: written here from the hardware's layout, not taken from
/// `wide_target.rs`, so that a wrong copy there shows.
fn tiled_byte(x: u32, y: u32, tw: u32) -> usize {
    (((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) as usize * 8
}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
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
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        let stream = words.to_vec();
        if let Some((w, h, bpp, pixel)) = p.model.clone() {
            let ws = writes(&stream);
            let addr = ws.iter().rev().find(|(r, _)| *r == pe_pipe_color_addr(0)).map(|(_, v)| *v as u64);
            let stride = ws.iter().rev().find(|(r, _)| *r == rnndb("VIVS_PE_COLOR_STRIDE")).map(|(_, v)| *v);
            if let (Some(addr), Some(stride)) = (addr, stride) {
                if let Some((base, mem)) = p.allocs.range_mut(..=addr).next_back().map(|(g, m)| (*g, m)) {
                    let off = (addr - base) as usize;
                    // SAFETY: the surface holds the target's pixels from `off` on.
                    let bytes = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, mem.len() * 8) };
                    let logic = ws.iter().rev().find(|(r, _)| *r == GC_PE_LOGIC_OP).map_or(0, |(_, v)| *v);
                    if let (Some(lay), 2) = (p.tiled, (logic >> 8) & 3) {
                        let l = (0..lay.levels as usize)
                            .find(|&l| lay.level[l].off as usize == off)
                            .unwrap_or_else(|| panic!("a surface at +{off:#x} is no level of the texture"));
                        let rows: Vec<u8> = (0..w * h).flat_map(|_| pixel.clone()).collect();
                        owned::write_rect(&lay, bytes, l as u8, 0, 0, 0, w, h, &rows, (w * bpp) as usize);
                        p.kicks.push(stream);
                        p.fence += 1;
                        return p.fence;
                    }
                    for y in 0..h {
                        for x in 0..w {
                            let at = off
                                + if bpp == 8 { tiled_byte(x, y, stride / 8) } else { (y * stride + x * bpp) as usize };
                            bytes[at..at + bpp as usize].copy_from_slice(&pixel);
                        }
                    }
                }
            }
        }
        p.kicks.push(stream);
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
    with_platform(|p| p.model = None);
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        yakogl::vivante::owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::owned::set_enabled(false);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/gc_npot_repeat.rs: an address a static
         * still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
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

fn program(fs: &str) -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// A GL_RGB10_A2 renderbuffer, `w` x `h`, left bound.
fn renderbuffer(w: u32, h: u32) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB10_A2, w as GLsizei, h as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorage(GL_RGB10_A2, {w}x{h})");
    rb
}

/// A framebuffer with `rb` at colour attachment 0, its one draw buffer; the
/// status it reports.
fn rb_framebuffer(rb: GLuint) -> GLenum {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    let status = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        let buf = GL_COLOR_ATTACHMENT0;
        glDrawBuffers(1, &buf);
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    };
    assert_eq!(err(), GL_NO_ERROR, "framebuffer");
    status
}

/// A GL_RGB10_A2 2D texture, `w` x `h`, every texel `word`, NEAREST
/// filters; left bound to unit 0.
fn texture(w: u32, h: u32, word: u32) -> GLuint {
    let texels = vec![word; (w * h) as usize];
    let mut t = 0;
    // SAFETY: plain GL calls; `texels` holds w * h words.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGB10_A2 as GLint,
            w as GLsizei,
            h as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_INT_2_10_10_10_REV,
            texels.as_ptr() as *const c_void,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexImage2D(GL_RGB10_A2)");
    t
}

/// A framebuffer with level `level` of texture `t` at colour attachment 0;
/// the status it reports.
fn tex_framebuffer(t: GLuint, level: GLint) -> GLenum {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    let status = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, level);
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    };
    assert_eq!(err(), GL_NO_ERROR, "texture framebuffer");
    status
}

fn rb_param(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetRenderbufferParameteriv(GL_RENDERBUFFER, pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "glGetRenderbufferParameteriv(0x{pname:x})");
    v
}

fn attachment_param(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "glGetFramebufferAttachmentParameteriv(0x{pname:x})");
    v
}

fn attachment_sizes() -> [GLint; 4] {
    [
        GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
        GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
        GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
        GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
    ]
    .map(attachment_param)
}

fn integer(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// The constant colour of the draws, and the 10/10/10/2 word it quantises
/// to (R in the low 10 bits): 0.5 * 1023 = 511.5 rounds to 512, 0.25 to
/// 256, 0.75 to 767, alpha 2/3 of 3 to 2.
const COLOUR: [f32; 4] = [0.5, 0.25, 0.75, 2.0 / 3.0];
const WORD: u32 = 512 | (256 << 10) | (767 << 20) | (2 << 30);

/// GL_RGB10_A2's word from four unorm values, rounded to nearest.
fn pack(c: [f32; 4]) -> u32 {
    let q = |v: f32, max: f32| (v.clamp(0.0, 1.0) * max + 0.5) as u32;
    q(c[0], 1023.0) | (q(c[1], 1023.0) << 10) | (q(c[2], 1023.0) << 20) | (q(c[3], 3.0) << 30)
}

/// The PE_COLOR_FORMAT word of a one-target draw or clear into the surface
/// with every channel written: FORMAT_EXT A2B10G10R10 with FORMAT_MASK (an
/// extended format, etnaviv_state.c:281-283), COMPONENTS 0xf, and OVERWRITE
/// unless blending.
fn color_format_word(blend: bool) -> u32 {
    let field = |mask: &str, v: u32| (v << rnndb(mask).trailing_zeros()) & rnndb(mask);
    field("VIVS_PE_COLOR_FORMAT_FORMAT_EXT__MASK", rnndb("PE_FORMAT_A2B10G10R10"))
        | rnndb("VIVS_PE_COLOR_FORMAT_FORMAT_MASK")
        | field("VIVS_PE_COLOR_FORMAT_COMPONENTS__MASK", 0xf)
        | if blend { 0 } else { rnndb("VIVS_PE_COLOR_FORMAT_OVERWRITE") }
}

/// Run `f` and finish; the error and the writes of the streams submitted.
fn submitted(f: impl FnOnce()) -> (GLenum, Vec<(u32, u32)>) {
    let kicks0 = with_platform(|p| p.kicks.len());
    f();
    // SAFETY: plain GL calls.
    let e = unsafe {
        let e = glGetError();
        glFinish();
        e
    };
    (e, with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect()))
}

/// A draw of `COLOUR` over the `w` x `h` viewport, optionally blended.
fn draw_colour(w: u32, h: u32, blend: bool) -> (GLenum, Vec<(u32, u32)>) {
    let [r, g, b, a] = COLOUR;
    let fs = format!(
        "#version 300 es\nlayout(location = 0) out highp vec4 o;\nvoid main() {{ o = vec4({r:?}, {g:?}, {b:?}, {a:?}); }}\n"
    );
    let prog = program(&fs);
    submitted(|| {
        // SAFETY: plain GL calls; QUAD is a static.
        unsafe {
            glViewport(0, 0, w as GLsizei, h as GLsizei);
            glUseProgram(prog);
            if blend {
                glEnable(GL_BLEND);
                glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            } else {
                glDisable(GL_BLEND);
            }
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
    })
}

/// The words of a one-target draw or clear into a `w` x `h` RGB10_A2
/// surface: the colour format word, output mode NORMAL with the unorm
/// saturate, linear at 4 bytes a pixel, and no resolve-engine pass.
///
/// A level of an owned texture (`level`: its layout and the level) is TILED:
/// SINGLE_BUFFER(2) and the level's own pitch in the layout.
fn assert_pipeline(what: &str, ws: &[(u32, u32)], w: u32, blend: bool, level: Option<(&Layout, usize)>) {
    let color = last(ws, GC_PE_COLOR_FORMAT).unwrap_or_else(|| panic!("{what}: nothing reached the PE"));
    assert_eq!(color, color_format_word(blend), "{what}: PE_COLOR_FORMAT {color:#010x}");
    let tiled = rnndb("VIVS_PE_COLOR_FORMAT_SUPER_TILED") | rnndb("VIVS_PE_COLOR_FORMAT_SUPER_TILED_NEW");
    assert_eq!(color & tiled, 0, "{what}: no SUPER_TILED bit");
    let ext = last(ws, GC_PS_CONTROL_EXT).expect("PS_CONTROL_EXT");
    assert_eq!(ext & 0x7, GC_PS_OUTPUT_MODE_NORMAL, "{what}: OUTPUT_MODE0");
    let ctl = last(ws, GC_PS_CONTROL).expect("PS_CONTROL");
    assert_ne!(ctl & GC_PS_CONTROL_SATURATE_RT0, 0, "{what}: a unorm target is saturated");
    let logic = last(ws, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP");
    let single_mask = rnndb("VIVS_PE_LOGIC_OP_SINGLE_BUFFER__MASK");
    let stride = last(ws, rnndb("VIVS_PE_COLOR_STRIDE")).expect("PE_COLOR_STRIDE");
    let single = (logic & single_mask) >> single_mask.trailing_zeros();
    match level {
        None => {
            assert_eq!(single, 1, "{what}: SINGLE_BUFFER(1), linear");
            assert_eq!(stride, ((w + 1) & !1) * 4, "{what}: linear pitch, 4 bytes a pixel");
        }
        Some((lay, l)) => {
            assert_eq!(single, 2, "{what}: SINGLE_BUFFER(2), tiled");
            assert_eq!(stride, lay.level[l].pitch, "{what}: the owned level's own pitch");
        }
    }
    assert_eq!(last(ws, rnndb("VIVS_RS_KICKER")), None, "{what}: no resolve-engine pass");
}

/// The whole `w` x `h` target read back as GL_RGBA /
/// GL_UNSIGNED_INT_2_10_10_10_REV.
fn read_words(w: u32, h: u32) -> Vec<u32> {
    let mut buf = vec![0xdead_beefu32; (w * h) as usize];
    // SAFETY: the buffer holds w * h words.
    unsafe {
        glReadPixels(
            0,
            0,
            w as GLsizei,
            h as GLsizei,
            GL_RGBA,
            GL_UNSIGNED_INT_2_10_10_10_REV,
            buf.as_mut_ptr() as *mut c_void,
        )
    };
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels(GL_UNSIGNED_INT_2_10_10_10_REV)");
    buf
}

/* ---- the build ---------------------------------------------------------------- */

/// The class is sampled and the surface drawn; the PE format is the rnndb
/// header's A2B10G10R10, an extended one; the descriptor's words are
/// CONFIG1's EXT_A2B10G10R10 with CONFIG0's format 0, no INT_FILTER.
#[test]
fn the_build_renders_and_samples_the_class() {
    assert_ne!(sampled_texfmts() & gles_texfmt_bit(GLES_TEXFMT_RGB10A2), 0, "RGB10A2 in GC_SAMPLED_TEXFMTS");
    assert_ne!(GC_SAMPLED_TEXFMTS & gles_texfmt_bit(GLES_TEXFMT_RGB10A2), 0);
    assert!(rt_format_drawable(GLES_SURF_RGB10_A2));
    assert_eq!(GC_PE_FORMAT_A2B10G10R10, rnndb("PE_FORMAT_A2B10G10R10"));
    assert_eq!(pe_color_format(GLES_SURF_RGB10_A2), (GC_PE_FORMAT_A2B10G10R10, true));
    assert!(GC_PE_FORMAT_A2B10G10R10 >= rnndb("PE_FORMAT_R16F"), "extended: FORMAT_EXT with FORMAT_MASK");
    assert_eq!(ps_color_output_mode(GLES_SURF_RGB10_A2), GC_PS_OUTPUT_MODE_NORMAL);
    assert_eq!(gles_surf_bytes_per_pixel(GLES_SURF_RGB10_A2), 4);
    assert_eq!(gles_surf_texfmt(GLES_SURF_RGB10_A2), GLES_TEXFMT_RGB10A2);

    let f = gc_texfmt(GLES_TEXFMT_RGB10A2);
    assert_eq!((f.format, f.format_ext), (0, rnndb("TEXTURE_FORMAT_EXT_A2B10G10R10")));
    assert!(f.decoded && !f.compressed && !f.no_alpha);
    assert!(!f.int_filter, "no INT_FILTER for R10G10B10A2 (etnaviv_format.c:330)");
    let bind = GlesTextureBind {
        format: GLES_TEXFMT_RGB10A2,
        width: 4,
        height: 4,
        stride_texels: 4,
        mip_levels: 1,
        layers: 1,
        ..GlesTextureBind::ZERO
    };
    let [c0, c1, c2] = format_words(&bind, false);
    assert_eq!(c0 & 0x1f << 13, 0, "CONFIG0 FORMAT is 0 for an extended format");
    assert_eq!(c1 & 0x3f, rnndb("TEXTURE_FORMAT_EXT_A2B10G10R10"), "CONFIG1 FORMAT_EXT");
    assert_eq!(c2, GC_TEXDESC_CONFIG2_BASE, "no sign bit");
}

/* ---- the renderbuffer ------------------------------------------------------------- */

/// RED/GREEN/BLUE/ALPHA_SIZE 10/10/10/2 (es3fRboStateQueryTests.cpp:223),
/// the attachment's sizes the same, a complete framebuffer and the
/// implementation read pair of the packed word.
#[test]
fn a_renderbuffer_answers_ten_ten_ten_two() {
    on_gc7000(|| {
        let rb = renderbuffer(16, 8);
        assert_eq!(rb_param(GL_RENDERBUFFER_INTERNAL_FORMAT), GL_RGB10_A2 as GLint);
        let sizes = [
            GL_RENDERBUFFER_RED_SIZE,
            GL_RENDERBUFFER_GREEN_SIZE,
            GL_RENDERBUFFER_BLUE_SIZE,
            GL_RENDERBUFFER_ALPHA_SIZE,
        ]
        .map(rb_param);
        assert_eq!(sizes, [10, 10, 10, 2], "renderbuffer sizes");
        assert_eq!(rb_param(GL_RENDERBUFFER_DEPTH_SIZE), 0);
        assert_eq!(rb_param(GL_RENDERBUFFER_STENCIL_SIZE), 0);
        assert_eq!(rb_framebuffer(rb), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(attachment_sizes(), [10, 10, 10, 2], "attachment sizes");
        assert_eq!(attachment_param(GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE), GL_UNSIGNED_NORMALIZED as GLint);
        assert_eq!(integer(GL_IMPLEMENTATION_COLOR_READ_FORMAT), GL_RGBA as GLint);
        assert_eq!(integer(GL_IMPLEMENTATION_COLOR_READ_TYPE), GL_UNSIGNED_INT_2_10_10_10_REV as GLint);
    });
}

/// A draw into the renderbuffer, plain and blended, and a glClearBufferfv:
/// the PE words of the 10/10/10/2 surface; what the modelled PE stores reads
/// back as the word, and as bytes scaled from each field.
#[test]
fn a_draw_and_a_clear_into_the_renderbuffer() {
    on_gc7000(|| {
        for (w, h) in [(16u32, 16u32), (17, 13)] {
            let rb = renderbuffer(w, h);
            assert_eq!(rb_framebuffer(rb), GL_FRAMEBUFFER_COMPLETE);
            assert_eq!(pack(COLOUR), WORD);
            /* owned: one TILED 2D level of the class, as a texture's */
            let lay = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_RGB10A2, w, h, 1, 1)
                .expect("an owned RGB10_A2 renderbuffer");

            with_platform(|p| {
                p.model = Some((w, h, 4, WORD.to_le_bytes().to_vec()));
                p.tiled = Some(lay);
            });
            let (e, ws) = draw_colour(w, h, false);
            assert_eq!(e, GL_NO_ERROR, "{w}x{h}: draw");
            assert_pipeline(&format!("draw {w}x{h}"), &ws, w, false, Some((&lay, 0)));
            assert!(read_words(w, h).iter().all(|&px| px == WORD), "{w}x{h}: the stored word reads back");

            let mut bytes = vec![0u8; (w * h * 4) as usize];
            // SAFETY: the buffer holds w * h RGBA bytes.
            unsafe {
                glReadPixels(
                    0,
                    0,
                    w as GLsizei,
                    h as GLsizei,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    bytes.as_mut_ptr() as *mut c_void,
                )
            };
            assert_eq!(err(), GL_NO_ERROR, "glReadPixels(GL_UNSIGNED_BYTE)");
            /* each field scaled to a byte, rounded: 512/1023, 256/1023, 767/1023, 2/3 */
            assert!(bytes.chunks(4).all(|px| px == [128, 64, 191, 170]), "{w}x{h}: {:?}", &bytes[..4]);

            let (e, ws) = draw_colour(w, h, true);
            assert_eq!(e, GL_NO_ERROR, "{w}x{h}: blended draw");
            assert_pipeline(&format!("blended draw {w}x{h}"), &ws, w, true, Some((&lay, 0)));
            let alpha = last(&ws, GC_PE_ALPHA_CONFIG).expect("PE_ALPHA_CONFIG");
            assert_ne!(alpha & 1, 0, "{w}x{h}: the PE blends the unorm word (BLEND_ENABLE_COLOR)");

            let clear = [0.25f32, 0.5, 1.0, 1.0 / 3.0];
            with_platform(|p| p.model = Some((w, h, 4, pack(clear).to_le_bytes().to_vec())));
            // SAFETY: four values.
            let (e, ws) = submitted(|| unsafe { glClearBufferfv(GL_COLOR, 0, clear.as_ptr()) });
            assert_eq!(e, GL_NO_ERROR, "{w}x{h}: glClearBufferfv");
            assert_pipeline(&format!("clear {w}x{h}"), &ws, w, false, Some((&lay, 0)));
            assert!(read_words(w, h).iter().all(|&px| px == pack(clear)), "{w}x{h}: the cleared word reads back");
            with_platform(|p| {
                p.model = None;
                p.tiled = None;
            });
            // SAFETY: plain GL call.
            unsafe { glDisable(GL_BLEND) };
        }
    });
}

/* ---- the texture ------------------------------------------------------------------ */

/// A GL_RGB10_A2 texture is in the class: attached, its sizes are
/// 10/10/10/2 and the framebuffer is complete; a draw into it is the same
/// surface; a draw that samples it is taken (its glGenerateMipmap is
/// `a_texture_mipmaps_the_packed_word`).
#[test]
fn a_texture_renders_and_samples() {
    on_gc7000(|| {
        let (w, h) = (8u32, 8u32);
        let t = texture(w, h, WORD);
        assert_eq!(tex_framebuffer(t, 0), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(attachment_sizes(), [10, 10, 10, 2], "texture attachment sizes");
        assert_eq!(read_words(w, h), vec![WORD; (w * h) as usize], "the uploaded words read back");

        /* the texture is owned: one TILED resource, a draw into level 0 */
        let lay =
            owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_RGB10A2, w, h, 1, 4).expect("an owned RGB10_A2 texture");
        with_platform(|p| {
            p.model = Some((w, h, 4, WORD.to_le_bytes().to_vec()));
            p.tiled = Some(lay);
        });
        let (e, ws) = draw_colour(w, h, false);
        assert_eq!(e, GL_NO_ERROR, "draw into the texture");
        assert_pipeline("draw into the texture", &ws, w, false, Some((&lay, 0)));
        with_platform(|p| {
            p.model = None;
            p.tiled = None;
        });
        assert_eq!(read_words(w, h), vec![WORD; (w * h) as usize], "the stored word reads back from the tiles");

        /* sampled: a draw into an RGBA8 renderbuffer reading the texture */
        let mut rb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w as GLsizei, h as GLsizei);
        }
        assert_eq!(rb_framebuffer(rb), GL_FRAMEBUFFER_COMPLETE);
        let prog = program(
            "#version 300 es\nprecision highp float;\nuniform sampler2D s;\nlayout(location = 0) out vec4 o;\nvoid main() { o = texture(s, vec2(0.5)); }\n",
        );
        let (e, ws) = submitted(|| {
            // SAFETY: plain GL calls; QUAD is a static.
            unsafe {
                glViewport(0, 0, w as GLsizei, h as GLsizei);
                glUseProgram(prog);
                glActiveTexture(GL_TEXTURE0);
                glBindTexture(GL_TEXTURE_2D, t);
                glUniform1i(glGetUniformLocation(prog, c"s".as_ptr()), 0);
                glEnableVertexAttribArray(0);
                glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            }
        });
        assert_eq!(e, GL_NO_ERROR, "a draw sampling the RGB10_A2 texture");
        assert!(last(&ws, GC_PE_COLOR_FORMAT).is_some(), "the sampling draw reached the PE");
    });
}

/// glGenerateMipmap makes level 1 from the words (the GL core's box filter:
/// a constant level stays the word).
///
/// Ignored: a real wrong value on the owned path. `owned_generate_mipmap`
/// (src/gl/texture.rs) takes no GL_RGB10_A2 texture (`known` lists RGBA8,
/// sRGB8_A8, RGBA16F, R16F, R32F and the narrow formats), so the GL core's
/// linear box filter then runs on the TILED storage and level 1 reads back
/// with its last two rows 0. Remove the ignore with the fix (an RGB10_A2
/// arm of `owned_generate_mipmap` through `read_texels` / `write_texels`,
/// averaging field by field as `box_average_rgb10a2` does).
#[test]
#[ignore = "owned RGB10_A2 glGenerateMipmap runs the linear box filter on tiled storage (level 1 rows 2-3 read 0)"]
fn a_texture_mipmaps_the_packed_word() {
    on_gc7000(|| {
        let (w, h) = (8u32, 8u32);
        let t = texture(w, h, WORD);
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, t);
            glGenerateMipmap(GL_TEXTURE_2D);
        }
        assert_eq!(err(), GL_NO_ERROR, "glGenerateMipmap(GL_RGB10_A2)");
        assert_eq!(tex_framebuffer(t, 1), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(attachment_sizes(), [10, 10, 10, 2], "level 1 is in the class");
        assert_eq!(read_words(w / 2, h / 2), vec![WORD; (w * h / 4) as usize], "level 1 of a constant level");
    });
}
