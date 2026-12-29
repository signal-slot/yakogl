// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): `textureSize(s, lod)` at a non-literal level counts
//! the level from GL_TEXTURE_BASE_LEVEL.
//!
//! dEQP-GLES3 `functional.shaders.texture_functions.texturesize.*`
//! (es3fShaderTextureFunctionTests.cpp, `TextureSizeCase`) sets
//! GL_TEXTURE_BASE_LEVEL to `lodBase` and expects
//! `max(size >> (lod + lodBase), 1)` (a 2D array's layers unshifted). On the
//! Armadillo-X2 every texturesize case failed with "Got unexpected texture
//! size" (rule tools/cts/x2-gles3-families/gc-texfunc-texturesize-level.txt,
//! slice 2026-12-23-x2-gles3-a6ce30fe-...). The compiled code was right
//! (tests/es3_texsize_gc.rs: `max(reg >> lod, 1)`); the register it reads,
//! filled by `const_value` (src/vivante/shader.rs), held level 0's size
//! whatever the base level. It now holds the base level's, as Mesa's
//! etnaviv_uniforms.c does (`u_minify(width0, first_level)`).
//!
//! Each test draws through the GL API and the Vivante back end on a stand-in
//! OSAL that keeps every submitted stream (as tests/es3_lod_range_gc.rs), with
//! GL_TEXTURE_BASE_LEVEL 1 and `u_lod` 1 and 2, then:
//!
//! - reads the fragment stage's constant file out of the kick's stream and
//!   pins the three size registers (`SHC_VIV_CONST_TEXTURE_WIDTH` /
//!   `_HEIGHT` / `_DEPTH`) at the base level's size;
//! - runs the same fragment shader, compiled by the online compiler, in the
//!   GC7000 interpreter of tests/common on that constant file, and pins the
//!   size the shader computes: dEQP's expected value.
//!
//! HOST-ONLY: what the driver writes and what the shader computes from it;
//! the board run on the X2 is what retires the rule.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texturesize_level_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::{
    ShcShader, SHC_STAGE_FRAGMENT, SHC_VIV_CONST_TEXTURE_DEPTH, SHC_VIV_CONST_TEXTURE_HEIGHT,
    SHC_VIV_CONST_TEXTURE_WIDTH,
};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_copy_reuse.rs) ---------------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end, `g_backend` and the
/// online compiler's store (one static: a compile frees the previous
/// compile's extents) are process-global. Taken once per test, around the
/// separate compile and the GL draws both.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
}

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context. The caller holds [`SERIAL`].
fn on_gc7000(case: impl FnOnce()) {
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing -------------------------------------------------------- */

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

/// dEQP's fragment case: the level a uniform; the size written out as a
/// colour, unscaled, so the interpreter's output is the size itself.
fn frag(sampler: &str, ty: &str, pad: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out highp vec4 o_color;\nuniform highp {sampler} u_sampler;\n\
         uniform highp int u_lod;\nvoid main()\n{{\n    {ty} s = textureSize(u_sampler, u_lod);\n    \
         o_color = vec4(vec4(s, {pad}));\n}}\n"
    )
}

/* ---- the shader, compiled as glCompileShader does ------------------------ */

struct Compiled {
    code: Vec<Instr>,
    /// the fragment stage's constant-file contents, one per dword
    contents: Vec<u8>,
    out_reg: u8,
}

fn compile(src: &str) -> Compiled {
    forget_compiled();
    let text = CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(SHC_STAGE_FRAGMENT, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    let log: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "{src}: {log}");
    // SAFETY: the record's code, `usc_dw` dwords, alive until the next compile.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    let code = words.chunks(4).map(|c| decode_instr(&c.try_into().unwrap()).expect("decodes")).collect();
    Compiled { code, contents: sh.viv.const_contents().to_vec(), out_reg: sh.viv.ps_color_out_reg }
}

/* ---- one shape ---------------------------------------------------------- */

#[derive(Clone, Copy)]
struct Shape {
    name: &'static str,
    target: GLenum,
    sampler: &'static str,
    ty: &'static str,
    pad: &'static str,
    /// width, height, depth (layers of an array, slices of a volume) of level 0
    size: [i32; 3],
}

const BASE_LEVEL: GLint = 1;

/// The texture of `s` with its whole chain (immutable storage), on unit 0,
/// GL_TEXTURE_BASE_LEVEL [`BASE_LEVEL`], and one quad drawn per level in
/// `lods`: per draw, the fragment stage's constant file as the kick wrote it.
fn draw(s: Shape, fs: &str, lods: &[GLint]) -> Vec<Vec<u32>> {
    let mut files = Vec::new();
    on_gc7000(|| {
        let [w, h, d] = s.size;
        let levels = 32 - (w.max(h).max(if s.target == GL_TEXTURE_3D { d } else { 1 }) as u32).leading_zeros();
        // SAFETY: plain GL calls; QUAD is alive across them.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
            glBindAttribLocation(p, 0, c"a_position".as_ptr());
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "{}: link failed", s.name);

            let mut t: GLuint = 0;
            glGenTextures(1, &mut t);
            glBindTexture(s.target, t);
            if s.target == GL_TEXTURE_3D || s.target == GL_TEXTURE_2D_ARRAY {
                glTexStorage3D(s.target, levels as GLsizei, GL_RGBA8, w, h, d);
            } else {
                glTexStorage2D(s.target, levels as GLsizei, GL_RGBA8, w, h);
            }
            no_error("storage");
            glTexParameteri(s.target, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
            glTexParameteri(s.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexParameteri(s.target, GL_TEXTURE_BASE_LEVEL, BASE_LEVEL);
            no_error("sampler state");
            glViewport(0, 0, 64, 64);
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"u_sampler".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            for &lod in lods {
                glUniform1i(glGetUniformLocation(p, c"u_lod".as_ptr()), lod);
                let kicks0 = with_platform(|p| p.kicks.len());
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                no_error("draw");
                glFinish();
                let stream = with_platform(|p| (p.kicks.len() > kicks0).then(|| p.kicks.last().cloned().unwrap()));
                let stream =
                    writes(&stream.unwrap_or_else(|| panic!("{} lod {lod}: the draw produced a kick", s.name)));
                let last = |reg: u32| stream.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v);
                let vs_vec4 = last(GC_PS_UNIFORM_BASE).expect("the kick writes PS_UNIFORM_BASE");
                let base = GC_SH_HALTI5_UNIFORMS_PS + vs_vec4 * 16;
                /* the fragment stage's file: every dword the kick wrote from
                 * its base on, up to the first it did not */
                let mut file = Vec::new();
                while let Some(v) = last(base + 4 * file.len() as u32) {
                    file.push(v);
                }
                files.push(file);
            }
        }
    });
    files
}

/// What dEQP expects of `textureSize(u_sampler, lod)` with the base level
/// [`BASE_LEVEL`]: `max(size >> (lod + base), 1)`, a 2D array's layers
/// unshifted.
fn expected(s: Shape, lod: i32) -> Vec<u32> {
    let k = lod + BASE_LEVEL;
    let m = |v: i32| (v >> k).max(1) as u32;
    let [w, h, d] = s.size;
    match s.target {
        GL_TEXTURE_3D => vec![m(w), m(h), m(d)],
        GL_TEXTURE_2D_ARRAY => vec![m(w), m(h), d as u32],
        _ => vec![m(w), m(h)],
    }
}

/// The base level's size: what the three size registers must hold.
fn base_size(s: Shape) -> [u32; 3] {
    let m = |v: i32| (v >> BASE_LEVEL).max(1) as u32;
    let [w, h, d] = s.size;
    match s.target {
        GL_TEXTURE_3D => [m(w), m(h), m(d)],
        GL_TEXTURE_2D_ARRAY => [m(w), m(h), d as u32],
        _ => [m(w), m(h), 1],
    }
}

fn check(s: Shape) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let src = frag(s.sampler, s.ty, s.pad);
    let c = compile(&src);
    let lods = [1, 2];
    let files = draw(s, &src, &lods);
    let slot = |contents: u8| {
        c.contents
            .iter()
            .position(|&x| x == contents)
            .unwrap_or_else(|| panic!("{}: no slot {contents} in the file", s.name))
    };
    let want_regs = base_size(s);
    for (lod, file) in lods.iter().zip(&files) {
        let what = format!("{} lod {lod}, base level {BASE_LEVEL}", s.name);
        assert!(
            file.len() >= c.contents.len(),
            "{what}: the kick wrote {} of {} constant dwords",
            file.len(),
            c.contents.len()
        );
        /* the registers the driver fills */
        let w = file[slot(SHC_VIV_CONST_TEXTURE_WIDTH)];
        let h = file[slot(SHC_VIV_CONST_TEXTURE_HEIGHT)];
        assert_eq!([w, h], [want_regs[0], want_regs[1]], "{what}: width and height registers");
        if s.ty == "ivec3" {
            let d = file[slot(SHC_VIV_CONST_TEXTURE_DEPTH)];
            assert_eq!(d, want_regs[2], "{what}: depth register");
        }
        /* the size the shader computes from them */
        let mut consts = vec![[0u32; 4]; 512];
        for (k, &v) in file.iter().enumerate().take(consts.len() * 4) {
            consts[k / 4][k % 4] = v;
        }
        let regs = vec![[0u32; 4]; 128];
        let out = match common::run(&c.code, &regs, &consts) {
            common::Run::Done { regs, .. } => regs[c.out_reg as usize],
            common::Run::Unsupported(why) => panic!("{what}: the interpreter cannot run it: {why}"),
        };
        let want = expected(s, *lod);
        let got: Vec<u32> = out[..want.len()].iter().map(|b| f32::from_bits(*b) as u32).collect();
        assert_eq!(got, want, "{what}: textureSize");
    }
}

#[test]
fn texture_2d_counts_the_level_from_the_base_level() {
    check(Shape {
        name: "sampler2D 100x31",
        target: GL_TEXTURE_2D,
        sampler: "sampler2D",
        ty: "ivec2",
        pad: "0, 1",
        size: [100, 31, 1],
    });
}

#[test]
fn texture_3d_counts_the_level_from_the_base_level_in_all_three_axes() {
    check(Shape {
        name: "sampler3D 100x31x18",
        target: GL_TEXTURE_3D,
        sampler: "sampler3D",
        ty: "ivec3",
        pad: "1",
        size: [100, 31, 18],
    });
}

#[test]
fn texture_2d_array_keeps_its_layers() {
    check(Shape {
        name: "sampler2DArray 100x31, 18 layers",
        target: GL_TEXTURE_2D_ARRAY,
        sampler: "sampler2DArray",
        ty: "ivec3",
        pad: "1",
        size: [100, 31, 18],
    });
}

#[test]
fn texture_cube_counts_the_level_from_the_base_level() {
    check(Shape {
        name: "samplerCube 64x64",
        target: GL_TEXTURE_CUBE_MAP,
        sampler: "samplerCube",
        ty: "ivec2",
        pad: "0, 1",
        size: [64, 64, 1],
    });
}
