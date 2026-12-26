// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a vertex shader that samples a texture
//! whose storage the back end owns, during transform-feedback capture
//! (issue #24, docs/notes/gc-tiled-storage.md section 6 row 14).
//!
//! The GL core evaluates the sampler on the CPU in `tf_capture.rs`. An owned
//! texture is one 4x4-tiled resource, not the GL core's linear rows, so the
//! capture reads each level it needs through `hooks::read_texels` into a
//! scratch of its own. This file uploads a 2D texture, a cube and a 2D array
//! (RGBA8, two levels, owned: `owned::set_enabled(true)`), captures
//! `textureLod` at known coordinates and compares the captured values with
//! the texels uploaded: the face, the layer, the level and the texel each
//! name themselves in their bytes.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_tfcapture
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
#![allow(dead_code, unused_imports)]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    owned_layout, read_texels, GlesTextureBind, TexelRect, GLES_TEXFMT_ETC2_RGB, GLES_TEXFMT_L8, GLES_TEXFMT_R32F,
    GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY,
    GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE,
};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_gc_units_cube.rs) -------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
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
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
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
        p.allocs.insert(gpu, Alloc { mem, size });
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

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    let b = read_gpu(gpu, n * 4);
    let (words, _) = b.as_chunks::<4>();
    words.iter().map(|c| u32::from_le_bytes(*c)).collect()
}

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

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage, and for every test of this file */
        owned::set_enabled(true);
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
    owned::set_enabled(false);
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
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/* ---- the textures and the captures --------------------------------------- */

const SIZE: u32 = 8;
const LEVELS: u32 = 2;

/// The RGBA8 texel (x, y) of layer `k` (a cube's face) of level `l` of
/// texture `id`: every one of them is told from the others by its bytes.
fn texel(id: u32, k: u32, l: u32, x: u32, y: u32) -> [u8; 4] {
    [(id * 64 + k * 8 + l * 4 + 1) as u8, (x * 16 + 8) as u8, (y * 16 + 8) as u8, 0xa5]
}

fn image(id: u32, k: u32, l: u32) -> Vec<u8> {
    let s = SIZE >> l;
    (0..s).flat_map(|y| (0..s).flat_map(move |x| texel(id, k, l, x, y))).collect()
}

/// A sampler's target, the GLSL type, and the layers a level holds.
struct Class {
    id: u32,
    target: GLenum,
    glsl: &'static str,
    layers: u32,
    type_: u8,
}

const TEX2D: Class = Class { id: 1, target: GL_TEXTURE_2D, glsl: "sampler2D", layers: 1, type_: GLES_TEXTYPE_2D };
const CUBE: Class =
    Class { id: 2, target: GL_TEXTURE_CUBE_MAP, glsl: "samplerCube", layers: 6, type_: GLES_TEXTYPE_CUBE };
const ARRAY: Class =
    Class { id: 3, target: GL_TEXTURE_2D_ARRAY, glsl: "sampler2DArray", layers: 3, type_: GLES_TEXTYPE_2D_ARRAY };

fn upload(c: &Class) {
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let mut name: GLuint = 0;
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(c.target, name);
        for l in 0..LEVELS {
            let s = (SIZE >> l) as GLsizei;
            match c.target {
                GL_TEXTURE_2D => {
                    let img = image(c.id, 0, l);
                    glTexImage2D(
                        c.target,
                        l as GLint,
                        GL_RGBA8 as GLint,
                        s,
                        s,
                        0,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        img.as_ptr().cast(),
                    );
                }
                GL_TEXTURE_CUBE_MAP => {
                    for k in 0..6 {
                        let img = image(c.id, k, l);
                        let t = GL_TEXTURE_CUBE_MAP_POSITIVE_X + k;
                        glTexImage2D(
                            t,
                            l as GLint,
                            GL_RGBA8 as GLint,
                            s,
                            s,
                            0,
                            GL_RGBA,
                            GL_UNSIGNED_BYTE,
                            img.as_ptr().cast(),
                        );
                    }
                }
                _ => {
                    let img: Vec<u8> = (0..c.layers).flat_map(|k| image(c.id, k, l)).collect();
                    glTexImage3D(
                        c.target,
                        l as GLint,
                        GL_RGBA8 as GLint,
                        s,
                        s,
                        c.layers as GLsizei,
                        0,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        img.as_ptr().cast(),
                    );
                }
            }
        }
        /* two levels are the whole chain */
        glTexParameteri(c.target, GL_TEXTURE_MAX_LEVEL, (LEVELS - 1) as GLint);
        for (p, v) in [
            (GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST),
            (GL_TEXTURE_MAG_FILTER, GL_NEAREST),
            (GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE),
            (GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE),
        ] {
            glTexParameteri(c.target, p, v as GLint);
        }
    }
    no_error("upload");
}

/// One look-up: the coordinate GLSL text, the level of detail, and the texel
/// it must read: (layer, level, x, y).
struct Look {
    coord: &'static str,
    lod: u32,
    want: (u32, u32, u32, u32),
}

/// Capture `textureLod` of the looks in one draw of one point; the values
/// the vertex shader wrote, one vec4 per look.
fn capture(c: &Class, looks: &[Look]) -> Vec<[f32; 4]> {
    let mut vs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {} s;\nlayout(location = 0) in vec4 a;\n",
        c.glsl
    );
    for i in 0..looks.len() {
        vs += &format!("out vec4 v{i};\n");
    }
    vs += "void main() {\n";
    for (i, l) in looks.iter().enumerate() {
        vs += &format!("v{i} = textureLod(s, {}, {}.0);\n", l.coord, l.lod);
    }
    vs += "gl_Position = vec4(0.0); }\n";
    let fs = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let inputs = [[0.0f32; 4]];
    let mut out = vec![[0.0f32; 4]; looks.len()];
    // SAFETY: plain GL calls; every pointer outlives its call.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, &vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        let names: Vec<CString> = (0..looks.len()).map(|i| CString::new(format!("v{i}")).unwrap()).collect();
        let ptrs: Vec<*const c_char> = names.iter().map(|n| n.as_ptr()).collect();
        glTransformFeedbackVaryings(p, ptrs.len() as GLsizei, ptrs.as_ptr(), GL_INTERLEAVED_ATTRIBS);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        let bytes = looks.len() * 16;
        let mut b = 0;
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_TRANSFORM_FEEDBACK_BUFFER, b);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, bytes as isize, core::ptr::null(), GL_DYNAMIC_READ);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, b);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, GL_FALSE as GLboolean, 0, inputs.as_ptr().cast());
        glBeginTransformFeedback(GL_POINTS);
        glDrawArrays(GL_POINTS, 0, 1);
        no_error("the capture is not refused");
        glEndTransformFeedback();
        let m = glMapBufferRange(GL_TRANSFORM_FEEDBACK_BUFFER, 0, bytes as isize, GL_MAP_READ_BIT) as *const f32;
        assert!(!m.is_null(), "the buffer maps");
        for (i, v) in out.iter_mut().enumerate() {
            for (k, slot) in v.iter_mut().enumerate().take(4) {
                *slot = m.add(i * 4 + k).read_unaligned();
            }
        }
        glUnmapBuffer(GL_TRANSFORM_FEEDBACK_BUFFER);
        glDisableVertexAttribArray(0);
        glUseProgram(0);
        glDeleteBuffers(1, &b);
    }
    out
}

fn check(c: &Class, looks: &[Look]) {
    upload(c);
    assert!(
        owned_layout(
            c.type_,
            GLES_TEXFMT_RGBA8,
            SIZE,
            SIZE,
            if c.target == GL_TEXTURE_CUBE_MAP { 6 } else { c.layers },
            LEVELS as u8
        )
        .is_some(),
        "the texture is owned"
    );
    let got = capture(c, looks);
    for (l, g) in looks.iter().zip(&got) {
        let (k, lv, x, y) = l.want;
        let want = texel(c.id, k, lv, x, y).map(|b| f32::from(b) / 255.0);
        for i in 0..4 {
            assert!(
                (g[i] - want[i]).abs() < 1.0 / 512.0,
                "{} {}: got {g:?}, texel {:?} is {want:?}",
                c.glsl,
                l.coord,
                l.want
            );
        }
    }
}

#[test]
fn a_2d_texture_is_sampled_from_its_tiled_storage() {
    on_gc7000(|| {
        check(
            &TEX2D,
            &[
                Look { coord: "vec2(0.6875, 0.3125)", lod: 0, want: (0, 0, 5, 2) },
                Look { coord: "vec2(0.0625, 0.9375)", lod: 0, want: (0, 0, 0, 7) },
                Look { coord: "vec2(0.875, 0.375)", lod: 1, want: (0, 1, 3, 1) },
            ],
        );
    });
}

#[test]
fn a_cube_face_is_sampled_from_its_tiled_storage() {
    on_gc7000(|| {
        check(
            &CUBE,
            &[
                Look { coord: "vec3(1.0, 0.375, -0.375)", lod: 0, want: (0, 0, 5, 2) },
                Look { coord: "vec3(0.625, -0.625, -1.0)", lod: 0, want: (5, 0, 1, 6) },
                Look { coord: "vec3(1.0, 0.25, -0.75)", lod: 1, want: (0, 1, 3, 1) },
            ],
        );
    });
}

#[test]
fn an_array_layer_is_sampled_from_its_tiled_storage() {
    on_gc7000(|| {
        check(
            &ARRAY,
            &[
                Look { coord: "vec3(0.8125, 0.4375, 2.0)", lod: 0, want: (2, 0, 6, 3) },
                Look { coord: "vec3(0.3125, 0.6875, 1.0)", lod: 0, want: (1, 0, 2, 5) },
                Look { coord: "vec3(0.375, 0.625, 2.0)", lod: 1, want: (2, 1, 1, 2) },
            ],
        );
    });
}
