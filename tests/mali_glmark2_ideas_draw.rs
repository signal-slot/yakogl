// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: the GL usage of glmark2-es2's `ideas` scene (plan
//! #367) on the Mali back end, through the GL core and the back end's own
//! `mali_draw`. The scene draws a set of small lit meshes ("table", "paper",
//! "logo", "lamp") with several programs switched within one frame; each
//! program takes a model-view-projection `mat4`, a normal `mat3` and a light
//! array of `vec4`s; the table and paper are indexed, the logo and lamp are
//! drawn from arrays, the lamp is blended, depth test on throughout.
//!
//! The shaders are written for this test in that shape (a lambert term over
//! a `vec4` light array); no glmark2 text is copied.
//!
//! Checked: every shader compiles and every program links on the Mali
//! compiler; the uniforms read back as set (`mat4`, `mat3`, `vec4[2]`);
//! one frame of draws (programs switched, indexed and non-indexed) raises no
//! GL error, each draw reaches the Mali with its vertex or index count, its
//! depth state and (the lamp only) blend state, and the Mali takes it.
//!
//! The host has no Mali OSAL: `mali_draw` ends at `-ENODEV` and no pixel is
//! written, so only state is asserted.
//!
//! The forms of the scene the tip's Mali compiler still refuses are pinned
//! as refused (`the_forms_still_refused`), so the test moves only forward:
//! a lowering that takes one fails that test and the form moves to `CASES`.
//!
//! The scene's real programs: the tests whose names start `real_` link the
//! nine programs of glmark2's `ideas` scene from its own shader files
//! (`data/shaders/ideas-*`, GPL-3.0, read at run time from `GLMARK2_SRC` or
//! `$CONNECTED_DEPS_DIR/glmark2-src`, never copied here; these tests are
//! `#[ignore]`d and fail when run without the source) and draw one frame of each, set up as
//! `src/scene-ideas.cpp` and `src/scene-ideas/{table,logo,lamp}.cc` set it up:
//! VBO and element buffer, the uniforms by name, depth and cull state of the
//! scene's order, the logo's shadow texture. The lit lamp (fs 1aca) compiles
//! since `ideas-1aca-finish` and the logo's fs c565 since `fix-op-ideas`, so
//! their tests run.
//!
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_ideas_draw -- --include-ignored
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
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
    index_size: u8,
    depth_test: bool,
    depth_write: bool,
    blend: bool,
    num_textures: u8,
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
        index_size: d.index_size,
        depth_test: d.depth_test,
        depth_write: d.depth_write,
        blend: d.blend,
        num_textures: d.num_textures,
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

/// Compile both stages, bind `a_pos` to 0 and `a_normal` to 1, link and use the
/// program; Err names the stage and carries the message.
fn program(vs: &str, fs: &str) -> Result<GLuint, String> {
    let v = shader(GL_VERTEX_SHADER, vs).map_err(|e| format!("vertex shader refused: {e}"))?;
    let f = shader(GL_FRAGMENT_SHADER, fs).map_err(|e| format!("fragment shader refused: {e}"))?;
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glBindAttribLocation(p, 1, c"a_normal".as_ptr());
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            let mut log = [0u8; 1024];
            let mut n: GLsizei = 0;
            glGetProgramInfoLog(p, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
            glDeleteProgram(p);
            return Err(format!("link failed: {}", String::from_utf8_lossy(&log[..n as usize])));
        }
        glUseProgram(p);
        Ok(p)
    }
}

/* ---- the programs: a lambert term over a vec4 light array ----------------- */

/// Table and paper: mat4 mvp, mat3 normal matrix, two lights as vec4s.
const LIT_VS: &str = "attribute vec3 a_pos;
attribute vec3 a_normal;
uniform mat4 u_mvp;
uniform mat3 u_normal;
uniform vec4 u_light[2];
varying mediump vec3 v_col;
void main()
{
    vec3 n = normalize(u_normal * a_normal);
    float d0 = max(dot(n, u_light[0].xyz), 0.0);
    float d1 = max(dot(n, u_light[1].xyz), 0.0);
    v_col = u_light[0].w * d0 * vec3(1.0, 0.9, 0.8) + u_light[1].w * d1 * vec3(0.5, 0.6, 1.0);
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
";
const LIT_FS: &str = "precision mediump float;
uniform vec4 u_color;
varying mediump vec3 v_col;
void main()
{
    gl_FragColor = vec4(u_color.rgb * v_col, u_color.a);
}
";
/// Logo and lamp: flat colour, mat4 only; the lamp blends by its alpha.
const FLAT_VS: &str = "attribute vec3 a_pos;
attribute vec3 a_normal;
uniform mat4 u_mvp;
void main()
{
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
";
const FLAT_FS: &str = "precision mediump float;
uniform vec4 u_color;
void main()
{
    gl_FragColor = u_color;
}
";

fn loc(p: GLuint, name: &core::ffi::CStr) -> GLint {
    // SAFETY: plain GL call.
    let l = unsafe { glGetUniformLocation(p, name.as_ptr()) };
    assert!(l >= 0, "{name:?} is active");
    l
}

const IDENT4: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
const IDENT3: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
const LIGHTS: [f32; 8] = [0.0, 0.6, 0.8, 0.9, 0.6, 0.0, 0.8, 0.4];

/// A depth-tested colour+depth target: RGBA8 texture, 16-bit depth buffer.
fn target() -> GLuint {
    let (mut fbo, mut tex, mut rb) = (0, 0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 8, 8, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, 8, 8);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, 8, 8);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    fbo
}

/// A mesh: a 4x4 vertex grid in z = 0 (positions and normals), 18 indices
/// (three quads) of 16 bits.
fn mesh() -> (Vec<f32>, Vec<f32>, Vec<u16>) {
    let (mut pos, mut nrm) = (Vec::new(), Vec::new());
    for j in 0..4 {
        for i in 0..4 {
            pos.extend_from_slice(&[i as f32 / 2.0 - 0.75, j as f32 / 2.0 - 0.75, 0.0]);
            nrm.extend_from_slice(&[0.0, 0.0, 1.0]);
        }
    }
    let mut idx = Vec::new();
    for i in 0..3u16 {
        idx.extend_from_slice(&[i, i + 1, i + 4, i + 4, i + 1, i + 5]);
    }
    (pos, nrm, idx)
}

fn set_matrices(p: GLuint, lit: bool) {
    // SAFETY: arrays of the sizes the calls read.
    unsafe {
        glUseProgram(p);
        glUniformMatrix4fv(loc(p, c"u_mvp"), 1, 0, IDENT4.as_ptr());
        if lit {
            glUniformMatrix3fv(loc(p, c"u_normal"), 1, 0, IDENT3.as_ptr());
            glUniform4fv(loc(p, c"u_light"), 2, LIGHTS.as_ptr());
        }
        glUniform4f(loc(p, c"u_color"), 0.8, 0.7, 0.6, 1.0);
    }
}

fn bind_mesh(pos: &[f32], nrm: &[f32]) {
    // SAFETY: the slices outlive the draws (glFinish).
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 0, pos.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 3, GL_FLOAT, 0, 0, nrm.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
    }
}

#[test]
fn uniforms_read_back_as_set() {
    let _g = context();
    let _fbo = target();
    let p = program(LIT_VS, LIT_FS).expect("the lit program compiles and links");
    set_matrices(p, true);
    let mut m4 = [0f32; 16];
    let mut m3 = [0f32; 9];
    let mut l = [0f32; 4];
    // SAFETY: buffers of the sizes the calls write.
    unsafe {
        glGetUniformfv(p, loc(p, c"u_mvp"), m4.as_mut_ptr());
        glGetUniformfv(p, loc(p, c"u_normal"), m3.as_mut_ptr());
        glGetUniformfv(p, loc(p, c"u_light[1]"), l.as_mut_ptr());
    }
    assert_eq!(m4, IDENT4);
    assert_eq!(m3, IDENT3);
    assert_eq!(l, [0.6, 0.0, 0.8, 0.4]);
    assert_eq!(err(), GL_NO_ERROR);
}

#[test]
fn one_frame_of_four_programs() {
    let _g = context();
    let _fbo = target();
    let lit = program(LIT_VS, LIT_FS).expect("table/paper program");
    let flat = program(FLAT_VS, FLAT_FS).expect("logo/lamp program");
    let (pos, nrm, idx) = mesh();
    // SAFETY: plain GL calls; the arrays outlive the draws (glFinish).
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClearDepthf(1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        bind_mesh(&pos, &nrm);
        // table: indexed, lit
        set_matrices(lit, true);
        glDrawElements(GL_TRIANGLES, 18, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        // paper: indexed, lit, other colour
        glUniform4f(loc(lit, c"u_color"), 1.0, 1.0, 0.9, 1.0);
        glDrawElements(GL_TRIANGLES, 12, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        // logo: arrays, flat
        set_matrices(flat, false);
        glDrawArrays(GL_TRIANGLES, 0, 9);
        // lamp: arrays, flat, blended
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        glUniform4f(loc(flat, c"u_color"), 1.0, 0.9, 0.5, 0.5);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glDisable(GL_BLEND);
        // back to the table's program for a second pass
        set_matrices(lit, true);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "the frame raises no GL error");
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    let shape: Vec<(u32, u8, bool)> = s.iter().map(|d| (d.index_count, d.index_size, d.blend)).collect();
    assert_eq!(
        shape,
        vec![(18, 2, false), (12, 2, false), (9, 0, false), (6, 0, true), (6, 2, false)],
        "five draws, indexed and not, only the lamp blends: {s:?}"
    );
    for d in &s {
        assert!(d.depth_test && d.depth_write, "depth test and write on: {d:?}");
        assert_eq!(d.mali, -ENODEV, "the Mali takes the draw and ends at -ENODEV on the host: {d:?}");
    }
}

/// Forms of the `ideas` scene the Mali compiler refuses at this tip; when a
/// lowering takes one the assertion fails and the form moves into `CASES`.
#[test]
fn the_forms_still_refused() {
    let _g = context();
    // (stage, what it is, source)
    let vs_head = "attribute vec3 a_pos;
attribute vec3 a_normal;
uniform mat4 u_mvp;
uniform vec4 u_p;
varying mediump vec3 v_col;
void main()
{
";
    let vs_tail = "    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
";
    let fs_head = "precision mediump float;
uniform vec4 u_p;
varying mediump vec3 v_col;
void main()
{
";
    let cases: [(GLenum, &str, String); 2] = [
        (
            GL_VERTEX_SHADER,
            "ARITH_CONST: a constant times a product with a constant",
            format!(
                "{vs_head}    float k = 2.0 * 3.0 * a_pos.x;
    v_col = vec3(k, k * 0.5, 0.1 * 7.0 * u_p.z);
{vs_tail}"
            ),
        ),
        (
            GL_FRAGMENT_SHADER,
            "FRAGCOLOR_LANE: an int value into gl_FragColor",
            format!(
                "{fs_head}    int k = int(v_col.x * 4.0);
    gl_FragColor = vec4(float(k) * 0.25);
}}
"
            ),
        ),
    ];
    for (ty, what, src) in &cases {
        match shader(*ty, src) {
            Ok(s) => {
                // SAFETY: a name shader() made.
                unsafe { glDeleteShader(s) };
                println!("{what} now compiles; it can move into the drawn programs");
            }
            Err(log) => assert!(log.contains("refused"), "{what}: refused with a message, got {log:?}"),
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "a refusal raises no GL error");
}

/* ---- the scene's real programs ------------------------------------------- */

/// The glmark2 source tree.
fn glmark2_dir() -> std::path::PathBuf {
    let d = std::env::var_os("GLMARK2_SRC")
        .map(std::path::PathBuf::from)
        .or_else(|| Some(std::path::PathBuf::from(std::env::var_os("CONNECTED_DEPS_DIR")?).join("glmark2-src")))
        .expect("no glmark2 source: set GLMARK2_SRC to a glmark2 checkout");
    assert!(
        d.join("data/shaders/ideas-table.vert").is_file(),
        "{} holds no data/shaders/ideas-table.vert",
        d.display()
    );
    d
}

/// One stage's text as glmark2 hands it to the compiler: the file, and for a
/// fragment shader the default `precision mediump float;` of the ES path.
fn scene_source(dir: &std::path::Path, name: &str, frag: bool) -> String {
    let f = dir.join("data/shaders").join(format!("ideas-{name}.{}", if frag { "frag" } else { "vert" }));
    let t = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
    if frag {
        format!("precision mediump float;\n{t}")
    } else {
        t
    }
}

/// Link `ideas-<name>` as the scene does: `vertex` at 0 and `normal` at 1
/// (the scene reads the locations back; fixed ones are as good).
fn scene_program(dir: &std::path::Path, name: &str) -> Result<GLuint, String> {
    let v =
        shader(GL_VERTEX_SHADER, &scene_source(dir, name, false)).map_err(|e| format!("vertex shader refused: {e}"))?;
    let f = shader(GL_FRAGMENT_SHADER, &scene_source(dir, name, true))
        .map_err(|e| format!("fragment shader refused: {e}"))?;
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"vertex".as_ptr());
        glBindAttribLocation(p, 1, c"normal".as_ptr());
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            glDeleteProgram(p);
            return Err("link failed".into());
        }
        Ok(p)
    }
}

/// The scene's geometry: positions and normals in one array buffer (the
/// normals after the positions, as the objects' data maps do), a strip of
/// 16-bit indices in an element buffer. Returns (normal offset, index count).
fn scene_buffers(components: usize) -> (usize, i32) {
    let (mut pos, mut nrm) = (Vec::<f32>::new(), Vec::<f32>::new());
    for j in 0..4 {
        for i in 0..4 {
            pos.extend_from_slice(&[i as f32 / 2.0 - 0.75, j as f32 / 2.0 - 0.75, 0.0][..components]);
            nrm.extend_from_slice(&[0.0, 0.0, 1.0]);
        }
    }
    let idx: Vec<u16> = (0..4u16).flat_map(|i| [i + 4, i]).collect();
    let mut data = pos.clone();
    data.extend_from_slice(&nrm);
    let mut bufs = [0u32; 2];
    // SAFETY: the vectors outlive the calls; BufferData copies.
    unsafe {
        glGenBuffers(2, bufs.as_mut_ptr());
        glBindBuffer(GL_ARRAY_BUFFER, bufs[0]);
        glBufferData(GL_ARRAY_BUFFER, (data.len() * 4) as GLsizeiptr, data.as_ptr().cast(), GL_STATIC_DRAW);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, bufs[1]);
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, (idx.len() * 2) as GLsizeiptr, idx.as_ptr().cast(), GL_STATIC_DRAW);
    }
    assert_eq!(err(), GL_NO_ERROR, "scene buffers");
    (pos.len() * 4, idx.len() as i32)
}

fn set_mat4(p: GLuint, name: &core::ffi::CStr) {
    // SAFETY: a 16-float array.
    unsafe { glUniformMatrix4fv(loc(p, name), 1, 0, IDENT4.as_ptr()) };
}

/// Draw the program once the way the scene does: `vertex` from the buffer
/// (`comps` floats), `normal` too when `normals`, as a strip of the element
/// buffer; returns the draw the back end saw.
fn scene_draw(p: GLuint, comps: i32, normals: bool, depth: bool, cull: bool) -> Seen {
    let (nrm_off, n) = scene_buffers(comps as usize);
    // SAFETY: plain GL calls; offsets inside the bound buffers.
    unsafe {
        glUseProgram(p);
        if depth {
            glEnable(GL_DEPTH_TEST);
        } else {
            glDisable(GL_DEPTH_TEST);
        }
        if cull {
            glEnable(GL_CULL_FACE);
        } else {
            glDisable(GL_CULL_FACE);
        }
    }
    set_mat4(p, c"projection");
    set_mat4(p, c"modelview");
    // SAFETY: plain GL calls.
    unsafe {
        glVertexAttribPointer(0, comps, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(0);
        if normals {
            glVertexAttribPointer(1, 3, GL_FLOAT, 0, 0, nrm_off as *const c_void);
            glEnableVertexAttribArray(1);
        }
    }
    SEEN.lock().unwrap().clear();
    // SAFETY: the element buffer is bound.
    unsafe {
        glDrawElements(GL_TRIANGLE_STRIP, n, GL_UNSIGNED_SHORT, core::ptr::null());
        glFinish();
        glDisableVertexAttribArray(0);
        glDisableVertexAttribArray(1);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
    }
    assert_eq!(err(), GL_NO_ERROR, "the draw raises no GL error");
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    assert_eq!(s.len(), 1, "one draw reaches the Mali: {s:?}");
    let d = s[0];
    assert_eq!(d.index_count, n as u32);
    assert_eq!(d.index_size, 2);
    assert!(!d.blend, "the scene never blends: {d:?}");
    assert_eq!(d.depth_test, depth, "{d:?}");
    assert_eq!(d.mali, -ENODEV, "the Mali takes the draw and ends at -ENODEV on the host: {d:?}");
    d
}

/// The frame's target, the scene's depth-tested one.
fn scene_context() -> (MutexGuard<'static, ()>, std::path::PathBuf) {
    let dir = glmark2_dir();
    let g = context();
    let _fbo = target();
    (g, dir)
}

/// Table and paper: the table's strips with depth off, the paper with depth
/// on; `lightPosition` and `logoDirection` vec3s, `currentTime` a float.
fn table_like(name: &str, depth: bool) {
    let (_g, dir) = scene_context();
    let p = scene_program(&dir, name).unwrap_or_else(|e| panic!("ideas-{name}: {e}"));
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform3f(loc(p, c"lightPosition"), 0.0, 2.0, 0.0);
        glUniform3f(loc(p, c"logoDirection"), 0.0, 1.0, 0.0);
        glUniform1f(loc(p, c"currentTime"), 11.0);
    }
    scene_draw(p, 3, false, depth, false);
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_table() {
    table_like("table", false);
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_paper() {
    table_like("paper", true);
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_text() {
    let (_g, dir) = scene_context();
    let p = scene_program(&dir, "text").unwrap_or_else(|e| panic!("ideas-text: {e}"));
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform1f(loc(p, c"currentTime"), 11.0);
    }
    // vertex is a vec2; depth off as the text is drawn
    scene_draw(p, 2, false, false, false);
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_under_table() {
    let (_g, dir) = scene_context();
    let p = scene_program(&dir, "under-table").unwrap_or_else(|e| panic!("ideas-under-table: {e}"));
    scene_draw(p, 3, false, false, false);
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_logo_flat() {
    let (_g, dir) = scene_context();
    let p = scene_program(&dir, "logo-flat").unwrap_or_else(|e| panic!("ideas-logo-flat: {e}"));
    // SAFETY: plain GL call.
    unsafe {
        glUseProgram(p);
        glUniform4f(loc(p, c"logoColor"), 0.25, 0.2, 0.35, 1.0);
    }
    // the shadow pass: cull on, depth off
    scene_draw(p, 3, false, false, true);
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_logo_shadow() {
    let (_g, dir) = scene_context();
    let p = scene_program(&dir, "logo-shadow").unwrap_or_else(|e| panic!("ideas-logo-shadow: {e}"));
    // The logo's 32x32 alpha texture: repeat, nearest.
    let texels = [0xffu8; 32 * 32];
    // SAFETY: plain GL calls; the texel array is 32*32 bytes.
    unsafe {
        let mut tex = 0;
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_ALPHA as GLint,
            32,
            32,
            0,
            GL_ALPHA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr().cast(),
        );
        glUseProgram(p);
        glUniform1i(loc(p, c"tex"), 0);
    }
    assert_eq!(err(), GL_NO_ERROR, "the shadow texture");
    let d = scene_draw(p, 3, false, false, true);
    assert_eq!(d.num_textures, 1, "{d:?}");
}

/// The lit logo (vs c236-ish, fs c565) and the lit lamp (fs 1aca): `normal`,
/// the normal matrix and the light positions; depth on, cull off.
fn lit(name: &str, lights: &[&core::ffi::CStr]) {
    let (_g, dir) = scene_context();
    let p = scene_program(&dir, name).unwrap_or_else(|e| panic!("ideas-{name}: {e}"));
    // SAFETY: plain GL calls; a 9-float array.
    unsafe {
        glUseProgram(p);
        glUniformMatrix3fv(loc(p, c"normalMatrix"), 1, 0, IDENT3.as_ptr());
        for (i, l) in lights.iter().enumerate() {
            glUniform4f(loc(p, l), 0.0, 1.0 - i as f32, i as f32, 0.0);
        }
    }
    scene_draw(p, 3, true, true, false);
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_logo() {
    lit("logo", &[c"light0Position"]);
}

/// ideas fs 1aca (the lit lamp) compiles since `ideas-1aca-finish`.
#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_lamp_lit() {
    lit("lamp-lit", &[c"light0Position", c"light1Position", c"light2Position"]);
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn real_lamp_unlit() {
    let (_g, dir) = scene_context();
    let p = scene_program(&dir, "lamp-unlit").unwrap_or_else(|e| panic!("ideas-lamp-unlit: {e}"));
    scene_draw(p, 3, false, true, false);
}
