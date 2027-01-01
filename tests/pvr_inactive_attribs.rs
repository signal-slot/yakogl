// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: a program that declares more attributes than the 16 locations
//! links when the ones it reads fit (plan #337, issue #313): dEQP-GLES2
//! `attribute_location.bind_aliasing.max_inactive_{float,vec2,vec3,vec4,
//! mat2,mat3,mat4}`.
//!
//! Each case declares two attributes per location run, `a_k` read under
//! `if (u_A != 0.0)` and `a_(k+16)` under `if (0 != 0)`, and binds both to
//! the run (glsAttributeLocationTests.cpp
//! `BindInactiveAliasingAttributeTest`). ES 2.0 section 2.10.4 counts active
//! attributes only, so the link succeeds.
//!
//! The compile numbers attributes in declaration order, dead ones included,
//! and left the numbering to the link (`layout_at_link`) only when the
//! vertex-input registers ran out. Since fb6d6947f folds the branch on
//! `0 != 0` first, the 16 read attributes fit the registers, the compile
//! kept its numbers up to 30, and the link refused them ("attribute 'a_8'
//! has location 16, beyond the 16 vertex inputs"). The compile now leaves
//! every shader with a read attribute past location 15 to the link
//! (`online::codegen` `compile_powervr`).
//!
//! Pinned, through the public GL API on the host: the seven programs link,
//! with every read attribute at its binding and the others not active; the
//! same without bindings; a draw of the same shapes, each read attribute
//! under a weight of its own, run on the USC byte model (`tests/usc_exec`)
//! with the attributes placed where the draw's rows say, gives the sum the
//! GLSL defines; and one read attribute more than the locations hold is
//! still a link error. Without the fix the first three fail at the link.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_inactive_attribs
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

mod usc_exec;

use core::ffi::{c_char, c_void};
use std::ffi::{CStr, CString};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{gles_attribf_bit, GlesDraw, GlesHeap, YakoglBackend, GLES_ATTRIBF_RAW};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::{compiler_constants, ShcShader};

/// The generic attribute locations (GL_MAX_VERTEX_ATTRIBS).
const LOCATIONS: usize = 16;

/// The cases' types: name, locations one takes, components a location has,
/// glGetActiveAttrib's type.
const TYPES: [(&str, usize, usize, GLenum); 7] = [
    ("float", 1, 1, GL_FLOAT),
    ("vec2", 1, 2, GL_FLOAT_VEC2),
    ("vec3", 1, 3, GL_FLOAT_VEC3),
    ("vec4", 1, 4, GL_FLOAT_VEC4),
    ("mat2", 2, 2, GL_FLOAT_MAT2),
    ("mat3", 3, 3, GL_FLOAT_MAT3),
    ("mat4", 4, 4, GL_FLOAT_MAT4),
];

/// The cases' fragment shader.
const FS: &str = "#version 100\n\nvarying mediump vec4 v_color;\nvoid main (void)\n{\n\tgl_FragColor = v_color;\n}\n";

/// One declared attribute: its name, the location the case binds it to,
/// whether the shader reads it.
struct Attr {
    name: String,
    bind: usize,
    read: bool,
}

/// The attributes of `max_inactive_<type>`, in declaration order: from the
/// top location run down, `a_k` read and `a_(k+16)` not, both bound to it.
fn case_attrs(columns: usize) -> Vec<Attr> {
    (0..LOCATIONS / columns)
        .flat_map(|k| {
            let bind = LOCATIONS - (k + 1) * columns;
            [(k, true), (k + LOCATIONS, false)].map(|(n, read)| Attr { name: format!("a_{n}"), bind, read })
        })
        .collect()
}

/// The vertex shader dEQP generates for `attrs` (byte for byte the
/// DEQP_ES2_PROGRAMS harvest's for [`case_attrs`]). `weighted`: the n-th
/// attribute's term is multiplied by n + 1, so that two attributes read
/// from each other's registers change the sum.
fn vertex_shader(ty: &str, attrs: &[Attr], weighted: bool) -> String {
    let mut s = String::from("#version 100\nvarying mediump vec4 v_color;\n");
    for a in attrs {
        s += &format!("attribute mediump {ty} {};\n", a.name);
    }
    s += "\nuniform mediump float u_A;\n\nvoid main (void)\n{\n\tmediump vec4 color = vec4(0.0);\n\n";
    for (i, a) in attrs.iter().enumerate() {
        let n = &a.name;
        let term = match ty {
            "vec2" => format!("vec4({n}.xy, {n}.yx)"),
            "vec3" => format!("vec4({n}.xyz, {n}.x)"),
            _ => format!("vec4({n})"),
        };
        let weight = if weighted { format!(" * {}.0", i + 1) } else { String::new() };
        let cond = if a.read { "u_A != 0.0" } else { "0 != 0" };
        s += &format!("\tif ({cond})\n\t{{\n\t\tcolor += {term}{weight};\n\t}}\n");
    }
    s += "\n\tv_color = color;\n\tgl_Position = color;\n}\n";
    s
}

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

/// One attribute row of a draw: where the fetch puts it, and the first
/// vertex's value as the fetch reads it.
#[derive(Clone, Copy, Debug)]
struct Fetched {
    vi_reg: u8,
    components: u8,
    value: [u32; 4],
}

/// What the back end was handed for one draw.
#[derive(Clone, Copy)]
struct Drawn {
    /// The draw's vertex shader (a copy; its record lives while the program
    /// or the variant holds it).
    vs: ShcShader,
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
        let base = if a.cpu.is_null() { (a.buffer_gpu + u64::from(a.offset)) as *const u8 } else { a.cpu as *const u8 };
        let mut value = [0u32; 4];
        for (c, x) in value.iter_mut().enumerate().take(a.components as usize) {
            *x = core::ptr::read_unaligned(base.add(c * 4) as *const u32);
        }
        *o = Some(Fetched { vi_reg: a.vi_reg, components: a.components, value });
    }
    DRAWS.lock().unwrap().push(Drawn { vs, attribs });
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
    name: c"pvr-inactive-attribs".as_ptr() as *const c_char,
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

/// Link `vs` with the cases' fragment shader, `attrs` bound as the case
/// binds them when `bind`: the program, or the link's log.
fn link(vs: &str, attrs: &[Attr], bind: bool) -> Result<GLuint, String> {
    // SAFETY: plain GL calls; the names are NUL-terminated and the log
    // buffer has the length given.
    unsafe {
        let pg = glCreateProgram();
        for s in [shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, FS)] {
            glAttachShader(pg, s);
            glDeleteShader(s);
        }
        for a in attrs.iter().filter(|_| bind) {
            let n = CString::new(a.name.as_str()).unwrap();
            glBindAttribLocation(pg, a.bind as GLuint, n.as_ptr());
        }
        glLinkProgram(pg);
        assert_eq!(glGetError(), GL_NO_ERROR);
        let mut ok: GLint = 0;
        glGetProgramiv(pg, GL_LINK_STATUS, &mut ok);
        if ok == 1 {
            return Ok(pg);
        }
        let mut log = [0 as c_char; 512];
        glGetProgramInfoLog(pg, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr());
        glDeleteProgram(pg);
        Err(CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned())
    }
}

fn location(pg: GLuint, name: &str) -> GLint {
    let n = CString::new(name).unwrap();
    // SAFETY: a plain GL call; the name is NUL-terminated.
    unsafe { glGetAttribLocation(pg, n.as_ptr()) }
}

/// The names and types glGetActiveAttrib lists, sorted.
fn active(pg: GLuint) -> Vec<(String, GLenum)> {
    let mut n: GLint = 0;
    // SAFETY: plain GL calls; the name buffer has the length given.
    let mut all: Vec<_> = unsafe {
        glGetProgramiv(pg, GL_ACTIVE_ATTRIBUTES, &mut n);
        (0..n as GLuint)
            .map(|i| {
                let (mut size, mut ty, mut text) = (0, 0, [0 as c_char; 64]);
                glGetActiveAttrib(pg, i, 64, core::ptr::null_mut(), &mut size, &mut ty, text.as_mut_ptr());
                assert_eq!((glGetError(), size), (GL_NO_ERROR, 1));
                (name(&text), ty)
            })
            .collect()
    };
    all.sort();
    all
}

/// Check that the read attributes of `attrs`, and only they, are active.
fn check_active(what: &str, pg: GLuint, attrs: &[Attr], gl_type: GLenum) {
    let mut want: Vec<_> = attrs.iter().filter(|a| a.read).map(|a| (a.name.clone(), gl_type)).collect();
    want.sort();
    assert_eq!(active(pg), want, "{what}: the active attributes");
    for a in attrs.iter().filter(|a| !a.read) {
        assert_eq!(location(pg, &a.name), -1, "{what}: {} is not active", a.name);
    }
}

/// The seven dEQP programs link with the case's bindings, and the queries
/// the case makes answer.
#[test]
fn the_max_inactive_programs_link() {
    let _g = context();
    let mut failed = Vec::new();
    for (ty, columns, _, gl_type) in TYPES {
        let attrs = case_attrs(columns);
        let pg = match link(&vertex_shader(ty, &attrs, false), &attrs, true) {
            Ok(pg) => pg,
            Err(log) => {
                failed.push(format!("max_inactive_{ty}: {log}"));
                continue;
            }
        };
        check_active(ty, pg, &attrs, gl_type);
        for a in attrs.iter().filter(|a| a.read) {
            assert_eq!(location(pg, &a.name), a.bind as GLint, "{ty}: {} is at its binding", a.name);
        }
        // SAFETY: a plain GL call.
        unsafe { glDeleteProgram(pg) };
    }
    assert!(failed.is_empty(), "programs that do not link:\n{}", failed.join("\n"));
}

/// Without a binding the link places the read attributes itself: each has a
/// run of locations of its own among the 16, wherever the unread ones are
/// declared.
#[test]
fn unbound_read_attributes_take_the_locations() {
    let _g = context();
    for (ty, columns, _, gl_type) in TYPES {
        let mut attrs = case_attrs(columns);
        for unread_first in [false, true] {
            if unread_first {
                attrs.sort_by_key(|a| a.read);
            }
            let what = format!("{ty}, unread first {unread_first}");
            let pg =
                link(&vertex_shader(ty, &attrs, false), &attrs, false).unwrap_or_else(|log| panic!("{what}: {log}"));
            check_active(&what, pg, &attrs, gl_type);
            let mut taken: Vec<GLint> = attrs
                .iter()
                .filter(|a| a.read)
                .flat_map(|a| (0..columns as GLint).map(|c| location(pg, &a.name) + c))
                .collect();
            taken.sort();
            let runs = LOCATIONS / columns * columns;
            assert_eq!(taken, (0..runs as GLint).collect::<Vec<_>>(), "{what}: the locations taken");
            // SAFETY: a plain GL call.
            unsafe { glDeleteProgram(pg) };
        }
    }
}

/// Component `c` of the value at location `l`: small integers, all apart.
fn value(l: usize, c: usize) -> f32 {
    (l * 4 + c + 1) as f32
}

/// `v_color` of the draw's vertex shader on the byte model, each attribute
/// where the draw's fetch puts it.
fn v_color(d: &Drawn, u_a: f32) -> [f32; 4] {
    let sh = &d.vs;
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    // SAFETY: the record's rows live as long as the compile's keep.
    let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
    if let Some(u) = rows.iter().find(|u| name(&u.name) == "u_A") {
        inp.shared[u.dword_off as usize] = u_a.to_bits();
    }
    /* the numbers the code reads behind the uniforms, as the draw appends them */
    let end = sh.uniform_dwords as usize;
    let consts = compiler_constants(sh);
    inp.shared[end..end + consts.len()].copy_from_slice(consts);
    for a in d.attribs.iter().flatten() {
        for c in 0..a.components as usize {
            inp.vtxin[a.vi_reg as usize + c] = a.value[c];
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

/// The four components the shader adds for an attribute at location `l`.
fn term(ty: &str, l: usize) -> [f32; 4] {
    let at = |(column, c): (usize, usize)| value(l + column, c);
    match ty {
        "float" => [(0, 0); 4],
        "vec2" => [(0, 0), (0, 1), (0, 1), (0, 0)],
        "vec3" => [(0, 0), (0, 1), (0, 2), (0, 0)],
        "mat2" => [(0, 0), (0, 1), (1, 0), (1, 1)],
        "mat3" => [(0, 0), (0, 1), (0, 2), (1, 0)],
        _ => [(0, 0), (0, 1), (0, 2), (0, 3)],
    }
    .map(at)
}

/// A draw fetches each read attribute from its binding into the registers
/// the shader reads it from: with every attribute weighted by a number of
/// its own the sum is the GLSL's, for both values of the cases' condition.
#[test]
fn a_draw_reads_each_active_attribute_from_its_registers() {
    let _g = context();
    /* one vertex per array, a vec4 per location */
    let data: Vec<[f32; 4]> = (0..LOCATIONS).map(|l| core::array::from_fn(|c| value(l, c))).collect();
    for (ty, columns, components, _) in TYPES {
        let attrs = case_attrs(columns);
        let pg = link(&vertex_shader(ty, &attrs, true), &attrs, true).unwrap_or_else(|log| panic!("{ty}: {log}"));
        // SAFETY: plain GL calls; `data` outlives the draws.
        unsafe {
            glUseProgram(pg);
            for (l, v) in data.iter().enumerate() {
                let at = v.as_ptr() as *const c_void;
                glVertexAttribPointer(l as GLuint, components as GLint, GL_FLOAT, GL_FALSE as GLboolean, 0, at);
                glEnableVertexAttribArray(l as GLuint);
            }
        }
        for u_a in [1.0f32, 0.0] {
            // SAFETY: plain GL calls.
            unsafe {
                glUniform1f(glGetUniformLocation(pg, c"u_A".as_ptr()), u_a);
                glDrawArrays(GL_POINTS, 0, 1);
                assert_eq!(glGetError(), GL_NO_ERROR, "{ty}");
            }
            let d = {
                let mut all = DRAWS.lock().unwrap();
                assert_eq!(all.len(), 1, "{ty}: one draw reached the back end");
                all.pop().unwrap()
            };
            let mut want = [0.0f32; 4];
            for (i, a) in attrs.iter().enumerate().filter(|(_, a)| a.read && u_a != 0.0) {
                for (w, t) in want.iter_mut().zip(term(ty, a.bind)) {
                    *w += t * (i + 1) as f32;
                }
            }
            assert_eq!(v_color(&d, u_a), want, "{ty}, u_A = {u_a}: v_color");
        }
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(0);
            glDeleteProgram(pg);
        }
    }
}

/// One read attribute more than the 16 locations hold is a link error (ES
/// 2.0 section 2.10.4), with and without unread ones beside it.
#[test]
fn too_many_read_attributes_do_not_link() {
    let _g = context();
    for (ty, columns, _, _) in TYPES {
        let fit = LOCATIONS / columns;
        for unread in [0, 32 / columns - (fit + 1)] {
            let attrs: Vec<Attr> =
                (0..fit + 1 + unread).map(|n| Attr { name: format!("a_{n}"), bind: 0, read: n >= unread }).collect();
            let what = format!("{ty}: {} read, {unread} unread", fit + 1);
            let log = link(&vertex_shader(ty, &attrs, false), &attrs, false).expect_err(&what);
            assert!(log.contains("do not fit MAX_VERTEX_ATTRIBS = 16"), "{what}: {log:?}");
        }
    }
}
