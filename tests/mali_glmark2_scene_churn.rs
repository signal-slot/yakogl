// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test of glmark2's scene-to-scene churn on the Mali back end
//! (plan #367). glmark2 runs 33 scenes in one context; each creates
//! programs, a texture, buffers and a framebuffer, draws, and deletes them.
//! The board tally counts out-of-memory lines, so the churn must leave no
//! GL error and no growth the host can see.
//!
//! Each iteration: two programs (a lit pair and a textured pair, shaders
//! deleted after link as glmark2 does), a 2x2 texture, a VBO of the quad, an
//! RGBA8 FBO; draw with program A, switch to B with uniform updates, draw,
//! read one pixel, delete everything; three frames a scene. 40 iterations
//! (> 33 scenes) run in `churn_like_33_scenes`, 500 in `churn_500`.
//!
//! Level reached: link plus draw submission (as `mali_glmark2_scene_draw`):
//! the host has no Mali OSAL, so `mali_draw` ends at `-ENODEV` and no pixel
//! is written, and the read-back pixel's value is not checked (only that
//! glReadPixels raises no error). "Correct" is what the Mali was handed for
//! each draw: the scene's 8x8 FBO texture as the target, the lit program's
//! `u_color` of that frame in its fragment uniform words and no texture, the
//! textured program's own fragment shader and this scene's 2x2 texture on
//! unit 0; and no GL error anywhere.
//!
//! Resource use is observed through the stand-in OSAL: it counts every
//! `gpu_alloc` and `gpu_free` (textures and buffers are allocated there, 9
//! allocations a scene at c95c78fc, 7183f671 and d207ede5), and after every
//! scene the live count and bytes must equal those after the first scene.
//! The shader keep region (`shaderc::online::store::keep_in_use`) must not
//! grow either, and the GL names handed out must be recycled. Measured at
//! c95c78fc, 7183f671 and d207ede5: no growth over 500 scenes, no defect
//! found.
//!
//! Not a tools/check.sh row (a later check-rows item adds it).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_scene_churn
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glDeleteBuffers, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::backend::{mali_draw, yakogl_backend_mali};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENODEV;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

/// GPU memory the back end holds: allocations not yet freed, and their bytes.
/// The host memory itself is leaked (a freed block is never handed out again,
/// so a use after free cannot alias a new object).
static ALLOCS: AtomicI64 = AtomicI64::new(0);
static LIVE: AtomicI64 = AtomicI64::new(0);
static LIVE_BYTES: AtomicI64 = AtomicI64::new(0);
/// The gpu address of the last allocation, to know where a texture's storage is.
static LAST_GPU: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u8; size].into_boxed_slice()).as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    ALLOCS.fetch_add(1, Ordering::SeqCst);
    LAST_GPU.store(p as u64, Ordering::SeqCst);
    LIVE.fetch_add(1, Ordering::SeqCst);
    LIVE_BYTES.fetch_add(size as i64, Ordering::SeqCst);
    0
}
unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    if !mem.is_null() && !(*mem).cpu.is_null() {
        LIVE.fetch_sub(1, Ordering::SeqCst);
        LIVE_BYTES.fetch_sub((*mem).size as i64, Ordering::SeqCst);
    }
    0
}

fn allocs() -> i64 {
    ALLOCS.load(Ordering::SeqCst)
}

fn live() -> (i64, i64) {
    (LIVE.load(Ordering::SeqCst), LIVE_BYTES.load(Ordering::SeqCst))
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// What the back end was handed for one draw, and what the Mali made of it.
#[derive(Clone, Debug)]
struct Seen {
    target_gpu: u64,
    target_w: u32,
    fs: usize,
    num_textures: u8,
    tex_unit: u8,
    tex_gpu: u64,
    tex_w: u32,
    fs_words: Vec<u32>,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let t = &d.textures[0];
    let fs_words = if d.fs_uniform_cpu.is_null() {
        Vec::new()
    } else {
        core::slice::from_raw_parts(d.fs_uniform_cpu as *const u32, d.fs_uniform_dwords as usize).to_vec()
    };
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen {
        target_gpu: d.target_gpu,
        target_w: d.target_w,
        fs: d.fs as usize,
        num_textures: d.num_textures,
        tex_unit: t.unit,
        tex_gpu: t.base_gpu,
        tex_w: t.width,
        fs_words,
        mali,
    });
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The Mali's table with the stand-in's own entries (a draw that records, a
/// heap base, no hardware to start or wait for).
fn stand_in() -> &'static YakoglBackend {
    let m = &yakogl_backend_mali;
    Box::leak(Box::new(YakoglBackend {
        name: m.name,
        native_attrib_formats: m.native_attrib_formats,
        rt_rgba8888_is_bgra: m.rt_rgba8888_is_bgra,
        mip_level_align: m.mip_level_align,
        compressed_blocks_in_rows: m.compressed_blocks_in_rows,
        native_layered_textures: m.native_layered_textures,
        front_facing_shader_variant: m.front_facing_shader_variant,
        etc1_decoded_at_upload: m.etc1_decoded_at_upload,
        init: Some(b_init),
        shutdown: None,
        draw: Some(b_draw),
        flush: Some(b_ok),
        finish: Some(b_ok),
        finish_previous: None,
        kick_id: None,
        kick_pending: None,
        heap_base: Some(b_heap_base),
        counters: None,
        texture_released: None,
        surface_swapped: None,
        texture_uploaded: None,
        max_instance_divisor: m.max_instance_divisor,
        wait_kick: None,
        samples_texel_copies: m.samples_texel_copies,
        attachment_gone: None,
        depth_resolve: None,
        query_begin: None,
        query_end: None,
        query_result: None,
        generate_mipmap: m.generate_mipmap,
        return_mipmap_chain: m.return_mipmap_chain,
        linear_row_align: m.linear_row_align,
        uniforms_host_only: m.uniforms_host_only,
        ds_write: None,
        stencil_resolve: None,
        max_samples: m.max_samples,
    }))
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = stand_in();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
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
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n as usize]));
        s
    }
}

fn program(vs: &str, fs: &str, attribs: &[&core::ffi::CStr]) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        for (i, a) in attribs.iter().enumerate() {
            glBindAttribLocation(p, i as GLuint, a.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glDetachShader(p, v);
        glDetachShader(p, f);
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/// An RGBA8 texture as the colour attachment of a framebuffer.
fn target(w: i32, h: i32) -> (GLuint, GLuint) {
    let (mut fbo, mut tex) = (0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, w, h);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    (fbo, tex)
}

/// Position (xyz) and coordinate (uv) per vertex, two triangles.
static QUAD: [f32; 30] = [
    -1.0, -1.0, 0.0, 0.0, 0.0, 1.0, -1.0, 0.0, 1.0, 0.0, -1.0, 1.0, 0.0, 0.0, 1.0, -1.0, 1.0, 0.0, 0.0, 1.0, 1.0, -1.0,
    0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0,
];

const LIT_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform mat4 u_mvp;
varying mediump vec2 v_uv;
void main()
{
    gl_Position = u_mvp * vec4(a_pos, 1.0);
    v_uv = a_uv;
}
";
const LIT_FS: &str = "precision mediump float;
uniform vec4 u_color;
varying mediump vec2 v_uv;
void main()
{
    gl_FragColor = vec4(u_color.rgb * (0.2 + 0.8 * v_uv.x), 1.0);
}
";
const TEX_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
varying mediump vec2 v_uv;
void main()
{
    gl_Position = vec4(a_pos, 1.0);
    v_uv = a_uv;
}
";
const TEX_FS: &str = "precision mediump float;
uniform sampler2D u_tex;
varying mediump vec2 v_uv;
void main()
{
    gl_FragColor = texture2D(u_tex, v_uv);
}
";

/// What one iteration handed out, to compare across iterations.
#[derive(Debug, PartialEq)]
struct Names {
    progs: [GLuint; 2],
    tex: GLuint,
    rt: GLuint,
    vbo: GLuint,
    fbo: GLuint,
}

fn draw_quad(vbo: GLuint) -> (GLenum, Seen) {
    SEEN.lock().unwrap().clear();
    // SAFETY: the VBO holds QUAD; strides and offsets are inside it.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 20, core::ptr::null());
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 20, 12usize as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    let de = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    assert_eq!(s.len(), 1, "one glDrawArrays, one draw handed to the back end");
    (de, s.into_iter().next().unwrap())
}

/// One scene: create, draw, switch, read, delete.
fn scene() -> Names {
    let mut n = Names { progs: [0; 2], tex: 0, rt: 0, vbo: 0, fbo: 0 };
    let texels = [0xffu8, 0, 0, 0xff, 0, 0xff, 0, 0xff, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
    let ident: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    n.progs[0] = program(LIT_VS, LIT_FS, &[c"a_pos", c"a_uv"]);
    n.progs[1] = program(TEX_VS, TEX_FS, &[c"a_pos", c"a_uv"]);
    let (fbo, rt) = target(8, 8);
    n.fbo = fbo;
    n.rt = rt;
    let src_gpu;
    // SAFETY: room for one name each; the arrays outlive the calls.
    unsafe {
        glGenTextures(1, &mut n.tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, n.tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        let before = allocs();
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        assert_eq!(allocs(), before + 1, "the 2x2 texture's storage is one allocation");
        src_gpu = LAST_GPU.load(Ordering::SeqCst);
        glGenBuffers(1, &mut n.vbo);
        glBindBuffer(GL_ARRAY_BUFFER, n.vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            core::mem::size_of_val(&QUAD) as GLsizeiptr,
            QUAD.as_ptr().cast(),
            GL_STATIC_DRAW,
        );
    }
    assert_eq!(err(), GL_NO_ERROR, "scene set-up");
    let mut frames = 0;
    let mut rt_gpu = None;
    for f in 0..3 {
        // SAFETY: the programs are live and have these uniforms.
        let (a, b) = unsafe {
            glUseProgram(n.progs[0]);
            glUniformMatrix4fv(glGetUniformLocation(n.progs[0], c"u_mvp".as_ptr()), 1, 0, ident.as_ptr());
            glUniform4f(glGetUniformLocation(n.progs[0], c"u_color".as_ptr()), 1.0, 0.5, 0.25 + f as f32 * 0.25, 1.0);
            let a = draw_quad(n.vbo);
            glUseProgram(n.progs[1]);
            glUniform1i(glGetUniformLocation(n.progs[1], c"u_tex".as_ptr()), 0);
            (a, draw_quad(n.vbo))
        };
        for (de, s) in [&a, &b] {
            assert_eq!(*de, GL_NO_ERROR, "frame {f} draw");
            assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");
            // Every draw of the scene goes to the same 8x8 target, the FBO's
            // texture, not the sampled one.
            assert_eq!(s.target_w, 8, "frame {f}: the draw goes to this scene's 8x8 FBO");
            assert_ne!(s.target_gpu, 0);
            assert_ne!(s.target_gpu, src_gpu, "frame {f}: the target is not the sampled texture");
            assert_eq!(*rt_gpu.get_or_insert(s.target_gpu), s.target_gpu, "frame {f}: the target moved");
            frames += 1;
        }
        let (a, b) = (a.1, b.1);
        // Program A: no texture, this frame's u_color in its uniform words.
        assert_eq!(a.num_textures, 0, "frame {f}: the lit program samples nothing");
        let want = [1.0f32, 0.5, 0.25 + f as f32 * 0.25].map(f32::to_bits);
        assert!(
            a.fs_words.windows(3).any(|w| w == want),
            "frame {f}: u_color {want:x?} not in the lit draw's words {:x?}",
            a.fs_words
        );
        // Program B: this scene's 2x2 texture on unit 0, its own shader.
        assert_eq!(
            (b.num_textures, b.tex_unit, b.tex_gpu, b.tex_w),
            (1, 0, src_gpu, 2),
            "frame {f}: the textured draw samples this scene's texture"
        );
        assert_ne!(a.fs, b.fs, "frame {f}: the switch changes the fragment shader");
    }
    assert_eq!(frames, 6);
    let mut px = [0u8; 4];
    // SAFETY: one pixel into `px`.
    unsafe { glReadPixels(4, 4, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    assert_eq!(err(), GL_NO_ERROR, "read-back");
    // SAFETY: names this function made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, 0);
        glUseProgram(0);
        glDeleteFramebuffers(1, &n.fbo);
        glDeleteTextures(1, &n.rt);
        glDeleteTextures(1, &n.tex);
        glDeleteBuffers(1, &n.vbo);
        glDeleteProgram(n.progs[0]);
        glDeleteProgram(n.progs[1]);
    }
    assert_eq!(err(), GL_NO_ERROR, "scene teardown");
    n
}

fn churn(iters: usize) {
    let _g = context();
    let first = scene();
    let base = live();
    let keep = yakogl::shaderc::online::store::keep_in_use();
    for i in 1..iters {
        let a0 = allocs();
        let n = scene();
        // The counter sees the scene's storage (two textures' and the VBO's,
        // at least the sampled one's; the FBO's may be deferred) ...
        assert!(allocs() > a0, "iteration {i}: the scene allocated nothing the OSAL saw");
        // ... and all of it is given back: what is held after a scene is
        // what was held after the first one.
        assert_eq!(live(), base, "iteration {i}: GPU allocations (count, bytes) grew");
        assert_eq!(yakogl::shaderc::online::store::keep_in_use(), keep, "iteration {i}: the shader keep region grew");
        // Names are recycled: a growing name space would show a leak.
        assert_eq!(n, first, "iteration {i}: object names grew or changed");
    }
    eprintln!("after {iters} scenes: {} allocations, live {:?}, after the first {base:?}", allocs(), live());
}

#[test]
fn churn_like_33_scenes() {
    churn(40);
}

#[test]
fn churn_500() {
    churn(500);
}
