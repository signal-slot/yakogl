// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: the vertex-input and sampler-state variants of a vertex shader
//! read every attribute from the registers the program's table names (plan
//! #337, issue #313).
//!
//! A draw fetches its arrays by the PROGRAM's attribute table (`gl::draw`
//! `vertex_inputs(&p.rvs)`) whichever variant of the vertex shader it runs,
//! and the registers are ranked over the locations the compiled module reads
//! (`powervr::abi::attribs_placed`). A uniform-value variant can lose a read
//! and needs a floor (tests/pvr_random_vertex28.rs). The other two cannot,
//! and these tests hold them to it:
//!
//! - vertex-input (`online_vertex_variant`): the decode (`vtxfmt`) runs after
//!   the constant folding and starts with a load of the raw words, even when
//!   the component the shader reads is one the array does not supply, a
//!   constant. Selection ranks the registers before it drops anything
//!   (`select_in`), so no later pass moves one.
//! - sampler-state (`online_sampler_variant`): the one key a PowerVR vertex
//!   stage is sensitive to is `mag_switch`, whose remap (`lodkey`) runs
//!   before the folding but only adds instructions on an explicit level; the
//!   level stays an operand. The GL core asks for it only in a `report-es2`
//!   build, so there it is drawn; the entry is called in both.
//!
//! The shaders are the shapes that would lose a read if one could be lost:
//! an attribute in the middle read only through a component the array lacks,
//! only under a branch the decode makes constant, only as the level. For
//! each, the variant's rows and vertex-id register are the program's, and the
//! variant run on the USC byte model (tests/usc_exec), fed where the draw's
//! rows say, gives what the program's own shader gives.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_vertex_variant_regs
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test pvr_vertex_variant_regs
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online,report-es2
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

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
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::backend::{uni_key_of, vtx_key_of};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{release_shader, LodKey, ShcShader, VtxFormat, VtxKey, VTX_SHORT};

/// Vertices of every draw.
const VERTS: usize = 3;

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
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// One attribute of a draw: the register the fetch writes and the dwords it
/// moves for each vertex.
#[derive(Clone, Debug)]
struct Fetched {
    vi_reg: u8,
    words: Vec<Vec<u32>>,
}

/// What the back end was handed for one draw.
#[derive(Clone)]
struct Drawn {
    /// A copy; its record lives while the program or its variant slot does.
    vs: ShcShader,
    attribs: Vec<Fetched>,
}

// SAFETY: the shader's pointers are into the compiler's keep region; the
// tests that read them are serialised by `context`.
unsafe impl Send for Drawn {}

static DRAWS: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the draw, its vertex shader and its arrays are valid for the
    // call; on the host a buffer's GPU address is its CPU address
    // (`m_gpu_alloc`), and the GL core checked the elements' extent.
    let d = &*d;
    let attribs = d.attribs[..d.num_attribs as usize]
        .iter()
        .map(|a| {
            let n = a.components as usize;
            let stride = if a.stride != 0 { a.stride as usize } else { n * 4 };
            let base =
                if a.cpu.is_null() { (a.buffer_gpu + u64::from(a.offset)) as *const u8 } else { a.cpu as *const u8 };
            let word = |v: usize, c: usize| core::ptr::read_unaligned(base.add(v * stride + c * 4) as *const u32);
            Fetched { vi_reg: a.vi_reg, words: (0..VERTS).map(|v| (0..n).map(|c| word(v, c)).collect()).collect() }
        })
        .collect();
    DRAWS.lock().unwrap().push(Drawn { vs: *d.vs, attribs });
    0
}

static OSAL: OsalOps = {
    // SAFETY: OsalOps is Options of fn pointers; all-zero is None.
    let mut o: OsalOps = unsafe { core::mem::zeroed() };
    o.gpu_alloc = Some(m_gpu_alloc);
    o.gpu_free = Some(m_gpu_free);
    o.cache_flush = Some(m_cache);
    o.cache_invd = Some(m_cache);
    o
};

const fn backend(formats: u32) -> YakoglBackend {
    // SAFETY: a pointer, Options of fn pointers, bools and integers: all-zero
    // is null, None, false, 0 (a field another change adds needs no edit).
    let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
    b.name = c"pvr-vertex-variant-regs".as_ptr() as *const c_char;
    b.native_attrib_formats = formats;
    b.init = Some(b_ok);
    b.draw = Some(b_draw);
    b.flush = Some(b_ok);
    b.finish = Some(b_ok);
    b.heap_base = Some(b_heap_base);
    b.max_instance_divisor = 1;
    b
}

/// The PowerVR's claim: raw words, which the vertex shader decodes.
static RAW: YakoglBackend = backend(gles_attribf_bit(GLES_ATTRIBF_RAW));
/// No raw words: the GL core converts such an array and the draw runs the
/// program's own shader, the reference here.
static CONVERT: YakoglBackend = backend(0);

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: all tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &RAW;
            yakogl::shaderc::g_shaderc = &SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    DRAWS.lock().unwrap().clear();
    g
}

/* ---- programs and arrays --------------------------------------------------- */

const FS_100: &str = "precision mediump float; varying vec4 v; void main() { gl_FragColor = v; }";

fn shader(kind: GLenum, text: &str) -> GLuint {
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(kind);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

/// A linked program in use. `bound`: its attributes at locations 0, 3, 5, 9
/// in the order `pos`, `b`, `c`, `o` (the link's map); else where the link
/// puts them.
fn program(vs: &str, fs: &str, bound: bool) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        if bound {
            for (n, l) in [(c"pos", 0), (c"b", 3), (c"c", 5), (c"o", 9)] {
                glBindAttribLocation(p, l, n.as_ptr());
            }
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{vs} did not link");
        glUseProgram(p);
        p
    }
}

/// How the array of `b` is declared.
#[derive(Clone, Copy, Debug)]
struct Array {
    ty: GLenum,
    size: GLint,
    normalized: bool,
    /// glVertexAttribIPointer
    integer: bool,
}

const FLOAT4: Array = Array { ty: GL_FLOAT, size: 4, normalized: false, integer: false };

/// Set attribute `name` of `p`, if the program has it, to an array of `f`.
fn array(p: GLuint, name: &str, f: Array, bytes: &[u8]) {
    let n = CString::new(name).unwrap();
    // SAFETY: plain GL calls; the data outlives glBufferData.
    unsafe {
        let loc = glGetAttribLocation(p, n.as_ptr());
        if loc < 0 {
            return;
        }
        let mut buf = 0;
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_ARRAY_BUFFER, buf);
        glBufferData(GL_ARRAY_BUFFER, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
        if f.integer {
            glVertexAttribIPointer(loc as GLuint, f.size, f.ty, 0, core::ptr::null());
        } else {
            let norm = f.normalized as GLboolean;
            glVertexAttribPointer(loc as GLuint, f.size, f.ty, norm, 0, core::ptr::null());
        }
        glEnableVertexAttribArray(loc as GLuint);
    }
}

/// `VERTS` float vec4s, no two components alike.
fn floats(seed: f32) -> Vec<u8> {
    (0..VERTS * 4).flat_map(|i| (seed + i as f32 * 0.0625).to_le_bytes()).collect()
}

/// Bytes for `VERTS` elements of any format: no field is an extreme of its
/// type, no half is an infinity or a NaN.
fn pattern(f: Array) -> Vec<u8> {
    if f.ty == GL_FLOAT {
        return floats(0.375);
    }
    const P: [u8; 7] = [0x10, 0x23, 0x35, 0x41, 0x2C, 0x3A, 0x19];
    (0..VERTS * 16).map(|i| P[i % P.len()]).collect()
}

/// Draw on `b`: what reached the back end. Its shader is a variant slot's or
/// the program's, live until the program has drawn two more array layouts.
fn draw(b: &'static YakoglBackend) -> Drawn {
    // SAFETY: the tests are serialised by `context`; plain GL calls.
    unsafe {
        yakogl::backend::g_backend = b;
        glDrawArrays(GL_POINTS, 0, VERTS as GLsizei);
        assert_eq!(glGetError(), GL_NO_ERROR);
        yakogl::backend::g_backend = &RAW;
    }
    let mut all = DRAWS.lock().unwrap();
    assert_eq!(all.len(), 1, "one draw reached the back end");
    let d = all.pop().unwrap();
    assert!(uni_key_of(&d.vs).is_none(), "no uniform-value variant here");
    d
}

/* ---- the property ---------------------------------------------------------- */

/// Each attribute row of `sh`: name, location, components, register.
fn rows(sh: &ShcShader) -> Vec<(String, u8, u8, u8)> {
    let name = |n: &[c_char]| n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    sh.attribs[..sh.num_attribs as usize].iter().map(|a| (name(&a.name), a.location, a.components, a.vi_reg)).collect()
}

/// `variant` reads each attribute, and the vertex and instance ids, from the
/// registers of `program`'s table.
fn same_registers(what: &str, variant: &ShcShader, program: &ShcShader) {
    assert_eq!(rows(variant), rows(program), "{what}: the attribute registers");
    let ids = |s: &ShcShader| (s.vs_vertex_id_reg1, s.vs_instance_id_reg1);
    assert_eq!(ids(variant), ids(program), "{what}: the id registers");
}

/// The varying `v` of `sh` at vertex `n` on the byte model, each attribute
/// where the draw's fetch puts it.
fn v_of(sh: &ShcShader, attribs: &[Fetched], n: usize) -> [f32; 4] {
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    inp.shared[0..4].copy_from_slice(&usc_exec::tex_state(0x5eed_0010));
    for a in attribs {
        let at = a.vi_reg as usize;
        inp.vtxin[at..at + a.words[n].len()].copy_from_slice(&a.words[n]);
    }
    if sh.vs_vertex_id_reg1 != 0 {
        inp.vtxin[sh.vs_vertex_id_reg1 as usize - 1] = n as u32;
    }
    let image: Vec<u8> = sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
    let out = usc_exec::run_binary(&image, &inp, true).expect("the model runs it");
    let at = u32::from(sh.varyings[..sh.num_varyings as usize].first().expect("v is written").vtxout_off);
    core::array::from_fn(|c| f32::from_bits(*out.get(&(at + c as u32)).expect("every component of v")))
}

/// `v` at every vertex.
fn all_v(sh: &ShcShader, attribs: &[Fetched]) -> Vec<[f32; 4]> {
    (0..VERTS).map(|n| v_of(sh, attribs, n)).collect()
}

/// Equal but for the rounding of a normalized component (a reciprocal in
/// the shader, a division on the CPU).
fn close(got: &[[f32; 4]], want: &[[f32; 4]]) -> bool {
    got.iter().flatten().zip(want.iter().flatten()).all(|(g, w)| (g - w).abs() <= 1e-6 * w.abs().max(1.0))
}

fn delete(p: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        for i in 0..16 {
            glDisableVertexAttribArray(i);
        }
        glUseProgram(0);
        glDeleteProgram(p);
    }
}

/* ---- vertex-input variants ------------------------------------------------- */

/// The non-float4 formats `b` may have: every type and size the context
/// takes, normalized or not.
fn formats() -> Vec<Array> {
    let mut types = vec![GL_BYTE, GL_UNSIGNED_BYTE, GL_SHORT, GL_UNSIGNED_SHORT, GL_FIXED, GL_FLOAT];
    if !yakogl::REPORT_ES2 {
        types.extend([GL_HALF_FLOAT, GL_INT, GL_UNSIGNED_INT]);
    }
    let mut out = Vec::new();
    for ty in types {
        let real = matches!(ty, GL_FIXED | GL_FLOAT | GL_HALF_FLOAT);
        for size in 1..=4 {
            for normalized in [false, true] {
                if !(real && normalized || ty == GL_FLOAT && size == 4) {
                    out.push(Array { ty, size, normalized, integer: false });
                }
            }
        }
    }
    if !yakogl::REPORT_ES2 {
        for ty in [GL_INT_2_10_10_10_REV, GL_UNSIGNED_INT_2_10_10_10_REV] {
            out.extend([false, true].map(|normalized| Array { ty, size: 4, normalized, integer: false }));
        }
    }
    out
}

/// Draw `vs` with `b` in each of `formats`, keyed and converted.
fn check_inputs(vs: &str, fs: &str, formats: &[Array]) {
    for bound in [false, true] {
        let p = program(vs, fs, bound);
        array(p, "pos", FLOAT4, &floats(1.0));
        array(p, "c", FLOAT4, &floats(20.0));
        array(p, "o", FLOAT4, &floats(40.0));
        for f in formats {
            let what = format!("{vs}\nbound {bound}, b {f:?}");
            array(p, "b", *f, &pattern(*f));
            let base = draw(&CONVERT);
            assert!(vtx_key_of(&base.vs).is_none(), "{what}: the program's own shader");
            let want = all_v(&base.vs, &base.attribs);
            let keyed = draw(&RAW);
            assert!(!vtx_key_of(&keyed.vs).is_none(), "{what}: a vertex-input variant");
            same_registers(&what, &keyed.vs, &base.vs);
            let regs = |d: &Drawn| d.attribs.iter().map(|a| a.vi_reg).collect::<Vec<_>>();
            assert_eq!(regs(&keyed), regs(&base), "{what}: the fetch");
            let got = all_v(&keyed.vs, &keyed.attribs);
            assert!(close(&got, &want), "{what}: v {got:?}, the program's shader gives {want:?}");
        }
        delete(p);
    }
}

/// `b` lies between `pos` and the attributes after it, and is read only
/// through components a narrow array does not supply: the decode makes them
/// the constants 0 and 1, so nothing of `b` itself is used.
#[test]
fn a_vertex_input_variant_keeps_an_attribute_whose_reads_became_constants() {
    let _g = context();
    for read in ["b.w", "b.z", "b.y * 0.5 + b.w"] {
        let vs = format!(
            "attribute vec4 pos; attribute vec4 b; attribute vec4 o; varying vec4 v; \
             void main() {{ gl_Position = pos; v = o + vec4({read}); }}"
        );
        check_inputs(&vs, FS_100, &formats());
    }
}

/// `c` is read only under a branch on `b.w`, which is the constant 1 for a
/// narrow array: `c` keeps its registers whether or not a pass sees that.
#[test]
fn a_vertex_input_variant_keeps_an_attribute_only_a_constant_branch_reads() {
    let _g = context();
    for cond in ["b.w != 1.0", "b.w == 1.0"] {
        let vs = format!(
            "attribute vec4 pos; attribute vec4 b; attribute vec4 c; attribute vec4 o; varying vec4 v; \
             void main() {{ gl_Position = pos; v = o; if ({cond}) v += c; }}"
        );
        check_inputs(&vs, FS_100, &formats());
    }
}

/// An integer input, whose branch is integer work the folding would take,
/// and `gl_VertexID`, whose register follows the attributes'.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_vertex_input_variant_keeps_integer_inputs_and_the_vertex_id() {
    let _g = context();
    let fs = "#version 300 es\nprecision mediump float; in vec4 v; out vec4 f; void main() { f = v; }";
    for (ty, types) in
        [("ivec4", [GL_BYTE, GL_SHORT, GL_INT]), ("uvec4", [GL_UNSIGNED_BYTE, GL_UNSIGNED_SHORT, GL_UNSIGNED_INT])]
    {
        let vs = format!(
            "#version 300 es\nin vec4 pos; in {ty} b; in vec4 c; in vec4 o; out vec4 v; \
             void main() {{ gl_Position = pos; v = o + vec4(gl_VertexID); if (int(b.w) != 1) v += c; }}"
        );
        /* four 32-bit integers are fetched as they lie, with no key */
        let formats: Vec<Array> = types
            .iter()
            .flat_map(|&ty| (1..=4).map(move |size| Array { ty, size, normalized: false, integer: true }))
            .filter(|f| f.size < 4 || !matches!(f.ty, GL_INT | GL_UNSIGNED_INT))
            .collect();
        check_inputs(&vs, fs, &formats);
    }
}

/* ---- sampler-state variants ------------------------------------------------ */

/// A complete 8x8 RGBA texture with its four levels, bound.
fn texture() {
    // SAFETY: plain GL calls; each level's data outlives its glTexImage2D.
    unsafe {
        let mut t = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let px = [0x40u8; 8 * 8 * 4];
        for l in 0..4 {
            let s = 8 >> l;
            let data = px.as_ptr() as *const c_void;
            glTexImage2D(GL_TEXTURE_2D, l, GL_RGBA as GLint, s, s, 0, GL_RGBA, GL_UNSIGNED_BYTE, data);
        }
    }
}

fn filters(min: GLenum, mag: GLenum) {
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, mag as GLint);
    }
}

/// Explicit levels: only from the attribute `b`; a literal the remap
/// replaces; a constant the folding has to find, whose compare and select
/// the remap adds before it; and a branch on `b` around the look-up.
const LEVELS: [&str; 5] = [
    "v = o + texture2DLod(s, c.xy, b.x);",
    "v = o + b + texture2DLod(s, c.xy, 0.25);",
    "float l = 0.25; v = o + b + texture2DLod(s, c.xy, l);",
    "float l = 0.25; if (b.y > 100.0) l = b.x; v = o + texture2DLod(s, c.xy, l);",
    "v = o; if (b.y < 100.0) v += texture2DLod(s, c.xy, min(b.x, 0.5));",
];

/// The level of every look-up is at most 0.5, where the variant magnifies
/// (level -1) and the program's shader reads the base level: one texel of
/// the model either way, so the two agree exactly while the levels show
/// which program ran.
#[test]
fn a_sampler_state_variant_keeps_the_attribute_registers() {
    let _g = context();
    texture();
    let key = LodKey { mag_switch: 1, ..LodKey::NONE };
    for body in LEVELS {
        for bound in [false, true] {
            let vs = format!(
                "attribute vec4 pos; attribute vec4 b; attribute vec4 c; attribute vec4 o; \
                 uniform sampler2D s; varying vec4 v; void main() {{ gl_Position = pos; {body} }}"
            );
            let what = format!("{vs}\nbound {bound}");
            let p = program(&vs, FS_100, bound);
            /* b.x, the level: 0.125 .. 0.375 */
            let level: Vec<u8> = (0..VERTS * 4).flat_map(|i| (0.125 + i as f32 * 0.03125).to_le_bytes()).collect();
            array(p, "pos", FLOAT4, &floats(1.0));
            array(p, "b", FLOAT4, &level);
            array(p, "c", FLOAT4, &floats(0.03));
            array(p, "o", FLOAT4, &floats(40.0));

            filters(GL_NEAREST, GL_NEAREST);
            let base = draw(&RAW);
            let _ = usc_exec::take_levels();
            let want = all_v(&base.vs, &base.attribs);
            let levels = usc_exec::take_levels();
            assert!(levels.iter().all(|&l| f32::from_bits(l) > 0.0), "{what}: the shader's own levels");
            let check = |how: &str, vs: &ShcShader, attribs: &[Fetched]| {
                let what = format!("{what}, {how}");
                same_registers(&what, vs, &base.vs);
                let got = all_v(vs, attribs);
                assert_eq!(usc_exec::take_levels(), vec![(-1.0f32).to_bits(); VERTS], "{what}: the remapped level");
                assert_eq!(got, want, "{what}: v");
            };

            /* the filters that put GL's switch at 0.5 */
            filters(GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR);
            let drawn = draw(&RAW);
            if yakogl::REPORT_ES2 {
                check("drawn", &drawn.vs, &drawn.attribs);
            } else {
                assert_eq!(drawn.vs.usc, base.vs.usc, "{what}: no vertex sampler key in an ES 3.0 build");
            }

            /* the entries the GL core calls: the sampler key alone, and with
             * a vertex-input key, `o` from an array of one short */
            let mut log = [0 as c_char; 192];
            let mut out = ShcShader::ZERO;
            // SAFETY: a live shader, a real output, a log of the size said.
            let rc = unsafe {
                let f = SHC_ONLINE.sampler_variant.unwrap();
                f(&base.vs, key.bits(), key.compare_func, &mut out, log.as_mut_ptr(), log.len())
            };
            assert_eq!(rc, 0, "{what}: the sampler-state variant");
            check("sampler_variant", &out, &base.attribs);
            release_shader(&out);

            let at = |n: &str| rows(&base.vs).into_iter().find(|r| r.0 == n).expect("an active attribute");
            let mut vtx = VtxKey::NONE;
            vtx.set(at("o").1, VtxFormat::new(VTX_SHORT, 1, false, false));
            let [lo, hi] = vtx.words();
            let mut out = ShcShader::ZERO;
            // SAFETY: as above.
            let rc = unsafe {
                let f = SHC_ONLINE.vertex_variant.unwrap();
                f(&base.vs, key.bits(), key.compare_func, lo, hi, &mut out, log.as_mut_ptr(), log.len())
            };
            assert_eq!(rc, 0, "{what}: the variant of both keys");
            same_registers(&format!("{what}, both keys"), &out, &base.vs);
            release_shader(&out);
            delete(p);
        }
    }
}
