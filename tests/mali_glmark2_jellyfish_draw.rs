// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL usage of glmark2's jellyfish scene on the Mali back end, through the
//! GL API on the host: a full-screen gradient background draw (blending off),
//! then the jellyfish mesh with additive blending
//! (`glBlendFunc(GL_SRC_ALPHA, GL_ONE)`), two textures on units 0 and 1 (the
//! jellyfish and the caustics), a float time uniform, a vec3 light uniform, a
//! mat4, and per-vertex position, normal, colour and texcoord attributes from
//! a VBO and an index buffer.
//!
//! The shaders are this test's own, of the same shape; glmark2's text is GPL
//! and is not in the tree. Mali's `mali_draw` takes every draw over a mock
//! OSAL, so nothing is rendered; the test checks what the back end is handed:
//! the bound units and their texels, the uniform words, the blend state and
//! the draws, and that no GL error is raised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_jellyfish_draw
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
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

/// The CPU address of `n` bytes at GPU VA `gpu`, inside one buffer.
fn cpu_of(gpu: u64, n: usize) -> Option<usize> {
    let b = BUFFERS.lock().unwrap();
    let &(g, cpu, size) = b.iter().find(|&&(g, _, s)| (g..g + s as u64).contains(&gpu))?;
    let off = (gpu - g) as usize;
    (off + n <= size).then_some(cpu + off)
}

unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    let _ = (kick, len);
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

/// What the back end was given for one draw.
#[derive(Clone, Debug)]
struct Seen {
    index_count: u32,
    target_gpu: u64,
    /// (unit, format, base GPU address, width, height, row pitch in bytes).
    textures: Vec<(u8, u8, u64, u32, u32, u32)>,
    fs_uniforms: Vec<u32>,
    vs_uniforms: Vec<u32>,
    num_attribs: u8,
    depth_test: bool,
    blend: bool,
    src_rgb: u8,
    dst_rgb: u8,
    src_a: u8,
    dst_a: u8,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let dr = &*d;
    let mali = yakogl::mali::backend::mali_draw(d);
    let fs_uniforms = if dr.fs_uniform_cpu.is_null() {
        Vec::new()
    } else {
        core::slice::from_raw_parts(dr.fs_uniform_cpu.cast::<u32>(), dr.fs_uniform_dwords as usize).to_vec()
    };
    let vs_uniforms = if dr.vs_uniform_cpu.is_null() {
        Vec::new()
    } else {
        core::slice::from_raw_parts(dr.vs_uniform_cpu.cast::<u32>(), dr.vs_uniform_dwords as usize).to_vec()
    };
    SEEN.lock().unwrap().push(Seen {
        vs_uniforms,
        num_attribs: dr.num_attribs,
        depth_test: dr.depth_test,
        index_count: dr.index_count,
        target_gpu: dr.target_gpu,
        textures: dr.textures[..dr.num_textures as usize]
            .iter()
            .map(|t| (t.unit, t.format, t.base_gpu, t.width, t.height, 4 * t.stride_texels))
            .collect(),
        fs_uniforms,
        blend: dr.blend,
        src_rgb: dr.blend_src_rgb,
        dst_rgb: dr.blend_dst_rgb,
        src_a: dr.blend_src_alpha,
        dst_a: dr.blend_dst_alpha,
        mali,
    });
    mali
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

const N: GLsizei = 16;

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
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn ok(what: &str) {
    // SAFETY: plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: glGetError 0x{e:x}");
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

fn program(vs: &str, fs: &str, attribs: &[(GLuint, &core::ffi::CStr)]) -> GLuint {
    let v = shader(GL_VERTEX_SHADER, vs);
    let f = shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        for (i, n) in attribs {
            glBindAttribLocation(p, *i, n.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link");
        p
    }
}

/// The background: a full-screen quad, a colour per vertex as the gradient.
const BG_VS: &str = "attribute vec4 a_pos;\nattribute vec4 a_color;\nvarying vec4 v_color;\nvoid main() { gl_Position = a_pos; v_color = a_color; }\n";
const BG_FS: &str = "precision mediump float;\nvarying vec4 v_color;\nvoid main() { gl_FragColor = v_color; }\n";

/// The mesh: a matrix, a light direction and a time that moves the texture
/// coordinate, a lit per-vertex colour; two look-ups summed.
const JF_VS: &str = "attribute vec3 a_pos;\nattribute vec3 a_normal;\nattribute vec4 a_color;\nattribute vec2 a_uv;\nuniform mat4 u_mvp;\nuniform vec3 u_light;\nuniform float u_time;\nvarying vec4 v_color;\nvarying vec2 v_uv;\nvoid main() {\n  gl_Position = u_mvp * vec4(a_pos, 1.0);\n  float d = max(dot(a_normal, u_light), 0.0);\n  v_color = vec4(a_color.rgb * (0.5 + 0.5 * d), a_color.a);\n  v_uv = a_uv + vec2(u_time * 0.25, 0.0);\n}\n";
const JF_FS: &str = "precision mediump float;\nuniform sampler2D u_jelly;\nuniform sampler2D u_caustics;\nvarying vec4 v_color;\nvarying vec2 v_uv;\nvoid main() { gl_FragColor = (texture2D(u_jelly, v_uv) + texture2D(u_caustics, v_uv)) * v_color; }\n";

fn solid_texture(rgba: [u8; 4]) -> GLuint {
    let texels: Vec<u8> = (0..16).flat_map(|_| rgba).collect();
    let mut tex = 0;
    // SAFETY: 16 RGBA8 texels.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
    }
    tex
}

const JELLY: [u8; 4] = [204, 102, 0, 255];
const CAUSTICS: [u8; 4] = [0, 51, 153, 255];

fn texel(t: &(u8, u8, u64, u32, u32, u32)) -> [u8; 4] {
    assert_eq!(t.1, backend::GLES_TEXFMT_RGBA8);
    let cpu = cpu_of(t.2, 4).expect("the texture's buffer");
    // SAFETY: inside a leaked buffer.
    unsafe { *(cpu as *const [u8; 4]) }
}

fn buffer(target: GLenum, bytes: &[u8]) -> GLuint {
    let mut b = 0;
    // SAFETY: the data is copied by the call.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(target, b);
        glBufferData(target, bytes.len() as GLsizeiptr, bytes.as_ptr().cast(), GL_STATIC_DRAW);
    }
    b
}

fn bytes_of(f: &[f32]) -> Vec<u8> {
    f.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn run_draw(count: GLsizei, ty: GLenum) -> Seen {
    SEEN.lock().unwrap().clear();
    let before = backend::draws_refused();
    // SAFETY: a bound index buffer; offset 0.
    unsafe {
        glDrawElements(GL_TRIANGLES, count, ty, core::ptr::null());
        glFinish();
    }
    ok("draw");
    assert_eq!(backend::draws_refused(), before, "a draw was refused");
    let s = SEEN.lock().unwrap().iter().rev().find(|s| s.index_count == count as u32).cloned();
    let s = s.expect("the draw reached the back end");
    assert_eq!(s.mali, 0, "mali_draw refused");
    s
}

struct Frame {
    bg: GLuint,
    jf: GLuint,
    bg_vbo: GLuint,
    bg_ibo: GLuint,
    mesh_vbo: GLuint,
    mesh_ibo: GLuint,
}

fn setup() -> Frame {
    let bg = program(BG_VS, BG_FS, &[(0, c"a_pos"), (1, c"a_color")]);
    let jf = program(JF_VS, JF_FS, &[(0, c"a_pos"), (1, c"a_normal"), (2, c"a_color"), (3, c"a_uv")]);
    // Background: x y z w, r g b a per vertex (top light, bottom dark).
    let bgv: [f32; 32] = [
        -1.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.25, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.25, 1.0, -1.0, 1.0, 0.0, 1.0, 0.0,
        0.5, 0.75, 1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.5, 0.75, 1.0,
    ];
    let bg_vbo = buffer(GL_ARRAY_BUFFER, &bytes_of(&bgv));
    let bg_ibo = buffer(GL_ELEMENT_ARRAY_BUFFER, &[0, 0, 1, 0, 2, 0, 2, 0, 1, 0, 3, 0]);
    // Mesh: pos(3) normal(3) colour(4) uv(2) = 12 floats, a quad in z = 0.5.
    let v = |x: f32, y: f32, u: f32, w: f32| [x, y, 0.5, 0.0, 0.0, 1.0, 0.8, 0.6, 0.9, 0.5, u, w];
    let mesh: Vec<f32> =
        [v(-0.5, -0.5, 0.0, 0.0), v(0.5, -0.5, 1.0, 0.0), v(-0.5, 0.5, 0.0, 1.0), v(0.5, 0.5, 1.0, 1.0)].concat();
    let mesh_vbo = buffer(GL_ARRAY_BUFFER, &bytes_of(&mesh));
    let mesh_ibo = buffer(GL_ELEMENT_ARRAY_BUFFER, &[0, 0, 1, 0, 2, 0, 2, 0, 1, 0, 3, 0]);
    // SAFETY: plain GL calls.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        solid_texture(JELLY);
        glActiveTexture(GL_TEXTURE1);
        solid_texture(CAUSTICS);
        glUseProgram(jf);
        glUniform1i(glGetUniformLocation(jf, c"u_jelly".as_ptr()), 0);
        glUniform1i(glGetUniformLocation(jf, c"u_caustics".as_ptr()), 1);
    }
    ok("set-up");
    Frame { bg, jf, bg_vbo, bg_ibo, mesh_vbo, mesh_ibo }
}

fn draw_background(f: &Frame) -> Seen {
    // SAFETY: plain GL calls on buffers made by `setup`.
    unsafe {
        glUseProgram(f.bg);
        glDisable(GL_BLEND);
        glDisable(GL_DEPTH_TEST);
        glBindBuffer(GL_ARRAY_BUFFER, f.bg_vbo);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 32, core::ptr::null());
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 32, 16 as *const c_void);
        glEnableVertexAttribArray(1);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, f.bg_ibo);
    }
    run_draw(6, GL_UNSIGNED_SHORT)
}

fn draw_mesh(f: &Frame, time: f32) -> Seen {
    let mvp: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    // SAFETY: plain GL calls on buffers made by `setup`.
    unsafe {
        glUseProgram(f.jf);
        glUniformMatrix4fv(glGetUniformLocation(f.jf, c"u_mvp".as_ptr()), 1, 0, mvp.as_ptr());
        glUniform3f(glGetUniformLocation(f.jf, c"u_light".as_ptr()), 0.0, 0.0, 1.0);
        glUniform1f(glGetUniformLocation(f.jf, c"u_time".as_ptr()), time);
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE);
        glDisable(GL_DEPTH_TEST);
        glBindBuffer(GL_ARRAY_BUFFER, f.mesh_vbo);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 48, core::ptr::null());
        glVertexAttribPointer(1, 3, GL_FLOAT, 0, 48, 12 as *const c_void);
        glVertexAttribPointer(2, 4, GL_FLOAT, 0, 48, 24 as *const c_void);
        glVertexAttribPointer(3, 2, GL_FLOAT, 0, 48, 40 as *const c_void);
        for i in 0..4 {
            glEnableVertexAttribArray(i);
        }
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, f.mesh_ibo);
    }
    run_draw(6, GL_UNSIGNED_SHORT)
}

fn words(w: &[u32]) -> Vec<f32> {
    w.iter().map(|&x| f32::from_bits(x)).collect()
}

/// The background draw: no blending, no fragment textures, two attributes.
#[test]
fn background_gradient_draw() {
    let _g = context();
    let f = setup();
    let d = draw_background(&f);
    assert!(!d.blend, "the background is not blended");
    assert_ne!(d.target_gpu, 0);
    assert!(d.textures.is_empty(), "no texture: {:?}", d.textures);
    assert!(d.num_attribs >= 2, "{}", d.num_attribs);
    ok("background");
}

/// The mesh draw: additive blending, both units bound with their own texels,
/// four attributes, and the time, light and matrix reach the uniform words.
#[test]
fn mesh_draw_state_and_uniforms() {
    let _g = context();
    let f = setup();
    draw_background(&f);
    let d = draw_mesh(&f, 0.5);
    use yakogl::shaderc::{SHC_BF_ONE, SHC_BF_SRC_ALPHA};
    assert!(d.blend, "the mesh is blended");
    assert_eq!(u32::from(d.src_rgb), SHC_BF_SRC_ALPHA);
    assert_eq!(u32::from(d.dst_rgb), SHC_BF_ONE);
    assert_eq!(u32::from(d.src_a), SHC_BF_SRC_ALPHA);
    assert_eq!(u32::from(d.dst_a), SHC_BF_ONE);
    assert!(!d.depth_test);
    assert!(d.num_attribs >= 4, "{}", d.num_attribs);
    assert_eq!(d.textures.iter().map(|t| t.0).collect::<Vec<_>>(), vec![0, 1], "{:?}", d.textures);
    assert_eq!(texel(&d.textures[0]), JELLY, "unit 0 is the jellyfish texture");
    assert_eq!(texel(&d.textures[1]), CAUSTICS, "unit 1 is the caustics texture");
    let vs = words(&d.vs_uniforms);
    for want in [0.5f32, 1.0] {
        assert!(vs.contains(&want), "uniform value {want} is in {vs:?}");
    }
    assert!(d.fs_uniforms.is_empty(), "the samplers are not uniform words: {:?}", d.fs_uniforms);
    ok("mesh");
}

/// The time uniform moves between frames and each draw carries its own.
#[test]
fn time_is_not_stale() {
    let _g = context();
    let f = setup();
    let mut seen = Vec::new();
    for t in [0.125f32, 0.75, 0.375] {
        draw_background(&f);
        let d = draw_mesh(&f, t);
        let vs = words(&d.vs_uniforms);
        assert!(vs.contains(&t), "time {t} is in {vs:?}");
        seen.push(d.vs_uniforms);
    }
    assert_ne!(seen[0], seen[1]);
    assert_ne!(seen[1], seen[2]);
    assert_ne!(seen[0], seen[2]);
    ok("frames");
}
