// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3 shaders.texture_functions.texturesize on the cube and 2D-array
//! samplers, as dEQP's `TextureSizeCase` (es3fShaderTextureFunctionTests.cpp)
//! makes them, through the GL core on a stand-in with the PowerVR's shape:
//! glTexStorage2D (cube) or glTexStorage3D (array) of `lod + lodBase + 1`
//! levels, nothing uploaded, NEAREST, GL_TEXTURE_BASE_LEVEL `lodBase`, the
//! case's own format (RGBA8, RGBA16F, RGBA8I, RGBA8UI, DEPTH_COMPONENT16
//! with the compare mode on), one draw per row of dEQP's table. The bind
//! the draw hands the back end is turned into descriptor words by
//! `pvr::backend::texture_descriptor`, and the compiled `textureSize(s,
//! lod)` program of each sampler kind runs over them in the byte model
//! (tests/usc_exec) in the vertex and the fragment stage: the answer is the
//! table's expected size (GLSL ES 3.00 8.8 with ES 3.0.6 3.8.13's base
//! level: level `lodBase + lod`'s width and height, an array's layer count
//! unshifted).
//!
//! The AM62P's cube and 2D-array texturesize cases (family
//! gl-texsize-array-cube, Issue #313) failed with "Got unexpected texture
//! size" in a build (637c0dd5) without 962db06b (the one-level native cube
//! and 2D-array copies hold GL_TEXTURE_BASE_LEVEL's image) and abfff918 (a
//! NPOT 2D array keeps its whole chain, so that copy can be level 1 of the
//! 100x31x18 array rather than level 0). On 637c0dd5 these tests fail on
//! every "lod base" row; on 962db06b the cube passes and the NPOT array
//! row still fails; from abfff918 on, both pass. tests/es3_pvr_texsize.rs
//! pins 962db06b for power-of-two textures whose every level is filled;
//! this test pins dEQP's own textures, never filled, over its whole table,
//! with the native cube and array copies on (the PowerVR's default and the
//! board's variant native-3d-array).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_texsize_array_cube
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]
use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::powervr::chain::{compile_fragment, compile_vertex};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{compiler_constants, SHC_UNIFORM_NO_BLOCK};

mod usc_exec;

/* ---- the stand-in back end: it keeps the first texture bind of the last draw */

struct Seen(Option<GlesTextureBind>);
// SAFETY: the bind's `cpu` pointer is only carried, never dereferenced
// through SEEN; the tests are serialised by SERIAL.
unsafe impl Send for Seen {}
static SEEN: Mutex<Seen> = Mutex::new(Seen(None));

unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a live job.
    let d = unsafe { &*d };
    assert!(d.num_textures >= 1, "the program reads one texture");
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(d.textures[0]);
    0
}

/* Every field not named here is zero, as in pvr::backend's own table for
 * the layout fields, so a field another change adds needs no edit here
 * (CLAUDE.md, "Two green pull requests, red main"). */
static BACKEND: YakoglBackend = {
    // SAFETY: YakoglBackend is a pointer, Options of fn pointers, bools and
    // integers, for which all-zero is a valid value.
    let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
    b.name = c"es3-texsize-array-cube".as_ptr() as *const c_char;
    b.init = Some(b_init);
    b.draw = Some(b_draw);
    b.flush = Some(b_ok);
    b.finish = Some(b_ok);
    b.heap_base = Some(b_heap_base);
    b.max_instance_divisor = 1;
    b
};

/// GPU memory is host memory: a copy's `base_gpu` is its address.
unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice());
    let cpu = mem.as_mut_ptr() as *mut c_void;
    // SAFETY: `out` is the core's.
    unsafe { *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu } };
    0
}
unsafe extern "C" fn o_gpu_free(_m: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn o_cache(_cpu: *mut c_void, _n: usize) {}

static OSAL: OsalOps = {
    // SAFETY: OsalOps is Options of fn pointers, for which all-zero is None.
    let mut o: OsalOps = unsafe { core::mem::zeroed() };
    o.gpu_alloc = Some(o_gpu_alloc);
    o.gpu_free = Some(o_gpu_free);
    o.cache_flush = Some(o_cache);
    o.cache_invd = Some(o_cache);
    o
};

/// One case at a time: the GL context, the compiler's arena and its
/// switches are process-wide.
static SERIAL: Mutex<()> = Mutex::new(());

/// `case` on a fresh GL context over the stand-in, the PowerVR's native
/// cube and array copies `native` (on is the PowerVR's default), the
/// switches back at their defaults afterwards, panic or not.
fn on_powervr<T>(native: bool, case: impl FnOnce() -> T) -> T {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    struct Defaults;
    impl Drop for Defaults {
        fn drop(&mut self) {
            yakogl::shaderc::pvr_set_native_cube(yakogl::shaderc::PVR_NATIVE_CUBE_DEFAULT);
            yakogl::shaderc::pvr_set_native_array(yakogl::shaderc::PVR_NATIVE_ARRAY_DEFAULT);
        }
    }
    let _d = Defaults;
    yakogl::shaderc::pvr_set_native_cube(i32::from(native));
    yakogl::shaderc::pvr_set_native_array(i32::from(native));
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &BACKEND;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    match r {
        Ok(v) => v,
        Err(e) => std::panic::resume_unwind(e),
    }
}

/* ---- GL plumbing ------------------------------------------------------------ */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

/// dEQP's one triangle over the viewport.
static TRIANGLE: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 4.0, -1.0, 0.0, 1.0, -1.0, 4.0, 0.0, 1.0];

/// The shader of one case: `s` of `kind`, the size at the uniform level
/// `il`. A vertex shader writes the lanes to `v` as they are (read back as
/// float bits); a fragment shader writes one lane `c` as its low and high
/// byte, exact through an RGBA8 pixel.
fn source(stage: Stage, kind: &str, lanes: usize, c: char) -> String {
    let head = "#version 300 es\nprecision highp float;\nprecision highp int;\n";
    let decl = format!("uniform highp {kind} s;\nuniform int il;\n");
    match stage {
        Stage::Vertex => {
            let (ivec, pad) = if lanes == 3 { ("ivec3", "vec3(t), 0.0") } else { ("ivec2", "vec2(t), 0.0, 0.0") };
            format!(
                "{head}{decl}in vec4 a;\nout vec4 v;\nvoid main() {{ gl_Position = a; {ivec} t = textureSize(s, il); v = vec4({pad}); }}\n"
            )
        }
        _ => format!(
            "{head}{decl}out vec4 o;\nvoid main() {{ int q = textureSize(s, il).{c}; int hi = q / 256; \
             o = vec4(float(q - hi * 256), float(hi), 0.0, 1.0) / 255.0; }}\n"
        ),
    }
}

/// A program in use whose fragment shader reads `textureSize` of `kind`
/// (the program the draw binds the texture for), sampler unit 0.
fn program(kind: &str, lanes: usize) {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n"));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &source(Stage::Fragment, kind, lanes, 'x')));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRIANGLE.as_ptr() as *const c_void);
    }
    no_error("the program");
}

/// One row's texture as `TextureSizeCase::testTextureSize` makes it, then
/// one draw: the bind the back end got, as descriptor words (read inside
/// the context: a copy's view is the context's).
fn row_descriptor(target: GLenum, ifmt: GLenum, shadow: bool, [w, h, n]: [u32; 3], levels: u32, base: u32) -> Vec<u32> {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls on one name; nothing is uploaded.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, base as GLint);
        if shadow {
            glTexParameteri(target, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
            glTexParameteri(target, GL_TEXTURE_COMPARE_FUNC, GL_LESS as GLint);
        }
        if target == GL_TEXTURE_CUBE_MAP {
            glTexStorage2D(target, levels as GLsizei, ifmt, w as GLsizei, h as GLsizei);
        } else {
            glTexStorage3D(target, levels as GLsizei, ifmt, w as GLsizei, h as GLsizei, n as GLsizei);
        }
    }
    no_error("the texture");
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).0 = None;
    // SAFETY: plain GL calls; the program and attribute are set up.
    unsafe {
        glViewport(0, 0, 1, 1);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    no_error("the draw");
    let bind = SEEN.lock().unwrap_or_else(|e| e.into_inner()).0.take().expect("drawn with a texture");
    let desc = yakogl::pvr::backend::texture_descriptor(&bind).to_vec();
    // SAFETY: a plain GL call on the name made above.
    unsafe { glDeleteTextures(1, &name) };
    desc
}

/* ---- textureSize in the byte model ------------------------------------------ */

/// One program through the chain and the byte model over descriptor
/// `desc` of the one sampler `s` at level `lod`, the layer count `layers`
/// in the hidden uniform when the program has one: the output dwords (a
/// fragment program's pixel at 0, a vertex program's outputs by dword).
fn run(stage: Stage, src: &str, desc: &[u32], lod: u32, layers: u32) -> BTreeMap<u32, u32> {
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, stage, text).unwrap_or_else(|e| panic!("front end: {}\n{src}", e.msg));
        let rec = if stage == Stage::Fragment {
            compile_fragment(&l.module, &l.reflection, a)
        } else {
            compile_vertex(&l.module, &l.reflection, a)
        }
        .unwrap_or_else(|e| panic!("refused: {e:?}\n{src}"));
        // SAFETY: the record's code and uniform rows live in `keep`.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        /* the shared file as the driver fills it: the sampler's descriptor,
         * then the uniform block by name */
        inp.shared[..desc.len()].copy_from_slice(desc);
        let base = desc.len();
        for u in rows.iter().filter(|u| u.dword_off != SHC_UNIFORM_NO_BLOCK) {
            let name: String = u.name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
            let value = match name.as_str() {
                "il" => lod,
                "pvr_layers_s" => (layers as f32).to_bits(),
                _ => 0,
            };
            for k in 0..u.dwords as usize {
                inp.shared[base + u.dword_off as usize + k] = value;
            }
        }
        /* and the numbers the code reads behind the block, as a draw appends them */
        let end = base + rec.uniform_dwords as usize;
        let consts = compiler_constants(&rec);
        inp.shared[end..end + consts.len()].copy_from_slice(consts);
        usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("the byte model: {e}\n{src}"))
    })
    .unwrap()
}

/// `textureSize(s, lod)` of `kind` over `desc` in `stage`: its lanes.
fn size_of(stage: Stage, kind: &str, lanes: usize, desc: &[u32], lod: u32, layers: u32) -> Vec<u32> {
    match stage {
        Stage::Vertex => {
            let out = run(stage, &source(stage, kind, lanes, 'x'), desc, lod, layers);
            /* gl_Position is outputs 0..3; v follows */
            (4..4 + lanes as u32).map(|k| f32::from_bits(*out.get(&k).expect("an output")) as u32).collect()
        }
        _ => "xyz"
            .chars()
            .take(lanes)
            .map(|c| {
                let px = *run(stage, &source(stage, kind, lanes, c), desc, lod, layers).get(&0).expect("a pixel");
                (px & 0xff) + ((px >> 8) & 0xff) * 256
            })
            .collect(),
    }
}

/* ---- dEQP's cases ------------------------------------------------------------- */

/// `TextureSizeCase::iterate`'s table: (size, lod, lodBase, expected size).
const TABLE: [([u32; 3], u32, u32, [u32; 3]); 36] = [
    ([1, 2, 1], 1, 0, [1, 1, 1]),
    ([1, 2, 1], 0, 0, [1, 2, 1]),
    ([1, 3, 2], 0, 0, [1, 3, 2]),
    ([1, 3, 2], 1, 0, [1, 1, 1]),
    ([100, 31, 18], 0, 0, [100, 31, 18]),
    ([100, 31, 18], 1, 0, [50, 15, 9]),
    ([100, 31, 18], 2, 0, [25, 7, 4]),
    ([100, 31, 18], 3, 0, [12, 3, 2]),
    ([100, 31, 18], 4, 0, [6, 1, 1]),
    ([100, 31, 18], 5, 0, [3, 1, 1]),
    ([100, 31, 18], 6, 0, [1, 1, 1]),
    ([100, 128, 32], 0, 0, [100, 128, 32]),
    ([100, 128, 32], 1, 0, [50, 64, 16]),
    ([100, 128, 32], 2, 0, [25, 32, 8]),
    ([100, 128, 32], 3, 0, [12, 16, 4]),
    ([100, 128, 32], 4, 0, [6, 8, 2]),
    ([100, 128, 32], 5, 0, [3, 4, 1]),
    ([100, 128, 32], 6, 0, [1, 2, 1]),
    ([100, 128, 32], 7, 0, [1, 1, 1]),
    ([128, 64, 32], 0, 0, [128, 64, 32]),
    ([128, 64, 32], 1, 0, [64, 32, 16]),
    ([128, 64, 32], 2, 0, [32, 16, 8]),
    ([128, 64, 32], 3, 0, [16, 8, 4]),
    ([128, 64, 32], 4, 0, [8, 4, 2]),
    ([128, 64, 32], 5, 0, [4, 2, 1]),
    ([128, 64, 32], 6, 0, [2, 1, 1]),
    ([128, 64, 32], 7, 0, [1, 1, 1]),
    ([1, 1, 1], 0, 0, [1, 1, 1]),
    ([64, 64, 64], 0, 0, [64, 64, 64]),
    ([64, 64, 64], 1, 0, [32, 32, 32]),
    ([64, 64, 64], 2, 0, [16, 16, 16]),
    ([64, 64, 64], 3, 0, [8, 8, 8]),
    ([64, 64, 64], 4, 0, [4, 4, 4]),
    ([100, 31, 18], 3, 1, [6, 1, 1]),
    ([128, 64, 32], 3, 1, [8, 4, 2]),
    ([64, 64, 64], 1, 1, [16, 16, 16]),
];

/// A case of the texturesize group: the dEQP name stem, the sampler kind,
/// the texture's internal format, and whether the compare mode is on.
type Case = (&'static str, &'static str, GLenum, bool);

const CUBE: [Case; 5] = [
    ("samplercube_fixed", "samplerCube", GL_RGBA8, false),
    ("samplercube_float", "samplerCube", GL_RGBA16F, false),
    ("isamplercube", "isamplerCube", GL_RGBA8I, false),
    ("usamplercube", "usamplerCube", GL_RGBA8UI, false),
    ("samplercubeshadow", "samplerCubeShadow", GL_DEPTH_COMPONENT16, true),
];

const ARRAY: [Case; 5] = [
    ("sampler2darray_fixed", "sampler2DArray", GL_RGBA8, false),
    ("sampler2darray_float", "sampler2DArray", GL_RGBA16F, false),
    ("isampler2darray", "isampler2DArray", GL_RGBA8I, false),
    ("usampler2darray", "usampler2DArray", GL_RGBA8UI, false),
    ("sampler2darrayshadow", "sampler2DArrayShadow", GL_DEPTH_COMPONENT16, true),
];

/// Every row of the table dEQP runs for `case` on `target` (a cube skips
/// the non-square sizes, an array the rows whose level is past the
/// chain, as `testTextureSize` does), the native copies `native`: the
/// draw's descriptor, then `textureSize` in both stages against the
/// expected size. Returns the mismatches, so a failure names every row.
fn check_case(target: GLenum, (stem, kind, ifmt, shadow): Case, native: bool) -> Vec<String> {
    let cube = target == GL_TEXTURE_CUBE_MAP;
    let lanes = if cube { 2 } else { 3 };
    let rows: Vec<_> = TABLE
        .iter()
        .filter(
            |(sz, lod, base, _)| {
                if cube {
                    sz[0] == sz[1]
                } else {
                    (sz[0] >> (lod + base)) != 0 || (sz[1] >> (lod + base)) != 0
                }
            },
        )
        .collect();
    on_powervr(native, || {
        program(kind, lanes);
        let mut bad = Vec::new();
        for &&(sz, lod, base, want) in &rows {
            let size = if cube { [sz[0], sz[1], 6] } else { sz };
            let desc = row_descriptor(target, ifmt, shadow, size, lod + base + 1, base);
            /* an array's third lane is its layer count (dEQP's expectedSize.z is the 3D rows') */
            let want: Vec<u32> = if cube { want[..2].to_vec() } else { vec![want[0], want[1], sz[2]] };
            for stage in [Stage::Vertex, Stage::Fragment] {
                let got = size_of(stage, kind, lanes, &desc, lod, sz[2]);
                if got != want {
                    bad.push(format!(
                        "{stem} {stage:?} native {native}: {}x{}x{} lod {lod} base {base}: got {got:?}, want {want:?}",
                        sz[0], sz[1], sz[2]
                    ));
                }
            }
        }
        bad
    })
}

fn check_all(target: GLenum, cases: &[Case], native: bool) {
    let bad: Vec<String> = cases.iter().flat_map(|c| check_case(target, *c, native)).collect();
    assert!(bad.is_empty(), "{} rows give the wrong size:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn deqps_cube_rows_native() {
    check_all(GL_TEXTURE_CUBE_MAP, &CUBE, true);
}

#[test]
fn deqps_array_rows_native() {
    check_all(GL_TEXTURE_2D_ARRAY, &ARRAY, true);
}
