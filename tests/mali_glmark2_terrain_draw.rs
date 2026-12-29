// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: the GL usage of glmark2-es2's `terrain` scene on the
//! Mali back end (plan #367), with shaders written for this test in the shape
//! of that scene's (no glmark2 text is copied).
//!
//! The scene's frame: a noise pass and a normal-map pass, each rendered into
//! an RGBA8 FBO texture; a terrain draw whose vertex shader reads the height
//! map (a vertex texture look-up); then a bloom blur (two passes between two
//! FBO textures) and a blended overlay on the default framebuffer.
//!
//! Checked: every FBO is complete; the recorded draws are the frame's passes
//! in order, with the target size, the texture counts (fragment and vertex)
//! and the blend flag of each; no draw raises a GL error and `mali_draw`
//! takes each. Then the refusal path glmark2 meets on the board: a shader the
//! online compiler refuses leaves `GL_LINK_STATUS` false, `glUseProgram` on
//! it raises `GL_INVALID_OPERATION` and leaves the current program alone, and
//! a later draw with a good program still succeeds.
//!
//! Shapes the compiler refuses are pinned by `refused_shapes_stay_pinned`,
//! so the test moves only forward: a lowering that takes one fails that test
//! and moves the shape into `PASSES`.
//!
//! With `mali-shader-nir` a stage the old walks refuse may wait for its
//! program, and its refusal is then glLinkProgram's (the program's info
//! log; docs/notes/mali-shader-nir.md 7.4).
//!
//! Pixels: the host has no Mali OSAL, so `mali_draw` ends at `-ENODEV` and
//! nothing is written (as in `tests/mali_glmark2_cfl_draw.rs`).
//!
//! The real programs (`mali-shader-nir` build only: the old walks refuse
//! fs 4d26 and c549's look-ups): `real_main_program_links_and_draws` (vs
//! 18bc with fs 4d26), `real_normal_pass_links_and_draws` (vs 8b69 with fs
//! c549) and `real_noise_pass_links_and_draws` (vs 8b69 with fs
//! 1637) read glmark2's own shader texts from the corpus (GPL-3.0 text,
//! never committed: `build/glmark2-host/shaders/` or `GLMARK2_CORPUS`; made
//! by `GM2_ENTRIES='^terrain$' GM2_WRITE=0 tools/hostharness/glmark2/run.sh
//! <glmark2 22c527cb> build/glmark2-host vivante`; with none each prints a
//! SKIP line, and a named directory without the files fails). The main
//! program and the normal pass link with their active uniforms and samplers
//! as declared and draw into FBOs as the scene does (the normal pass into a
//! texture the main program then samples). The noise program is the one the
//! board crashed on before it linked: it must link and draw into the
//! height map's FBO, and the normal pass then reads that texture.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `GLMARK2_CORPUS` and `GLMARK2_SRC` set, and fails on a SKIP
//! line. The other test rows keep the skip (docs/ci.md, section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_terrain_draw
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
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
use yakogl::mali::backend::{mali_draw, yakogl_backend_mali};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENODEV;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u8; size].into_boxed_slice()).as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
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

/// What the back end was handed for a draw, and what the Mali made of it.
#[derive(Clone, Copy, Debug)]
struct Seen {
    index_count: u32,
    num_textures: u8,
    num_vs_textures: u8,
    target_w: u32,
    target_h: u32,
    target_gpu: u64,
    blend: bool,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen {
        index_count: d.index_count,
        num_textures: d.num_textures,
        num_vs_textures: d.num_vs_textures,
        target_w: d.target_w,
        target_h: d.target_h,
        target_gpu: d.target_gpu,
        blend: d.blend,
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
        max_index_size: 0,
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

/// Compile one shader; Err is the compiler's message.
fn shader(ty: GLenum, text: &str) -> Result<GLuint, String> {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok == 1 {
            return Ok(s);
        }
        let mut log = [0u8; 1024];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        glDeleteShader(s);
        Err(String::from_utf8_lossy(&log[..n as usize]).into_owned())
    }
}

/// Compile both stages, bind `a_pos` to 0 and `a_uv` to 1, link. Err names
/// the stage and carries the message. The program is not made current.
fn try_program(vs: &str, fs: &str) -> Result<GLuint, String> {
    let v = shader(GL_VERTEX_SHADER, vs).map_err(|e| format!("vertex shader refused: {e}"))?;
    let f = shader(GL_FRAGMENT_SHADER, fs).map_err(|e| format!("fragment shader refused: {e}"))?;
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glBindAttribLocation(p, 1, c"a_uv".as_ptr());
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            // The refusal of a stage that waited for its program (the
            // shader NIR path, docs/notes/mali-shader-nir.md 7.4) is the
            // program's info log, not the shader's.
            let mut log = [0u8; 1024];
            let mut n: GLsizei = 0;
            glGetProgramInfoLog(p, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
            glDeleteProgram(p);
            return Err(format!("link failed: {}", String::from_utf8_lossy(&log[..n as usize])));
        }
        Ok(p)
    }
}

/// An RGBA8 texture of `w` x `h`, NPOT-safe (linear, clamped).
fn texture(w: i32, h: i32) -> GLuint {
    let mut tex = 0;
    // SAFETY: room for one name; null texels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    tex
}

/// An FBO with `tex` as colour 0 (and a 16-bit depth renderbuffer if
/// `depth`); asserts completeness.
fn fbo(tex: GLuint, w: i32, h: i32, depth: bool) -> GLuint {
    let mut f = 0;
    // SAFETY: room for one name each.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        if depth {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, w, h);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "FBO completeness");
    }
    assert_eq!(err(), GL_NO_ERROR, "FBO set-up");
    f
}

/// A full-screen quad: positions (xyz) and coordinates (uv).
static QPOS: [f32; 18] =
    [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0];
static QUV: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0];

/// A grid of `n` x `n` cells over the clip square, two triangles each.
fn grid(n: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut pos, mut uv) = (Vec::new(), Vec::new());
    let d = 1.0 / n as f32;
    for j in 0..n {
        for i in 0..n {
            let (x0, y0) = (i as f32 * d, j as f32 * d);
            for (dx, dy) in [(0.0, 0.0), (d, 0.0), (0.0, d), (0.0, d), (d, 0.0), (d, d)] {
                let (x, y) = (x0 + dx, y0 + dy);
                pos.extend_from_slice(&[x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0]);
                uv.extend_from_slice(&[x, y]);
            }
        }
    }
    (pos, uv)
}

/// Draw `count` vertices of the arrays on the current target; returns the
/// GL error of the draw and the draws the back end saw.
fn draw(pos: &[f32], uv: &[f32], count: i32) -> (GLenum, Vec<Seen>) {
    SEEN.lock().unwrap().clear();
    // SAFETY: the slices outlive the draw (glFinish).
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 0, pos.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, uv.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, count);
        glFinish();
    }
    let e = err();
    (e, core::mem::take(&mut *SEEN.lock().unwrap()))
}

fn bind_sampler(p: GLuint, name: &core::ffi::CStr, unit: i32, tex: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + unit as GLenum);
        glBindTexture(GL_TEXTURE_2D, tex);
        let l = glGetUniformLocation(p, name.as_ptr());
        assert!(l >= 0, "sampler {name:?} is active");
        glUniform1i(l, unit);
    }
}

/* ---- the shaders: shaped like the scene's, written for this test -------- */

const PASS_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
varying mediump vec2 v_uv;
void main()
{
    gl_Position = vec4(a_pos, 1.0);
    v_uv = a_uv;
}
";

/// The noise pass: a hash-based value noise of two octaves.
const NOISE_REFUSED: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform float u_seed;
float hash(vec2 p)
{
    return fract(sin(dot(p, vec2(12.9898, 78.233)) + u_seed) * 43758.5453);
}
float vnoise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash(i);
    float b = hash(i + vec2(1.0, 0.0));
    float c = hash(i + vec2(0.0, 1.0));
    float d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
void main()
{
    float h = 0.6 * vnoise(v_uv * 8.0) + 0.4 * vnoise(v_uv * 16.0);
    gl_FragColor = vec4(h, h, h, 1.0);
}
";

/// The normal-map pass: central differences of the height map.
const NORMAL_REFUSED: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform sampler2D u_height;
uniform float u_texel;
void main()
{
    float l = texture2D(u_height, v_uv - vec2(u_texel, 0.0)).r;
    float r = texture2D(u_height, v_uv + vec2(u_texel, 0.0)).r;
    float d = texture2D(u_height, v_uv - vec2(0.0, u_texel)).r;
    float u = texture2D(u_height, v_uv + vec2(0.0, u_texel)).r;
    vec3 n = normalize(vec3(l - r, d - u, 0.1));
    gl_FragColor = vec4(n * 0.5 + 0.5, 1.0);
}
";

/// The terrain draw: the height map read in the vertex shader.
const TERRAIN_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform sampler2D u_height;
uniform mat4 u_mvp;
varying mediump vec2 v_uv;
varying mediump float v_h;
void main()
{
    float h = texture2D(u_height, a_uv).r;
    v_h = h;
    v_uv = a_uv;
    gl_Position = u_mvp * vec4(a_pos.x, a_pos.y, h * 0.5, 1.0);
}
";

/// The terrain's fragment stage: the normal map and a light.
const TERRAIN_REFUSED: &str = "precision mediump float;
varying mediump vec2 v_uv;
varying mediump float v_h;
uniform sampler2D u_normal;
uniform vec3 u_light;
void main()
{
    vec3 n = texture2D(u_normal, v_uv).rgb * 2.0 - 1.0;
    float l = max(dot(normalize(n), normalize(u_light)), 0.0);
    gl_FragColor = vec4(vec3(l) * (0.4 + v_h), 1.0);
}
";

/// The blur passes: five taps along `u_dir`, a bright-pass in the first.
const BLUR_REFUSED: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform sampler2D u_src;
uniform vec2 u_dir;
void main()
{
    vec4 s = texture2D(u_src, v_uv) * 0.38;
    s += texture2D(u_src, v_uv + u_dir) * 0.24;
    s += texture2D(u_src, v_uv - u_dir) * 0.24;
    s += texture2D(u_src, v_uv + 2.0 * u_dir) * 0.07;
    s += texture2D(u_src, v_uv - 2.0 * u_dir) * 0.07;
    gl_FragColor = s;
}
";

/// The overlay: the blurred bloom added over the frame, blended.
const OVERLAY_FS: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform sampler2D u_bloom;
uniform float u_amount;
void main()
{
    gl_FragColor = vec4(texture2D(u_bloom, v_uv).rgb * u_amount, u_amount);
}
";

/// The compile-clean stand-ins of the frame's fragment shaders: what the
/// Mali compiler takes today of each pass's form (arithmetic of +, -, * on
/// varyings and uniforms; one texture look-up on a varying coordinate).
const NOISE_FS: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform float u_seed;
void main()
{
    float h = v_uv.x * v_uv.y * u_seed + v_uv.x;
    gl_FragColor = vec4(h, h, h, 1.0);
}
";
const NORMAL_FS: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform sampler2D u_height;
uniform float u_texel;
void main()
{
    vec4 a = texture2D(u_height, v_uv);
    gl_FragColor = vec4(a.rgb * u_texel, 1.0);
}
";
const TERRAIN_FS: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform sampler2D u_normal;
uniform vec3 u_light;
void main()
{
    vec4 a = texture2D(u_normal, v_uv);
    gl_FragColor = vec4(a.rgb * u_light, 1.0);
}
";
const BLUR_FS: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform sampler2D u_src;
uniform vec2 u_dir;
void main()
{
    vec4 s = texture2D(u_src, v_uv);
    gl_FragColor = vec4(s.rgb * u_dir.x, s.a);
}
";

struct Frame {
    noise: GLuint,
    normal: GLuint,
    terrain: GLuint,
    blur: GLuint,
    overlay: GLuint,
}

fn frame_programs() -> Frame {
    let mk = |vs, fs, what| try_program(vs, fs).unwrap_or_else(|e| panic!("{what}: {e}"));
    Frame {
        noise: mk(PASS_VS, NOISE_FS, "noise"),
        normal: mk(PASS_VS, NORMAL_FS, "normal map"),
        terrain: mk(TERRAIN_VS, TERRAIN_FS, "terrain"),
        blur: mk(PASS_VS, BLUR_FS, "blur"),
        overlay: mk(PASS_VS, OVERLAY_FS, "overlay"),
    }
}

const HM: i32 = 64; // height and normal map size
const SC: i32 = 8; // the default framebuffer's size (the context's)
const BL: i32 = 24; // the bloom textures' (NPOT) size

fn mvp() -> [f32; 16] {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
}

/// A draw that must be taken: no GL error, one draw reached the back end
/// with `n` vertices on a `w` x `h` target and the Mali took it.
fn expect_draw(what: &str, pos: &[f32], uv: &[f32], n: i32, (w, h): (i32, i32), textures: (u8, u8)) -> Seen {
    let (e, s) = draw(pos, uv, n);
    assert_eq!(e, GL_NO_ERROR, "{what}: GL error after the draw");
    assert_eq!(s.len(), 1, "{what}: one draw reached the back end");
    let s = s[0];
    assert_eq!(s.index_count, n as u32, "{what}: vertices");
    assert_eq!((s.target_w, s.target_h), (w as u32, h as u32), "{what}: target size");
    assert_eq!((s.num_textures, s.num_vs_textures), textures, "{what}: fragment and vertex textures");
    assert_eq!(s.mali, -ENODEV, "{what}: the Mali took the draw (ended at -ENODEV on the host)");
    s
}

#[test]
fn terrain_frame_passes() {
    let _g = context();
    let f = frame_programs();
    let (hm_tex, nm_tex) = (texture(HM, HM), texture(HM, HM));
    let hm_fbo = fbo(hm_tex, HM, HM, false);
    let nm_fbo = fbo(nm_tex, HM, HM, false);
    let (b0_tex, b1_tex) = (texture(BL, BL), texture(BL, BL));
    let b0_fbo = fbo(b0_tex, BL, BL, false);
    let b1_fbo = fbo(b1_tex, BL, BL, false);
    // The scene's own pass: colour texture plus a depth renderbuffer.
    let scene_tex = texture(SC * 4, SC * 4);
    let scene_fbo = fbo(scene_tex, SC * 4, SC * 4, true);
    let (gpos, guv) = grid(16);
    let gn = gpos.len() as i32 / 3;
    let mut seen = Vec::new();

    // SAFETY: plain GL calls throughout; the arrays live in this frame.
    unsafe {
        /* 1: noise into the height map */
        glBindFramebuffer(GL_FRAMEBUFFER, hm_fbo);
        glViewport(0, 0, HM, HM);
        glUseProgram(f.noise);
        glUniform1f(glGetUniformLocation(f.noise, c"u_seed".as_ptr()), 0.5);
    }
    seen.push(expect_draw("noise", &QPOS, &QUV, 6, (HM, HM), (0, 0)));

    /* 2: the normal map reads the height map */
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, nm_fbo);
        glUseProgram(f.normal);
        glUniform1f(glGetUniformLocation(f.normal, c"u_texel".as_ptr()), 1.0 / HM as f32);
    }
    bind_sampler(f.normal, c"u_height", 0, hm_tex);
    seen.push(expect_draw("normal map", &QPOS, &QUV, 6, (HM, HM), (1, 0)));

    /* 3: the terrain, height map in the vertex stage, normal map in the
     * fragment stage, into the scene FBO with depth */
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, scene_fbo);
        glViewport(0, 0, SC * 4, SC * 4);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClearDepthf(1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
        glUseProgram(f.terrain);
        let m = mvp();
        glUniformMatrix4fv(glGetUniformLocation(f.terrain, c"u_mvp".as_ptr()), 1, 0, m.as_ptr());
        glUniform3f(glGetUniformLocation(f.terrain, c"u_light".as_ptr()), 0.3, 0.5, 0.8);
    }
    bind_sampler(f.terrain, c"u_height", 1, hm_tex);
    bind_sampler(f.terrain, c"u_normal", 0, nm_tex);
    let t = expect_draw("terrain", &gpos, &guv, gn, (SC * 4, SC * 4), (1, 1));
    assert!(!t.blend);
    seen.push(t);

    /* 4: bloom, two blur passes between two NPOT textures; the first reads
     * the scene */
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_DEPTH_TEST);
        glViewport(0, 0, BL, BL);
        glUseProgram(f.blur);
        glBindFramebuffer(GL_FRAMEBUFFER, b0_fbo);
        glUniform2f(glGetUniformLocation(f.blur, c"u_dir".as_ptr()), 1.0 / BL as f32, 0.0);
    }
    bind_sampler(f.blur, c"u_src", 0, scene_tex);
    seen.push(expect_draw("blur h", &QPOS, &QUV, 6, (BL, BL), (1, 0)));
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, b1_fbo);
        glUniform2f(glGetUniformLocation(f.blur, c"u_dir".as_ptr()), 0.0, 1.0 / BL as f32);
    }
    bind_sampler(f.blur, c"u_src", 0, b0_tex);
    seen.push(expect_draw("blur v", &QPOS, &QUV, 6, (BL, BL), (1, 0)));

    /* 5: the overlay, blended on the default framebuffer */
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, SC, SC);
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE);
        glUseProgram(f.overlay);
        glUniform1f(glGetUniformLocation(f.overlay, c"u_amount".as_ptr()), 0.6);
    }
    bind_sampler(f.overlay, c"u_bloom", 0, b1_tex);
    let o = expect_draw("overlay", &QPOS, &QUV, 6, (SC, SC), (1, 0));
    assert!(o.blend, "overlay: blending is on");
    seen.push(o);
    // SAFETY: plain GL call.
    unsafe { glDisable(GL_BLEND) };

    /* the passes drew into six distinct-or-chained surfaces */
    assert_ne!(seen[0].target_gpu, seen[1].target_gpu, "height and normal maps are two surfaces");
    assert_ne!(seen[1].target_gpu, seen[2].target_gpu);
    assert_ne!(seen[4].target_gpu, seen[3].target_gpu, "the blur ping-pongs");
    assert_eq!(err(), GL_NO_ERROR, "whole frame");
}

/// A noise written out octave by octave with 40 live float locals, summed
/// at the end (the form of terrain's noise fragment shader, more than 32
/// locals).
fn locals_fs() -> String {
    let mut s =
        String::from("precision mediump float;\nvarying mediump vec2 v_uv;\nuniform float u_seed;\nvoid main()\n{\n");
    for k in 0..40 {
        let f = 1.0 + k as f32 * 0.37;
        s +=
            &format!("    float o{k} = fract(sin(dot(v_uv * {f:.2}, vec2(12.9898, 78.233)) + u_seed) * 43758.5453);\n");
    }
    s += "    float h = 0.0;\n";
    for k in 0..40 {
        s += &format!("    h += o{k} * {:.3};\n", 1.0 / (1.0 + k as f32));
    }
    s += "    gl_FragColor = vec4(h, h, h, 1.0);\n}\n";
    s
}

/// A vertex shader of two look-ups of the height map in different
/// coordinates (terrain vs 18bc's form: a height and a displacement).
const TWO_LOOKUP_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform sampler2D u_height;
uniform sampler2D u_detail;
uniform mat4 u_mvp;
varying mediump vec2 v_uv;
varying mediump float v_h;
void main()
{
    float h = texture2D(u_height, a_uv).r;
    float d = texture2D(u_detail, a_uv * 4.0).r;
    v_h = h + 0.1 * d;
    v_uv = a_uv;
    gl_Position = u_mvp * vec4(a_pos.x, a_pos.y, v_h * 0.5, 1.0);
}
";

/// The shapes of the scene the compiler refuses at this tip, with the stage
/// that refuses them; pinned so the test moves only forward.
fn refused_shapes() -> Vec<(&'static str, &'static str, String)> {
    vec![
        ("noise: fract(sin(..)) hash (ARITH)", PASS_VS, NOISE_REFUSED.to_string()),
        ("normal map: four look-ups beside each other (TEX_MULTI)", PASS_VS, NORMAL_REFUSED.to_string()),
        ("terrain fs: a varying read as coordinate and in arithmetic", TERRAIN_VS, TERRAIN_REFUSED.to_string()),
        ("blur: five taps on computed coordinates (TEX_MULTI)", PASS_VS, BLUR_REFUSED.to_string()),
        ("noise with more than 32 locals (LOCALS 1637's form)", PASS_VS, locals_fs()),
    ]
}

/// Each of [`refused_shapes`] is refused with a message, or compiles and
/// links now (printed: it can move into the frame); either raises no GL
/// error.
#[test]
fn refused_shapes_stay_pinned() {
    let _g = context();
    for (name, vs, fs) in refused_shapes() {
        match try_program(vs, &fs) {
            Ok(p) => {
                // SAFETY: a name try_program made.
                unsafe { glDeleteProgram(p) };
                println!("{name}: now compiles and links; it can move into the frame");
            }
            Err(log) => assert!(log.contains("refused"), "{name}: refused with a message: {log}"),
        }
    }
    // The two-look-up vertex shader (TEX_VERTEX, terrain vs 18bc) is taken.
    let p = try_program(TWO_LOOKUP_VS, TERRAIN_FS).expect("two vertex look-ups compile");
    // SAFETY: a name try_program made.
    unsafe { glDeleteProgram(p) };
    assert_eq!(err(), GL_NO_ERROR, "refusals raise no GL error");
}

/// glmark2 goes on after a refusal: the refused program does not link,
/// glUseProgram on it is GL_INVALID_OPERATION and changes nothing, and the
/// good program drawn afterwards is taken.
#[test]
fn refusal_leaves_the_context_usable() {
    let _g = context();
    let good = try_program(PASS_VS, NOISE_FS).expect("good program");
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(good) };
    assert_eq!(err(), GL_NO_ERROR);
    /* refused by construction: one local past the locals table's 512 */
    let locals: String = (0..513)
        .map(|i| if i == 0 { "float a0 = v_uv.x; ".to_string() } else { format!("float a{i} = a{}; ", i - 1) })
        .collect();
    let fs = format!(
        "precision highp float; varying highp vec2 v_uv; void main() {{ {locals} gl_FragColor = vec4(a512); }}"
    );
    let (vs, fs) = (PASS_VS, fs.as_str());
    let v = shader(GL_VERTEX_SHADER, vs).unwrap();
    // The old walks refuse it at glCompileShader. With the shader NIR path
    // a stage the old walks refuse and the path may own waits for its
    // program, and the refusal is glLinkProgram's
    // (docs/notes/mali-shader-nir.md 7.4); the link below fails either way.
    #[cfg(not(feature = "mali-shader-nir"))]
    assert!(shader(GL_FRAGMENT_SHADER, fs).is_err(), "the fragment shader is refused");
    #[cfg(feature = "mali-shader-nir")]
    {
        let f = shader(GL_FRAGMENT_SHADER, fs).expect("the fragment shader waits for its program");
        // SAFETY: a name shader made.
        unsafe { glDeleteShader(f) };
    }
    // Build the program as glmark2 does after a refusal: the vertex shader
    // attached, the refused one (an empty shader object) attached too, link.
    let bad = {
        let text = std::ffi::CString::new(fs).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let f = glCreateShader(GL_FRAGMENT_SHADER);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(f, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(f);
            let q = glCreateProgram();
            glAttachShader(q, v);
            glAttachShader(q, f);
            glLinkProgram(q);
            q
        }
    };
    let mut ok: GLint = -1;
    // SAFETY: plain GL calls.
    unsafe {
        glGetProgramiv(bad, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 0, "GL_LINK_STATUS of the program with the refused shader");
        assert_eq!(err(), GL_NO_ERROR);
        glUseProgram(bad);
    }
    assert_eq!(err(), GL_INVALID_OPERATION, "glUseProgram on the unlinked program");
    let mut cur: GLint = -1;
    // SAFETY: plain GL call.
    unsafe { glGetIntegerv(GL_CURRENT_PROGRAM, &mut cur) };
    assert_eq!(cur as GLuint, good, "the refused glUseProgram left the current program alone");
    // A draw with the stale program is still the good one, and is taken.
    let (e, s) = draw(&QPOS, &QUV, 6);
    assert_eq!(e, GL_NO_ERROR);
    assert_eq!(s.len(), 1, "the good program's draw reached the back end");
    assert_eq!(s[0].mali, -ENODEV, "the Mali took it");
    // And a draw with no usable program raises no error beyond GL's own.
    // SAFETY: plain GL call.
    unsafe { glUseProgram(0) };
    let (_, s) = draw(&QPOS, &QUV, 6);
    assert!(s.is_empty(), "no program: nothing reaches the Mali");
    assert_eq!(err(), GL_NO_ERROR);
    // Afterwards the whole frame still works.
    frame_programs();
    assert_eq!(err(), GL_NO_ERROR);
}

/* ---- glmark2's own terrain programs (shader NIR build) ------------------- */

/// The corpus file of `stage` (`vert` or `frag`) whose name carries `hash`.
#[cfg(feature = "mali-shader-nir")]
fn corpus_shader(stage: &str, hash: &str) -> Option<String> {
    let named = std::env::var_os("GLMARK2_CORPUS");
    let dir = match &named {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("build/glmark2-host/shaders"),
    };
    let suffix = format!(".{stage}.glsl");
    let found = std::fs::read_dir(&dir).ok().and_then(|rd| {
        rd.flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .find(|n| n.starts_with(&format!("terrain-{hash}")) && n.ends_with(&suffix))
    });
    match found {
        Some(f) => Some(std::fs::read_to_string(dir.join(f)).expect("a corpus shader")),
        None => {
            assert!(named.is_none(), "GLMARK2_CORPUS={} has no terrain-{hash}*{suffix}", dir.display());
            None
        }
    }
}

/// Both corpus texts of a pair, or None (with a SKIP line) without a corpus.
#[cfg(feature = "mali-shader-nir")]
fn corpus_pair(test: &str, vs: &str, fs: &str) -> Option<(String, String)> {
    match (corpus_shader("vert", vs), corpus_shader("frag", fs)) {
        (Some(v), Some(f)) => Some((v, f)),
        _ => {
            eprintln!("SKIP {test}: no glmark2 corpus (tools/hostharness/glmark2/run.sh)");
            None
        }
    }
}

/// Compile and link as glmark2 does: no attribute binding before the link.
/// Err is the program (0 if a shader was refused) and the link's info log (a stage the old walks refuse waits for its
/// program on this build). The program is not made current.
#[cfg(feature = "mali-shader-nir")]
fn link_plain(vs: &str, fs: &str) -> Result<GLuint, (GLuint, String)> {
    let v = shader(GL_VERTEX_SHADER, vs).map_err(|e| (0, format!("vertex shader refused: {e}")))?;
    let f = shader(GL_FRAGMENT_SHADER, fs).map_err(|e| (0, format!("fragment shader refused: {e}")))?;
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            let mut log = [0u8; 1024];
            let mut n: GLsizei = 0;
            glGetProgramInfoLog(p, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
            return Err((p, format!("link failed: {}", String::from_utf8_lossy(&log[..n as usize]))));
        }
        Ok(p)
    }
}

/// The program's active uniforms as (name without a trailing `[0]`, type).
#[cfg(feature = "mali-shader-nir")]
fn active_uniforms(p: GLuint) -> Vec<(String, GLenum)> {
    let mut n: GLint = 0;
    // SAFETY: plain GL calls; the buffer holds 64 bytes.
    unsafe {
        glGetProgramiv(p, GL_ACTIVE_UNIFORMS, &mut n);
        (0..n as GLuint)
            .map(|i| {
                let (mut len, mut size, mut ty) = (0, 0, 0);
                let mut name = [0u8; 64];
                glGetActiveUniform(p, i, 64, &mut len, &mut size, &mut ty, name.as_mut_ptr().cast());
                let name = String::from_utf8_lossy(&name[..len as usize]).into_owned();
                (name.strip_suffix("[0]").map(str::to_owned).unwrap_or(name), ty)
            })
            .collect()
    }
}

/// Draw the quad (`pos` 3 floats per vertex) with the attributes the program
/// names, each given as `(name, floats per vertex, data)`; returns the draw's
/// GL error and the draws the back end saw.
#[cfg(feature = "mali-shader-nir")]
fn draw_named(p: GLuint, arrays: &[(&core::ffi::CStr, GLint, &[f32])]) -> (GLenum, Vec<Seen>) {
    SEEN.lock().unwrap().clear();
    // SAFETY: the slices outlive the draw (glFinish).
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        for (name, n, data) in arrays {
            let l = glGetAttribLocation(p, name.as_ptr());
            assert!(l >= 0, "attribute {name:?} is active");
            glVertexAttribPointer(l as GLuint, *n, GL_FLOAT, 0, 0, data.as_ptr() as *const c_void);
            glEnableVertexAttribArray(l as GLuint);
        }
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    let e = err();
    (e, core::mem::take(&mut *SEEN.lock().unwrap()))
}

#[cfg(feature = "mali-shader-nir")]
const IDENT: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

#[cfg(feature = "mali-shader-nir")]
fn uloc(p: GLuint, name: &core::ffi::CStr) -> GLint {
    // SAFETY: plain GL call.
    unsafe { glGetUniformLocation(p, name.as_ptr()) }
}

/// glmark2 terrain's main program: vs 18bc with fs 4d26 links with the
/// declared uniforms and samplers (the fog uniforms are `#ifdef`'d out) and
/// draws into the scene's FBO with colour and depth, the normal map (the
/// output of the normal pass) in the vertex and the fragment stage.
#[cfg(feature = "mali-shader-nir")]
#[test]
fn real_main_program_links_and_draws() {
    let Some((vs, fs)) = corpus_pair("real_main_program_links_and_draws", "18bc", "4d26") else {
        return;
    };
    let _g = context();
    let p =
        link_plain(&vs, &fs).unwrap_or_else(|e| panic!("terrain vs 18bc + fs 4d26 on the shader NIR build: {}", e.1));
    let active = active_uniforms(p);
    let ty = |n: &str| active.iter().find(|(m, _)| m == n).map(|(_, t)| *t);
    let samplers = ["tDiffuse1", "tDiffuse2", "tDetail", "tNormal", "tSpecular", "tDisplacement"];
    for s in samplers {
        assert_eq!(ty(s), Some(GL_SAMPLER_2D), "{s} is an active sampler2D: {active:?}");
    }
    for m in ["modelViewMatrix", "normalMatrix", "projectionMatrix", "viewMatrix"] {
        assert_eq!(ty(m), Some(GL_FLOAT_MAT4), "{m} is an active mat4: {active:?}");
    }
    for u in [
        "uDisplacementScale",
        "uDisplacementBias",
        "uAmbientColor",
        "uDiffuseColor",
        "uSpecularColor",
        "uShininess",
        "uOpacity",
        "uNormalScale",
        "uRepeatOverlay",
        "uOffset",
        "ambientLightColor",
        "pointLightColor",
        "pointLightPosition",
        "pointLightDistance",
    ] {
        assert!(ty(u).is_some(), "{u} is active: {active:?}");
    }
    for u in ["fogColor", "fogNear", "fogFar", "fogDensity"] {
        assert!(ty(u).is_none(), "{u} is not declared (USE_FOG is off): {active:?}");
    }
    for a in [c"position", c"normal", c"tangent", c"uv"] {
        // SAFETY: plain GL call.
        let l = unsafe { glGetAttribLocation(p, a.as_ptr()) };
        assert!(l >= 0, "attribute {a:?} is active");
    }

    // The scene's pass: colour texture plus a depth renderbuffer; every
    // sampler on its own unit, the height/normal maps as FBO textures.
    const W: i32 = 32;
    let scene_tex = texture(W, W);
    let scene_fbo = fbo(scene_tex, W, W, true);
    let texs: Vec<GLuint> = samplers.iter().map(|_| texture(8, 8)).collect();
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, scene_fbo);
        glViewport(0, 0, W, W);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClearDepthf(1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glUseProgram(p);
        for m in [c"modelViewMatrix", c"normalMatrix", c"projectionMatrix", c"viewMatrix"] {
            glUniformMatrix4fv(uloc(p, m), 1, 0, IDENT.as_ptr());
        }
        glUniform1f(uloc(p, c"uDisplacementScale"), 0.1);
        glUniform1f(uloc(p, c"uDisplacementBias"), 0.0);
        glUniform1f(uloc(p, c"uOpacity"), 1.0);
        glUniform1f(uloc(p, c"uShininess"), 30.0);
        glUniform1f(uloc(p, c"uNormalScale"), 1.0);
        glUniform2f(uloc(p, c"uRepeatOverlay"), 2.0, 2.0);
        glUniform2f(uloc(p, c"uOffset"), 0.0, 0.0);
        glUniform3f(uloc(p, c"uAmbientColor"), 0.1, 0.1, 0.1);
        glUniform3f(uloc(p, c"uDiffuseColor"), 0.8, 0.8, 0.8);
        glUniform3f(uloc(p, c"uSpecularColor"), 0.5, 0.5, 0.5);
        glUniform3f(uloc(p, c"ambientLightColor"), 0.2, 0.2, 0.2);
        glUniform3f(uloc(p, c"pointLightColor"), 1.0, 1.0, 1.0);
        glUniform3f(uloc(p, c"pointLightPosition"), 0.0, 2.0, 2.0);
        glUniform1f(uloc(p, c"pointLightDistance"), 0.0);
    }
    for (i, (name, t)) in samplers.iter().zip(&texs).enumerate() {
        let c = CString::new(*name).unwrap();
        bind_sampler(p, &c, i as i32, *t);
    }
    let nrm: Vec<f32> = [0.0, 0.0, 1.0].repeat(6);
    let tan: Vec<f32> = [1.0, 0.0, 0.0].repeat(6);
    let (e, seen) =
        draw_named(p, &[(c"position", 3, &QPOS), (c"normal", 3, &nrm), (c"tangent", 3, &tan), (c"uv", 2, &QUV)]);
    assert_eq!(e, GL_NO_ERROR, "the draw raises no GL error");
    assert_eq!(seen.len(), 1, "one draw reaches the back end");
    let s = seen[0];
    assert_eq!((s.target_w, s.target_h), (W as u32, W as u32), "into the scene FBO");
    assert!(s.num_textures >= 1, "the fragment stage samples textures");
    assert_eq!(s.num_vs_textures, 2, "the vertex stage reads the normal and displacement maps");
    assert!(!s.blend);
    assert_eq!(s.mali, -ENODEV, "the Mali took the draw (ended at -ENODEV on the host)");
    assert_eq!(err(), GL_NO_ERROR);
}

/// fs c549 (the normal-map pass: three look-ups of the height map) with its
/// vertex shader 8b69: links, and draws into an FBO texture reading the
/// height map's FBO texture, as the scene does.
#[cfg(feature = "mali-shader-nir")]
#[test]
fn real_normal_pass_links_and_draws() {
    let Some((vs, fs)) = corpus_pair("real_normal_pass_links_and_draws", "8b69", "c549") else {
        return;
    };
    let _g = context();
    let p =
        link_plain(&vs, &fs).unwrap_or_else(|e| panic!("terrain vs 8b69 + fs c549 on the shader NIR build: {}", e.1));
    let active = active_uniforms(p);
    let ty = |n: &str| active.iter().find(|(m, _)| m == n).map(|(_, t)| *t);
    assert_eq!(ty("heightMap"), Some(GL_SAMPLER_2D), "heightMap is the sampler: {active:?}");
    for u in ["height", "resolution", "uvOffset", "uvScale"] {
        assert!(ty(u).is_some(), "{u} is active: {active:?}");
    }

    const HM: i32 = 64;
    let (hm_tex, nm_tex) = (texture(HM, HM), texture(HM, HM));
    let hm_fbo = fbo(hm_tex, HM, HM, false);
    let nm_fbo = fbo(nm_tex, HM, HM, false);
    assert_ne!(hm_fbo, nm_fbo);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, nm_fbo);
        glViewport(0, 0, HM, HM);
        glUseProgram(p);
        glUniform1f(uloc(p, c"height"), 0.05);
        glUniform2f(uloc(p, c"resolution"), HM as f32, HM as f32);
        glUniform2f(uloc(p, c"uvScale"), 1.0, 1.0);
        glUniform2f(uloc(p, c"uvOffset"), 0.0, 0.0);
    }
    bind_sampler(p, c"heightMap", 0, hm_tex);
    let (e, seen) = draw_named(p, &[(c"position", 3, &QPOS)]);
    assert_eq!(e, GL_NO_ERROR, "the draw raises no GL error");
    assert_eq!(seen.len(), 1, "one draw reaches the back end");
    let s = seen[0];
    assert_eq!((s.target_w, s.target_h), (HM as u32, HM as u32), "into the normal map's FBO");
    assert_eq!((s.num_textures, s.num_vs_textures), (1, 0), "the height map is the one texture");
    assert_eq!(s.mali, -ENODEV, "the Mali took the draw (ended at -ENODEV on the host)");
    assert_eq!(err(), GL_NO_ERROR);
}

/// The noise program (vs 8b69 with fs 1637), the one the board crashed on
/// before it linked: it must link on the shader NIR path (a refusal fails
/// this test), draws into the height map's FBO as the scene's first pass,
/// and the normal pass then draws reading that texture.
#[cfg(feature = "mali-shader-nir")]
#[test]
fn real_noise_pass_links_and_draws() {
    let Some((vs, fs)) = corpus_pair("real_noise_pass_links_and_draws", "8b69", "1637") else {
        return;
    };
    let _g = context();
    let p =
        link_plain(&vs, &fs).unwrap_or_else(|e| panic!("terrain vs 8b69 + fs 1637 on the shader NIR build: {}", e.1));
    let active = active_uniforms(p);
    let ty = |n: &str| active.iter().find(|(m, _)| m == n).map(|(_, t)| *t);
    assert_eq!(ty("time"), Some(GL_FLOAT), "time is the float: {active:?}");
    for u in ["uvScale", "uvOffset"] {
        assert!(ty(u).is_some(), "{u} is active: {active:?}");
    }

    const HM: i32 = 64;
    let (hm_tex, nm_tex) = (texture(HM, HM), texture(HM, HM));
    let hm_fbo = fbo(hm_tex, HM, HM, false);
    let nm_fbo = fbo(nm_tex, HM, HM, false);
    assert_ne!(hm_fbo, nm_fbo);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, hm_fbo);
        glViewport(0, 0, HM, HM);
        glUseProgram(p);
        assert_eq!(err(), GL_NO_ERROR, "a linked program is usable");
        glUniform1f(uloc(p, c"time"), 1.5);
        glUniform2f(uloc(p, c"uvScale"), 1.0, 1.0);
        glUniform2f(uloc(p, c"uvOffset"), 0.0, 0.0);
    }
    let (e, seen) = draw_named(p, &[(c"position", 3, &QPOS)]);
    assert_eq!(e, GL_NO_ERROR, "the noise draw raises no GL error");
    assert_eq!(seen.len(), 1, "one draw reaches the back end");
    let s = seen[0];
    assert_eq!((s.target_w, s.target_h), (HM as u32, HM as u32), "into the height map's FBO");
    assert_eq!((s.num_textures, s.num_vs_textures), (0, 0), "the noise pass reads no texture");
    assert_eq!(s.mali, -ENODEV, "the Mali took the draw (ended at -ENODEV on the host)");

    // The normal pass reads the noise pass's texture.
    let (nvs, nfs) = (corpus_shader("vert", "8b69").unwrap(), corpus_shader("frag", "c549").unwrap());
    let q = link_plain(&nvs, &nfs).expect("the normal pass links");
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, nm_fbo);
        glViewport(0, 0, HM, HM);
        glUseProgram(q);
        glUniform1f(uloc(q, c"height"), 0.05);
        glUniform2f(uloc(q, c"resolution"), HM as f32, HM as f32);
        glUniform2f(uloc(q, c"uvScale"), 1.0, 1.0);
        glUniform2f(uloc(q, c"uvOffset"), 0.0, 0.0);
    }
    bind_sampler(q, c"heightMap", 0, hm_tex);
    let (e, seen) = draw_named(q, &[(c"position", 3, &QPOS)]);
    assert_eq!(e, GL_NO_ERROR, "the normal draw raises no GL error");
    assert_eq!(seen.len(), 1, "one draw reaches the back end");
    assert_eq!((seen[0].num_textures, seen[0].num_vs_textures), (1, 0), "the noise texture is the one texture");
    assert_eq!(seen[0].mali, -ENODEV);
    assert_eq!(err(), GL_NO_ERROR);
}
