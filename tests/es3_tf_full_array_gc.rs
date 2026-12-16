// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP), HOST-ONLY: the two dEQP-GLES3
//! `functional.transform_feedback.random_full_array_capture` programs that
//! failed with `Compile failed: '' at es3fTransformFeedbackTests.cpp:1043` on
//! GPU=vivante (RC4 in docs/es3/host-gles3-notpass.tsv; on the board, the
//! cause map's `gc-xfb-varying-packing` lines of tools/cts/imx8mp-gles3-causes.tsv):
//! `interleaved.points.3` and `separate.triangles.8`.
//!
//! What refused was the vertex shader, at glCompileShader:
//! `Abi(LoadBalancingTempsUnmeasured { num_out: 14 | 15, temps: 17,
//! temps_max: 16 })`. Both programs write 14 or 15 varying vectors one
//! attribute each, and every output row held its own copy of its attribute
//! beside it. 965d678b9 ("an output takes its dying source's register") made
//! the copy share its source's register, so both programs now fit in 16
//! temporaries. Every host table that lists the two (05769bf2, 5454be1b,
//! c29a5ffe) and the X2 board run at 9bc82915 predate that commit. This file
//! pins the result: both programs compile, and they link with their capture
//! list, through the GL API as dEQP's `createVertexCaptureProgram` builds them.
//! The capture itself runs on the CPU (src/gl/tf_capture.rs) and is not looked at.
//!
//! The programs are dEQP's own. `RandomCase::init` and `genShaderSources`
//! (VK-GL-CTS 93bca01, modules/gles3/functional/es3fTransformFeedbackTests.cpp)
//! are ported below, with `de::Random` (framework/delibs/debase/deRandom.c,
//! decpp/deRandom.hpp) and `deInt32Hash`, and the seed is the case tree's
//! `deInt32Hash(bufferMode) ^ deInt32Hash(primitiveType) ^ deInt32Hash(ndx)`.
//! The varyings and the capture list the port draws are compared with those
//! that dEQP's C++ (`RandomCase::init` built against that checkout's deRandom.c)
//! drew for the same two cases, written out below.
//!
//! No GPU runs (the smallest OSAL and back end that make a GL context, as in
//! tests/es3_shaderc_infolog.rs). Not in a `report-es2` build.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_tf_full_array_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- dEQP's random numbers ------------------------------------------------------- */

/// `de::Random` (xorshift128, deRandom.c).
struct DeRandom {
    x: u32,
    y: u32,
    z: u32,
    w: u32,
}

impl DeRandom {
    fn new(seed: u32) -> DeRandom {
        DeRandom {
            x: (seed as i32).wrapping_neg() as u32 ^ 123_456_789,
            y: 362_436_069u32.wrapping_mul(seed),
            z: 521_288_629 ^ (seed >> 7),
            w: 88_675_123 ^ (seed << 3),
        }
    }

    fn get_u32(&mut self) -> u32 {
        let w = self.w;
        let t = self.x ^ (self.x << 11);
        self.x = self.y;
        self.y = self.z;
        self.z = w;
        self.w = (w ^ (w >> 19)) ^ (t ^ (t >> 8));
        self.w
    }

    fn get_float(&mut self) -> f32 {
        (self.get_u32() & 0x0FFF_FFFF) as f32 / (0x0FFF_FFFFu32 + 1) as f32
    }

    /// `getInt(min, max)`, inclusive.
    fn get_int(&mut self, min: i32, max: i32) -> i32 {
        min + (self.get_u32() % ((max as u32).wrapping_sub(min as u32).wrapping_add(1))) as i32
    }

    /// `choose(first, last, result, n)`: reservoir sampling of `n`.
    fn choose_n<T: Clone>(&mut self, items: &[T], n: usize) -> Vec<T> {
        let mut out: Vec<T> = items[..n].to_vec();
        for (ndx, it) in items.iter().enumerate().skip(n) {
            let r = self.get_int(0, ndx as i32) as usize;
            if r < n {
                out[r] = it.clone();
            }
        }
        out
    }

    /// `choose<T>(first, last)`.
    fn choose<T: Clone>(&mut self, items: &[T]) -> T {
        self.choose_n(items, 1).remove(0)
    }

    /// `shuffle` (Fisher-Yates from the back).
    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.get_int(0, i as i32) as usize;
            items.swap(i, j);
        }
    }
}

/// `deInt32Hash`.
fn de_int32_hash(a: u32) -> u32 {
    let mut key = a;
    key = (key ^ 61) ^ (key >> 16);
    key = key.wrapping_add(key << 3);
    key ^= key >> 4;
    key = key.wrapping_mul(0x27d4_eb2d);
    key ^ (key >> 15)
}

/* ---- RandomCase::init ------------------------------------------------------------ */

/// A basic type: its name, whether it is float, its columns (1 for a scalar or
/// vector) and the components per column.
#[derive(Clone, Copy)]
struct Ty {
    name: &'static str,
    float: bool,
    cols: usize,
    rows: usize,
}

const fn ty(name: &'static str, float: bool, cols: usize, rows: usize) -> Ty {
    Ty { name, float, cols, rows }
}

/// `typeCandidates`, in dEQP's order: the first 12, 13, 15, 18 or 21 are drawn from.
const TYPE_CANDIDATES: [Ty; 21] = [
    ty("float", true, 1, 1),
    ty("vec2", true, 1, 2),
    ty("vec3", true, 1, 3),
    ty("vec4", true, 1, 4),
    ty("int", false, 1, 1),
    ty("ivec2", false, 1, 2),
    ty("ivec3", false, 1, 3),
    ty("ivec4", false, 1, 4),
    ty("uint", false, 1, 1),
    ty("uvec2", false, 1, 2),
    ty("uvec3", false, 1, 3),
    ty("uvec4", false, 1, 4),
    ty("mat2", true, 2, 2),
    ty("mat2x3", true, 2, 3),
    ty("mat2x4", true, 2, 4),
    ty("mat3x2", true, 3, 2),
    ty("mat3", true, 3, 3),
    ty("mat3x4", true, 3, 4),
    ty("mat4x2", true, 4, 2),
    ty("mat4x3", true, 4, 3),
    ty("mat4", true, 4, 4),
];

const PRECISIONS: [&str; 3] = ["lowp", "mediump", "highp"];

/// `interpModes`, in dEQP's order.
const INTERPS: [&str; 3] = ["flat", "smooth", "centroid"];

struct Varying {
    name: String,
    ty: Ty,
    prec: &'static str,
    interp: &'static str,
    /// 0: not an array.
    array: usize,
}

impl Varying {
    /// `<interp> <prec> <type> <name>[<n>]`, the declaration without `in`/`out`.
    fn decl(&self) -> String {
        let arr = if self.array != 0 { format!("[{}]", self.array) } else { String::new() };
        format!("{} {} {} {}{arr}", self.interp, self.prec, self.ty.name, self.name)
    }

    /// One entry per vector: the varying's `[e][c]` path, the attribute
    /// (`getAttributeName`), the vector's type and its component count.
    fn vectors(&self) -> Vec<(String, String, String, usize)> {
        let base = self.name.strip_prefix("v_").unwrap_or(&self.name);
        let mut out = Vec::new();
        for e in 0..self.array.max(1) {
            for c in 0..self.ty.cols {
                let (mut path, mut attr) = (String::new(), format!("a_{base}"));
                if self.array != 0 {
                    path += &format!("[{e}]");
                    attr += &format!("_e{e}");
                }
                let vty = if self.ty.cols > 1 {
                    path += &format!("[{c}]");
                    attr += &format!("_c{c}");
                    if self.ty.rows == 1 {
                        "float".to_string()
                    } else {
                        format!("vec{}", self.ty.rows)
                    }
                } else {
                    self.ty.name.to_string()
                };
                out.push((path, attr, vty, self.ty.rows));
            }
        }
        out
    }
}

/// One `random_full_array_capture` case.
struct Case {
    name: String,
    separate: bool,
    points: bool,
    varyings: Vec<Varying>,
    point_size: bool,
    tf: Vec<String>,
}

/// `RandomCase::init` with `elementCapture` false (a whole array is captured).
fn random_case(name: &str, separate: bool, prim: GLenum, ndx: u32) -> Case {
    let mode = if separate { GL_SEPARATE_ATTRIBS } else { GL_INTERLEAVED_ATTRIBS };
    let seed = de_int32_hash(mode) ^ de_int32_hash(prim) ^ de_int32_hash(ndx);
    const MAX_ATTRIBUTE_VECTORS: i32 = 16;
    let max_tf_vars = if separate { 4 } else { MAX_ATTRIBUTE_VECTORS as usize };
    let mut rnd = DeRandom::new(seed);
    let use_position = rnd.get_float() < 0.7;
    let point_size = rnd.get_float() < 0.1;
    let to_use = rnd.get_int(1, MAX_ATTRIBUTE_VECTORS - 1 - point_size as i32);
    let (mut have, mut varyings) = (0, Vec::new());
    while have < to_use {
        let max_vecs = if separate { 2.min(to_use - have) } else { to_use - have };
        let end = match max_vecs {
            4.. => 21,
            3 => 18,
            2 if separate => 13,
            2 => 15,
            _ => 12,
        };
        let t = rnd.choose(&TYPE_CANDIDATES[..end]);
        let prec = rnd.choose(&PRECISIONS);
        let interp = if t.float { rnd.choose(&INTERPS) } else { "flat" };
        let num_vecs = t.cols as i32;
        let num_comps = (t.cols * t.rows) as i32;
        let max_array_len = 1.max(if separate { 4 / num_comps } else { max_vecs / num_vecs });
        let use_array = rnd.get_float() < 0.3;
        let array_len = if use_array { rnd.get_int(1, max_array_len) } else { 1 };
        let name = format!("v_var{}", varyings.len());
        varyings.push(Varying { name, ty: t, prec, interp, array: if use_array { array_len as usize } else { 0 } });
        have += array_len * num_vecs;
    }
    let mut candidates = Vec::new();
    if use_position {
        candidates.push("gl_Position".to_string());
    }
    if point_size {
        candidates.push("gl_PointSize".to_string());
    }
    candidates.extend(varyings.iter().map(|v| v.name.clone()));
    let mut tf = rnd.choose_n(&candidates, candidates.len().min(max_tf_vars));
    rnd.shuffle(&mut tf);
    Case { name: name.into(), separate, points: prim == GL_POINTS, varyings, point_size, tf }
}

/// `genShaderSources`: the vertex and the fragment shader.
fn sources(c: &Case) -> (String, String) {
    let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\n");
    let mut fs = String::from(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n\
         uniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n",
    );
    if c.point_size {
        vs += "in highp float a_pointSize;\n";
    }
    for v in &c.varyings {
        for (_, attr, vty, _) in v.vectors() {
            vs += &format!("in {} {vty} {attr};\n", v.prec);
        }
    }
    for v in &c.varyings {
        let d = v.decl();
        let (interp, rest) = d.split_once(' ').unwrap();
        vs += &format!("{interp} out {rest};\n");
        fs += &format!("{interp} in {rest};\n");
    }
    vs += "\nvoid main (void)\n{\n\tgl_Position = a_position;\n";
    fs += "\nvoid main (void)\n{\n\thighp vec4 res = vec4(0.0);\n";
    if c.point_size {
        vs += "\tgl_PointSize = a_pointSize;\n";
    } else if c.points {
        vs += "\tgl_PointSize = 1.0;\n";
    }
    for v in &c.varyings {
        for (path, attr, _, n) in v.vectors() {
            let var = format!("{}{path}", v.name);
            vs += &format!("\t{var} = {attr};\n");
            fs += &match n {
                1 => format!("\tres += vec4({var});\n"),
                2 => format!("\tres += vec2({var}).xxyy;\n"),
                3 => format!("\tres += vec3({var}).xyzx;\n"),
                _ => format!("\tres += vec4({var});\n"),
            };
        }
    }
    fs += "\to_color = res * u_scale + u_bias;\n}\n";
    vs += "}\n";
    (vs, fs)
}

/// The two cases: (name, separate, primitive, ndx) as the case tree makes them
/// (`ndx + 1` is the case's number).
fn cases() -> [Case; 2] {
    [
        random_case("interleaved.points.3", false, GL_POINTS, 2),
        random_case("separate.triangles.8", true, GL_TRIANGLES, 7),
    ]
}

/// What dEQP's C++ drew for the two cases: the varyings' declarations, then
/// the capture list in order.
const DEQP_DRAWS: [(&str, &[&str], &[&str]); 2] = [
    (
        "interleaved.points.3",
        &[
            "flat highp uvec4 v_var0",
            "smooth lowp mat4 v_var1",
            "smooth lowp mat2 v_var2",
            "flat highp ivec3 v_var3",
            "flat highp uint v_var4",
            "flat lowp uvec4 v_var5[5]",
        ],
        &["v_var0", "v_var3", "v_var4", "v_var5", "v_var1", "v_var2", "gl_Position"],
    ),
    (
        "separate.triangles.8",
        &[
            "flat mediump uvec2 v_var0[1]",
            "centroid mediump float v_var1",
            "smooth lowp vec3 v_var2[1]",
            "centroid mediump vec4 v_var3",
            "flat mediump uvec4 v_var4",
            "flat lowp ivec3 v_var5",
            "flat highp float v_var6",
            "flat mediump uint v_var7[2]",
            "smooth lowp vec4 v_var8",
            "centroid lowp vec2 v_var9[1]",
            "flat lowp ivec3 v_var10",
            "smooth lowp float v_var11",
            "flat highp uint v_var12",
            "centroid mediump vec3 v_var13[1]",
        ],
        &["v_var6", "v_var9", "v_var5", "v_var3"],
    ),
];

/* ---- a GL context on the host ----------------------------------------------------- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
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
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-tf-full-array-gc".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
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
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/// One context, and the compiler's one arena: one test at a time.
fn context() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    static ONCE: Once = Once::new();
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    g
}

fn shader_log(s: GLuint) -> String {
    let mut log = vec![0u8; 4096];
    let mut len: GLsizei = 0;
    // SAFETY: a buffer of the size announced.
    unsafe { glGetShaderInfoLog(s, log.len() as GLsizei, &mut len, log.as_mut_ptr() as *mut c_char) };
    String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned()
}

fn program_log(p: GLuint) -> String {
    let mut log = vec![0u8; 4096];
    let mut len: GLsizei = 0;
    // SAFETY: a buffer of the size announced.
    unsafe { glGetProgramInfoLog(p, log.len() as GLsizei, &mut len, log.as_mut_ptr() as *mut c_char) };
    String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned()
}

/// `createVertexCaptureProgram`: both stages compiled, the capture list set,
/// the program linked. `Err` names the step that refused and its log.
fn build(c: &Case) -> Result<(), String> {
    let (vs, fs) = sources(c);
    // SAFETY: plain GL calls on the one context; every pointer outlives its call.
    unsafe {
        let mut shaders = Vec::new();
        let mut result = Ok(());
        for (ty, text, stage) in [(GL_VERTEX_SHADER, &vs, "vertex"), (GL_FRAGMENT_SHADER, &fs, "fragment")] {
            let s = glCreateShader(ty);
            let text = CString::new(text.as_str()).unwrap();
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            if ok != 1 && result.is_ok() {
                result = Err(format!("{stage} shader does not compile: {}", shader_log(s)));
            }
            shaders.push(s);
        }
        if result.is_ok() {
            let p = glCreateProgram();
            for s in &shaders {
                glAttachShader(p, *s);
            }
            let names: Vec<CString> = c.tf.iter().map(|n| CString::new(n.as_str()).unwrap()).collect();
            let ptrs: Vec<*const c_char> = names.iter().map(|n| n.as_ptr()).collect();
            let mode = if c.separate { GL_SEPARATE_ATTRIBS } else { GL_INTERLEAVED_ATTRIBS };
            glTransformFeedbackVaryings(p, ptrs.len() as GLsizei, ptrs.as_ptr(), mode);
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            if ok != 1 {
                result = Err(format!("the program does not link: {}", program_log(p)));
            }
            glDeleteProgram(p);
        }
        for s in shaders {
            glDeleteShader(s);
        }
        let err = glGetError();
        if result.is_ok() && err != GL_NO_ERROR {
            result = Err(format!("GL error {err:#x}"));
        }
        while glGetError() != GL_NO_ERROR {}
        result
    }
}

/* ---- the tests -------------------------------------------------------------------- */

/// The port draws what dEQP drew, and the programs have the shape that
/// refused: 14 and 15 varying vectors, one attribute each.
#[test]
fn the_two_programs_are_deqps() {
    for (c, (name, decls, tf)) in cases().iter().zip(DEQP_DRAWS) {
        assert_eq!(c.name, name);
        let got: Vec<String> = c.varyings.iter().map(Varying::decl).collect();
        assert_eq!(got, decls, "{name}: the varyings dEQP declares");
        assert_eq!(c.tf, tf, "{name}: the capture list dEQP sets");
        assert!(!c.point_size, "{name}: no a_pointSize");
        let vectors: usize = c.varyings.iter().map(|v| v.vectors().len()).sum();
        assert_eq!(vectors, if c.separate { 15 } else { 14 }, "{name}: varying vectors");
    }
}

/// RC4: both programs compile on the GC7000 and link with their capture list.
#[test]
fn both_programs_compile_and_link_on_the_gc7000() {
    let _g = context();
    let failed: Vec<String> =
        cases().iter().filter_map(|c| build(c).err().map(|e| format!("{}: {e}", c.name))).collect();
    assert!(failed.is_empty(), "random_full_array_capture refused on the GC7000:\n{}", failed.join("\n"));
}
