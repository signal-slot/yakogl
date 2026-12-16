// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (AM62P): two draws of one frame that sample the same cube through
//! the TPU's own cube (`gl::native_cube`, `pvr_native_cube`, on by default),
//! the first with the whole mip chain and the second at
//! GL_TEXTURE_MAX_LEVEL 0, each keep the copy they were bound to.
//!
//! dEQP-GLES3 `texture.mipmap.cube.max_level.linear_linear` (family
//! `gl-cube-max-level-copy-rewrite`, M4 of docs/notes/pvr-tex-mipmap-es3.md)
//! draws a grid of cells from one cube, changing GL_TEXTURE_MAX_LEVEL between
//! them, with no flush. A cell whose MAX_LEVEL is 0 samples one level, so it
//! gets a one-level copy; the copy cache (`gl::native_cube::copy_from`) found
//! a copy by its texels alone and rewrote the chain's copy in place for it.
//! The earlier cells of the frame, already recorded with that copy's
//! address, then sampled the one-level faces (levels above 0 zeroed) when the
//! frame ran. The cache now keys a copy by its level range as well.
//!
//! The stand-in back end records the texture bind of each draw; the test
//! reads the first draw's copy after the second draw was recorded (as the
//! GPU would when the frame runs) and checks that every face and level of
//! it is still the chain that was uploaded, in the TPU's layout (face-major,
//! each face a full twiddled chain, faces one layer stride apart).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_cube_max_level
//! ```
//!
//! Needs the in-process compiler (the quad's program is not in the offline
//! table), as tests/pvr_npot_cube.rs does. Compiles to nothing under
//! report-es2: GL_TEXTURE_MAX_LEVEL is ES 3.0's.
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in back end: it records the texture bind of every draw ----- */

// SAFETY (Send): GlesTextureBind holds a raw `cpu` pointer; the test reads it
// only on the thread that drew, while the context lives.
struct SendBind(GlesTextureBind);
unsafe impl Send for SendBind {}
static BINDS: Mutex<Vec<SendBind>> = Mutex::new(Vec::new());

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
    if d.num_textures > 0 {
        BINDS.lock().unwrap_or_else(|e| e.into_inner()).push(SendBind(d.textures[0]));
    }
    0
}

/// The PowerVR's flags (src/pvr/backend.rs `yakogl_backend_pvr`): packed mip
/// levels (`mip_level_align` 0), the TPU walks no layers itself. Its flush
/// submits nothing: the frame's draws are all still recorded when the test
/// reads their copies, as on the board before the frame runs.
static PVR_SHAPE: YakoglBackend = YakoglBackend {
    name: c"pvr cube max_level stand-in".as_ptr() as *const c_char,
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

/// Pointer-valued device addresses: a GPU address is its CPU pointer.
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

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(o_gpu_alloc),
    gpu_free: Some(o_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(o_cache),
    cache_invd: Some(o_cache),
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

static SERIAL: Mutex<()> = Mutex::new(());

/// A fresh context on the PowerVR shape, for the length of `case`.
fn on_powervr(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &PVR_SHAPE;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    BINDS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL plumbing ------------------------------------------------------------ */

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

const VS: &str = "attribute vec4 p;\nvarying vec3 v;\nvoid main() { v = vec3(p.xy, 1.0); gl_Position = p; }\n";
const FS: &str = "precision mediump float;\nuniform samplerCube s;\nvarying vec3 v;\n\
                  void main() { gl_FragColor = textureCube(s, v); }\n";
static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The cube program, linked and in use, sampling unit 0.
fn cube_program() {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
    }
    no_error("the cube program");
}

/// One cell: a quad in the viewport at (x, 0), 16x16.
fn draw_cell(x: GLint) {
    // SAFETY: plain GL calls.
    unsafe {
        glViewport(x, 0, 16, 16);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("the cell");
}

/* ---- the cube ------------------------------------------------------------------ */

const SIDE: u32 = 16;
const LEVELS: u32 = 5; /* 16, 8, 4, 2, 1 */
const BPP: u32 = 4;

/// The RGBA8 value uploaded for texel (x, y) of `face`, level `l`: no two
/// (face, level) pairs share the first byte, and inside a level x and y
/// tell the texel apart.
fn value(face: u32, l: u32, x: u32, y: u32) -> [u8; 4] {
    [(face * 16 + l + 1) as u8, x as u8, y as u8, 0xA5]
}

/// A 16x16 RGBA8 cube, every level of every face uploaded, sampled
/// LINEAR_MIPMAP_LINEAR (the dEQP case's filter).
fn upload_cube() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; each level's texels are n x n RGBA8.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_CUBE_MAP, name);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        for face in 0..6 {
            for l in 0..LEVELS {
                let n = (SIDE >> l).max(1);
                let px: Vec<u8> = (0..n).flat_map(|y| (0..n).flat_map(move |x| value(face, l, x, y))).collect();
                glTexImage2D(
                    GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                    l as GLint,
                    GL_RGBA8 as GLint,
                    n as GLsizei,
                    n as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    px.as_ptr().cast(),
                );
            }
        }
    }
    no_error("the cube");
    name
}

/* ---- the TPU's view of a copy --------------------------------------------------- */

/// Morton index of (x, y) in a `p`-square twiddled level, y the low bit.
fn twiddle(x: u32, y: u32, p: u32) -> u32 {
    (0..p.max(1).trailing_zeros()).fold(0, |o, b| o | ((y >> b) & 1) << (2 * b) | ((x >> b) & 1) << (2 * b + 1))
}

/// Texel (x, y) of level `l` of `face` in the copy `b` is bound to: faces
/// one layer stride (a sixth of the copy) apart, each the full twiddled
/// chain of a SIDE-square face.
fn texel(b: &GlesTextureBind, face: u32, l: u32, x: u32, y: u32) -> [u8; 4] {
    let layer = b.bytes / 6;
    let before: u32 = (0..l).map(|k| (SIDE >> k).max(1).pow(2)).sum();
    let off = face * layer + (before + twiddle(x, y, (SIDE >> l).max(1))) * BPP;
    assert!(off + BPP <= b.bytes, "face {face} level {l} ({x}, {y}) is outside the copy");
    // SAFETY: inside the copy the draw bound (the stand-in OSAL's device
    // address is its CPU pointer), which lives in the native cube's cache
    // while the context does.
    unsafe { *((b.base_gpu + u64::from(off)) as *const [u8; 4]) }
}

/// The texels of levels `0..upto` of every face of copy `b` that are not the
/// uploaded ones: counted, the first few named.
fn wrong_texels(b: &GlesTextureBind, upto: u32) -> (u32, Vec<String>) {
    let (mut bad, mut first) = (0u32, Vec::new());
    for face in 0..6 {
        for l in 0..upto {
            let n = (SIDE >> l).max(1);
            for y in 0..n {
                for x in 0..n {
                    let (got, want) = (texel(b, face, l, x, y), value(face, l, x, y));
                    if got != want {
                        bad += 1;
                        if first.len() < 4 {
                            first.push(format!("face {face} level {l} ({x}, {y}): {got:?}, want {want:?}"));
                        }
                    }
                }
            }
        }
    }
    (bad, first)
}

/// Cell 0 with the whole chain, then cell 1 at GL_TEXTURE_MAX_LEVEL 0, in
/// one frame: cell 0's copy still holds the whole chain when the frame runs,
/// and cell 1 is bound to a one-level copy of its own.
#[test]
fn a_max_level_0_cell_leaves_the_chain_copy_of_an_earlier_cell_alone() {
    on_powervr(|| {
        upload_cube();
        cube_program();
        draw_cell(0);
        // SAFETY: a plain GL call on the bound cube.
        unsafe { glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAX_LEVEL, 0) };
        no_error("MAX_LEVEL 0");
        draw_cell(16);

        let binds: Vec<GlesTextureBind> = BINDS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|b| b.0).collect();
        assert_eq!(binds.len(), 2, "two cells drawn with the cube");
        let (full, one) = (&binds[0], &binds[1]);
        for (b, what) in [(full, "cell 0"), (one, "cell 1")] {
            assert_eq!(b.type_, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, "{what}: the native cube's copy is bound");
            assert_eq!(b.incomplete, 0, "{what}: complete");
        }
        assert!(full.mip_filter != 0 && u32::from(full.mip_levels) == LEVELS, "cell 0 samples the whole chain");
        assert!(one.mip_levels <= 1, "cell 1 samples level 0 alone");
        /* what cell 0 reads when the frame runs: the chain uploaded */
        let (bad, first) = wrong_texels(full, LEVELS);
        assert_eq!(bad, 0, "cell 0's copy was rewritten by cell 1: {first:#?}");
        /* and cell 1's copy is level 0 */
        let (bad, first) = wrong_texels(one, 1);
        assert_eq!(bad, 0, "cell 1's one-level copy: {first:#?}");
        assert_ne!(full.base_gpu, one.base_gpu, "the one-level cell has a copy of its own");
    });
}

/// Back to the whole chain for a third cell: it is bound to the chain's
/// copy again (kept, not made again from the one-level one), whose texels
/// are still the chain.
#[test]
fn a_later_full_chain_cell_finds_the_chain_copy_again() {
    on_powervr(|| {
        upload_cube();
        cube_program();
        draw_cell(0);
        // SAFETY: plain GL calls on the bound cube.
        unsafe { glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAX_LEVEL, 0) };
        draw_cell(16);
        let n0 = yakogl::gl::native_cube::copies();
        // SAFETY: as above.
        unsafe { glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAX_LEVEL, 1000) };
        draw_cell(32);
        no_error("the third cell");

        let binds: Vec<GlesTextureBind> = BINDS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|b| b.0).collect();
        assert_eq!(binds.len(), 3, "three cells drawn with the cube");
        assert_eq!(binds[2].base_gpu, binds[0].base_gpu, "cell 2 reads cell 0's copy");
        assert_eq!(yakogl::gl::native_cube::copies(), n0, "the kept chain copy, not a new one");
        let (bad, first) = wrong_texels(&binds[2], LEVELS);
        assert_eq!(bad, 0, "the chain copy: {first:#?}");
    });
}
