// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): a shadow look-up samples its depth texture through
//! a depth format, so the texture engine's compare takes effect.
//!
//! On the Armadillo-X2 (x2-gles3-rerun4, rule
//! tools/cts/x2-gles3-families/gc-shadow-wrong-value.txt) every
//! dEQP-GLES3 texture.shadow case gave back the depth texel itself, because
//! SAMP_CTRL0's COMPARE_ENABLE and COMPARE_FUNC have no effect on an R32F
//! format. Mesa's etnaviv samples depth as D16 / D24X8 (etnaviv_format.c:113,
//! 179-180) and compares there (etnaviv_texture_desc.c:112-113). A depth
//! texture is owned SUPER_TILED D24S8 storage (docs/notes/gc-tiled-storage.md,
//! `owned::depth_layout`); it is sampled in place through
//! `owned_desc::owned_descriptor`, whose descriptor names
//! `TEXTURE_FORMAT_D24X8` with and without a compare
//! (docs/notes/gc-shadow-compare.md section 9).
//!
//! The host read-back is black, so these tests draw through the GL API on a
//! stand-in OSAL, with owned storage switched on, and read the kick's
//! command stream (hypothesis H4 of the shadow trace: the emitted state, not
//! only the shader): slot 0's SAMP_CTRL0 compare bits for the bound
//! function, its descriptor's format, type and addressing, and the D24S8
//! words of the owned storage the descriptor's level 0 points at, for
//! `sampler2DShadow`, `samplerCubeShadow` and `sampler2DArrayShadow`; and
//! that a depth texture sampled without a compare names the same D24X8
//! format over the same words and sets no compare bit. The compared textures
//! are DEPTH_COMPONENT24 and DEPTH_COMPONENT16, the fixed-point depths this
//! route is for: a DEPTH_COMPONENT32F one compares in the shader instead,
//! unclamped (note section 10, tests/es3_shadow32f_gc.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_shadow_state_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_D24S8, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_CUBE};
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
use yakogl::vivante::depth_sample::GC_TEX_FORMAT_D24X8;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_lod_range_gc.rs) ---------------- */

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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let (ctx, was) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage: a depth texture is owned D24S8 */
        let was = owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        (c, was)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(was);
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
        assert_eq!(ok, 1, "the shader compiles: {text:?}");
        s
    }
}

/// A program whose fragment shader declares `sampler` as `s` and writes
/// `look` (a float) to every channel.
fn program(sampler: &str, look: &str) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {sampler} s;\nout vec4 o;\nvoid main() {{ o = vec4({look}); }}\n"
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// The texture's shape and its sampler in GLSL.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    D2,
    Cube,
    D2Array,
}

/// The depth format and its texels.
#[derive(Clone, Copy, Debug)]
enum Depth {
    /// DEPTH_COMPONENT32F, GL_FLOAT: texel `i` of each layer is
    /// `F32_TEXELS[i % 4]`. Under a compare it is not this route: its shadow
    /// look-ups compare in the shader (tests/es3_shadow32f_gc.rs).
    F32,
    /// DEPTH_COMPONENT24, GL_UNSIGNED_INT: the same depths as unsigned
    /// fractions (`U24_TEXELS`)
    U24,
    /// DEPTH_COMPONENT16, GL_UNSIGNED_SHORT: 0 and 0xffff alternating
    U16,
}

/// Depth values whose 24-bit unorm is exact: 0, 2^22, 2^23 and 2^24 - 1.
const F32_TEXELS: [f32; 4] = [0.0, 0.25, 0.5, 1.0];
/// Their D24X8 words: the 24-bit depth in bits 31..8, rounded to nearest.
const F32_WORDS: [u32; 4] = [0, 0x4000_0000, 0x8000_0000, 0xffff_ff00];
/// `F32_TEXELS` as DEPTH_COMPONENT24's GL_UNSIGNED_INT texels (v / (2^32 -
/// 1), which the GL core stores as the same floats).
const U24_TEXELS: [u32; 4] = [0, 0x4000_0000, 0x8000_0000, 0xffff_ffff];

/// The compare state of the draw.
#[derive(Clone, Copy, Debug)]
enum Compare {
    /// GL_TEXTURE_COMPARE_MODE GL_NONE (GL's default)
    None,
    /// GL_COMPARE_REF_TO_TEXTURE with this function, on the texture
    Texture(GLenum),
    /// on a sampler object bound to unit 0, the texture's mode GL_NONE
    Sampler(GLenum),
}

/// What one draw wrote for slot 0: SAMP_CTRL0, the descriptor's CONFIG0 and
/// CONFIG1, CONFIG0's HALIGN, and the 16 D24S8 words of each layer's 4x4
/// tile of the owned storage its level 0 points at.
struct Drawn {
    ctrl0: u32,
    config0: u32,
    config1: u32,
    texels: Vec<u32>,
}

const SIDE: i32 = 4;
const LAYERS: usize = 3;

/// A 4x4 depth texture of `shape` (6 faces, 3 layers or one), one level,
/// NEAREST, the compare state `cmp`, sampled by a shader `sampler` / `look`
/// in one quad.
fn draw_once(shape: Shape, depth: Depth, cmp: Compare, sampler: &str, look: &str) -> Drawn {
    let mut out = None;
    on_gc7000(|| {
        let p = program(sampler, look);
        let kicks0 = with_platform(|p| p.kicks.len());
        let n = (SIDE * SIDE) as usize;
        let f32s: Vec<f32> = (0..n * 6).map(|i| F32_TEXELS[i % 4]).collect();
        let u16s: Vec<u16> = (0..n * 6).map(|i| if i % 2 == 0 { 0 } else { 0xffff }).collect();
        let u24s: Vec<u32> = (0..n * 6).map(|i| U24_TEXELS[i % 4]).collect();
        let (internal, ty, data): (GLenum, GLenum, *const c_void) = match depth {
            Depth::F32 => (GL_DEPTH_COMPONENT32F, GL_FLOAT, f32s.as_ptr().cast()),
            Depth::U16 => (GL_DEPTH_COMPONENT16, GL_UNSIGNED_SHORT, u16s.as_ptr().cast()),
            Depth::U24 => (GL_DEPTH_COMPONENT24, GL_UNSIGNED_INT, u24s.as_ptr().cast()),
        };
        let target = match shape {
            Shape::D2 => GL_TEXTURE_2D,
            Shape::Cube => GL_TEXTURE_CUBE_MAP,
            Shape::D2Array => GL_TEXTURE_2D_ARRAY,
        };
        // SAFETY: plain GL calls; the images and QUAD are alive across them.
        unsafe {
            let mut t: GLuint = 0;
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glGenTextures(1, &mut t);
            glBindTexture(target, t);
            match shape {
                Shape::D2 => glTexImage2D(target, 0, internal as GLint, SIDE, SIDE, 0, GL_DEPTH_COMPONENT, ty, data),
                Shape::Cube => {
                    for face in 0..6 {
                        glTexImage2D(
                            GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                            0,
                            internal as GLint,
                            SIDE,
                            SIDE,
                            0,
                            GL_DEPTH_COMPONENT,
                            ty,
                            data,
                        );
                    }
                }
                Shape::D2Array => glTexImage3D(
                    target,
                    0,
                    internal as GLint,
                    SIDE,
                    SIDE,
                    LAYERS as GLsizei,
                    0,
                    GL_DEPTH_COMPONENT,
                    ty,
                    data,
                ),
            }
            no_error("upload");
            glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            match cmp {
                Compare::None => {}
                Compare::Texture(func) => {
                    glTexParameteri(target, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
                    glTexParameteri(target, GL_TEXTURE_COMPARE_FUNC, func as GLint);
                }
                Compare::Sampler(func) => {
                    let mut s: GLuint = 0;
                    glGenSamplers(1, &mut s);
                    glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                    glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                    glSamplerParameteri(s, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
                    glSamplerParameteri(s, GL_TEXTURE_COMPARE_FUNC, func as GLint);
                    glBindSampler(0, s);
                }
            }
            no_error("sampler state");
            glViewport(0, 0, 64, 64);
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            no_error("draw");
            glFinish();
            /* the unit's sampler binding outlives the context (the next
             * context of the same index finds it), so unbind it here */
            glBindSampler(0, 0);
        }
        let stream = with_platform(|p| (p.kicks.len() > kicks0).then(|| p.kicks.last().cloned().unwrap()));
        let stream = writes(&stream.expect("the draw produced a kick"));
        let last = |reg: u32| stream.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v);
        let ctrl0 = last(nte_descriptor_samp_ctrl0(0)).expect("the kick writes slot 0's SAMP_CTRL0");
        let addr = last(nte_descriptor_addr(0)).expect("the kick writes slot 0's descriptor address");
        let desc = words_at(u64::from(addr), GC_TEXDESC_BYTES / 4);
        let lod0 = desc[texdesc_lod_addr(0) as usize / 4];
        let (layers, type_) = match shape {
            Shape::D2 => (1, GLES_TEXTYPE_2D),
            Shape::Cube => (6, GLES_TEXTYPE_CUBE),
            Shape::D2Array => (LAYERS, GLES_TEXTYPE_2D_ARRAY),
        };
        let layout = owned::layout_of(type_, GLES_TEXFMT_D24S8, SIDE as u32, SIDE as u32, layers as u32, 1)
            .expect("a depth texture is owned");
        assert_eq!(layout.pad_x, owned::SUPER_PAD, "the depth layout is SUPER_TILED");
        let stride = u64::from(layout.level[0].layer_stride);
        /* a 4x4 level is one 4x4 tile, the first 64 bytes of a layer: its
         * words are in the linear order */
        let texels = (0..layers as u64).flat_map(|l| words_at(u64::from(lod0) + l * stride, n)).collect();
        out = Some(Drawn {
            ctrl0,
            config0: desc[GC_TEXDESC_CONFIG0 as usize / 4],
            config1: desc[GC_TEXDESC_CONFIG1 as usize / 4],
            texels,
        });
    });
    out.expect("the case ran")
}

/// SAMP_CTRL0's compare field: COMPARE_ENABLE and COMPARE_FUNC.
const COMPARE_BITS: u32 = GC_SAMP_COMPARE_ENABLE | samp_compare_func(7);

/// GL's eight functions in `compare_op` order, with Mesa's hardware value
/// (common_3d.xml.h:132-139, `TEXTURE_COMPARE_FUNC_*`).
const FUNCS: [(GLenum, u32); 8] = [
    (GL_NEVER, 7),
    (GL_LESS, 2),
    (GL_EQUAL, 4),
    (GL_LEQUAL, 0),
    (GL_GREATER, 3),
    (GL_NOTEQUAL, 5),
    (GL_GEQUAL, 1),
    (GL_ALWAYS, 6),
];

const FORMAT_FIELD: u32 = texdesc_format(0x1f);
const TYPE_FIELD: u32 = texdesc_type(0x7);
const ADDRESSING_FIELD: u32 = texdesc_addressing_mode(0x3);

/// The descriptor names `TEXTURE_FORMAT_D24X8` (a CONFIG0 format, no
/// FORMAT_EXT), TILED over HALIGN SUPER_TILED, of `hw_type`, and the swizzle (R, 0, 0, 1).
fn is_d24x8(d: &Drawn, hw_type: u32, what: &str) {
    assert_eq!(d.config0 & FORMAT_FIELD, texdesc_format(GC_TEX_FORMAT_D24X8), "{what}: CONFIG0 FORMAT D24X8");
    assert_eq!(d.config0 & TYPE_FIELD, texdesc_type(hw_type), "{what}: CONFIG0 TYPE");
    assert_eq!(d.config0 & ADDRESSING_FIELD, texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED), "{what}: tiled storage");
    assert_eq!(
        d.config1 & texdesc_halign(0x7),
        texdesc_halign(GC_TEXTURE_HALIGN_SUPER_TILED),
        "{what}: HALIGN SUPER_TILED"
    );
    assert_eq!(d.config1 & texdesc_format_ext(0x3f), 0, "{what}: no FORMAT_EXT");
    let swizzle = texdesc_swizzle_r(7) | texdesc_swizzle_g(7) | texdesc_swizzle_b(7) | texdesc_swizzle_a(7);
    assert_eq!(
        d.config1 & swizzle,
        texdesc_swizzle_r(GC_SWIZZLE_R)
            | texdesc_swizzle_g(GC_SWIZZLE_0)
            | texdesc_swizzle_b(GC_SWIZZLE_0)
            | texdesc_swizzle_a(GC_SWIZZLE_1),
        "{what}: GL's (d, 0, 0, 1)"
    );
}

/// The compare field holds COMPARE_ENABLE and `hw`.
fn compares_with(d: &Drawn, hw: u32, what: &str) {
    assert_eq!(d.ctrl0 & COMPARE_BITS, GC_SAMP_COMPARE_ENABLE | samp_compare_func(hw), "{what}: 0x{:08x}", d.ctrl0);
}

/// Every layer of a 4x4 level is one 4x4 tile, so the storage's words are in
/// the linear order, `F32_WORDS[i % 4]`, the stencil byte 0.
fn holds_f32_words(d: &Drawn, what: &str) {
    let want: Vec<u32> = (0..d.texels.len()).map(|i| F32_WORDS[i % 4]).collect();
    assert_eq!(d.texels, want, "{what}: the D24S8 words of 0, 0.25, 0.5, 1");
}

const LOOK_2D: (&str, &str) = ("sampler2DShadow", "texture(s, vec3(0.5, 0.5, 0.5))");
const LOOK_CUBE: (&str, &str) = ("samplerCubeShadow", "texture(s, vec4(1.0, 0.0, 0.0, 0.5))");
const LOOK_ARRAY: (&str, &str) = ("sampler2DArrayShadow", "texture(s, vec4(0.5, 0.5, 1.0, 0.5))");

#[test]
fn sampler2d_shadow_samples_d24x8_with_the_bound_function() {
    for (func, hw) in FUNCS {
        let d = draw_once(Shape::D2, Depth::U24, Compare::Texture(func), LOOK_2D.0, LOOK_2D.1);
        let what = format!("sampler2DShadow, GL 0x{func:04x}");
        compares_with(&d, hw, &what);
        is_d24x8(&d, GC_TEX_TYPE_2D, &what);
        holds_f32_words(&d, &what);
    }
}

#[test]
fn sampler_cube_shadow_samples_d24x8_with_the_bound_function() {
    for (func, hw) in [(GL_LESS, 2), (GL_GEQUAL, 1)] {
        let d = draw_once(Shape::Cube, Depth::U24, Compare::Texture(func), LOOK_CUBE.0, LOOK_CUBE.1);
        let what = format!("samplerCubeShadow, GL 0x{func:04x}");
        compares_with(&d, hw, &what);
        is_d24x8(&d, GC_TEX_TYPE_CUBE_MAP, &what);
        holds_f32_words(&d, &what);
    }
}

#[test]
fn sampler2d_array_shadow_samples_d24x8_with_the_bound_function() {
    let d = draw_once(Shape::D2Array, Depth::U24, Compare::Texture(GL_GREATER), LOOK_ARRAY.0, LOOK_ARRAY.1);
    compares_with(&d, 3, "sampler2DArrayShadow");
    is_d24x8(&d, GC_TEX_TYPE_3D, "sampler2DArrayShadow");
    assert_ne!(d.config1 & GC_TEXDESC_TEXTURE_ARRAY, 0, "sampler2DArrayShadow: CONFIG1 TEXTURE_ARRAY");
    holds_f32_words(&d, "sampler2DArrayShadow");
}

#[test]
fn a_depth_component16_texture_keeps_its_16_bits_in_d24x8() {
    /* 0 and 0xffff: 0 and 1.0 as depths, 0 and 2^24 - 1 in the D24 words */
    let d = draw_once(Shape::D2, Depth::U16, Compare::Texture(GL_LEQUAL), LOOK_2D.0, LOOK_2D.1);
    compares_with(&d, 0, "DEPTH_COMPONENT16");
    is_d24x8(&d, GC_TEX_TYPE_2D, "DEPTH_COMPONENT16");
    let want: Vec<u32> = (0..16).map(|i| if i % 2 == 0 { 0 } else { 0xffff_ff00 }).collect();
    assert_eq!(d.texels, want);
}

#[test]
fn a_sampler_object_s_compare_takes_the_depth_format_too() {
    /* the texture's mode is GL_NONE; the sampler object's REF_TO_TEXTURE
     * and GL_GREATER replace it (es3::sampler_compare) */
    let d = draw_once(Shape::D2, Depth::U24, Compare::Sampler(GL_GREATER), LOOK_2D.0, LOOK_2D.1);
    compares_with(&d, 3, "a sampler object's GL_GREATER");
    is_d24x8(&d, GC_TEX_TYPE_2D, "a sampler object's GL_GREATER");
    holds_f32_words(&d, "a sampler object's GL_GREATER");
}

#[test]
fn a_depth_sample_without_a_compare_is_d24x8_and_sets_no_compare() {
    /* GL_NONE: the look-up returns the depth itself, from the same owned
     * D24S8 storage through the same D24X8 format (no R32F copy) */
    for (shape, sampler, look, ty) in [
        (Shape::D2, "sampler2D", "texture(s, vec2(0.5, 0.5)).r", GC_TEX_TYPE_2D),
        (Shape::Cube, "samplerCube", "texture(s, vec3(1.0, 0.0, 0.0)).r", GC_TEX_TYPE_CUBE_MAP),
    ] {
        let d = draw_once(shape, Depth::F32, Compare::None, sampler, look);
        let what = format!("{sampler} of a depth texture, GL_NONE");
        assert_eq!(d.ctrl0 & COMPARE_BITS, 0, "{what}: no compare bit, 0x{:08x}", d.ctrl0);
        is_d24x8(&d, ty, &what);
        holds_f32_words(&d, &what);
    }
}
