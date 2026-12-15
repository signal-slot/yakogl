// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP, measured on the Armadillo-X2): an R8 or RG8 texture
//! held as RGBA8888 keeps 0 in the green and blue it lacks under draws and
//! clears (family `gc-narrow-target`, tools/cts/x2-gles3-families/; issue
//! #24; src/vivante/narrow_rt.rs, docs/notes/gc-narrow-colour-targets.md).
//!
//! The texture unit samples such a texture's RGBA8888 store as it is, so a
//! draw or a clear that wrote green or blue showed them in the next look-up
//! (dEQP-GLES3 fbo.render.shared_colorbuffer{,_clear}.tex2d_{r8,rg8}). The
//! words pinned here:
//!
//! * PE_COLOR_FORMAT's COMPONENTS of a draw into an R8 texture is red alone
//!   (alpha is out already: the format has none), an RG8 texture's red and
//!   green, without OVERWRITE; blending changes neither. An R8
//!   renderbuffer is the same store and gets the same mask. RGB8 and RGBA8
//!   textures keep their words (0x7; 0xf with OVERWRITE).
//! * A whole clear of an R8 or RG8 texture is still one resolve-engine
//!   fill, its value's green and blue 0 (A8R8G8B8: alpha 0xff, the format
//!   has none); an RGBA8 texture's fill keeps every channel.
//! * A scissored clear (the clear quad) writes all four channels with
//!   OVERWRITE, as before, from a value whose green and blue are 0.
//! * Draws into an RGBA8 and an R8 texture in one stream each get their own
//!   word (the state group's key carries what the target lacks).
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/gc_pe_wire_stream.rs). No GPU runs; what the X2 shows is the
//! board rerun's question.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_narrow_target
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBindRenderbuffer, glCheckFramebufferStatus, glFramebufferRenderbuffer, glFramebufferTexture2D,
    glGenFramebuffers, glGenRenderbuffers, glRenderbufferStorage,
};
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{
    glBlendFunc, glClear, glClearColor, glDisable, glEnable, glFinish, glGetError, glScissor, glViewport,
};
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_debug_rs_clear, gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are
/// process-global.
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
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        /* leaked, not freed: a static of the library that still names the
         * block must find memory (tests/gc_npot_repeat.rs) */
        match p.allocs.remove(&m.gpu) {
            Some(a) => core::mem::forget(a.mem),
            None if !m.impl_.is_null() => {
                p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu))
            }
            None => {}
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The stream is kept and its fence raised; every kick completes at once.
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
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        let words = words.to_vec();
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

/* ---- GL plumbing ------------------------------------------------------------------- */

/// Run `case` on the real Vivante back end over the stand-in OSAL and a
/// fresh 64x64 context.
fn with_backend<R>(case: impl FnOnce() -> R) -> R {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        *p = Platform::default();
    });
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        gc_debug_rs_clear(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    r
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

const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0, 0.5, 0.25, 0.5); }\n";

/// One triangle's positions.
static TRI: [f32; 12] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0];

/// A program and a buffer of [`TRI`] at attribute 0, bound and enabled.
fn setup() {
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glViewport(0, 0, 64, 64);
        let mut vbo: GLuint = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            core::mem::size_of_val(&TRI) as GLsizeiptr,
            TRI.as_ptr() as *const c_void,
            GL_STATIC_DRAW,
        );
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
    }
    no_error("the setup");
}

/// A complete 64x64 framebuffer object with a texture at colour 0 (sized
/// `internalformat`, uploaded as `format`) and no depth or stencil
/// attachment, bound.
fn tex_fbo(internalformat: GLenum, format: GLenum) {
    // SAFETY: plain GL calls.
    unsafe {
        let mut fb: GLuint = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let mut tex: GLuint = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, internalformat as GLint, 64, 64, 0, format, GL_UNSIGNED_BYTE, core::ptr::null());
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, 64, 64);
    }
    no_error("the framebuffer object");
}

/// A complete 64x64 framebuffer object with a `format` renderbuffer at
/// colour 0 and nothing else, bound.
fn rb_fbo(format: GLenum) {
    // SAFETY: plain GL calls.
    unsafe {
        let mut fb: GLuint = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let mut rb: GLuint = 0;
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, 64, 64);
    }
    no_error("the framebuffer object");
}

/// Every register write of `words`, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    out.push((base + 4 * k as u32, words[i + 1 + k]));
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

/// What `f` submits, after a glFinish.
fn streams(f: impl FnOnce()) -> Vec<Vec<u32>> {
    with_platform(|p| p.kicks.clear());
    f();
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    no_error("the commands");
    with_platform(|p| core::mem::take(&mut p.kicks))
}

/// The value `reg` holds at each DRAW_INSTANCED of what `f` submits
/// (u32::MAX: never written in that kick).
fn at_each_draw(reg: u32, f: impl FnOnce()) -> Vec<u32> {
    let mut found = Vec::new();
    for words in streams(f) {
        let mut cur = u32::MAX;
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = ((w >> 16) & 0x3ff) as usize;
                    let base = (w & 0xffff) * 4;
                    for k in 0..count {
                        if base + 4 * k as u32 == reg {
                            cur = words[i + 1 + k];
                        }
                    }
                    i += 1 + count;
                }
                GC_OP_DRAW_INSTANCED => {
                    found.push(cur);
                    i += 4;
                }
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    found
}

/// The one draw's PE_COLOR_FORMAT.
fn pe_color_of(f: impl FnOnce()) -> u32 {
    let v = at_each_draw(GC_PE_COLOR_FORMAT, f);
    assert_eq!(v.len(), 1, "one DRAW_INSTANCED");
    v[0]
}

fn draw() {
    // SAFETY: a plain GL call; setup() bound the program and the array.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
}

/// COMPONENTS and OVERWRITE of a PE_COLOR_FORMAT word.
fn colour_bits(v: u32) -> (u32, bool) {
    let comp = (0..16).find(|&m| v & pe_color_format_components(0xf) == pe_color_format_components(m)).unwrap();
    (comp, v & GC_PE_COLOR_FORMAT_OVERWRITE != 0)
}

/// A colour of distinct channels: 0xcc, 0x66, 0x1a, 0x99 as unorm bytes.
const COLOUR: [f32; 4] = [0.8, 0.4, 0.1, 0.6];

fn clear_colour() {
    // SAFETY: a plain GL call.
    unsafe { glClearColor(COLOUR[0], COLOUR[1], COLOUR[2], COLOUR[3]) };
}

/// The RS fill values of a whole colour clear (RS_CLEAR_CONTROL's four
/// value words after it); the clear must be a fill, not a quad.
fn fill_value(kicks: &[Vec<u32>]) -> u32 {
    let all: Vec<(u32, u32)> = kicks.iter().flat_map(|k| writes(k)).collect();
    let at = all.iter().position(|&(r, _)| r == GC_RS_CLEAR_CONTROL).expect("an RS fill");
    let values: Vec<u32> = all[at + 1..at + 5].iter().map(|&(_, v)| v).collect();
    assert!(values.iter().all(|&v| v == values[0]), "one value in every word: {values:x?}");
    values[0]
}

/// Do three consecutive registers of `kicks` hold `v`'s bits, in order?
fn writes_floats(kicks: &[Vec<u32>], v: [f32; 3]) -> bool {
    let want = v.map(f32::to_bits);
    kicks.iter().any(|k| {
        writes(k).windows(3).any(|w| w[1].0 == w[0].0 + 4 && w[2].0 == w[1].0 + 4 && [w[0].1, w[1].1, w[2].1] == want)
    })
}

/* ---- draws ---------------------------------------------------------------------- */

#[test]
fn a_draw_into_an_r8_texture_writes_red_alone() {
    with_backend(|| {
        setup();
        tex_fbo(GL_R8, GL_RED);
        assert_eq!(colour_bits(pe_color_of(draw)), (0x1, false));
    });
}

#[test]
fn a_draw_into_an_rg8_texture_writes_red_and_green() {
    with_backend(|| {
        setup();
        tex_fbo(GL_RG8, GL_RG);
        assert_eq!(colour_bits(pe_color_of(draw)), (0x3, false));
    });
}

#[test]
fn blending_into_an_r8_texture_keeps_the_mask() {
    with_backend(|| {
        setup();
        tex_fbo(GL_R8, GL_RED);
        let c = pe_color_of(|| {
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_BLEND);
                glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            }
            draw();
        });
        assert_eq!(colour_bits(c), (0x1, false));
    });
}

#[test]
fn an_r8_renderbuffer_is_masked_the_same() {
    with_backend(|| {
        setup();
        rb_fbo(GL_R8);
        assert_eq!(colour_bits(pe_color_of(draw)), (0x1, false));
    });
}

#[test]
fn rgb8_and_rgba8_textures_keep_their_words() {
    with_backend(|| {
        setup();
        tex_fbo(GL_RGB8, GL_RGB);
        assert_eq!(colour_bits(pe_color_of(draw)), (0x7, false), "RGB8: alpha alone out");
        tex_fbo(GL_RGBA8, GL_RGBA);
        assert_eq!(colour_bits(pe_color_of(draw)), (0xf, true), "RGBA8: every channel, OVERWRITE");
    });
}

#[test]
fn each_target_of_one_stream_gets_its_own_word() {
    with_backend(|| {
        setup();
        /* two framebuffers drawn one after the other, no flush between: the
         * pixel engine's group must not be skipped as unchanged */
        let fbos: Vec<(GLenum, GLenum, GLuint)> = [(GL_RGBA8, GL_RGBA), (GL_R8, GL_RED), (GL_RGBA8, GL_RGBA)]
            .into_iter()
            .map(|(i, f)| {
                tex_fbo(i, f);
                let mut fb: GLint = 0;
                // SAFETY: a plain GL query.
                unsafe { yakogl::gl::state::glGetIntegerv(GL_FRAMEBUFFER_BINDING, &mut fb) };
                (i, f, fb as GLuint)
            })
            .collect();
        let words = at_each_draw(GC_PE_COLOR_FORMAT, || {
            for &(_, _, fb) in &fbos {
                // SAFETY: plain GL calls on a framebuffer this test made.
                unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
                draw();
            }
        });
        let bits: Vec<(u32, bool)> = words.into_iter().map(colour_bits).collect();
        assert_eq!(bits, [(0xf, true), (0x1, false), (0xf, true)]);
    });
}

/* ---- clears --------------------------------------------------------------------- */

#[test]
fn a_whole_clear_of_an_r8_texture_fills_zero_green_and_blue() {
    with_backend(|| {
        tex_fbo(GL_R8, GL_RED);
        clear_colour();
        // SAFETY: a plain GL call.
        let kicks = streams(|| unsafe { glClear(GL_COLOR_BUFFER_BIT) });
        assert_eq!(fill_value(&kicks), 0xffcc_0000, "A8R8G8B8: alpha 1, red, no green or blue");
    });
}

#[test]
fn a_whole_clear_of_an_rg8_texture_fills_zero_blue() {
    with_backend(|| {
        tex_fbo(GL_RG8, GL_RG);
        clear_colour();
        // SAFETY: a plain GL call.
        let kicks = streams(|| unsafe { glClear(GL_COLOR_BUFFER_BIT) });
        assert_eq!(fill_value(&kicks), 0xffcc_6600);
    });
}

#[test]
fn a_whole_clear_of_an_rgba8_texture_keeps_every_channel() {
    with_backend(|| {
        tex_fbo(GL_RGBA8, GL_RGBA);
        clear_colour();
        // SAFETY: a plain GL call.
        let kicks = streams(|| unsafe { glClear(GL_COLOR_BUFFER_BIT) });
        assert_eq!(fill_value(&kicks), 0x99cc_661a);
    });
}

#[test]
fn a_clear_quad_of_an_r8_texture_writes_zero_green_and_blue() {
    with_backend(|| {
        tex_fbo(GL_R8, GL_RED);
        clear_colour();
        let scissored = || {
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_SCISSOR_TEST);
                glScissor(0, 0, 16, 16);
                glClear(GL_COLOR_BUFFER_BIT);
                glDisable(GL_SCISSOR_TEST);
            }
        };
        let kicks = streams(scissored);
        assert!(writes_floats(&kicks, [COLOUR[0], 0.0, 0.0]), "the quad's constants: red, 0, 0");
        assert!(!writes_floats(&kicks, [COLOUR[0], COLOUR[1], COLOUR[2]]), "not the application's green and blue");
        assert_eq!(colour_bits(pe_color_of(scissored)), (0xf, true), "the whole pixel, as before");
    });
}

#[test]
fn a_clear_quad_of_an_rgba8_texture_keeps_the_application_colour() {
    with_backend(|| {
        tex_fbo(GL_RGBA8, GL_RGBA);
        clear_colour();
        let kicks = streams(|| {
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_SCISSOR_TEST);
                glScissor(0, 0, 16, 16);
                glClear(GL_COLOR_BUFFER_BIT);
            }
        });
        assert!(writes_floats(&kicks, [COLOUR[0], COLOUR[1], COLOUR[2]]));
    });
}
