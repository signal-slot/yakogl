// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): dEQP-GLES3
//! `texture.specification.random_teximage2d.cube_7`, the one random
//! specification case that failed on the X2 at image 05769bf2
//! (`tools/cts/x2-gles3-families/gc-spec-random-cube-7.txt`, issue #24).
//!
//! The case's name carries no format. dEQP picks it with `de::Random(9)`
//! over the 49 colour formats of es3fTextureSpecificationTests.cpp (ten 2D
//! cases first, three draws each, then the cubes, two draws each): cube_7 is
//! GL_RGBA32I, 8x8, four levels. Its 24 level-face images are uploaded with
//! glTexImage2D in an order `de::Random(deStringHash("cube_7"))` shuffles
//! (Fisher-Yates), so level 0 is not the first image and the 1x1 level comes
//! long before the last level-0 face. At 05769bf2 RGBA32I had no storage
//! class on the GC (not in GC_SAMPLED_TEXFMTS), so every glTexImage2D of the
//! case was GL_INVALID_OPERATION and the draw sampled an incomplete texture
//! ("Image comparison failed"); the class joined the mask with 8f019daec,
//! sampled as two G32R32I planes (docs/notes/gc-128bit-texture-sampling.md).
//!
//! This file pins, on the stand-in OSAL of tests/es3_wide128_layers_gc.rs:
//!
//! - the pick: seed 9 gives cube_7 the format index of GL_RGBA32I and size
//!   8, and the upload order is the shuffled one (dEQP's xorshift, re-done
//!   here);
//! - every glTexImage2D of that order is taken (no GL error), the texture is
//!   complete, and a draw with an `isamplerCube` builds the descriptor pair
//!   (G32R32I, 8x8, four levels, plane 1 after the six faces of plane 0);
//! - every texel of every face of every level is in the tiled copy, R,G in
//!   plane 0 and B,A in plane 1, with values over the whole int32 range.
//!
//! The host OSAL keeps the command stream and reads every pixel black, so
//! the host dEQP verdict says nothing; the pixels are the board's to say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_spec_cube7_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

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
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

const COMMON_3D: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/common_3d.xml.h"));

/// The value of `#define <name>` in the vendored common_3d.xml.h.
fn rnndb(name: &str) -> u32 {
    let line = COMMON_3D
        .lines()
        .find(|l| l.starts_with("#define") && l.split_whitespace().nth(1) == Some(name))
        .unwrap_or_else(|| panic!("{name} is in common_3d.xml.h"));
    let v = line.split_whitespace().nth(2).expect("a value");
    u32::from_str_radix(v.trim_start_matches("0x"), 16).expect("hex")
}

/* ---- dEQP's pick (es3fTextureSpecificationTests.cpp, deRandom.c) -------- */

/// `colorFormats[]` of es3fTextureSpecificationTests.cpp at VK-GL-CTS
/// 93bca01, in order: the random cases index it.
const COLOR_FORMATS: [GLenum; 49] = [
    GL_RGBA32F,
    GL_RGBA32I,
    GL_RGBA32UI,
    GL_RGBA16F,
    GL_RGBA16I,
    GL_RGBA16UI,
    GL_RGBA8,
    GL_RGBA8I,
    GL_RGBA8UI,
    GL_SRGB8_ALPHA8,
    GL_RGB10_A2,
    GL_RGB10_A2UI,
    GL_RGBA4,
    GL_RGB5_A1,
    GL_RGBA8_SNORM,
    GL_RGB8,
    GL_RGB565,
    GL_R11F_G11F_B10F,
    GL_RGB32F,
    GL_RGB32I,
    GL_RGB32UI,
    GL_RGB16F,
    GL_RGB16I,
    GL_RGB16UI,
    GL_RGB8_SNORM,
    GL_RGB8I,
    GL_RGB8UI,
    GL_SRGB8,
    GL_RGB9_E5,
    GL_RG32F,
    GL_RG32I,
    GL_RG32UI,
    GL_RG16F,
    GL_RG16I,
    GL_RG16UI,
    GL_RG8,
    GL_RG8I,
    GL_RG8UI,
    GL_RG8_SNORM,
    GL_R32F,
    GL_R32I,
    GL_R32UI,
    GL_R16F,
    GL_R16I,
    GL_R16UI,
    GL_R8,
    GL_R8I,
    GL_R8UI,
    GL_R8_SNORM,
];

/// dEQP's `deRandom` (xorshift128).
struct DeRandom {
    x: u32,
    y: u32,
    z: u32,
    w: u32,
}

impl DeRandom {
    fn new(seed: u32) -> Self {
        DeRandom {
            x: (seed.wrapping_neg()) ^ 123_456_789,
            y: 362_436_069u32.wrapping_mul(seed),
            z: 521_288_629 ^ (seed >> 7),
            w: 88_675_123 ^ (seed << 3),
        }
    }
    fn next(&mut self) -> u32 {
        let t = self.x ^ (self.x << 11);
        self.x = self.y;
        self.y = self.z;
        self.z = self.w;
        self.w = (self.w ^ (self.w >> 19)) ^ (t ^ (t >> 8));
        self.w
    }
    /// `de::Random::getInt(min, max)`.
    fn int(&mut self, min: u32, max: u32) -> u32 {
        min + self.next() % (max - min + 1)
    }
}

/// `deStringHash` (the DT_GNU_HASH one).
fn string_hash(s: &str) -> u32 {
    s.bytes().fold(5381u32, |h, c| h.wrapping_mul(33).wrapping_add(u32::from(c)))
}

/// The internal format and size of random_teximage2d.cube_`n`.
fn random_cube_case(n: usize) -> (GLenum, u32) {
    let last = COLOR_FORMATS.len() as u32 - 1;
    let mut rnd = DeRandom::new(9);
    for _ in 0..10 {
        /* the 2D cases: format, width, height */
        rnd.int(0, last);
        rnd.int(2, 8);
        rnd.int(2, 8);
    }
    let mut pick = (0, 0);
    for _ in 0..=n {
        let f = rnd.int(0, last);
        let size = 1u32 << rnd.int(2, 8);
        pick = (COLOR_FORMATS[f as usize], size);
    }
    pick
}

/// `s_cubeMapFaces` of es3fTextureSpecificationTests.cpp: the GL target of
/// each `tcu::CubeFace` (-X, +X, -Y, +Y, -Z, +Z), the face numbers the
/// upload order holds.
const DEQP_FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
];

/// The (level, `tcu::CubeFace`) order the case uploads in: level-major pairs, shuffled
/// by `de::Random(deStringHash(name))`.
fn upload_order(name: &str, levels: u32) -> Vec<(u32, u32)> {
    let mut images: Vec<(u32, u32)> = (0..levels).flat_map(|l| (0..6).map(move |f| (l, f))).collect();
    let mut rnd = DeRandom::new(string_hash(name));
    for i in (1..images.len()).rev() {
        let j = rnd.int(0, i as u32) as usize;
        images.swap(i, j);
    }
    images
}

const SIZE: u32 = 8;
const LEVELS: u32 = 4;

#[test]
fn cube_7_is_an_8x8_rgba32i_cube_uploaded_out_of_order() {
    assert_eq!(random_cube_case(7), (GL_RGBA32I, SIZE));
    /* two neighbours, to show the pick is dEQP's sequence and not a fit */
    assert_eq!(random_cube_case(6), (GL_R32F, 64));
    assert_eq!(random_cube_case(8), (GL_RGB10_A2, 4));
    let order = upload_order("cube_7", LEVELS);
    assert_eq!(order.len(), 24);
    assert_eq!(&order[..4], &[(0, 3), (3, 5), (2, 4), (2, 2)], "the first images: a level-0 face, then the 1x1");
    assert_eq!(*order.last().unwrap(), (3, 2), "the last image is a 1x1 face");
    /* as the host run's log of the case shows it (VK-GL-CTS 93bca01):
     * POSITIVE_Y level 0 first, then POSITIVE_Z level 3 */
    assert_eq!(DEQP_FACES[order[0].1 as usize], GL_TEXTURE_CUBE_MAP_POSITIVE_Y);
    assert_eq!(DEQP_FACES[order[1].1 as usize], GL_TEXTURE_CUBE_MAP_POSITIVE_Z);
}

/* ---- the stand-in OSAL (as tests/es3_wide128_layers_gc.rs) -------------- */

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
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* owned tiled storage, before any texture has storage (issue #24) */
        yakogl::vivante::owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::owned::set_enabled(false);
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

/// dEQP's TextureCubeShader for an integer cube: a level, read by textureLod.
fn program() -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp isamplerCube;\n\
              uniform isamplerCube s;\nuniform float lod;\nout vec4 o;\n\
              void main() { o = vec4(textureLod(s, vec3(0.3, 0.5, 0.7), lod)); }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One quad sampling unit 0 with program `p`: the last kick's writes.
fn draw(p: GLuint) -> Vec<(u32, u32)> {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glUniform1f(glGetUniformLocation(p, c"lod".as_ptr()), 0.0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let stream = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "the quad produced no kick");
        p.kicks.last().cloned().unwrap()
    });
    writes(&stream)
}

/// The words of slot `slot`'s descriptor in the last kick, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

/* ---- the case ----------------------------------------------------------- */

fn align4(v: u32) -> u32 {
    (v + 3) & !3
}

/// Texel (x, y), channel c of `face` at `level`: distinct over the whole
/// texture, negative and positive (the case's random gradients span the
/// int32 range).
fn texel(level: u32, face: u32, x: u32, y: u32, c: u32) -> u32 {
    let h = (level + 1).wrapping_mul(0x9e37_79b1)
        ^ (face + 1).wrapping_mul(0x85eb_ca6b)
        ^ ((y * 16 + x) + 1).wrapping_mul(0xc2b2_ae35)
        ^ (c + 1).wrapping_mul(0x27d4_eb2f);
    h.rotate_left(c * 8 + level)
}

/// Byte offset of texel (x, y) in one plane of a `tw`-wide 4x4-tiled layer
/// of 8-byte texels.
fn tiled_at(x: u32, y: u32, tw: u32) -> u32 {
    ((y / 4) * (tw / 4) + x / 4) * 16 * 8 + (y % 4) * 4 * 8 + (x % 4) * 8
}

#[test]
fn cube_7_in_its_upload_order_is_two_complete_planes() {
    let (format, size) = random_cube_case(7);
    on_gc7000(|| {
        // SAFETY: plain GL calls; each image holds the texels of the level it names.
        unsafe {
            let mut t: GLuint = 0;
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_CUBE_MAP, t);
            for (level, deqp_face) in upload_order("cube_7", LEVELS) {
                let target = DEQP_FACES[deqp_face as usize];
                /* the copy's layer: GL's face order */
                let face = target - GL_TEXTURE_CUBE_MAP_POSITIVE_X;
                let s = (size >> level).max(1);
                let mut img = Vec::with_capacity((s * s * 16) as usize);
                for y in 0..s {
                    for x in 0..s {
                        for c in 0..4 {
                            img.extend(texel(level, face, x, y, c).to_le_bytes());
                        }
                    }
                }
                glTexImage2D(
                    target,
                    level as GLint,
                    format as GLint,
                    s as GLsizei,
                    s as GLsizei,
                    0,
                    GL_RGBA_INTEGER,
                    GL_INT,
                    img.as_ptr().cast(),
                );
                no_error(&format!("glTexImage2D level {level} face {face}"));
            }
            glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
            glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        }
        no_error("parameters");
        let stream = draw(program());
        let d0 = descriptor(&stream, 0).expect("a descriptor in slot 0");
        let d1 = descriptor(&stream, 1).expect("the companion descriptor in slot 1: RGBA32I is two planes");
        for (p, d) in [&d0, &d1].into_iter().enumerate() {
            assert_eq!(
                d[GC_TEXDESC_CONFIG0 as usize / 4],
                texdesc_type(GC_TEX_TYPE_CUBE_MAP) | texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                "plane {p}: a tiled cube"
            );
            assert_eq!(
                d[GC_TEXDESC_CONFIG1 as usize / 4] & 0x3f,
                rnndb("TEXTURE_FORMAT_EXT_G32R32I"),
                "plane {p}: G32R32I"
            );
            assert_eq!(
                d[GC_TEXDESC_SIZE as usize / 4],
                texdesc_size_width(size) | texdesc_size_height(size),
                "plane {p}: the level-0 size"
            );
            assert_eq!(
                d[GC_TEXDESC_BASELOD as usize / 4],
                texdesc_baselod_base(0) | texdesc_baselod_max(LEVELS - 1),
                "plane {p}: every level"
            );
        }
        /* owned tiled storage: a face is align4(s) rows of align16(s) texels of 8 bytes */
        let lay = yakogl::vivante::owned::layout_of(
            yakogl::backend::GLES_TEXTYPE_CUBE,
            yakogl::backend::GLES_TEXFMT_RGBA32I,
            size,
            size,
            6,
            LEVELS as u8,
        )
        .expect("an owned 128-bit cube layout");
        for l in 0..LEVELS {
            let s = (size >> l).max(1);
            let lv = lay.level[l as usize];
            let tw = lv.pitch / lay.plane_bpp();
            let layer = lv.pitch * align4(s);
            let (a0, a1) = (d0[texdesc_lod_addr(l) as usize / 4], d1[texdesc_lod_addr(l) as usize / 4]);
            assert_eq!(lv.layer_stride, layer, "level {l}: the owned face step");
            assert_eq!(a1, a0 + 6 * layer, "level {l}: plane 1 after the six faces of plane 0");
            for face in 0..6 {
                for y in 0..s {
                    for x in 0..s {
                        let at = u64::from(face * layer + tiled_at(x, y, tw));
                        let want: Vec<u32> = (0..4).map(|c| texel(l, face, x, y, c)).collect();
                        assert_eq!(
                            words_at(u64::from(a0) + at, 2),
                            want[..2],
                            "level {l} face {face} ({x}, {y}): R,G in plane 0"
                        );
                        assert_eq!(
                            words_at(u64::from(a1) + at, 2),
                            want[2..],
                            "level {l} face {face} ({x}, {y}): B,A in plane 1"
                        );
                    }
                }
            }
        }
    });
}
