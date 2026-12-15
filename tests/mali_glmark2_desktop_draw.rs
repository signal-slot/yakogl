// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2's desktop scene on the Mali back end, through the GL API on the
//! host: each window is drawn as a quad into its own NPOT FBO texture
//! (colour only), the blur effect runs a horizontal then a vertical
//! convolution pass between two FBOs, and the result is composited to the
//! default framebuffer with blending; the shadow effect draws a blended
//! shadow quad under each window.
//!
//! The real Mali back end runs over a mock OSAL; no GPU runs. The draw hook
//! records what the back end was given for each draw (target, textures,
//! blend state) and the test pins FBO completeness, the pass order, which
//! texture each pass samples (the storage the previous pass drew into), the
//! blend state of the composites and GL_NO_ERROR. The GLSL is the test's
//! own: the same shapes as the scene (three look-ups at constant offsets
//! from the varying; a window sampled through a colour; a constant-alpha
//! shadow), not glmark2's text.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_desktop_draw
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, YakoglBackend};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OsalMaliKick, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/* ---- the Mali over a mock OSAL ------------------------------------------ */

const GPU: OsalMaliGpu = OsalMaliGpu::T6;
const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

static FENCES: AtomicI64 = AtomicI64::new(0);

/// Buffers made so far: (GPU VA, CPU address, bytes). Each VA is its number
/// times 16 MiB, far from any CPU address.
static BUFFERS: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr().cast::<c_void>();
    let mut b = BUFFERS.lock().unwrap();
    let gpu = 0x40_0000_0000 + (b.len() as u64 + 1) * (16 << 20);
    b.push((gpu, cpu as usize, size));
    *out = OsalGpuMem { cpu, gpu, phys: 0, size, impl_: cpu };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem::ZERO;
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    if len == core::mem::size_of::<OsalMaliKick>() {
        let _ = *kick.cast::<OsalMaliKick>();
    }
    FENCES.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCES.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    match what {
        OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => *out.cast::<OsalMaliGpu>() = GPU,
        OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => *out.cast::<OsalMaliHeap>() = HEAP,
        _ => return -ENOTSUP,
    }
    0
}

/// The OSAL's log hook: the library only calls it as `log("%s", line)`.
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    eprintln!("osal log: {}", core::ffi::CStr::from_ptr(line).to_string_lossy());
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    // SAFETY: see `m_log`: the same calling convention for these arguments.
    log: Some(unsafe {
        core::mem::transmute::<
            unsafe extern "C" fn(*const c_char, *const c_char),
            unsafe extern "C" fn(*const c_char, ...),
        >(m_log)
    }),
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

use yakogl::shaderc::{SHC_BF_INV_SRC_ALPHA, SHC_BF_SRC_ALPHA};

/// What the back end was given for one draw.
#[derive(Clone, Copy, Debug)]
struct Seen {
    index_count: u32,
    target_gpu: u64,
    target_w: u32,
    target_h: u32,
    num_textures: u8,
    tex_incomplete: u8,
    tex_base_gpu: u64,
    tex_w: u32,
    tex_h: u32,
    tex_mips: u8,
    tex_linear: u8,
    tex_wrap: (u8, u8),
    blend: bool,
    src_rgb: u8,
    dst_rgb: u8,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

const W: usize = 200;
const H: usize = 150;

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let dr = &*d;
    let mali = yakogl::mali::backend::mali_draw(d);
    let t = &dr.textures[0];
    SEEN.lock().unwrap().push(Seen {
        index_count: dr.index_count,
        target_gpu: dr.target_gpu,
        target_w: dr.target_w,
        target_h: dr.target_h,
        num_textures: dr.num_textures,
        tex_incomplete: t.incomplete,
        tex_base_gpu: t.base_gpu,
        tex_w: t.width,
        tex_h: t.height,
        tex_mips: t.mip_levels,
        tex_linear: t.linear_filter,
        tex_wrap: (t.wrap_s, t.wrap_t),
        blend: dr.blend,
        src_rgb: dr.blend_src_rgb,
        dst_rgb: dr.blend_dst_rgb,
        mali,
    });
    mali
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

const N: GLsizei = 32;

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
        // SAFETY: the Mali table copied bit for bit with only `draw`
        // replaced; the OSAL and the copy are leaked; the lock serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            let mut b: YakoglBackend = core::ptr::read(&yakogl::mali::backend::yakogl_backend_mali);
            b.draw = Some(b_draw);
            backend::g_backend = Box::leak(Box::new(b));
            assert_eq!(yakogl::mali::backend::mali_init(), 0);
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(N as u32, N as u32).is_null());
            glViewport(0, 0, N, N);
        }
    });
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_BLEND);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn ok(what: &str) {
    // SAFETY: plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: glGetError 0x{e:x}");
}

/// Compile a shader; Err is the info log of a refusal.
fn try_shader(ty: GLenum, text: &str) -> Result<GLuint, String> {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        if ok == 1 {
            Ok(s)
        } else {
            Err(String::from_utf8_lossy(&log[..n as usize]).into_owned())
        }
    }
}

fn try_program(vs: &str, fs: &str) -> Result<GLuint, String> {
    let v = try_shader(GL_VERTEX_SHADER, vs).map_err(|e| format!("vertex: {e}"))?;
    let f = try_shader(GL_FRAGMENT_SHADER, fs).map_err(|e| format!("fragment: {e}"))?;
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok == 1 {
            Ok(p)
        } else {
            Err("link".into())
        }
    }
}

fn program(vs: &str, fs: &str) -> GLuint {
    try_program(vs, fs).unwrap_or_else(|e| panic!("did not build: {e}"))
}

const VS: &str = "attribute vec4 p;\nvarying vec2 uv;\nvoid main() { gl_Position = p; uv = p.xy * 0.5 + 0.5; }\n";
/// Window: a texture times a constant tint, one look-up at the varying.
const FS_WINDOW: &str = "precision mediump float;\nuniform sampler2D tex;\nvarying vec2 uv;\nvoid main() { gl_FragColor = texture2D(tex, uv) * vec4(0.9, 0.9, 0.9, 1.0); }\n";
/// Three taps along one axis at constant offsets of one texel from the
/// varying (weights 1/4, 1/2, 1/4), one program per axis.
fn fs_blur(dx: i32, dy: i32) -> String {
    let (sx, sy) = (dx as f32 / W as f32, dy as f32 / H as f32);
    format!(
        "precision mediump float;\nuniform sampler2D tex;\nvarying vec2 uv;\nvoid main() {{\n  vec4 c = texture2D(tex, uv + vec2({:.7}, {:.7})) * 0.25 + texture2D(tex, uv) * 0.5 + texture2D(tex, uv + vec2({:.7}, {:.7})) * 0.25;\n  gl_FragColor = vec4(c.xyz, 1.0);\n}}\n",
        -sx, -sy, sx, sy
    )
}
/// The composite of a blurred window: its texture times a constant alpha.
const FS_COMP: &str = "precision mediump float;\nuniform sampler2D tex;\nvarying vec2 uv;\nvoid main() { gl_FragColor = texture2D(tex, uv) * vec4(1.0, 1.0, 1.0, 0.8); }\n";
/// The same composite with the result's `.xyz` rebuilt into a vec4: the
/// shape of the scene's blur shader end (`vec4(c.xyz, 1.0)`).
const FS_XYZ: &str = "precision mediump float;\nuniform sampler2D tex;\nvarying vec2 uv;\nvoid main() { gl_FragColor = vec4(texture2D(tex, uv).xyz, 0.8); }\n";
/// The shadow: black with a constant alpha, no texture.
const FS_SHADOW: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.0, 0.0, 0.0, 0.5); }\n";

/// A full-viewport quad as two triangles; the draw's record.
fn quad(what: &str) -> Seen {
    let p: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    static IDX: [u16; 6] = [0, 2, 1, 2, 1, 3];
    SEEN.lock().unwrap().clear();
    let before = backend::draws_refused();
    // SAFETY: `p` and `IDX` outlive the draw, which `glFinish` completes.
    let e = unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, p.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
        glFinish();
        glGetError()
    };
    assert_eq!(e, GL_NO_ERROR, "{what}: glGetError 0x{e:x}, draws {:?}", SEEN.lock().unwrap());
    assert_eq!(backend::draws_refused(), before, "{what}: a draw was refused");
    let s = SEEN.lock().unwrap().iter().rev().find(|s| s.index_count == 6).copied();
    let s = s.unwrap_or_else(|| panic!("{what}: the draw did not reach the back end"));
    assert_eq!(s.mali, 0, "{what}: mali_draw refused");
    s
}

/// An NPOT RGBA texture (window size, LINEAR, CLAMP_TO_EDGE, no mips) and
/// an FBO with it as the only attachment; the FBO must be complete.
fn target() -> (GLuint, GLuint) {
    let (mut tex, mut fbo) = (0, 0);
    // SAFETY: room for one name each; the texture has no data.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            W as GLsizei,
            H as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        let st = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        assert_eq!(st, GL_FRAMEBUFFER_COMPLETE, "window FBO: status 0x{st:x}");
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    ok("target");
    (tex, fbo)
}

/// Draw one quad with program `p` into `fbo` (0: the default framebuffer),
/// sampling `src` on unit 0 when it is not 0.
fn pass(p: GLuint, src: GLuint, fbo: GLuint, blend: bool, what: &str) -> Seen {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        if fbo != 0 {
            glViewport(0, 0, W as GLsizei, H as GLsizei);
        } else {
            glViewport(0, 0, N, N);
        }
        glUseProgram(p);
        if src != 0 {
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, src);
            glUniform1i(glGetUniformLocation(p, c"tex".as_ptr()), 0);
        }
        if blend {
            glEnable(GL_BLEND);
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        } else {
            glDisable(GL_BLEND);
        }
    }
    ok(&format!("{what}: setup"));
    let d = quad(what);
    if fbo != 0 {
        assert_ne!(d.target_gpu, 0, "{what}: draws to the FBO's texture");
        assert_eq!((d.target_w, d.target_h), (W as u32, H as u32), "{what}: target size");
    } else {
        assert_eq!((d.target_w, d.target_h), (N as u32, N as u32), "{what}: default target size");
    }
    assert_eq!(d.blend, blend, "{what}: blend state");
    if blend {
        assert_eq!((d.src_rgb, d.dst_rgb), (SHC_BF_SRC_ALPHA as u8, SHC_BF_INV_SRC_ALPHA as u8), "{what}: factors");
    }
    if src != 0 {
        assert_eq!(d.num_textures, 1, "{what}: one texture");
        assert_eq!(d.tex_incomplete, 0, "{what}: the sampled texture is complete");
        assert_eq!((d.tex_w, d.tex_h), (W as u32, H as u32), "{what}: texture size");
        assert_eq!(d.tex_mips, 1, "{what}: no mips");
        assert_eq!(d.tex_linear, 1, "{what}: GL_LINEAR");
        assert_eq!(d.tex_wrap, (backend::GLES_WRAP_CLAMP_TO_EDGE, backend::GLES_WRAP_CLAMP_TO_EDGE), "{what}: wrap");
    }
    d
}

/// A tiny RGBA texture standing in for the window's content source.
fn content_texture() -> GLuint {
    let mut t = 0;
    let px = [[200u8, 100, 50, 255]; W * H];
    // SAFETY: W*H texels.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            W as GLsizei,
            H as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr().cast(),
        );
    }
    ok("content texture");
    t
}

/// Window quads rendered into NPOT FBO textures: two windows, each its own
/// FBO and storage, each sampling the content texture.
#[test]
fn windows_render_to_npot_textures() {
    let _g = context();
    let content = content_texture();
    let win = program(VS, FS_WINDOW);
    let (_t0, f0) = target();
    let (_t1, f1) = target();
    let d0 = pass(win, content, f0, false, "window 0");
    let d1 = pass(win, content, f1, false, "window 1");
    assert_ne!(d0.target_gpu, d1.target_gpu, "each window has its own storage");
    assert_ne!(d0.tex_base_gpu, d0.target_gpu, "the content is not the target");
    assert_eq!(d0.tex_base_gpu, d1.tex_base_gpu, "both windows sample the same content");
    assert_eq!(backend::draws_refused(), 0);
}

/// Blur effect: H then V between two FBOs, then the blended composite.
#[test]
fn blur_effect_passes_then_blended_composite() {
    let _g = context();
    let content = content_texture();
    let win = program(VS, FS_WINDOW);
    let (twin, fwin) = target();
    let (tmid, fmid) = target();
    let (tout, fout) = target();
    let (bh, bv) = (program(VS, &fs_blur(1, 0)), program(VS, &fs_blur(0, 1)));
    let comp = program(VS, FS_COMP);

    let w = pass(win, content, fwin, false, "window");
    let h = pass(bh, twin, fmid, false, "horizontal");
    let v = pass(bv, tmid, fout, false, "vertical");
    assert_eq!(h.tex_base_gpu, w.target_gpu, "horizontal samples the window's storage");
    assert_eq!(v.tex_base_gpu, h.target_gpu, "vertical samples the horizontal pass's storage");
    assert_ne!(h.target_gpu, w.target_gpu);
    assert_ne!(v.target_gpu, h.target_gpu);
    assert_ne!(v.target_gpu, w.target_gpu);

    /* the composite: the vertical pass's output, blended on the default framebuffer */
    let c = pass(comp, tout, 0, true, "composite");
    assert_eq!(c.tex_base_gpu, v.target_gpu, "the composite samples the vertical pass's storage");
    assert_eq!(backend::draws_refused(), 0);
}

/// Shadow effect: a blended, texture-less shadow quad under each window's
/// blended composite, on the default framebuffer.
#[test]
fn shadow_quad_under_each_window() {
    let _g = context();
    let content = content_texture();
    let win = program(VS, FS_WINDOW);
    let shadow = program(VS, FS_SHADOW);
    let comp = program(VS, FS_COMP);
    let (tw0, f0) = target();
    let (tw1, f1) = target();
    pass(win, content, f0, false, "window 0");
    pass(win, content, f1, false, "window 1");
    let mut order = Vec::new();
    for (i, t) in [tw0, tw1].into_iter().enumerate() {
        let s = pass(shadow, 0, 0, true, &format!("shadow {i}"));
        assert_eq!(s.num_textures, 0, "the shadow samples nothing");
        order.push(("shadow", s));
        let c = pass(comp, t, 0, true, &format!("window {i} composite"));
        order.push(("window", c));
    }
    let names: Vec<_> = order.iter().map(|o| o.0).collect();
    assert_eq!(names, ["shadow", "window", "shadow", "window"], "draw order: a shadow under each window");
    assert_ne!(order[1].1.tex_base_gpu, order[3].1.tex_base_gpu, "each composite samples its own window");
    assert_eq!(backend::draws_refused(), 0);
}

/// A texture result read through a swizzle (`.xyz`), refused at the tip
/// (TEX_SWIZZLE). The blur passes of the scene end with `vec4(c.xyz, 1.0)`,
/// so a lone `.xyz` after one look-up is refused while the three-tap sum
/// above builds. Refused with the gap's message, or compiled (printed): its
/// lowering is the change that draws it.
#[test]
fn texture_result_swizzle_is_refused() {
    let _g = context();
    match try_program(VS, FS_XYZ) {
        Err(e) => assert!(e.contains("is not lowered yet"), "{e}"),
        Ok(_) => println!("a swizzled texture result compiles now"),
    }
}
