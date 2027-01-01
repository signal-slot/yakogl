// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
//! dEQP-GLES3 functional.shaders.random.all_features.vertex.28 on the
//! PowerVR (plan #337): a uniform-value variant (issue #29236) keeps the
//! attribute registers of the program it was made from. 46805d036 added the
//! variants and with them this regression; f58b2c137 fixed it.
//!
//! The case's vertex shader branches on `m >= l` with `l` a uniform, so the
//! GL core draws it with the shader compiled again for `l`'s value
//! (`shaderc::online::backend::uniform_variant`). For `l` <= 4 the folded
//! branch drops the only read of attribute `b`, and the variant ranked `o`
//! into the registers the program gives `b` (vtxin 8, not 12). The draw
//! fetches by the program's table (`gl::draw` `vertex_inputs(&p.rvs)`), so
//! the variant read `b` as `o`: on the AM62P the case failed "Image
//! comparison failed" at 71b4dafc. The variant is now compiled with the
//! program's placed locations as its floor
//! (`powervr::abi::set_compile_placed_floor`).
//!
//! Pinned, through the public GL API on the host, for four values of `l`
//! (two that drop `b`, two that keep it): the draw takes a uniform-value
//! variant, its attribute rows are the registers the draw fetches into, and
//! the variant run on the USC byte model (`tests/usc_exec`) with the
//! attributes placed where the draw's rows say gives the colour the GLSL
//! defines at each of the case's four vertices. Revert check: without the
//! floor in `uniform_variant`, `l` = 4 and 0 fail both.
//!
//! The shader text is the case's, as dEQP's random shader generator
//! (VK-GL-CTS 93bca01861b0e3ef3c387027a9791e6d065f900c,
//! framework/randomshaders, Apache-2.0) makes it with es3fRandomShaderTests'
//! AllFeaturesGroup parameters, seed 28, vertex only, built with
//! tools/cts/host-fma-flags.sh's flags as tools/mali/selftest-host-rsg-fma.sh
//! builds it. The attribute values are the case's ranges (`o` -9 .. -1.25,
//! `b` -8.5 .. -6.5, `p` -1.25 .. -0.5), `g` = 1.0.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_random_vertex28
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

mod usc_exec;

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{gles_attribf_bit, GlesDraw, GlesHeap, YakoglBackend, GLES_ATTRIBF_RAW};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::backend::uni_key_of;
use yakogl::shaderc::{compiler_constants, ShcShader, UniKey};

/// The case's vertex shader, byte for byte as the generator writes it.
const VS: &str = "#version 300 es
in vec4 dEQP_Position;
const int q = int((ivec4(-1.0, 3, 16, 7.5)).xy.s);
in float p;
vec4 a = vec4(float(true) + float(6.0), int(12) * int(true), int(float(12)), float(20) * float(0.5)).garb.xwzy;
in float b;
const float c = float(ivec2(bool(1), -5.0).t * 1);
const float d = sqrt(9.0 * float(1.25) - (float(7.0)) - float(-8.0));
const vec4 e = (vec4(float(-1) + float(2.5), q <= int(true), vec3(true, d, 0.375).z, 7.0 + -0.5)).stpq;
vec4 f = log2(vec4(59, -54.25, -1.0, -28) * vec4(-0.5, -0.5, 0.5, q) * vec4(-1, float(true), 0, 0.5) - vec4(int(-17.5), c, int(77.75), float(17)) * (vec4(1.25, 0.25, -0.25, -1.0)));
uniform mediump float g;
in float h;
const int i = (ivec4(true, -5, c, q) - ivec4(d, -1.0, true, q)).t + int((vec2(3, 4).s));
float j = sqrt(float(float(13.25) - float(7.0)) + float(sin(-1.0)));
const bool k = ((ivec4(q, 0, true, true)).g) < (11 + int(-3) + int(int(-1.0)));
uniform mediump int l;
int m = -2 - (ivec4(q, -2.75, k, k) - ivec4(true, 4.5, true, k)).g;
const float n = 0.75 - exp2(1.5 + 5.0 - float(7.5));
in float o;
out mediump vec4 v_color;

void main()
{
\tgl_Position = dEQP_Position;
\tv_color = asin(exp2(tan((vec4(-1, q, p, -1)))));
\tif (log2(exp2(float(n))) * -2.0 <= (o) * n + 0.001)
\t\tif ((m) >= (l) * 1)
\t\t\tf = sqrt(vec4(exp2(tan(float(i))), log(vec3(2, false, k).x), int(j) + -1 + int(i) * int(g), float(h) + float(3) > (float(g))));
\t\telse 
\t\t\tv_color = exp(e * vec4(-1, d + c, b + 5.5, (float(-0.25))));
\telse 
\t\tv_color = log(log(a));
}
";

/// The case's fragment shader.
const FS: &str = "#version 300 es
precision mediump float;
in mediump vec4 v_color;
layout(location = 0)out mediump vec4 dEQP_FragColor;

void main()
{
\tdEQP_FragColor = v_color;
}
";

/// The four vertices' attribute values.
const P: [f32; 4] = [-1.25, -1.0, -0.75, -0.5];
const B: [f32; 4] = [-8.5, -8.0, -7.0, -6.5];
const O: [f32; 4] = [-9.0, -5.125, -5.125, -1.25];

/* ---- a context on the host ------------------------------------------------ */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    /* a page at least, as the Zephyr OSAL rounds */
    let mem = Box::leak(vec![0u8; size.next_multiple_of(4096)].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out =
        OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size: mem.len(), impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem { cpu: core::ptr::null_mut(), gpu: 0, phys: 0, size: 0, impl_: core::ptr::null_mut() };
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

/// One attribute row of a draw: where the fetch puts it, and the four
/// vertices' values as the fetch reads them.
#[derive(Clone, Copy, Debug)]
struct Fetched {
    vi_reg: u8,
    components: u8,
    values: [[u32; 4]; 4],
}

/// What the back end was handed for one draw.
#[derive(Clone, Copy)]
struct Drawn {
    /// The draw's vertex shader (a copy; its record lives while the program
    /// or the variant holds it).
    vs: ShcShader,
    uni: UniKey,
    attribs: [Option<Fetched>; 16],
}

// SAFETY: the shader's pointers are into the compiler's keep region; the
// tests that read them are serialised by `context`.
unsafe impl Send for Drawn {}

static DRAWS: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the draw, its vertex shader and its arrays are valid for the
    // call; on the host a buffer's GPU address is its CPU address
    // (`m_gpu_alloc`).
    let d = &*d;
    let vs = *d.vs;
    let mut attribs = [None; 16];
    for (o, a) in attribs.iter_mut().zip(&d.attribs[..d.num_attribs as usize]) {
        let stride = if a.stride != 0 { a.stride as usize } else { a.components as usize * 4 };
        let base = if a.cpu.is_null() { (a.buffer_gpu + u64::from(a.offset)) as *const u8 } else { a.cpu as *const u8 };
        let mut values = [[0u32; 4]; 4];
        for (v, row) in values.iter_mut().enumerate() {
            for (c, x) in row.iter_mut().enumerate().take(a.components as usize) {
                *x = core::ptr::read_unaligned(base.add(v * stride + c * 4) as *const u32);
            }
        }
        *o = Some(Fetched { vi_reg: a.vi_reg, components: a.components, values });
    }
    DRAWS.lock().unwrap().push(Drawn { vs, uni: uni_key_of(&vs), attribs });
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

/// A PowerVR-shaped back end: float32 as it lies, and raw words.
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"pvr-random-vertex28".as_ptr() as *const c_char,
    native_attrib_formats: gles_attribf_bit(GLES_ATTRIBF_RAW),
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

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: all tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    DRAWS.lock().unwrap().clear();
    g
}

fn shader(kind: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(kind);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

fn name(n: &[c_char]) -> String {
    n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// The case's program, linked and in use, with its four vertices in one
/// buffer per attribute and `g` = 1.0. The attributes take the locations
/// the link gives them, as the case's do.
fn case_program() -> GLuint {
    let pos: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    // SAFETY: plain GL calls; the names are NUL-terminated and the data
    // outlives glBufferData.
    unsafe {
        let pg = glCreateProgram();
        glAttachShader(pg, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(pg, shader(GL_FRAGMENT_SHADER, FS));
        glLinkProgram(pg);
        let mut ok: GLint = 0;
        glGetProgramiv(pg, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        glUseProgram(pg);
        for (n, data, size) in
            [(c"dEQP_Position", &pos[..], 4), (c"p", &P[..], 1), (c"b", &B[..], 1), (c"o", &O[..], 1)]
        {
            let loc = glGetAttribLocation(pg, n.as_ptr());
            assert!(loc >= 0, "{n:?} is active");
            let mut buf = 0;
            glGenBuffers(1, &mut buf);
            glBindBuffer(GL_ARRAY_BUFFER, buf);
            glBufferData(
                GL_ARRAY_BUFFER,
                (data.len() * 4) as GLsizeiptr,
                data.as_ptr() as *const c_void,
                GL_STATIC_DRAW,
            );
            glVertexAttribPointer(loc as GLuint, size, GL_FLOAT, GL_FALSE as GLboolean, 0, core::ptr::null());
            glEnableVertexAttribArray(loc as GLuint);
        }
        assert_eq!(glGetAttribLocation(pg, c"h".as_ptr()), -1, "h is read only by dead code");
        glUniform1f(glGetUniformLocation(pg, c"g".as_ptr()), 1.0);
        assert_eq!(glGetError(), GL_NO_ERROR);
        pg
    }
}

/// The case's four vertices drawn with `l` = `l`: what the back end was
/// handed.
fn draw(pg: GLuint, l: i32) -> Drawn {
    // SAFETY: plain GL calls.
    unsafe {
        glUniform1i(glGetUniformLocation(pg, c"l".as_ptr()), l);
        glDrawArrays(GL_POINTS, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    let mut all = DRAWS.lock().unwrap();
    assert_eq!(all.len(), 1, "one draw reached the back end");
    all.pop().unwrap()
}

/// `v_color` of vertex `v` of the draw's vertex shader on the byte model,
/// each attribute where the draw's fetch puts it.
fn v_color(d: &Drawn, l: i32, v: usize) -> [f32; 4] {
    let sh = &d.vs;
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    let need = (sh.uniform_dwords as usize + 64).max(inp.shared.len());
    let fill = inp.shared[0];
    inp.shared.resize(need, fill);
    // SAFETY: the record's rows live as long as the compile's keep.
    let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
    for (n, x) in [("l", l as u32), ("g", 1.0f32.to_bits())] {
        if let Some(u) = rows.iter().find(|u| name(&u.name) == n) {
            inp.shared[u.dword_off as usize] = x;
        }
    }
    /* the numbers the code reads behind the uniforms, as the draw appends them */
    let end = sh.uniform_dwords as usize;
    let consts = compiler_constants(sh);
    inp.shared[end..end + consts.len()].copy_from_slice(consts);
    for a in d.attribs.iter().flatten() {
        for c in 0..a.components as usize {
            inp.vtxin[a.vi_reg as usize + c] = a.values[v][c];
        }
    }
    let image: Vec<u8> = sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
    let out = usc_exec::run_binary(&image, &inp, true).expect("the model runs it");
    let at = sh.varyings[..sh.num_varyings as usize]
        .iter()
        .find(|r| name(&r.name) == "v_color")
        .map(|r| u32::from(r.vtxout_off))
        .expect("v_color is written");
    core::array::from_fn(|c| f32::from_bits(out.get(&(at + c as u32)).copied().unwrap_or(0)))
}

/// `v_color` as the GLSL defines it at vertex `v` for `l`: `n` = 0.25,
/// `m` = 4, `q` = -1, `e` = (1.5, 1, 0.375, 6.5), `d + c` = -1.5,
/// `a` = (12, 12, 7, 10).
fn want(l: i32, v: usize) -> [f32; 4] {
    let n = 0.25f64;
    if -2.0 * n <= f64::from(O[v]) * n + 0.001 {
        if 4 >= l {
            [-1.0, -1.0, f64::from(P[v]), -1.0].map(|x: f64| x.tan().exp2().asin() as f32)
        } else {
            [-1.5, -1.5, 0.375 * (f64::from(B[v]) + 5.5), 6.5 * -0.25].map(|x: f64| x.exp() as f32)
        }
    } else {
        [12.0, 12.0, 7.0, 10.0].map(|x: f64| x.ln().ln() as f32)
    }
}

/// `l` = 4 (the case's value) and 0 fold the branch that reads `b` away;
/// 5 and 9 keep it. Every draw takes a uniform-value variant keyed on `l`,
/// the variant's attribute rows are the registers the draw fetches into
/// (the program's table), and it computes the case's colours.
#[test]
fn the_variant_reads_the_attributes_the_draw_fetches() {
    let _g = context();
    let pg = case_program();
    for l in [4i32, 0, 5, 9] {
        let d = draw(pg, l);
        assert_eq!(d.uni.n, 1, "l = {l}: one word keyed");
        assert_eq!(d.uni.value[0], l as u32, "l = {l}: the value the draw has");
        let mut fetched: Vec<(u8, u8)> = d.attribs.iter().flatten().map(|a| (a.vi_reg, a.components)).collect();
        let mut placed: Vec<(u8, u8)> =
            d.vs.attribs[..d.vs.num_attribs as usize].iter().map(|a| (a.vi_reg, a.components)).collect();
        fetched.sort();
        placed.sort();
        assert_eq!(placed, fetched, "l = {l}: the variant's rows are the registers the draw fetches into");
        for v in 0..4 {
            let got = v_color(&d, l, v);
            let w = want(l, v);
            let close = got.iter().zip(&w).all(|(g, w)| (g - w).abs() <= 2e-3);
            assert!(close, "l = {l}, vertex {v}: v_color {got:?}, the GLSL defines {w:?}");
        }
    }
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(pg);
    }
}
