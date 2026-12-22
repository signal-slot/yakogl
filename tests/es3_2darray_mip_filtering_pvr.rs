// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (AM62P): the dEQP-GLES3 `texture.filtering.2d_array` arrays with a
//! mipmap minification filter, as the PowerVR back end describes them to the
//! TPU (family pvr-2darray-mip-filtering, tools/cts/am62p-gles3-families/;
//! issue #313).
//!
//! The cases: `combinations.*_mipmap_*` (123x107x7 RGBA8, 7 levels; the
//! mustpass keeps the clamp and mirror wraps) and `sizes.3x7x5_*_mipmap_*`
//! (3 levels, GL_REPEAT, mag LINEAR), es3fTextureFilteringTests.cpp. Both
//! extents are non-power-of-two; every 2d_array case that passed on the
//! AM62P is either not mipmapped or a power-of-two array.
//!
//! The cause (docs/notes/pvr-npot-array-levels.md, K4): on the PowerVR's
//! flags (packed levels, no native layered textures) the GL core kept ONE
//! level of an uncompressed NPOT 2D array, so glTexImage3D of levels >= 1
//! (glu::Texture2DArray::upload, one call per level) was recorded and
//! dropped, the bind said one level and every LOD read level 0. abfff918
//! (src/gl/texture.rs `packed_npot_array`, src/gl/draw.rs) keeps the chain,
//! and 167ed9cd5 (src/gl/native_array.rs `level_twiddle_extent`) twiddles a
//! NPOT level over its own extent. The failing AM62P slices ran 637c0dd5,
//! which has neither; at 5b557b96 (abfff918, not 167ed9cd5) the row
//! passed but for `sizes.3x7x5_*_mipmap_linear`.
//!
//! What this file pins, per case shape, from the draw's bind and the
//! descriptor `yakogl::pvr::backend::texture_descriptor` builds from it:
//!
//! - the bind is the native array's twiddled copy, complete, with GL's whole
//!   chain (`mip_levels`), the mipmap filter, the min and mag filters and
//!   the S and T wraps of the case;
//! - IMAGE_WORD0/1 (texstate.xml): width, height, layers - 1,
//!   mipmaps_present, num_mip_levels covering the chain;
//! - SAMPLER_WORD0: minlod 0, maxlod (levels - 1) * 64 (u4.6), mipfilter
//!   for *_MIPMAP_LINEAR, minfilter, magfilter, addrmode_u / addrmode_v
//!   (CLAMP_TO_EDGE 2, FLIP 1 for GL's mirrored repeat, REPEAT 0);
//! - every texel of every level of every layer sits where those words
//!   point, read through a model of the TPU's twiddled chain (Mesa 26.2.1
//!   pvr_image.c's layout, as tests/pvr_npot_array_chain.rs describes it:
//!   level l at u_minify(physical, l) in the layer's chain, its texels
//!   twiddled over the level's own extent rounded up to a power of two).
//!
//! On abfff918's parent both chain cases fail (the bind holds one level and
//! no mipmap filter); on abfff918 the 123x107x7 case passes and the 3x7x5
//! level 1 is misplaced (167ed9cd5). The host cannot judge pixels; the board rerun of the AM62P tree
//! (plans #262, #337, #349) decides the cases.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_2darray_mip_filtering_pvr
//! ```
//!
//! Needs the in-process compiler (the quad's programs are not in the offline
//! table). Compiles to nothing under report-es2.
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXTYPE_2D_ARRAY_TWIDDLED};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in back end: it records the texture bind of each draw ------- */

// SAFETY (Send): GlesTextureBind holds a raw `cpu` pointer; the tests read it
// only on the thread that drew, while the context lives.
struct SendBind(GlesTextureBind);
unsafe impl Send for SendBind {}
static BIND_SLOT: Mutex<Option<SendBind>> = Mutex::new(None);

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
        *BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(SendBind(d.textures[0]));
    }
    0
}

/// The PowerVR's flags (src/pvr/backend.rs `yakogl_backend_pvr`): packed mip
/// levels (`mip_level_align` 0), the TPU walks no layers itself.
static PVR_SHAPE: YakoglBackend = YakoglBackend {
    name: c"pvr 2d-array mip filtering stand-in".as_ptr() as *const c_char,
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
    *BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL plumbing ---------------------------------------------------------------- */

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

/// The shape of dEQP's 2D-array filtering shader (gluTextureTestUtil:
/// `texture(u_sampler, v_texCoord)` with a vec3 coordinate).
const VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec3 a_texCoord;\nout highp vec3 v_texCoord;\n\
                  void main() { gl_Position = a_position; v_texCoord = a_texCoord; }\n";
const FS: &str = "#version 300 es\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\nin highp vec3 v_texCoord;\n\
                  uniform highp sampler2DArray u_sampler;\n\
                  void main() { dEQP_FragColor = vec4(texture(u_sampler, v_texCoord)); }\n";
static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
/// The first dEQP case's coordinates (lod (1.5, 2.8), layers -0.5 .. 7.5).
static TC: [f32; 12] = [-1.0, -2.7, -0.5, -1.0, 3.0, 3.5, 4.0, -2.7, 3.5, 4.0, 3.0, 7.5];

/// One quad sampling the array on unit 0; the bind the back end was handed.
fn draw_quad() -> GlesTextureBind {
    *BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    // SAFETY: plain GL calls; POS and TC are statics.
    unsafe {
        glViewport(0, 0, 64, 64);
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
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 3, GL_FLOAT, 0, 0, TC.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("the quad");
    BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()).take().expect("the quad was drawn with a texture").0
}

/* ---- the arrays, uploaded as glu::Texture2DArray::upload does --------------------- */

const BPP: usize = 4;

/// GL's extent of level `l`: max(side >> l, 1) per axis; the layers stay.
fn gl_size(w: u32, h: u32, l: u32) -> (u32, u32) {
    ((w >> l).max(1), (h >> l).max(1))
}

/// dEQP's level count for the case: floor(log2(max(w, h))) + 1.
fn deqp_levels(w: u32, h: u32) -> u32 {
    32 - w.max(h).leading_zeros()
}

/// The RGBA8 value uploaded for texel (x, y) of `layer`, level `l`: no two
/// (layer, level) pairs share the first byte, and inside a level x and y
/// tell the texel apart (every extent here is under 256).
fn value(layer: u32, l: u32, x: u32, y: u32) -> [u8; 4] {
    [(layer * 16 + l + 1) as u8, x as u8, y as u8, 0xA5]
}

/// glTexImage3D of every level, all layers at once, UNPACK_ALIGNMENT 1:
/// glu::Texture2DArray::upload.
fn upload(w: u32, h: u32, layers: u32) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; each level's buffer is its layers x lw x lh
    // texels.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D_ARRAY, name);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        for l in 0..deqp_levels(w, h) {
            let (lw, lh) = gl_size(w, h, l);
            let px: Vec<u8> = (0..layers)
                .flat_map(|k| (0..lh).flat_map(move |y| (0..lw).flat_map(move |x| value(k, l, x, y))))
                .collect();
            glTexImage3D(
                GL_TEXTURE_2D_ARRAY,
                l as GLint,
                GL_RGBA8 as GLint,
                lw as GLsizei,
                lh as GLsizei,
                layers as GLsizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr().cast(),
            );
            no_error(&format!("{w}x{h}x{layers}: level {l}"));
        }
    }
    name
}

/// The filters and wraps of one case, set as the case's iterate() sets them.
fn set_params(min: GLenum, mag: GLenum, s: GLenum, t: GLenum) {
    // SAFETY: plain GL calls on the bound array.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAG_FILTER, mag as GLint);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_WRAP_S, s as GLint);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_WRAP_T, t as GLint);
    }
    no_error("the case's parameters");
}

/* ---- the descriptor's words ------------------------------------------------------ */

/// The fields of the descriptor these cases depend on.
#[derive(Debug, PartialEq, Eq)]
struct Words {
    textype: u64,
    width: u32,
    height: u32,
    num_mip_levels: u32,
    depth: u32,
    mipmaps_present: bool,
    texaddr: u64,
    layer: u32,
    minlod: u32,
    maxlod: u32,
    magfilter: u32,
    minfilter: u32,
    mipfilter: bool,
    addrmode_u: u32,
    addrmode_v: u32,
}

/// texstate.xml (third_party/mesa-26.2.1/src/imagination/csbgen/rogue):
/// IMAGE_WORD0 textype [0:2], width - 1 [34:47], height - 1 [48:61]; the
/// twiddled IMAGE_WORD1 num_mip_levels [0:3], depth [4:14], mipmaps_present
/// [15], texaddr >> 2 [16:53]; image meta dword 4 the layer stride;
/// SAMPLER_WORD0 minlod [13:22], maxlod [23:32], magfilter [36:37],
/// minfilter [38:39], mipfilter [40], addrmode_u [41:43], addrmode_v [44:46].
fn words(b: &GlesTextureBind) -> Words {
    let w = yakogl::pvr::backend::texture_descriptor(b);
    let w0 = u64::from(w[0]) | u64::from(w[1]) << 32;
    let w1 = u64::from(w[2]) | u64::from(w[3]) << 32;
    let s0 = u64::from(w[8]) | u64::from(w[9]) << 32;
    Words {
        textype: w0 & 7,
        width: ((w0 >> 34) & 0x3fff) as u32 + 1,
        height: ((w0 >> 48) & 0x3fff) as u32 + 1,
        num_mip_levels: (w1 & 0xf) as u32,
        depth: ((w1 >> 4) & 0x7ff) as u32,
        mipmaps_present: (w1 >> 15) & 1 != 0,
        texaddr: ((w1 >> 16) & ((1u64 << 38) - 1)) << 2,
        layer: w[4],
        minlod: ((s0 >> 13) & 0x3ff) as u32,
        maxlod: ((s0 >> 23) & 0x3ff) as u32,
        magfilter: ((s0 >> 36) & 3) as u32,
        minfilter: ((s0 >> 38) & 3) as u32,
        mipfilter: (s0 >> 40) & 1 != 0,
        addrmode_u: ((s0 >> 41) & 7) as u32,
        addrmode_v: ((s0 >> 44) & 7) as u32,
    }
}

/// texstate.xml ADDRMODE of a GL wrap: REPEAT 0, FLIP 1, CLAMP_TO_EDGE 2.
fn addrmode(wrap: GLenum) -> u32 {
    match wrap {
        GL_REPEAT => 0,
        GL_MIRRORED_REPEAT => 1,
        GL_CLAMP_TO_EDGE => 2,
        _ => unreachable!("not a wrap of these cases"),
    }
}

/// texstate.xml FILTER: POINT 0, LINEAR 1.
fn filter_word(linear: bool) -> u32 {
    linear as u32
}

/// Twiddled index of (x, y) in a `pw x ph` level (powers of two): the low
/// bits of x and y interleaved, y the low bit, up to the shorter side; the
/// longer side's remaining bits linear above.
fn twiddle(x: u32, y: u32, pw: u32, ph: u32) -> u32 {
    let n = pw.min(ph).max(1).trailing_zeros();
    let low = (0..n).fold(0, |o, b| o | ((y >> b) & 1) << (2 * b) | ((x >> b) & 1) << (2 * b + 1));
    let rest = if pw > ph { x >> n } else { y >> n };
    low | rest << (2 * n)
}

impl Words {
    /// The address of texel (x, y) of level `l` of `layer`: the level's
    /// offset in the physical chain (the API extent rounded up to a power of
    /// two, minified), the texel twiddled over the level's own extent
    /// rounded up.
    fn texel_addr(&self, layer: u32, l: u32, x: u32, y: u32) -> u64 {
        let (pw, ph) = (self.width.next_power_of_two(), self.height.next_power_of_two());
        let before: u32 = (0..l).map(|k| (pw >> k).max(1) * (ph >> k).max(1)).sum();
        let (lw, lh) = gl_size(self.width, self.height, l);
        let at = before + twiddle(x, y, lw.next_power_of_two(), lh.next_power_of_two());
        self.texaddr + u64::from(layer) * u64::from(self.layer) + u64::from(at) * BPP as u64
    }
}

/// The 40 bits of a device address texaddr holds (texstate.xml: [16:53],
/// shift 2). The stand-in's addresses are host pointers, wider than that.
const DEV_MASK: u64 = (1 << 40) - 1;

/// The 4 bytes at device address `a` of the copy bound in `b`.
fn read(b: &GlesTextureBind, a: u64) -> [u8; 4] {
    let host = (b.base_gpu & !DEV_MASK) | a;
    assert!(host >= b.base_gpu && host + BPP as u64 <= b.base_gpu + u64::from(b.bytes), "0x{a:x} is outside the copy");
    // SAFETY: inside the copy the draw bound, which lives in the native
    // array's cache while the context does.
    unsafe { *(host as *const [u8; 4]) }
}

/* ---- the cases ------------------------------------------------------------------- */

/// The mipmap minification filters: GL enum, min LINEAR, mip filter of the
/// bind (1 nearest level, 2 linear between levels).
const MIPMAP_MINS: [(GLenum, bool, u8); 4] = [
    (GL_NEAREST_MIPMAP_NEAREST, false, 1),
    (GL_NEAREST_MIPMAP_LINEAR, false, 2),
    (GL_LINEAR_MIPMAP_NEAREST, true, 1),
    (GL_LINEAR_MIPMAP_LINEAR, true, 2),
];

/// The bind and words of one case drawn over the bound array, with every
/// check of the filters, wraps and chain.
fn check_case(w: u32, h: u32, layers: u32, min: (GLenum, bool, u8), mag: GLenum, s: GLenum, t: GLenum) -> Words {
    let levels = deqp_levels(w, h);
    let what = format!("{w}x{h}x{layers} min 0x{:x} mag 0x{mag:x} wrap 0x{s:x}/0x{t:x}", min.0);
    set_params(min.0, mag, s, t);
    let b = draw_quad();
    assert_eq!(b.type_, GLES_TEXTYPE_2D_ARRAY_TWIDDLED, "{what}: the native array's copy is bound");
    assert_eq!(b.incomplete, 0, "{what}: complete");
    assert_eq!(
        (b.mip_filter, b.mip_levels as u32, b.min_linear, b.linear_filter),
        (min.2, levels, min.1 as u8, (mag == GL_LINEAR) as u8),
        "{what}: GL's whole chain and filters reach the back end"
    );
    let ws = words(&b);
    let want = Words {
        textype: 1,
        width: w,
        height: h,
        num_mip_levels: ws.num_mip_levels,
        depth: layers - 1,
        mipmaps_present: true,
        texaddr: b.base_gpu & DEV_MASK,
        layer: ws.layer,
        minlod: 0,
        maxlod: (levels - 1) * 64,
        magfilter: filter_word(mag == GL_LINEAR),
        minfilter: filter_word(min.1),
        mipfilter: min.2 == 2,
        addrmode_u: addrmode(s),
        addrmode_v: addrmode(t),
    };
    assert_eq!(ws, want, "{what}: the descriptor");
    assert!(ws.num_mip_levels >= levels, "{what}: the image word covers the chain: {ws:?}");
    assert_eq!(u64::from(ws.layer) * u64::from(layers), u64::from(b.bytes), "{what}: layers of the layer stride");

    /* every texel of every level of every layer where the words point */
    let mut bad = Vec::new();
    for k in 0..layers {
        for l in 0..levels {
            let (lw, lh) = gl_size(w, h, l);
            for y in 0..lh {
                for x in 0..lw {
                    let (got, want) = (read(&b, ws.texel_addr(k, l, x, y)), value(k, l, x, y));
                    if got != want && bad.len() < 4 {
                        bad.push(format!("layer {k} level {l} ({x}, {y}): {got:?}, want {want:?}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{what}: texels not where the descriptor points: {bad:#?}");
    ws
}

/// The model on hand-written words: dEQP's level counts, the 123x107 chain
/// (physical 128x128, 21845 texels a layer), the 3x7 level 1 twiddled over
/// 1x4.
#[test]
fn the_model_walks_the_deqp_extents() {
    assert_eq!((deqp_levels(123, 107), deqp_levels(3, 7)), (7, 3));
    let ws = Words {
        textype: 1,
        width: 123,
        height: 107,
        num_mip_levels: 8,
        depth: 6,
        mipmaps_present: true,
        texaddr: 0x1000,
        layer: 90112,
        minlod: 0,
        maxlod: 6 * 64,
        magfilter: 0,
        minfilter: 0,
        mipfilter: false,
        addrmode_u: 2,
        addrmode_v: 2,
    };
    assert_eq!(ws.texel_addr(0, 1, 0, 0), 0x1000 + 128 * 128 * 4);
    assert_eq!(ws.texel_addr(3, 6, 0, 0), 0x1000 + 3 * 90112 + (16384 + 4096 + 1024 + 256 + 64 + 16) * 4);
    let small = Words { width: 3, height: 7, texaddr: 0, layer: 4096, ..ws };
    /* level 1 is 1x3 over 1x4: y linear after level 0's 4x8 */
    assert_eq!(small.texel_addr(0, 1, 0, 2), (32 + 2) * 4);
    assert_eq!(small.texel_addr(0, 2, 0, 0), (32 + 8) * 4);
}

/// `combinations.*_mipmap_*`: the 123x107x7 array under each mipmap min
/// filter, both mag filters and the four clamp/mirror wrap pairs the
/// mustpass keeps. Each case binds the whole 7-level chain with its own
/// filter and wrap words.
#[test]
fn combinations_bind_the_whole_chain_with_their_filters_and_wraps() {
    const WRAPS: [(GLenum, GLenum); 4] = [
        (GL_CLAMP_TO_EDGE, GL_CLAMP_TO_EDGE),
        (GL_MIRRORED_REPEAT, GL_CLAMP_TO_EDGE),
        (GL_CLAMP_TO_EDGE, GL_MIRRORED_REPEAT),
        (GL_MIRRORED_REPEAT, GL_MIRRORED_REPEAT),
    ];
    on_powervr(|| {
        upload(123, 107, 7);
        for min in MIPMAP_MINS {
            for mag in [GL_NEAREST, GL_LINEAR] {
                for (s, t) in WRAPS {
                    check_case(123, 107, 7, min, mag, s, t);
                }
            }
        }
    });
}

/// `sizes.3x7x5_*_mipmap_*`: GL_REPEAT, mag LINEAR, each mipmap min filter;
/// the 3-level chain bound, level 1 (1x3) twiddled over 1x4.
#[test]
fn sizes_3x7x5_bind_the_whole_chain() {
    on_powervr(|| {
        upload(3, 7, 5);
        for min in MIPMAP_MINS {
            check_case(3, 7, 5, min, GL_LINEAR, GL_REPEAT, GL_REPEAT);
        }
    });
}

/// The non-mipmapped control: GL_LINEAR / GL_NEAREST on the same 123x107x7
/// array bind level 0 alone (these cases passed on the AM62P throughout).
#[test]
fn a_non_mipmapped_case_binds_level_0() {
    on_powervr(|| {
        upload(123, 107, 7);
        for min in [GL_NEAREST, GL_LINEAR] {
            set_params(min, GL_LINEAR, GL_CLAMP_TO_EDGE, GL_MIRRORED_REPEAT);
            let b = draw_quad();
            assert_eq!(b.type_, GLES_TEXTYPE_2D_ARRAY_TWIDDLED, "min 0x{min:x}: the native copy");
            assert_eq!(b.mip_filter, 0, "min 0x{min:x}: no mipmap filter");
            let ws = words(&b);
            assert!(!ws.mipfilter, "min 0x{min:x}: {ws:?}");
            for k in 0..7 {
                for (x, y) in [(0, 0), (122, 0), (0, 106), (122, 106), (61, 53)] {
                    assert_eq!(read(&b, ws.texel_addr(k, 0, x, y)), value(k, 0, x, y), "layer {k} ({x}, {y})");
                }
            }
        }
    });
}
