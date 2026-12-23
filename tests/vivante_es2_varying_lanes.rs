// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP, Armadillo-X2), ES 2.0 context: dEQP-GLES2
//! functional.shaders.random.exponential.fragment.66 links, and the fragment
//! shader reads each varying from the vertex output register and lanes the
//! vertex shader writes it in.
//!
//! [`VS`] and [`FS`] are the two sources dEQP generated for the case, taken
//! from the host run's .qpa (tools/cts/host-deqp-run.sh, GPU=vivante). The
//! vertex shader writes five scalar varyings; its packing
//! (online/select/varying_rows.rs, docs/notes/gc-varying-packing.md) puts
//! d, i, k and l in its first row and opens a second row for q. The
//! fragment shader reads only d and q (every other read is dead), so
//! compiled alone it packs them as one row, d in lane x and q in lane y.
//! At the link `VivRows::of_link` (src/shaderc/viv_rows.rs) found each of
//! them in a vertex row of its own at lane x and returned NONE, which to a
//! fragment compile means "pack by yourself": the shader kept its one shared
//! row and the link refused the program ("fragment varying 'q' is in lane 1
//! of its input row, but the vertex shader writes it in lane 0 of register
//! 2"). `of_link` now writes out the row-per-varying plan when the fragment
//! shader's own packing shares a row the vertex shader keeps apart.
//!
//! [`same_varyings_in_same_order_keep_one_shared_row`] keeps the usual
//! program as it was: both stages pack the same way, and the link does not
//! touch the fragment shader's rows.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test vivante_es2_varying_lanes
//! ```
//!
//! HOST-ONLY: the compiler's and the link's output, never a board result.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,report-es2
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "report-es2"))]

use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::{viv_in_name, viv_lane, viv_out_name, viv_rows, ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// random.exponential.fragment.66's vertex shader, as dEQP generates it.
const VS: &str = r#"attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_i;
attribute float a_k;
attribute float a_l;
attribute float a_q;
varying mediump float d;
varying mediump float i;
varying mediump float k;
varying mediump float l;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	i = a_i;
	k = a_k;
	l = a_l;
	q = a_q;
}
"#;

/// random.exponential.fragment.66's fragment shader, as dEQP generates it.
const FS: &str = r#"precision mediump float;
int b = int(7) - int(-6.5) + int(true);
int c = ((-3));
varying mediump float d;
const bool e = bool(int(bool(1.0)));
vec4 f = (vec4(-7, 0.25, -6.75, 0.75)) - (vec4(-7.0, 1.25, -6.25, -0.5));
uniform mediump float g;
const float h = -3.875 * -1.0 + vec4(-5.5, e, -11, e).r;
varying mediump float i;
const float j = -6.0 * float(0.25) - float(-7.0);
varying mediump float k;
varying mediump float l;
const float m = float(float(-8.75));
const bool n = e;
const int o = int(-5) - -1 + (int(4));
varying mediump float q;
const float r = 1.375;

void main()
{
	b = int(0 - int(-1.0));
	gl_FragColor = vec4(-1, 0.5, r, 3).wzyx * vec4(d, q, g, e);
	vec4 p = f;
	f = p.qtps;
	vec4 a = exp(vec4(o, -1.0, n, -1.75) * f);
	f = vec4(m, l, int(k), k) - vec4(j, i, h, 2) * vec4(g, 2.25, -2, 1.75);
	a = vec4(ivec3(c, e, d).z, d, -1 - 1, c + b);
	gl_FragColor = exp2(gl_FragColor);
}
"#;

/* ---- a context on the host: the smallest OSAL and back end that make one --- */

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
    name: c"vivante-es2-varying-lanes".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: None,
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

/// The one ES 2.0 context, the online compiler behind it; serialises the tests.
fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(16, 16).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe { while glGetError() != GL_NO_ERROR {} }
    g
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
        assert_eq!(ok, 1, "the shader compiles");
        s
    }
}

/// The program's info log.
fn program_log(p: GLuint) -> String {
    let mut buf = [0 as c_char; 1024];
    let mut len: GLsizei = 0;
    // SAFETY: a buffer of the size announced; GL NUL-terminates the log.
    unsafe {
        glGetProgramInfoLog(p, buf.len() as GLsizei, &mut len, buf.as_mut_ptr());
        CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    }
}

/// One stage through the compiler the context uses (`glCompileShader`'s).
fn compile(stage: u32, src: &str) -> ShcShader {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = CString::new(src).unwrap();
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    // SAFETY: the compiler NUL-terminates its log.
    let msg = unsafe { CStr::from_ptr(log.as_ptr()) }.to_string_lossy();
    assert_eq!(rc, 0, "the compile fails: {msg}");
    sh
}

/// The online back end's link of two compiled stages: its return code and log.
fn link(vs: &ShcShader, fs: &mut ShcShader) -> (i32, String) {
    let mut log = [0 as c_char; 1024];
    let link = yakogl::shaderc::online::SHC_ONLINE.link.expect("the online back end links");
    // SAFETY: two compiled stages and a log of the size announced.
    let rc = unsafe { link(vs, fs, log.as_mut_ptr(), log.len()) };
    // SAFETY: the compiler NUL-terminates its log.
    (rc, unsafe { CStr::from_ptr(log.as_ptr()) }.to_string_lossy().into_owned())
}

/// Where the vertex shader writes `name`: its output register and first lane.
fn vs_place(vs: &ShcShader, name: &str) -> (u8, u8) {
    let outs = vs.viv.outputs();
    let j = (0..outs.len()).find(|&j| viv_out_name(vs, j) == name.as_bytes()).expect("the vertex shader writes it");
    (outs[j].reg, viv_lane(outs, j))
}

/// Where the linked fragment shader reads `name`: the vertex output register
/// that feeds its input row (`vs_reg_of_in`) and its first lane in the row.
fn fs_place(fs: &ShcShader, name: &str) -> (u8, u8) {
    let ins = fs.viv.inputs();
    let i = (0..ins.len()).find(|&i| viv_in_name(fs, i) == name.as_bytes()).expect("the fragment shader reads it");
    (fs.viv.vs_reg_of_in[i], viv_lane(ins, i))
}

/// What dEQP does (ShaderRenderCase): compile, link; the case failed with
/// the varying-lane link refusal.
#[test]
fn fragment66_links_in_an_es2_context() {
    let _g = context();
    // SAFETY: the context's static version string.
    let version = unsafe { CStr::from_ptr(glGetString(GL_VERSION) as *const c_char) }.to_string_lossy().into_owned();
    assert!(version.starts_with("OpenGL ES 2.0"), "an ES 2.0 context: {version}");
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS));
    // SAFETY: plain GL calls on names made above.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "random.exponential.fragment.66 links: {}", program_log(p));
        assert_eq!(glGetError(), GL_NO_ERROR);
        glDeleteShader(v);
        glDeleteShader(f);
        glDeleteProgram(p);
    }
}

/// The shape behind the refusal, and the link's answer to it: the vertex
/// shader keeps d and q in two rows, the fragment shader compiled alone
/// shares one row between them, and after the link each is read from the
/// register and lane the vertex shader writes it in, a row of its own each.
#[test]
fn fragment66_reads_each_varying_where_the_vertex_shader_writes_it() {
    let _g = context();
    let vs = compile(SHC_STAGE_VERTEX, VS);
    let mut fs = compile(SHC_STAGE_FRAGMENT, FS);

    let (d, q) = (vs_place(&vs, "d"), vs_place(&vs, "q"));
    assert_ne!(d.0, q.0, "the vertex shader keeps d and q in two rows: d {d:?}, q {q:?}");
    for name in ["i", "k", "l"] {
        assert_eq!(vs_place(&vs, name).0, d.0, "{name} shares d's row in the vertex shader");
    }
    assert_eq!(q.1, 0, "q opens its row");
    let ins = fs.viv.inputs();
    assert_eq!(viv_rows(ins).count(), 1, "compiled alone, the fragment shader shares one row between d and q");

    let (rc, log) = link(&vs, &mut fs);
    assert_eq!(rc, 0, "the link: {log}");
    assert_eq!(fs_place(&fs, "d"), d, "d is read where the vertex shader writes it");
    assert_eq!(fs_place(&fs, "q"), q, "q is read where the vertex shader writes it");
    assert_eq!(viv_rows(fs.viv.inputs()).count(), 2, "after the link: a row each, as the vertex shader has them");
}

/// The usual program, unchanged: both stages declare and use the same
/// varyings in the same order, so the fragment shader's own packing is the
/// vertex shader's and the link keeps its one shared row.
#[test]
fn same_varyings_in_same_order_keep_one_shared_row() {
    let _g = context();
    let vs = compile(
        SHC_STAGE_VERTEX,
        "attribute vec4 p;\nattribute float a;\nattribute float b;\nvarying mediump float x;\n\
         varying mediump float y;\nvoid main() { gl_Position = p; x = a; y = b; }\n",
    );
    let mut fs = compile(
        SHC_STAGE_FRAGMENT,
        "precision mediump float;\nvarying mediump float x;\nvarying mediump float y;\n\
         void main() { gl_FragColor = vec4(x, y, 0.0, 1.0); }\n",
    );
    let (x, y) = (vs_place(&vs, "x"), vs_place(&vs, "y"));
    assert_eq!((x.0, x.1, y.1), (y.0, 0, 1), "the vertex shader packs x and y in one row");
    let (rc, log) = link(&vs, &mut fs);
    assert_eq!(rc, 0, "the link: {log}");
    assert_eq!(viv_rows(fs.viv.inputs()).count(), 1, "one shared row, as compiled alone");
    assert_eq!((fs_place(&fs, "x"), fs_place(&fs, "y")), (x, y));
}

/// A variant compiled again from the linked fragment shader (here the
/// flipped-front-face key the GC7000 back end asks for) keeps the link's
/// row-per-varying layout: the record says it was compiled with a written
/// out plan (`Compiled::viv_rows_unshared`), which its input list alone,
/// sharing no row, cannot tell from "pack by yourself".
#[test]
fn a_variant_of_the_linked_fragment_shader_keeps_its_rows() {
    let _g = context();
    let vs = compile(SHC_STAGE_VERTEX, VS);
    let mut fs = compile(SHC_STAGE_FRAGMENT, FS);
    let (rc, log) = link(&vs, &mut fs);
    assert_eq!(rc, 0, "the link: {log}");
    let variant = yakogl::shaderc::online::SHC_ONLINE.blend_variant.expect("the online back end has variants");
    let (mut out, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    // SAFETY: a compiled stage, a real output and a log of the size announced.
    let rc = unsafe { variant(&fs, yakogl::shaderc::SHC_VIV_KEY_FRONT_FLIPPED, &mut out, log.as_mut_ptr(), log.len()) };
    // SAFETY: the compiler NUL-terminates its log.
    assert_eq!(rc, 0, "the variant: {}", unsafe { CStr::from_ptr(log.as_ptr()) }.to_string_lossy());
    let rows = |sh: &ShcShader| {
        let ins = sh.viv.inputs();
        (0..ins.len()).map(|i| (ins[i].reg, viv_lane(ins, i), ins[i].components)).collect::<Vec<_>>()
    };
    assert_eq!(viv_rows(out.viv.inputs()).count(), 2, "the variant reads d and q from a row each");
    assert_eq!(rows(&out), rows(&fs), "the variant's input rows are the linked shader's");
}
