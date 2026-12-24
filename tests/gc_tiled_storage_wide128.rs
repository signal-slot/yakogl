// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a texture of 64-bit or 128-bit texels is
//! one TILED resource this back end owns, with no linear copy and no tiled
//! twin (issue #24, docs/notes/gc-tiled-storage.md section 5 row 2;
//! docs/notes/gc-128bit-texture-sampling.md).
//!
//! With `vivante::owned::set_enabled(true)` an RGBA32F, RGBA32UI or RGBA16F
//! 2D texture of 13x6 texels and 3 levels (13x6, 6x3, 3x1: not a multiple of
//! 4 on either axis, so the tiles are padded) is laid out as
//! `vivante::owned::owned_layout` says: 16x4 padding, levels on 64 bytes,
//! the base on a page, and for a 128-bit texel two G32R32 planes a level
//! (R,G, then B,A). For each class this file checks that
//!
//! - a glTexImage2D of level 0, and a glTexStorage2D chain of 3 levels
//!   filled by glTexSubImage2D, then a glTexSubImage2D rectangle in level 0
//!   (and level 1), leave the whole storage equal to the texels tiled here
//!   from the source, in the test's own arithmetic, at the layout's offsets
//!   and in both planes, and zero in every padding byte (the expectation is
//!   not `owned::write_rect`'s);
//! - the descriptor of plane 0 and, for 128-bit texels, the companion of
//!   plane 1 give each level's address as the layout's level offset and its
//!   second-plane offset from the storage's base;
//! - no tiled copy is made: `carveout_cpu_bytes` (the counter every copy
//!   adds to, `yakogl_gc_fallback_stats`) does not move across the uploads
//!   and the draws, and no other allocation holds the texels.
//!
//! A chain grown by one glTexImage2D per level is not here: the GL core's
//! re-layout that keeps levels still copies the old storage as its linear
//! chain (vivante/owned.rs header), and a 13x6 wide level 0 comes out with
//! texels zeroed once level 1 is specified.
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_wide128
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA32UI};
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
use yakogl::vivante::mipmap::{yakogl_gc_fallback_stats, YakoglGcFallbackStats};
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

/* ---- the textures ------------------------------------------------------- */

/// One class of the file: what GL is told and what the storage holds.
struct Class {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    data_type: GLenum,
    texfmt: u8,
    /// Bytes a texel takes: 8 (one plane) or 16 (two).
    bpp: u32,
    sampler: &'static str,
}

const CLASSES: [Class; 3] = [
    Class {
        name: "RGBA32F",
        internal: GL_RGBA32F,
        format: GL_RGBA,
        data_type: GL_FLOAT,
        texfmt: GLES_TEXFMT_RGBA32F,
        bpp: 16,
        sampler: "sampler2D",
    },
    Class {
        name: "RGBA32UI",
        internal: GL_RGBA32UI,
        format: GL_RGBA_INTEGER,
        data_type: GL_UNSIGNED_INT,
        texfmt: GLES_TEXFMT_RGBA32UI,
        bpp: 16,
        sampler: "usampler2D",
    },
    Class {
        name: "RGBA16F",
        internal: GL_RGBA16F,
        format: GL_RGBA,
        data_type: GL_HALF_FLOAT,
        texfmt: GLES_TEXFMT_RGBA16F,
        bpp: 8,
        sampler: "sampler2D",
    },
];

/// Level 0 is 13x6: neither side a multiple of 4 (nor of the 16-texel
/// padding); level 1 is 6x3 and level 2 3x1.
const W: u32 = 13;
const H: u32 = 6;
/// Levels of the chain of [`Via::Storage`]; [`Via::Image`] specifies level 0 alone.
const LEVELS: u8 = 3;

fn level_size(l: u32) -> (u32, u32) {
    ((W >> l).max(1), (H >> l).max(1))
}

/// The bytes of texel (x, y) of level `l` in upload `salt`: they name all of
/// those, so a texel in the wrong place or from another upload is seen.
/// Finite floats and halves, and words an integer sampler takes as they
/// are; never all zero, so a texel is told from the padding.
fn texel(c: &Class, salt: u32, l: u32, x: u32, y: u32) -> Vec<u8> {
    let tag = salt * 8 + l;
    match (c.bpp, c.texfmt) {
        (8, _) => [tag, x, y, 0x2a].iter().flat_map(|v| ((0x3c00 + v) as u16).to_le_bytes()).collect(),
        (_, GLES_TEXFMT_RGBA32UI) => {
            [tag * 0x0101_0101 + 1, x * 0x1000_0001 + 7, y * 0x0100_0100 + 9, 0xdead_0000 | (tag << 8) | 0x42]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect()
        }
        _ => [tag, x, y, 42].iter().flat_map(|v| (1.0 + *v as f32).to_le_bytes()).collect(),
    }
}

/// The rectangle (`x`, `y`, `w`, `h`) of level `l` as GL takes it: rows of
/// `w` texels, back to back (GL_UNPACK_ALIGNMENT 1).
fn image(c: &Class, salt: u32, l: u32, (x, y, w, h): (u32, u32, u32, u32)) -> Vec<u8> {
    (0..h).flat_map(|j| (0..w).flat_map(move |i| texel(c, salt, l, x + i, y + j))).collect()
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of `bpp`-byte
/// texels: tiles row-major, a tile's texels row-major.
fn tiled_at(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// Round `v` up to a multiple of `a`.
fn align(v: u32, a: u32) -> u32 {
    v.div_ceil(a) * a
}

/// What the storage holds once every level was uploaded with the salt
/// `salt_of(level, x, y)` gives, laid out here from Mesa's `setup_miptree`
/// and not from the layout under test: a level `align(w, 16) x align(h, 4)`
/// padded, in rows of 8-byte (plane) texels for a 128-bit level, which is
/// twice that size; levels on 64 bytes; plane 1 half-way into the level;
/// zero in every padding byte. Returns the bytes, the offset of each level
/// and the size of one plane of it.
fn expected(c: &Class, levels_n: u8, salt_of: impl Fn(u32, u32, u32) -> u32) -> (Vec<u8>, Vec<(usize, usize)>) {
    let plane = c.bpp.min(8);
    let mut at = 0usize;
    let mut levels = Vec::new();
    let mut out = Vec::new();
    for l in 0..u32::from(levels_n) {
        let (lw, lh) = level_size(l);
        let (pw, ph) = (align(lw, 16), align(lh, 4));
        let plane_bytes = (pw * ph * plane) as usize;
        let size = plane_bytes * (c.bpp / plane) as usize;
        at = at.next_multiple_of(64);
        levels.push((at, plane_bytes));
        out.resize(at + size, 0);
        for y in 0..lh {
            for x in 0..lw {
                let px = texel(c, salt_of(l, x, y), l, x, y);
                let o = at + tiled_at(x, y, pw, plane);
                out[o..o + plane as usize].copy_from_slice(&px[..plane as usize]);
                if c.bpp == 16 {
                    out[o + plane_bytes..o + plane_bytes + 8].copy_from_slice(&px[8..]);
                }
            }
        }
        at += size;
    }
    (out, levels)
}

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

fn fallback_cpu_bytes() -> u64 {
    let mut s = YakoglGcFallbackStats::default();
    // SAFETY: a valid out-parameter.
    assert_eq!(unsafe { yakogl_gc_fallback_stats(&mut s) }, 0);
    s.carveout_cpu_bytes
}

/// `got` is `want`, or say where they first differ (the arrays are too long to print).
fn same(what: &str, got: &[u8], want: &[u8]) {
    assert_eq!(got.len(), want.len(), "{what}: length");
    if let Some(i) = (0..got.len()).find(|i| got[*i] != want[*i]) {
        let n = (got.len() - i).min(16);
        panic!("{what}: byte {i} differs: got {:02x?}, want {:02x?}", &got[i..i + n], &want[i..i + n]);
    }
}

/// A glTexSubImage2D of `rect` of level `l` with `salt`'s texels.
fn sub_image(c: &Class, salt: u32, l: u32, rect: (u32, u32, u32, u32)) {
    let (x, y, w, h) = rect;
    let img = image(c, salt, l, rect);
    // SAFETY: plain GL call; `img` holds the rectangle's texels.
    unsafe {
        glTexSubImage2D(
            GL_TEXTURE_2D,
            l as GLint,
            x as GLint,
            y as GLint,
            w as GLsizei,
            h as GLsizei,
            c.format,
            c.data_type,
            img.as_ptr().cast(),
        )
    };
    no_error(&format!("glTexSubImage2D of level {l}"));
}

/// How the storage comes to be.
#[derive(Clone, Copy, PartialEq)]
enum Via {
    /// glTexStorage2D of [`LEVELS`] levels, then a glTexSubImage2D of each
    /// level whole: the chain is allocated once.
    Storage,
    /// glTexImage2D of level 0 alone.
    Image,
}

impl Via {
    fn levels(self) -> u8 {
        match self {
            Via::Storage => LEVELS,
            Via::Image => 1,
        }
    }
}

/// Make the texture on unit 0 and upload every level with salt 0. Returns
/// the storage the uploads allocated: its GPU address and size.
fn upload(c: &Class, via: Via, bytes: usize) -> (u64, usize) {
    let before = allocations();
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let mut name: GLuint = 0;
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, name);
        match via {
            Via::Storage => {
                glTexStorage2D(GL_TEXTURE_2D, GLsizei::from(LEVELS), c.internal, W as GLsizei, H as GLsizei);
                no_error("glTexStorage2D");
            }
            Via::Image => {
                let img = image(c, 0, 0, (0, 0, W, H));
                glTexImage2D(
                    GL_TEXTURE_2D,
                    0,
                    c.internal as GLint,
                    W as GLsizei,
                    H as GLsizei,
                    0,
                    c.format,
                    c.data_type,
                    img.as_ptr().cast(),
                );
                no_error("glTexImage2D");
            }
        }
    }
    if via == Via::Storage {
        for l in 0..u32::from(LEVELS) {
            let (lw, lh) = level_size(l);
            sub_image(c, 0, l, (0, 0, lw, lh));
        }
    }
    // SAFETY: plain GL calls.
    unsafe {
        let mip = if via == Via::Storage { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, mip as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    }
    no_error("texture");
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "{}: one allocation of the layout's {bytes} bytes: {new:x?}", c.name);
    new[0]
}

/// One quad that samples the texture on unit 0: the last kick's writes.
fn draw(c: &Class) -> Vec<(u32, u32)> {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let (prec, out) = match c.sampler {
        "usampler2D" => ("highp usampler2D", "uvec4"),
        _ => ("highp sampler2D", "vec4"),
    };
    let fs = format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform {prec} s;\nout {out} o;\nvoid main() {{ o = texture(s, vec2(0.3, 0.5)); }}\n"
    );
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{}: link failed", c.name);
        glViewport(0, 0, 64, 64);
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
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

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The words of slot `slot`'s descriptor in the last kick, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

/// Does the storage of `c` hold the uploads (and the sub-image) at the
/// bytes the test tiled, are the descriptors the layout's, and was no copy
/// made?
fn check(c: &Class, via: Via) {
    let n = via.levels();
    /* the layout under test agrees with the one computed here */
    let (_, lv0) = expected(c, n, |_, _, _| 0);
    let layout: Layout = owned::owned_layout(Kind::Tex2D, c.bpp, W, H, 1, n, owned::PAD_X).expect("a layout");
    assert_eq!(layout.align, 4096, "{}: a wide texture starts on a page", c.name);
    let bytes = layout.bytes as usize;
    for (l, (off, plane)) in lv0.iter().enumerate() {
        assert_eq!(layout.level[l].off as usize, *off, "{}: level {l}'s offset", c.name);
        let p1 = layout.second_plane_offset(l as u8);
        assert_eq!(p1.map(|p| p as usize), (c.bpp == 16).then_some(*plane), "{}: level {l}'s second plane", c.name);
    }
    assert_eq!(expected(c, n, |_, _, _| 0).0.len(), bytes, "{}: the storage's size", c.name);

    let copied0 = fallback_cpu_bytes();
    let (gpu, size) = upload(c, via, bytes);
    assert_eq!(gpu % 4096, 0, "{}: the storage is on a page", c.name);
    assert!(size >= bytes, "{}: the allocation holds the layout's bytes", c.name);
    same(
        &format!("{}: the storage after the uploads is the source, tiled", c.name),
        &read_gpu(gpu, bytes),
        &expected(c, n, |_, _, _| 0).0,
    );

    /* a rectangle cut by tiles on both axes of level 0, and one of level 1 */
    let subs: Vec<(u32, (u32, u32, u32, u32))> =
        [(0u32, (1u32, 1u32, 9u32, 4u32)), (1, (2, 0, 4, 3))].into_iter().filter(|(l, _)| *l < u32::from(n)).collect();
    for &(l, rect) in &subs {
        sub_image(c, 1, l, rect);
    }
    let salt_of = |l: u32, x: u32, y: u32| {
        u32::from(
            subs.iter().any(|&(sl, (rx, ry, rw, rh))| sl == l && x >= rx && x < rx + rw && y >= ry && y < ry + rh),
        )
    };
    let (want, levels) = expected(c, n, salt_of);
    same(&format!("{}: the storage after the sub-images", c.name), &read_gpu(gpu, bytes), &want);

    /* the draw: plane 0's descriptor and plane 1's companion */
    let stream = draw(c);
    let d = descriptor(&stream, 0).unwrap_or_else(|| panic!("{}: a descriptor in slot 0", c.name));
    let word = |d: &[u32], reg: u32| d[reg as usize / 4];
    assert_eq!(
        word(&d, GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
        texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "{}: ADDRESSING TILED",
        c.name
    );
    let pitch0 = align(W, 16) * c.bpp.min(8);
    assert_eq!(word(&d, GC_TEXDESC_LINEAR_STRIDE), pitch0, "{}: LINEAR_STRIDE: level 0's padded row", c.name);
    assert_eq!(word(&d, GC_TEXDESC_SLICE), pitch0 * align(H, 4), "{}: SLICE: level 0's plane", c.name);
    let others: Vec<Vec<u32>> = (1..32).filter_map(|s| descriptor(&stream, s)).collect();
    for (l, (off, plane)) in levels.iter().enumerate() {
        let a0 = u64::from(word(&d, texdesc_lod_addr(l as u32)));
        assert_eq!(a0, gpu + *off as u64, "{}: plane 0's level {l}: in the storage, at the offset", c.name);
        assert_eq!(a0 % 64, 0, "{}: level {l} on 64 bytes", c.name);
        if c.bpp == 16 {
            let a1 = u64::from(word(&others[0], texdesc_lod_addr(l as u32)));
            assert_eq!(a1, a0 + *plane as u64, "{}: plane 1's level {l}: half-way into the level", c.name);
        }
    }
    if c.bpp == 16 {
        assert_eq!(others.len(), 1, "{}: one companion slot", c.name);
        assert_eq!(word(&others[0], GC_TEXDESC_CONFIG0), word(&d, GC_TEXDESC_CONFIG0), "{}: companion CONFIG0", c.name);
        assert_eq!(word(&others[0], GC_TEXDESC_SLICE), word(&d, GC_TEXDESC_SLICE), "{}: companion SLICE", c.name);
    } else {
        assert!(others.is_empty(), "{}: no other sampler slot is programmed", c.name);
    }

    /* no tiled copy: the counter every copy adds to did not move, the
     * storage is as it was, and no other allocation holds the first tile
     * row of level 0 (a copy at either padding starts with it) */
    assert_eq!(fallback_cpu_bytes(), copied0, "{}: the uploads and the draw made no tiled copy", c.name);
    same(&format!("{}: the storage after the draw", c.name), &read_gpu(gpu, bytes), &want);
    let key = &want[..(4 * c.bpp.min(8)) as usize];
    for (a, n) in allocations() {
        if a == gpu {
            continue;
        }
        assert!(
            !read_gpu(a, n).windows(key.len()).any(|w| w == key),
            "{}: the allocation at 0x{a:x} ({n} bytes) holds the texture's texels: a copy",
            c.name
        );
    }
    /* and a second draw: still none */
    let again = descriptor(&draw(c), 0).expect("a descriptor in slot 0");
    assert_eq!(again, d, "{}: the second draw's descriptor", c.name);
    assert_eq!(fallback_cpu_bytes(), copied0, "{}: the second draw made no tiled copy", c.name);
    same(&format!("{}: the storage after the second draw", c.name), &read_gpu(gpu, bytes), &want);
}

/// A chain of 3 levels, allocated by glTexStorage2D, written by glTexSubImage2D.
#[test]
fn an_rgba32f_chain_is_uploaded_as_two_tiled_planes() {
    on_gc7000(|| check(&CLASSES[0], Via::Storage));
}

#[test]
fn an_rgba32ui_chain_is_uploaded_as_two_tiled_planes() {
    on_gc7000(|| check(&CLASSES[1], Via::Storage));
}

#[test]
fn an_rgba16f_chain_is_uploaded_as_one_tiled_plane_on_a_page() {
    on_gc7000(|| check(&CLASSES[2], Via::Storage));
}

/// Level 0 by glTexImage2D.
#[test]
fn an_rgba32f_teximage_is_two_tiled_planes() {
    on_gc7000(|| check(&CLASSES[0], Via::Image));
}

#[test]
fn an_rgba32ui_teximage_is_two_tiled_planes() {
    on_gc7000(|| check(&CLASSES[1], Via::Image));
}

#[test]
fn an_rgba16f_teximage_is_one_tiled_plane_on_a_page() {
    on_gc7000(|| check(&CLASSES[2], Via::Image));
}
