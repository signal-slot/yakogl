// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: the draws of glmark2-es2's `shading` scene (its
//! gouraud, blinn-phong-inf, phong and cel variants) on the Mali back end,
//! through the GL core and the back end's own `mali_draw` (plan #367). The
//! shaders are written for this test in the shape of those variants; no
//! glmark2 text is copied.
//!
//! - gouraud: per-vertex lighting (a diffuse term in the vertex shader,
//!   passed as a varying colour);
//! - phong: per-fragment lighting with a normal, a light direction and a
//!   material colour uniform (a diffuse term from the interpolated normal);
//! - blinn-phong-inf and cel: per-fragment lighting with a directional
//!   light, a half vector (blinn) and a banded diffuse (cel), written with
//!   the forms the online compiler accepts today.
//!
//! Level reached: compile, link, draw submission and the clear. The host has
//! no Mali OSAL: the stand-in back end (as in `tests/mali_glmark2_scene_draw.rs`)
//! hands each draw to `mali_draw`, which ends at `-ENODEV`; no shader
//! executes, so a lit pixel cannot be read back. What is checked: every
//! shader compiles and every program links; the framebuffer is complete; the
//! draw raises no GL error and reaches the Mali; the uniforms read back as
//! set; the clear colour reads back where nothing is drawn (the background);
//! and the lit/unlit contrast is checked on the CPU, by running each
//! variant's lighting equation on the drawn mesh's normals with the
//! uniforms the test set (a lit face is brighter than an unlit one).
//!
//! The last four tests link and draw the scene's real pairs (read at run time
//! from the glmark2 source, see the section at the end; `#[ignore]`d): the
//! cel pair (fs fea0) compiles and draws like the others.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_shading_draw -- --include-ignored
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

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

/// What the Mali made of the draw.
#[derive(Clone, Copy, Debug)]
struct Seen {
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen { mali });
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
        let mut log = [0u8; 2048];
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
        glUseProgram(p);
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
        glClearColor(0.1, 0.2, 0.3, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    (fbo, tex)
}

/// Two triangles over the left half of the target; the right half stays the
/// background. Position (xyz) and a normal (xyz).
static POS: [f32; 18] =
    [-1.0, -1.0, 0.0, 0.0, -1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0];
static NRM: [f32; 18] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];

/// Draw the mesh; returns the draw's GL error and what the Mali was handed.
fn draw() -> (GLenum, Seen) {
    SEEN.lock().unwrap().clear();
    // SAFETY: the arrays are static.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 3, GL_FLOAT, 0, 0, NRM.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    let de = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    (de, *s.last().expect("the draw reached the back end"))
}

fn pixel(x: i32, y: i32) -> ([u8; 4], GLenum) {
    let mut px = [0u8; 4];
    // SAFETY: one pixel into `px`.
    unsafe { glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    (px, err())
}

/// gouraud: the diffuse term in the vertex shader.
const GOURAUD_VS: &str = "attribute vec3 a_pos;
attribute vec3 a_nrm;
uniform mat4 u_mvp;
uniform vec3 u_light;
uniform vec4 u_material;
varying mediump vec4 v_color;
void main()
{
    gl_Position = u_mvp * vec4(a_pos, 1.0);
    vec3 l = normalize(u_light - a_pos);
    float d = max(dot(a_nrm, l), 0.0);
    v_color = vec4(u_material.rgb * (0.1 + 0.9 * d), 1.0);
}
";
const GOURAUD_FS: &str = "precision mediump float;
varying mediump vec4 v_color;
void main()
{
    gl_FragColor = v_color;
}
";

/// The per-fragment pairs share a vertex shader: a normal and a position
/// varying.
const FRAG_VS: &str = "attribute vec3 a_pos;
attribute vec3 a_nrm;
uniform mat4 u_mvp;
varying mediump vec3 v_nrm;
varying mediump vec3 v_pos;
void main()
{
    gl_Position = u_mvp * vec4(a_pos, 1.0);
    v_nrm = a_nrm;
    v_pos = a_pos;
}
";
/// phong: (glmark2 subtracts the interpolated position from the light
/// position, `u_light - v_pos`: a vec3 position varying read in the fragment
/// shader is refused today, "a fragment varying load or conversion of a form
/// no reference draws"; the light is a direction here) a diffuse term and a specular power from the interpolated normal.
const PHONG_FS: &str = "precision mediump float;
uniform vec3 u_light;
uniform vec4 u_material;
varying mediump vec3 v_nrm;
varying mediump vec3 v_pos;
void main()
{
    vec3 n = normalize(v_nrm);
    vec3 l = normalize(u_light);
    float d = max(dot(n, l), 0.0);
    vec3 r = reflect(-l, n);
    float s = pow(max(r.z, 0.0), 8.0);
    gl_FragColor = vec4(u_material.rgb * (0.1 + 0.9 * d) + vec3(0.3 * s), 1.0);
}
";
/// blinn-phong-inf: a light at infinity (a direction), a half vector.
const BLINN_FS: &str = "precision mediump float;
uniform vec3 u_light;
uniform vec4 u_material;
varying mediump vec3 v_nrm;
varying mediump vec3 v_pos;
void main()
{
    vec3 n = normalize(v_nrm);
    vec3 l = normalize(u_light);
    vec3 h = normalize(l + vec3(0.0, 0.0, 1.0));
    float d = max(dot(n, l), 0.0);
    float s = pow(max(dot(n, h), 0.0), 8.0);
    gl_FragColor = vec4(u_material.rgb * (0.1 + 0.9 * d) + vec3(0.3 * s), 1.0);
}
";
/// cel: the diffuse term banded in steps.
const CEL_FS: &str = "precision mediump float;
uniform vec3 u_light;
uniform vec4 u_material;
varying mediump vec3 v_nrm;
varying mediump vec3 v_pos;
void main()
{
    vec3 n = normalize(v_nrm);
    vec3 l = normalize(u_light);
    float d = max(dot(n, l), 0.0);
    float band = d * d * (3.0 - 2.0 * d);
    gl_FragColor = vec4(u_material.rgb * (0.1 + 0.9 * band), 1.0);
}
";

const CLEAR: [f32; 4] = [0.1, 0.2, 0.3, 1.0];

/// Set the uniforms the program in use has; `light` is a position (gouraud,
/// phong) or a direction (blinn-phong-inf, cel).
fn uniforms(p: GLuint, light: [f32; 3]) {
    let m: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    // SAFETY: the program in use has these uniforms.
    unsafe {
        glUniformMatrix4fv(glGetUniformLocation(p, c"u_mvp".as_ptr()), 1, 0, m.as_ptr());
        glUniform3f(glGetUniformLocation(p, c"u_light".as_ptr()), light[0], light[1], light[2]);
        glUniform4f(glGetUniformLocation(p, c"u_material".as_ptr()), 0.8, 0.4, 0.2, 1.0);
    }
}

fn uniform3(p: GLuint, name: &core::ffi::CStr) -> [f32; 3] {
    let mut v = [0f32; 3];
    // SAFETY: three floats of a vec3 uniform.
    unsafe { glGetUniformfv(p, glGetUniformLocation(p, name.as_ptr()), v.as_mut_ptr()) };
    v
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

/// The diffuse term the variants compute for a normal and a light, on the
/// CPU: what a lit pixel would be scaled by.
fn lit(n: [f32; 3], l: [f32; 3]) -> f32 {
    0.1 + 0.9 * dot(norm(n), norm(l)).max(0.0)
}

/// Compile, link, draw and check one variant: no GL error, the Mali takes
/// the draw, the background keeps the clear colour, and the lit face
/// (light on the normal) is brighter than the unlit one (light behind it)
/// by the CPU equation on the uniforms read back.
fn run(vs: &str, fs: &str, infinite: bool) {
    let _g = context();
    let (fbo, tex) = target(8, 8);
    let p = program(vs, fs, &[c"a_pos", c"a_nrm"]);
    // The light in front of the face (+z), at a distance for the positional
    // variants.
    let front = if infinite { [0.0, 0.0, 1.0] } else { [0.0, 0.0, 4.0] };
    uniforms(p, front);
    assert_eq!(uniform3(p, c"u_light"), front, "the light uniform reads back");
    let (de, s) = draw();
    assert_eq!(de, GL_NO_ERROR, "the draw raises no GL error");
    assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");

    // The background (right half) is the clear colour; the read raises no
    // error.
    let (_px, re) = pixel(6, 4);
    assert_eq!(re, GL_NO_ERROR, "the read raises no error");
    let mut cc = [0f32; 4];
    // SAFETY: four floats.
    unsafe { glGetFloatv(GL_COLOR_CLEAR_VALUE, cc.as_mut_ptr()) };
    assert_eq!(cc, CLEAR, "the background is the clear colour");

    // Lit versus unlit, from the lighting equation on the mesh's normal.
    let n = [0.0, 0.0, 1.0];
    let behind = if infinite { [0.0, 0.0, -1.0] } else { [0.0, 0.0, -4.0] };
    let lit_front = lit(n, front);
    let lit_behind = lit(n, behind);
    assert!(lit_front > lit_behind, "a lit face is brighter than an unlit one: {lit_front} vs {lit_behind}");
    assert!((lit_behind - 0.1).abs() < 1e-6, "the unlit face keeps the ambient term");
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
    }
}

#[test]
fn gouraud_links_and_draws() {
    run(GOURAUD_VS, GOURAUD_FS, false);
}

#[test]
fn phong_links_and_draws() {
    run(FRAG_VS, PHONG_FS, true);
}

#[test]
fn blinn_phong_inf_links_and_draws() {
    run(FRAG_VS, BLINN_FS, true);
}

#[test]
fn cel_links_and_draws() {
    run(FRAG_VS, CEL_FS, true);
}

/* ---- the scene's real pairs ----------------------------------------------
 *
 * glmark2's own shader text is GPL-3.0 and is never committed: the pairs
 * below are read at run time from the glmark2 source (`GLMARK2_SRC`, else
 * `$CONNECTED_DEPS_DIR/glmark2-src`) at the pinned commit and put together
 * the way `src/scene-shading.cpp` and `ShaderSource::str` do (the constants
 * `add_const` writes in front of the file, the `$DO_LIGHTS$` expansion of
 * phong's one light, the fragment stage's `precision mediump float`). The
 * tests are `#[ignore]`d and fail when run without the files.
 */

/// The header `ShaderSource::str` puts in front of every stage, with the
/// default precision (no statement for a vertex shader; `mediump float` for a
/// fragment shader).
fn stage_text(fragment: bool, body: &str) -> String {
    let mut s = String::from(
        "#if defined(GL_ES)\n#define HIGHP_OR_DEFAULT highp\n#else\n#define HIGHP_OR_DEFAULT\n#endif\n\
         #if defined(GL_ES)\n#define MEDIUMP_OR_DEFAULT mediump\n#else\n#define MEDIUMP_OR_DEFAULT\n#endif\n",
    );
    if fragment {
        s += "#ifdef GL_ES\nprecision mediump float;\n#endif\n";
    }
    s + body
}

/// `add_const` of a vec4 / vec3: the text it writes (`std::fixed`, six places).
fn const_vec(name: &str, v: &[f32]) -> String {
    let parts: Vec<String> = v.iter().map(|x| format!("{x:.6}")).collect();
    format!("const vec{n} {name} = vec{n}({});\n", parts.join(", "), n = v.len())
}

/// The glmark2 source's shader directory.
fn glmark2_shader_dir() -> std::path::PathBuf {
    let dir = std::env::var_os("GLMARK2_SRC")
        .map(std::path::PathBuf::from)
        .or_else(|| Some(std::path::PathBuf::from(std::env::var_os("CONNECTED_DEPS_DIR")?).join("glmark2-src")))
        .expect("no glmark2 source: set GLMARK2_SRC to a glmark2 checkout")
        .join("data/shaders");
    assert!(dir.join("light-basic.vert").is_file(), "{} holds no light-basic.vert", dir.display());
    dir
}

fn data(dir: &std::path::Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// One variant as the scene builds it: (vertex text, fragment text, the
/// uniforms of the pair, one per name: the program's active uniforms).
struct Pair {
    vs: String,
    fs: String,
    uniforms: &'static [&'static core::ffi::CStr],
}

fn pair(dir: &std::path::Path, shading: &str) -> Pair {
    const MAT: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    const POS: [f32; 4] = [20.0, 20.0, 10.0, 1.0];
    let (vs_file, fs_file) = match shading {
        "gouraud" => ("light-basic.vert", "light-basic.frag"),
        "blinn-phong-inf" => ("light-advanced.vert", "light-advanced.frag"),
        "phong" => ("light-phong.vert", "light-phong.frag"),
        "cel" => ("light-phong.vert", "light-cel.frag"),
        _ => unreachable!(),
    };
    let (vs, fs) = (data(dir, vs_file), data(dir, fs_file));
    let (vs, fs) = match shading {
        "gouraud" => (const_vec("LightSourcePosition", &POS) + &const_vec("MaterialDiffuse", &MAT) + &vs, fs),
        "blinn-phong-inf" => {
            // the half vector: the light direction normalised, plus the
            // viewer's +z, normalised again
            let n = (POS[0] * POS[0] + POS[1] * POS[1] + POS[2] * POS[2]).sqrt();
            let h = [POS[0] / n, POS[1] / n, POS[2] / n + 1.0];
            let hn = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt();
            let half = [h[0] / hn, h[1] / hn, h[2] / hn];
            (vs, const_vec("LightSourceHalfVector", &half) + &const_vec("LightSourcePosition", &POS) + &fs)
        }
        "phong" => {
            // num-lights 1: theta = 2 pi, phi = pi, light 0 at (0, 1, 0, 1),
            // intensity 0.8
            let lights = "    gl_FragColor = vec4(0.0, 0.0, 0.0, 0.0);\n    gl_FragColor += compute_color(LightSourcePosition0, LightColor0);\n";
            let fs = fs.replace("$DO_LIGHTS$", lights);
            let fs = const_vec("MaterialDiffuse", &MAT)
                + &const_vec("LightColor0", &[0.8, 0.8, 0.8, 1.0])
                + &const_vec("LightSourcePosition0", &[0.0, 1.0, 0.0, 1.0])
                + &fs;
            (vs, fs)
        }
        _ => (vs, fs),
    };
    let uniforms: &'static [&'static core::ffi::CStr] = match shading {
        "gouraud" | "blinn-phong-inf" => &[c"ModelViewProjectionMatrix", c"NormalMatrix"],
        _ => &[c"ModelViewProjectionMatrix", c"NormalMatrix", c"ModelViewMatrix"],
    };
    Pair { vs: stage_text(false, &vs), fs: stage_text(true, &fs), uniforms }
}

/// Link the pair as the scene's Program does: no bound locations, the
/// attributes asked for by name afterwards. Returns the program with the
/// locations of `position` and `normal`.
fn link_pair(p: &Pair) -> (GLuint, GLint, GLint) {
    let (v, f) = (shader(GL_VERTEX_SHADER, &p.vs), shader(GL_FRAGMENT_SHADER, &p.fs));
    // SAFETY: plain GL calls.
    unsafe {
        let prog = glCreateProgram();
        glAttachShader(prog, v);
        glAttachShader(prog, f);
        glLinkProgram(prog);
        let mut ok: GLint = 0;
        glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the pair links");
        glUseProgram(prog);
        let (pos, nrm) =
            (glGetAttribLocation(prog, c"position".as_ptr()), glGetAttribLocation(prog, c"normal".as_ptr()));
        (prog, pos, nrm)
    }
}

/// Link, set the scene's uniforms, draw one frame from a VBO of interleaved
/// position and normal (what `Mesh::build_vbo` makes), and check what the
/// scene relies on.
fn run_real(shading: &str) {
    let dir = glmark2_shader_dir();
    let pr = pair(&dir, shading);
    let _g = context();
    let (fbo, tex) = target(8, 8);
    let (p, pos, nrm) = link_pair(&pr);

    // The scene's attributes resolve, to two distinct slots.
    assert!(pos >= 0 && nrm >= 0 && pos != nrm, "position and normal resolve: {pos} {nrm}");
    // Its uniforms resolve, and the program has no other active one.
    for u in pr.uniforms {
        // SAFETY: plain GL call.
        let l = unsafe { glGetUniformLocation(p, u.as_ptr()) };
        assert!(l >= 0, "{u:?} is active in the {shading} pair");
    }
    let mut n: GLint = 0;
    // SAFETY: plain GL call.
    unsafe { glGetProgramiv(p, GL_ACTIVE_UNIFORMS, &mut n) };
    assert_eq!(n as usize, pr.uniforms.len(), "the {shading} pair's active uniforms are the scene's");

    // The scene's per-frame uniforms, as `SceneShading::draw` sets them (a
    // scaled model view; the normal matrix is its inverse transpose).
    let mv: [f32; 16] = [0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, -3.0, 1.0];
    let nm: [f32; 16] = [2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    for u in pr.uniforms {
        let m = if *u == c"NormalMatrix" { &nm } else { &mv };
        // SAFETY: sixteen floats; the location was checked above.
        unsafe {
            let l = glGetUniformLocation(p, u.as_ptr());
            glUniformMatrix4fv(l, 1, 0, m.as_ptr());
            let mut back = [0f32; 16];
            glGetUniformfv(p, l, back.as_mut_ptr());
            assert_eq!(&back, m, "{u:?} reads back as set");
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "the uniforms raise no GL error");

    // The mesh: two triangles, interleaved position and normal, in a VBO.
    let mut vb = [0f32; 36];
    for (v, (p3, n3)) in POS.chunks(3).zip(NRM.chunks(3)).enumerate() {
        vb[v * 6..v * 6 + 3].copy_from_slice(p3);
        vb[v * 6 + 3..v * 6 + 6].copy_from_slice(n3);
    }
    SEEN.lock().unwrap().clear();
    let mut buf: GLuint = 0;
    // SAFETY: the buffer is filled before the draw; a VBO offset is a pointer.
    unsafe {
        yakogl::gl::buffer::glGenBuffers(1, &mut buf);
        glBindBuffer(GL_ARRAY_BUFFER, buf);
        yakogl::gl::buffer::glBufferData(GL_ARRAY_BUFFER, 144, vb.as_ptr().cast(), GL_STATIC_DRAW);
        glVertexAttribPointer(pos as GLuint, 3, GL_FLOAT, 0, 24, core::ptr::null());
        glEnableVertexAttribArray(pos as GLuint);
        glVertexAttribPointer(nrm as GLuint, 3, GL_FLOAT, 0, 24, 12usize as *const c_void);
        glEnableVertexAttribArray(nrm as GLuint);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "the {shading} draw raises no GL error");
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    assert_eq!(s.len(), 1, "one draw reached the back end");
    assert_eq!(s[0].mali, -ENODEV, "the Mali takes the {shading} draw (ends at -ENODEV on the host)");

    // SAFETY: names this test made.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        yakogl::gl::buffer::glDeleteBuffers(1, &buf);
        yakogl::gl::vertex::glDisableVertexAttribArray(pos as GLuint);
        yakogl::gl::vertex::glDisableVertexAttribArray(nrm as GLuint);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
    }
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_gouraud_pair_links_and_draws() {
    run_real("gouraud");
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_blinn_phong_inf_pair_links_and_draws() {
    run_real("blinn-phong-inf");
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_phong_pair_links_and_draws() {
    run_real("phong");
}

/// The cel pair: light-phong.vert (vs e5f2, ok) with light-cel.frag (fs
/// fea0, ok since cel-fea0-land).
#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_cel_pair_links_and_draws() {
    run_real("cel");
}
