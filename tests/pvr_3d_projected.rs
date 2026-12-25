// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (AM62P): a draw that samples a mipmapped 3D texture through the
//! TPU's own volume (`pvr_native_3d`, on by default) runs the fragment
//! program with the exact per-pixel gradients (`pvr_proj_lod`), not the
//! variant compiled for a sampler with one level to read
//! (`LodKey::mip_free`).
//!
//! dEQP-GLES3 `texture.mipmap.3d.projected.*` (family pvr-3d-projected-lod,
//! issues #313 and #1285) draws a 4x4 grid of quads with a per-vertex w and
//! samples `texture(u_sampler, v_texCoord)` of the perspective varying. Each
//! level of its 32x32x32 volume is one colour, so only the level a pixel
//! takes can be wrong. The compiler gives that look-up the plane gradients
//! (6bca8839b; `select::gradients_for`), but the GL core asked for the
//! `mip_free` variant at every draw: `draw::binding_filters` said "more than
//! one level" from `GlTexture::levels`, which stays 1 for a 3D texture held
//! as a grid of slices (`texture_alloc_storage_3d`; its levels above 0 are
//! counted in `level_defined`, which `native_vol::sampled_levels` reads). So
//! the program run was the one with the TPU's own level, one per 2x2 quad,
//! and on the board the quads that straddle each cell's diagonal edge took
//! the other triangle's derivatives: five of the twelve cases failed at
//! bcd80684 and 2d1c4df9, exactly those whose random viewport puts that
//! edge through the quads' anti-diagonal pixels (x + y even). d6393ead1
//! changed only `textureProj`, which these cases do not call.
//!
//! The stand-in back end records the fragment shader of each draw; the test
//! decodes its `smp` and checks the level mode: `gradients` for the four
//! mipmap filters under each of dEQP's wrap modes, the TPU's own (`normal`)
//! for NEAREST and LINEAR (the `mip_free` variant still serves a sampler
//! that reads one level). The bound copy is the native volume with its six
//! levels either way. The host OSAL renders nothing: this is the code a draw
//! runs, not a picture; the board check is the twelve dEQP cases.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_3d_projected
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend, GLES_TEXTYPE_3D_TWIDDLED};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::ShcShader;

/* ---- the stand-in back end: it records what each draw runs ------------------ */

/// What one draw ran: the `lodm` of each `smp` of its fragment code, and the
/// type and level count of its first texture.
#[derive(Debug, Clone)]
struct Drawn {
    lodm: Vec<u32>,
    tex_type: u8,
    mip_levels: u8,
}

static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

/// The `lodm` field of every `smp` in `code`.
fn smp_lod_modes(code: &[u32]) -> Vec<u32> {
    let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let (mut modes, mut off) = (Vec::new(), 0);
    while off < image.len() {
        let g = decode_group(&image, off).expect("the draw's code decodes");
        for (_, ph, r) in g.instrs() {
            if ops_for(r, ph).any(|o| o.name == "smp") {
                modes.push(r.get("lodm").unwrap_or(0));
            }
        }
        if g.total == 0 {
            break;
        }
        off += g.total;
    }
    modes
}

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
    // SAFETY: the core passes a live job; its fragment shader is the
    // program's or a variant in its cache, alive while the context is.
    let d = unsafe { &*d };
    let fs: &ShcShader = unsafe { &*d.fs };
    let t = d.textures[0];
    DRAWN.lock().unwrap_or_else(|e| e.into_inner()).push(Drawn {
        lodm: smp_lod_modes(fs.usc_words()),
        tex_type: t.type_,
        mip_levels: t.mip_levels,
    });
    0
}

/// The PowerVR's flags (src/pvr/backend.rs `yakogl_backend_pvr`): packed mip
/// levels, no layered textures of the back end's own (a 3D texture is held
/// as a grid of slices and sampled through `gl::native_vol`'s copy).
static PVR_SHAPE: YakoglBackend = YakoglBackend {
    name: c"pvr 3d projected stand-in".as_ptr() as *const c_char,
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

/// A fresh context on the PowerVR shape with the in-process compiler and
/// the switches at their defaults, for the length of `case`.
fn on_powervr(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(yakogl::shaderc::proj_lod_mode(), yakogl::shaderc::PVR_PROJ_LOD_DEFAULT);
    assert_eq!(yakogl::shaderc::PVR_PROJ_LOD_DEFAULT, 2, "exact gradients for native 3D look-ups");
    assert!(yakogl::shaderc::native_3d_enabled(), "native 3D is the default");
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &PVR_SHAPE;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    DRAWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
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

/// dEQP's TextureRenderer 3D program (glsTextureTestUtil.cpp, GLSL 300 es,
/// highp, PROGRAM_3D_FLOAT).
const VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec3 a_texCoord;\n\
                  out highp vec3 v_texCoord;\n\
                  void main (void)\n{\n\tgl_Position = a_position;\n\tv_texCoord = a_texCoord;\n}\n";
const FS: &str = "#version 300 es\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\n\
                  in highp vec3 v_texCoord;\nuniform highp sampler3D u_sampler;\n\
                  uniform highp vec4 u_bias;\nuniform highp vec4 u_scale;\n\
                  void main (void)\n{\n\tdEQP_FragColor = vec4(texture(u_sampler, v_texCoord)) * u_scale + u_bias;\n}\n";

/// Cell 1 of the projected grid (es3fTextureMipmapTests.cpp: s_projections[1]
/// = (1.3, 0.8, 0.6, 2.0), getBasicTexCoord3D row 1), positions scaled by w
/// as TextureRenderer::renderQuad lays them out.
static POS: [f32; 16] = [-1.3, -1.3, 0.0, 1.3, -0.8, 0.8, 0.0, 0.8, 0.6, -0.6, 0.0, 0.6, 2.0, 2.0, 0.0, 2.0];
static TC: [f32; 12] = [-0.1, 0.3, 0.9, -0.1, 1.4, 1.4, 1.1, 0.3, 1.4, 1.1, 1.4, 1.9];
static IDX: [u16; 6] = [0, 1, 2, 2, 1, 3];

/// The program, linked and in use, sampling unit 0.
fn deqp_program() {
    // SAFETY: plain GL calls; the arrays are statics.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glBindAttribLocation(p, 1, c"a_texCoord".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"u_sampler".as_ptr()), 0);
        glUniform4f(glGetUniformLocation(p, c"u_scale".as_ptr()), 1.0, 1.0, 1.0, 1.0);
        glUniform4f(glGetUniformLocation(p, c"u_bias".as_ptr()), 0.0, 0.0, 0.0, 0.0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 3, GL_FLOAT, 0, 0, TC.as_ptr() as *const c_void);
    }
    no_error("the dEQP 3D program");
}

const SIDE: u32 = 32;
const LEVELS: u32 = 6; /* 32, 16, 8, 4, 2, 1 */

/// dEQP's volume: 32x32x32 RGBA8, each level one colour, every level
/// uploaded with glTexImage3D as glu::Texture3D::upload does.
fn upload_volume() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; each level's texels are n^3 RGBA8.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_3D, name);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        for l in 0..LEVELS {
            let n = SIDE >> l;
            let step = 0xff / (LEVELS - 1);
            let inc = (step * l).min(0xff) as u8;
            let px: Vec<u8> = (0..n * n * n).flat_map(|_| [0xff, 0xff - inc, inc, 0xff]).collect();
            glTexImage3D(
                GL_TEXTURE_3D,
                l as GLint,
                GL_RGBA8 as GLint,
                n as GLsizei,
                n as GLsizei,
                n as GLsizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr().cast(),
            );
        }
    }
    no_error("the volume");
    name
}

/// One draw of the cell with the bound volume's filters and wrap modes set
/// as the dEQP case sets them (mag NEAREST): what it ran.
fn draw_with(min: GLenum, wrap: GLenum) -> Drawn {
    // SAFETY: plain GL calls on the bound volume; IDX is a static.
    unsafe {
        for p in [GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T, GL_TEXTURE_WRAP_R] {
            glTexParameteri(GL_TEXTURE_3D, p, wrap as GLint);
        }
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glViewport(0, 0, 32, 32);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
    }
    no_error("the draw");
    let mut drawn = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(drawn.len(), 1, "one draw recorded");
    drawn.pop().unwrap()
}

fn lodm(name: &str) -> u32 {
    yakogl::shaderc::online::powervr::isa_tables::ENUMS
        .iter()
        .find(|e| e.name == "lodm")
        .and_then(|e| e.elems.iter().find(|(_, n)| *n == name))
        .map(|(v, _)| *v)
        .unwrap_or_else(|| panic!("lodm has no value {name}"))
}

const WRAPS: [(GLenum, &str); 3] = [(GL_CLAMP_TO_EDGE, "clamp"), (GL_REPEAT, "repeat"), (GL_MIRRORED_REPEAT, "mirror")];

/// The twelve dEQP cases' sampler states (texture.mipmap.3d.projected.
/// {nearest,linear}_{nearest,linear}_{clamp,repeat,mirror}): every draw runs
/// the program with the plane gradients, over the native volume's six levels.
#[test]
fn every_mipmap_filter_draws_the_volume_with_the_plane_gradients() {
    on_powervr(|| {
        upload_volume();
        deqp_program();
        let gradients = lodm("gradients");
        for (min, fname) in [
            (GL_NEAREST_MIPMAP_NEAREST, "nearest_nearest"),
            (GL_LINEAR_MIPMAP_NEAREST, "linear_nearest"),
            (GL_NEAREST_MIPMAP_LINEAR, "nearest_linear"),
            (GL_LINEAR_MIPMAP_LINEAR, "linear_linear"),
        ] {
            for (wrap, wname) in WRAPS {
                let what = format!("{fname}_{wname}");
                let d = draw_with(min, wrap);
                assert_eq!(d.tex_type, GLES_TEXTYPE_3D_TWIDDLED, "{what}: the native volume is bound");
                assert_eq!(u32::from(d.mip_levels), LEVELS, "{what}: the copy holds the six levels");
                assert_eq!(
                    d.lodm,
                    vec![gradients],
                    "{what}: one smp with the exact gradients, not the one-level variant's TPU level"
                );
            }
        }
    });
}

/// A sampler with no mipmap filter reads level 0 alone: there the draw runs
/// the one-level variant (`LodKey::mip_free`), the TPU's own level, and a
/// mipmap filter set again brings the gradients back.
#[test]
fn a_one_level_filter_keeps_the_tpu_level_and_a_mipmap_filter_takes_the_gradients_again() {
    on_powervr(|| {
        upload_volume();
        deqp_program();
        let (normal, gradients) = (lodm("normal"), lodm("gradients"));
        for min in [GL_NEAREST, GL_LINEAR] {
            let d = draw_with(min, GL_REPEAT);
            assert_eq!(d.tex_type, GLES_TEXTYPE_3D_TWIDDLED, "min {min:#x}: the native volume is bound");
            assert_eq!(d.mip_levels, 1, "min {min:#x}: one level sampled");
            assert_eq!(d.lodm, vec![normal], "min {min:#x}: the one-level variant");
        }
        let d = draw_with(GL_LINEAR_MIPMAP_LINEAR, GL_REPEAT);
        assert_eq!(d.lodm, vec![gradients], "a mipmap filter again: the gradients");
    });
}

/// A volume of one level (only level 0 uploaded) with a mipmap filter reads
/// one level too: the one-level variant serves it, as for a 2D texture of
/// one level (`binding_filters`' rule).
#[test]
fn a_volume_of_one_level_keeps_the_tpu_level() {
    on_powervr(|| {
        let mut name: GLuint = 0;
        let px = vec![0x80u8; (SIDE * SIDE * SIDE * 4) as usize];
        // SAFETY: plain GL calls; level 0's texels are SIDE^3 RGBA8.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_3D, name);
            glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAX_LEVEL, 0);
            glTexImage3D(
                GL_TEXTURE_3D,
                0,
                GL_RGBA8 as GLint,
                SIDE as GLsizei,
                SIDE as GLsizei,
                SIDE as GLsizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr().cast(),
            );
        }
        no_error("the one-level volume");
        deqp_program();
        let d = draw_with(GL_LINEAR_MIPMAP_LINEAR, GL_REPEAT);
        assert_eq!(d.lodm, vec![lodm("normal")], "one level: the one-level variant");
    });
}
