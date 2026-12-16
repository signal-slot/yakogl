// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (AM62P): the levels of a non-power-of-two 2D array sampled
//! through the native array (`gl::native_array`, `pvr_native_array`, on by
//! default since 02c5c9af), pinned layer by layer and level by level
//! (dEQP-GLES3 `texture.specification.basic_teximage3d.*_2d_array` 57x44x5,
//! `texture.filtering.2d_array.sizes.3x7x5_*_mipmap_linear`,
//! `texstorage3d.format.*_2d_array` 57x44x5, `texstorage3d.size.
//! 2d_array_57x63x5_2_levels`, `texsubimage3d_depth.*_2d_array`; cause K4 of
//! docs/es3/texture-failure-map.md 2.2.1) beside a power-of-two control
//! (64x32x3, 2 and 7 levels).
//!
//! Each case uploads the layers with a distinct value for every (layer,
//! level, x, y), draws one quad through a `sampler2DArray` with
//! NEAREST_MIPMAP_NEAREST on a stand-in back end with the PowerVR's flags,
//! takes the texture bind the draw hands the back end and the descriptor
//! the PowerVR back end builds from it
//! (`yakogl::pvr::backend::texture_descriptor`), and then reads the bytes
//! through a model of the TPU that knows only those words:
//!
//! - IMAGE_WORD0 (texstate.xml): textype at [0:2] (2D = 1), width - 1 at
//!   [34:47], height - 1 at [48:61], one layer's API extent;
//! - the twiddled IMAGE_WORD1: num_mip_levels at [0:3], depth (layers - 1)
//!   at [4:14], mipmaps_present at [15], texaddr (>> 2) at [16:53];
//! - image meta dword 4: one layer's bytes (the shader's layer stride,
//!   PCO_IMAGE_META_LAYER_SIZE);
//! - SAMPLER_WORD0: minlod at [13:22], maxlod at [23:32] (u4.6).
//!
//! The layout the model walks is Mesa 26.2.1 pvr's for a twiddled image
//! (`pvr_image.c`, not vendored; the rules gl/native_array.rs cites): the
//! physical extent is the API extent rounded up to a power of two per
//! axis, level l takes u_minify(physical, l) per axis, the levels follow
//! each other from the layer's start, and layer k starts k layer strides
//! from texaddr. Inside its level, a texel sits in twiddled order (y the low
//! bit, the longer axis' remaining bits linear above the interleave) over
//! the level's OWN extent, u_minify(API extent, l) rounded up to a power of
//! two per axis, which is narrower than the physical level when halving a
//! NPOT side lost a bit (57x44's level 4: 3x2, twiddled over 4x2 in a 4x4
//! level). A NEAREST_MIPMAP_NEAREST look-up at an
//! integer LOD L reads level min(L, maxlod, num_mip_levels - 1), or level
//! 0 without mipmaps_present.
//!
//! What it pins (k4-array-design, plan #400; docs/notes/
//! pvr-npot-array-levels.md). The native copy's layout is Mesa's for the
//! NPOT extent: level 0 of the 57x44 array lands where the descriptor
//! points on every layer, and gl/native_array.rs needs no change. The
//! failures are upstream of the copy: the GL core kept ONE level of
//! storage for an uncompressed NPOT array on the PowerVR (src/gl/texture.rs
//! `npot_mip_chains` is false for stacked layers without native layers,
//! and `stacked_decoded_array` held the chain of a decoded ETC2 array
//! only), so a level above 0 was recorded and its texels dropped, the
//! texture had `levels` 1, and every LOD read level 0. Such an array now
//! holds its chain laid out packed (texture.rs `packed_npot_array`: grown
//! on the glTexImage3D level path and by glGenerateMipmap, laid out whole
//! by glTexStorage3D), which the native copy re-lays level by level; a
//! stacked-array program (`pvr_native_array` off) samples level 0 alone
//! (gl/draw.rs), as its power-of-two-stepped walk of the stacked image
//! cannot find the packed levels (`a_stacked_array_program_samples_level_0_alone`).
//!
//! The copy then still twiddled a level over level 0's physical extent
//! halved, and this model walked the same order, so the two agreed on a
//! wrong placement (family pvr-npot-array-level-twiddle: 3x7x5's level 1 and
//! 57x44's level 4 on the AM62P). gl/native_array.rs now twiddles each level
//! over its own extent rounded up, and
//! `npot_array_levels_are_twiddled_over_their_own_size` pins the byte
//! offsets from hand-written tables, not from either walk.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_npot_array_chain
//! ```
//!
//! Needs the in-process compiler (the quad's programs are not in the
//! offline table). Compiles to nothing under report-es2: the cases are ES
//! 3.0's (glTexImage3D, glTexStorage3D, sampler2DArray). The tools/check.sh
//! rows that run it are the test rows of the host-test,gpu-powervr,
//! shaderc-online configurations, which run every target of tests/.
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_2D_ARRAY_TWIDDLED,
};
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
    name: c"pvr npot array stand-in".as_ptr() as *const c_char,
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

const VS: &str = "#version 300 es\nin vec4 p;\nout vec2 v;\nvoid main() { v = p.xy * 0.5 + 0.5; gl_Position = p; }\n";
const FS: &str = "#version 300 es\nprecision mediump float;\nuniform mediump sampler2DArray s;\nin vec2 v;\n\
                  out vec4 o;\nvoid main() { o = texture(s, vec3(v, 2.0)); }\n";
static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One quad sampling the array on unit 0; the bind the back end was handed.
fn draw_quad(fs: &str) -> GlesTextureBind {
    *BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("the quad");
    BIND_SLOT.lock().unwrap_or_else(|e| e.into_inner()).take().expect("the quad was drawn with a texture").0
}

/* ---- the arrays ------------------------------------------------------------------ */

/// How the case specifies its levels (the texture.specification groups).
#[derive(Clone, Copy, Debug)]
enum Spec {
    /// glTexImage3D per level (basic_teximage3d).
    Image,
    /// glTexStorage3D, then glTexSubImage3D of each whole level
    /// (texstorage3d.format, texstorage3d.size).
    Storage,
    /// glTexImage3D of every level with zeros, then glTexSubImage3D of each
    /// level in two halves of its layers (basic_texsubimage3d).
    SubImage,
    /// glTexImage3D of level 0, then glGenerateMipmap (no dEQP group; the
    /// same storage path). Its levels >= 1 are box-filtered, so only level
    /// 0 and the level count are checked texel by texel.
    Generate,
}

const SPECS: [Spec; 3] = [Spec::Image, Spec::Storage, Spec::SubImage];
const BPP: usize = 4;

/// GL's extent of level `l`: max(side >> l, 1) per axis; the layers stay.
fn gl_size(w: u32, h: u32, l: u32) -> (u32, u32) {
    ((w >> l).max(1), (h >> l).max(1))
}

/// The RGBA8 value uploaded for texel (x, y) of `layer`, level `l`: no two
/// (layer, level) pairs share the first byte, and inside a level x and y
/// tell the texel apart.
fn value(layer: u32, l: u32, x: u32, y: u32) -> [u8; 4] {
    [(layer * 16 + l + 1) as u8, x as u8, y as u8, 0xA5]
}

/// Layers `k0..k1` of level `l`, RGBA8, UNPACK_ALIGNMENT 1.
fn texels(w: u32, h: u32, l: u32, k0: u32, k1: u32) -> Vec<u8> {
    let (lw, lh) = gl_size(w, h, l);
    (k0..k1).flat_map(|k| (0..lh).flat_map(move |y| (0..lw).flat_map(move |x| value(k, l, x, y)))).collect()
}

fn upload_array(w: u32, h: u32, layers: u32, levels: u32, spec: Spec) -> GLuint {
    let mut name: GLuint = 0;
    let sub = |l: u32, k0: u32, k1: u32| {
        let px = texels(w, h, l, k0, k1);
        let (lw, lh) = gl_size(w, h, l);
        // SAFETY: `px` is the (k1 - k0) layers of lw x lh texels named.
        unsafe {
            glTexSubImage3D(
                GL_TEXTURE_2D_ARRAY,
                l as GLint,
                0,
                0,
                k0 as GLint,
                lw as GLsizei,
                lh as GLsizei,
                (k1 - k0) as GLsizei,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr().cast(),
            )
        };
    };
    let image = |l: u32, px: &[u8]| {
        let (lw, lh) = gl_size(w, h, l);
        // SAFETY: `px` is the level's layers x lw x lh texels.
        unsafe {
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
            )
        };
    };
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D_ARRAY, name);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        /* a chain short of 1x1 is complete up to its last level (the
         * 2-level cases) */
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAX_LEVEL, levels as GLint - 1);
        if matches!(spec, Spec::Storage) {
            glTexStorage3D(
                GL_TEXTURE_2D_ARRAY,
                levels as GLsizei,
                GL_RGBA8,
                w as GLsizei,
                h as GLsizei,
                layers as GLsizei,
            );
        }
    }
    for l in 0..levels {
        let (lw, lh) = gl_size(w, h, l);
        match spec {
            Spec::Image => image(l, &texels(w, h, l, 0, layers)),
            Spec::Storage => sub(l, 0, layers),
            Spec::SubImage => {
                image(l, &vec![0u8; (lw * lh * layers) as usize * BPP]);
                sub(l, 0, layers / 2);
                sub(l, layers / 2, layers);
            }
            Spec::Generate => {
                if l == 0 {
                    image(0, &texels(w, h, 0, 0, layers));
                    // SAFETY: plain GL call.
                    unsafe { glGenerateMipmap(GL_TEXTURE_2D_ARRAY) };
                }
            }
        }
        no_error(&format!("{spec:?} {w}x{h}x{layers}: level {l}"));
    }
    name
}

/* ---- the TPU's view, from the descriptor alone ----------------------------------- */

/// The fields of the descriptor the model walks.
#[derive(Debug)]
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
}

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
    }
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
    /// The physical extent: the API extent rounded up to a power of two.
    fn phys(&self) -> (u32, u32) {
        (self.width.next_power_of_two(), self.height.next_power_of_two())
    }

    /// The level a NEAREST_MIPMAP_NEAREST look-up at integer LOD `lod` reads.
    fn level_at(&self, lod: u32) -> u32 {
        if !self.mipmaps_present {
            return 0;
        }
        ((lod * 64).clamp(self.minlod, self.maxlod) / 64).min(self.num_mip_levels.max(1) - 1)
    }

    /// The address of texel (x, y) of level `l` of `layer`: the level's
    /// offset in the physical chain, the texel twiddled over the level's own
    /// extent rounded up to a power of two.
    fn texel_addr(&self, layer: u32, l: u32, x: u32, y: u32) -> u64 {
        let (pw, ph) = self.phys();
        let before: u32 = (0..l).map(|k| (pw >> k).max(1) * (ph >> k).max(1)).sum();
        let (lw, lh) = gl_size(self.width, self.height, l);
        let at = before + twiddle(x, y, lw.next_power_of_two(), lh.next_power_of_two());
        self.texaddr + u64::from(layer) * u64::from(self.layer) + u64::from(at) * BPP as u64
    }
}

/// The 40 bits of a device address texaddr holds (texstate.xml: [16:53],
/// shift 2). The stand-in's addresses are host pointers, wider than that.
const DEV_MASK: u64 = (1 << 40) - 1;

/// The 4 bytes at device address `a` (40 bits, as the TPU sees it) of the
/// copy bound in `b`: the stand-in OSAL's CPU pointer, its high bits put
/// back from the bind.
fn read(b: &GlesTextureBind, a: u64) -> [u8; 4] {
    let host = (b.base_gpu & !DEV_MASK) | a;
    assert!(host >= b.base_gpu && host + BPP as u64 <= b.base_gpu + u64::from(b.bytes), "0x{a:x} is outside the copy");
    // SAFETY: inside the copy the draw bound, which lives in the native
    // array's cache while the context does.
    unsafe { *(host as *const [u8; 4]) }
}

/// The draw's bind of a `w x h x layers` array of `levels` levels and its
/// words, with the checks every case shares: the native array's layers at
/// the API extent, texaddr the copy.
fn bound(w: u32, h: u32, layers: u32, levels: u32, spec: Spec) -> (GlesTextureBind, Words) {
    upload_array(w, h, layers, levels, spec);
    let b = draw_quad(FS);
    let what = format!("{spec:?} {w}x{h}x{layers} x{levels}");
    assert_eq!(b.type_, GLES_TEXTYPE_2D_ARRAY_TWIDDLED, "{what}: the native array's copy is bound");
    assert_eq!(b.incomplete, 0, "{what}: complete");
    let ws = words(&b);
    assert_eq!((ws.textype, ws.width, ws.height, ws.depth), (1, w, h, layers - 1), "{what}: {ws:?}");
    assert_eq!(u64::from(ws.layer) * u64::from(layers), u64::from(b.bytes), "{what}: layers of the layer stride");
    assert_eq!(ws.layer % 4096, 0, "{what}: layers on 4 KiB boundaries");
    assert_eq!(ws.texaddr, b.base_gpu & DEV_MASK, "{what}: texaddr is the copy");
    (b, ws)
}

/// Every texel of levels `0..upto` of every layer read through the words:
/// the mismatches, counted, with the first few named.
fn misplaced(b: &GlesTextureBind, ws: &Words, w: u32, h: u32, layers: u32, upto: u32) -> (u32, Vec<String>) {
    let (mut bad, mut first) = (0u32, Vec::new());
    for k in 0..layers {
        for l in 0..upto {
            let (lw, lh) = gl_size(w, h, l);
            for y in 0..lh {
                for x in 0..lw {
                    let (got, want) = (read(b, ws.texel_addr(k, l, x, y)), value(k, l, x, y));
                    if got != want {
                        bad += 1;
                        if first.len() < 4 {
                            first.push(format!("layer {k} level {l} ({x}, {y}): {got:?}, want {want:?}"));
                        }
                    }
                }
            }
        }
    }
    (bad, first)
}

/// Every GL level of every layer lands where the descriptor points.
fn every_level_lands(w: u32, h: u32, layers: u32, levels: u32, spec: Spec) {
    on_powervr(|| {
        let (b, ws) = bound(w, h, layers, levels, spec);
        let what = format!("{spec:?} {w}x{h}x{layers} x{levels}");
        assert_eq!((b.mip_filter, b.mip_levels as u32), (1, levels), "{what}: GL's chain reaches the back end");
        assert!(ws.mipmaps_present && ws.num_mip_levels >= levels, "{what}: the image word holds the chain: {ws:?}");
        let (bad, first) = misplaced(&b, &ws, w, h, layers, levels);
        assert_eq!(bad, 0, "{what}: texels not where the descriptor points: {first:#?}");
    });
}

/// A look-up at each LOD 0..levels reads that level's texels on every
/// layer (the centre and the four corners of the level), and a LOD past the
/// chain reads its last level.
fn each_level_samples_its_colour(w: u32, h: u32, layers: u32, levels: u32, spec: Spec) {
    on_powervr(|| {
        let (b, ws) = bound(w, h, layers, levels, spec);
        let what = format!("{spec:?} {w}x{h}x{layers} x{levels}");
        for lod in 0..levels + 2 {
            let want_l = lod.min(levels - 1);
            let l = ws.level_at(lod);
            assert_eq!(l, want_l, "{what}: LOD {lod} reads level {want_l}: {ws:?}");
            let (lw, lh) = gl_size(w, h, l);
            for k in 0..layers {
                for (x, y) in [(lw / 2, lh / 2), (0, 0), (lw - 1, 0), (0, lh - 1), (lw - 1, lh - 1)] {
                    let got = read(&b, ws.texel_addr(k, l, x, y));
                    assert_eq!(got, value(k, want_l, x, y), "{what}: LOD {lod} layer {k} ({x}, {y})");
                }
            }
        }
    });
}

/* ---- the model itself ------------------------------------------------------------ */

/// The walk on hand-written words: the rectangular twiddle, a 57x44
/// layer's physical chain 64x64 .. 1x1 (5461 texels, 4 KiB aligned: 24576
/// bytes), the LOD clamp.
#[test]
fn the_model_walks_mesas_twiddled_chain() {
    assert_eq!(twiddle(1, 0, 2, 2), 2);
    assert_eq!(twiddle(0, 1, 2, 2), 1);
    assert_eq!(twiddle(3, 5, 8, 8), 0b01_10_11);
    /* 8x2: one interleaved bit pair, then x's two remaining bits */
    assert_eq!(twiddle(5, 1, 8, 2), 0b1011);
    assert_eq!(twiddle(0, 3, 2, 4), 0b101);
    let ws = Words {
        textype: 1,
        width: 57,
        height: 44,
        num_mip_levels: 7,
        depth: 4,
        mipmaps_present: true,
        texaddr: 0x1000,
        layer: (5461 * 4u32).next_multiple_of(4096),
        minlod: 0,
        maxlod: 5 * 64,
    };
    assert_eq!((ws.phys(), ws.layer), ((64, 64), 24576));
    assert_eq!(ws.texel_addr(0, 1, 0, 0), 0x1000 + 64 * 64 * 4);
    assert_eq!(ws.texel_addr(2, 5, 0, 0), 0x1000 + 2 * 24576 + (4096 + 1024 + 256 + 64 + 16) * 4);
    /* level 4 is 3x2, twiddled over 4x2 (not the 4x4 physical level):
     * (2, 1) is the sixth texel */
    assert_eq!(ws.texel_addr(0, 4, 2, 1), 0x1000 + (4096 + 1024 + 256 + 64 + 5) * 4);
    assert_eq!((ws.level_at(3), ws.level_at(9)), (3, 5), "clamped to maxlod");
    assert_eq!(Words { mipmaps_present: false, ..ws }.level_at(3), 0);
}

/* ---- the power-of-two control (64x32x3: passes on the native-array arm) ---------- */

#[test]
fn pot_array_every_level_lands_where_the_descriptor_points() {
    for spec in SPECS {
        for levels in [2, 7] {
            every_level_lands(64, 32, 3, levels, spec);
        }
    }
}

#[test]
fn pot_array_each_level_samples_its_colour() {
    for spec in SPECS {
        for levels in [2, 7] {
            each_level_samples_its_colour(64, 32, 3, levels, spec);
        }
    }
}

/* ---- the non-power-of-two extents (57x44x5, 57x63x5) ----------------------------- */

/// The K4 sizes: basic_teximage3d / basic_texsubimage3d / texstorage3d.format
/// use 57x44x5 with the full chain (6 levels), texstorage3d.size
/// 57x63x5 with 2.
const NPOT: [(u32, u32, u32, u32); 3] = [(57, 44, 5, 6), (57, 44, 5, 2), (57, 63, 5, 2)];

/// Level 0 of each NPOT array, every texel of every layer, where the
/// descriptor points: the copy's NPOT placement (the 57x44 layer in the
/// top-left of its 64x64 physical layer, twiddled over 64x64) is the TPU's.
#[test]
fn npot_array_level_0_lands_where_the_descriptor_points() {
    for spec in SPECS {
        for (w, h, layers, levels) in NPOT {
            on_powervr(|| {
                let (b, ws) = bound(w, h, layers, levels, spec);
                let (bad, first) = misplaced(&b, &ws, w, h, layers, 1);
                assert_eq!(bad, 0, "{spec:?} {w}x{h}x{layers} x{levels} level 0: {first:#?}");
            });
        }
    }
}

/// Every GL level of every layer of the NPOT arrays lands where the
/// descriptor points: the GL core holds the chain (texture.rs
/// `packed_npot_array`) and the copy re-lays each level into the layer's
/// physical chain. Until it held the chain, levels >= 1 had no texels.
#[test]
fn npot_array_every_level_lands_where_the_descriptor_points() {
    for spec in SPECS {
        for (w, h, layers, levels) in NPOT {
            every_level_lands(w, h, layers, levels, spec);
        }
    }
}

/// A look-up at each LOD reads that level of the NPOT array (it read level
/// 0 at every LOD while the GL core kept one level).
#[test]
fn npot_array_each_level_samples_its_colour() {
    for spec in SPECS {
        for (w, h, layers, levels) in NPOT {
            each_level_samples_its_colour(w, h, layers, levels, spec);
        }
    }
}

/// glGenerateMipmap of a 57x44x5 array grows the packed chain: the bind
/// carries all 6 levels and level 0 is where the descriptor points.
#[test]
fn npot_array_generate_mipmap_holds_the_chain() {
    on_powervr(|| {
        let (b, ws) = bound(57, 44, 5, 6, Spec::Generate);
        assert_eq!((b.mip_filter, b.mip_levels), (1, 6), "the generated chain reaches the back end");
        assert!(ws.mipmaps_present && ws.num_mip_levels >= 6, "{ws:?}");
        let (bad, first) = misplaced(&b, &ws, 57, 44, 5, 1);
        assert_eq!(bad, 0, "level 0: {first:#?}");
        /* level 5 (1x1) of layer k: not level 0's texel (0, 0), which is what
         * every LOD read while the chain was one level */
        for k in 0..5 {
            assert_ne!(read(&b, ws.texel_addr(k, 5, 0, 0)), value(k, 0, 0, 0), "layer {k} level 5 is its own");
        }
    });
}

/* ---- a stacked-array program over the held chain --------------------------------- */

/// A program compiled with the native array off samples the stacked image
/// (`pvr_arrUV`), whose descriptor walks level l at the power-of-two step
/// of the stacked height, not where the packed chain keeps it: such a draw
/// is handed the 57x44x5 array as one level (no mipmap filter), the
/// storage itself, level 0's five layers stacked.
#[test]
fn a_stacked_array_program_samples_level_0_alone() {
    const FS_STACKED: &str = "#version 300 es\nprecision mediump float;\nuniform mediump sampler2DArray s;\n\
                              in vec2 v;\nout vec4 o;\nvoid main() { o = texture(s, vec3(v, 2.0)) * 1.0; }\n";
    for spec in SPECS {
        on_powervr(|| {
            struct Default;
            impl Drop for Default {
                fn drop(&mut self) {
                    yakogl::shaderc::pvr_set_native_array(yakogl::shaderc::PVR_NATIVE_ARRAY_DEFAULT);
                }
            }
            let _default = Default;
            yakogl::shaderc::pvr_set_native_array(0);
            upload_array(57, 44, 5, 6, spec);
            let b = draw_quad(FS_STACKED);
            let what = format!("{spec:?} 57x44x5 x6, stacked program");
            assert_eq!(b.type_, GLES_TEXTYPE_2D_ARRAY, "{what}: the stacked image is bound");
            assert_eq!(b.incomplete, 0, "{what}: complete");
            assert_eq!((b.mip_filter, b.mip_levels), (0, 1), "{what}: level 0 alone");
            for k in 0..5u32 {
                for (x, y) in [(0u32, 0u32), (56, 0), (0, 43), (56, 43), (28, 22)] {
                    let at = ((k * 44 + y) * b.stride_texels + x) as usize * BPP;
                    // SAFETY: inside level 0 of the texture's storage, which
                    // the bind names and the context keeps.
                    let got = unsafe { *(b.cpu as *const u8).add(at).cast::<[u8; 4]>() };
                    assert_eq!(got, value(k, 0, x, y), "{what}: layer {k} ({x}, {y})");
                }
            }
        });
    }
}

/* ---- each NPOT level twiddled over its own extent -------------------------------- */

/// The texel index of each (level, x, y) inside one layer of the copy,
/// written out by hand from Mesa's order (each level at its offset in the
/// physical chain, its texels twiddled over the level's own extent rounded
/// up to a power of two per axis: y the low bit, x the next, the longer
/// axis' remaining bits linear above), never from a twiddle function.
///
/// 3x7: physical 4x8, levels 4x8 (32 texels), 2x4 (8), 1x2, 1x1.
/// - level 0 is 3x7 over 4x8: two interleaved bit pairs, then y >> 2 at
///   bit 4;
/// - level 1 is 1x3 over 1x4: y linear (over the physical 2x4 it would be
///   0, 1, 4: y's bit 1 above the x bit);
/// - level 2 is 1x1 at 32 + 8.
const ORDER_3X7: [(u32, u32, u32, u32); 9] = [
    (0, 0, 0, 0),
    (0, 1, 0, 2),
    (0, 2, 1, 9),
    (0, 0, 4, 16),
    (0, 2, 6, 28),
    (1, 0, 0, 32),
    (1, 0, 1, 33),
    (1, 0, 2, 34),
    (2, 0, 0, 40),
];

/// 57x44: physical 64x64; levels 4096, 1024, 256, 64, 16, 4 texels, so
/// level 4 starts at 5440. Level 4 is 3x2, twiddled over 4x2 (over the
/// physical 4x4, (2, 0) and (2, 1) would sit at 8 and 9); level 5 (1x1) at
/// 5456. Level 3 is 7x5 over 8x8, as the physical level.
const ORDER_57X44: [(u32, u32, u32, u32); 9] = [
    (3, 6, 4, 4096 + 1024 + 256 + 0b11_10_00),
    (4, 0, 0, 5440),
    (4, 0, 1, 5441),
    (4, 1, 0, 5442),
    (4, 1, 1, 5443),
    (4, 2, 0, 5444),
    (4, 2, 1, 5445),
    (5, 0, 0, 5456),
    (0, 1, 1, 3),
];

/// The bytes of each NPOT level of every layer sit at the hand-written
/// texel index of `ORDER_3X7` / `ORDER_57X44`: the dEQP 3x7x5 array (3
/// levels) and the 57x44x5 one (6). Failed while the copy twiddled level l
/// over level 0's physical extent halved.
#[test]
fn npot_array_levels_are_twiddled_over_their_own_size() {
    for spec in SPECS {
        for (w, h, layers, levels, order) in [(3, 7, 5, 3, &ORDER_3X7), (57, 44, 5, 6, &ORDER_57X44)] {
            on_powervr(|| {
                let (b, ws) = bound(w, h, layers, levels, spec);
                let what = format!("{spec:?} {w}x{h}x{layers} x{levels}");
                assert_eq!((b.mip_filter, b.mip_levels as u32), (1, levels), "{what}: the chain is bound");
                for k in 0..layers {
                    for &(l, x, y, i) in order.iter() {
                        let a = ws.texaddr + u64::from(k) * u64::from(ws.layer) + u64::from(i) * BPP as u64;
                        assert_eq!(
                            read(&b, a),
                            value(k, l, x, y),
                            "{what}: layer {k} level {l} ({x}, {y}) at texel {i}"
                        );
                    }
                }
            });
        }
    }
}
