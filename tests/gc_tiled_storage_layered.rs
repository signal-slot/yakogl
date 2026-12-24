// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a mipmapped 3D texture and a 2D array
//! texture are one TILED resource this back end owns, with no linear copy
//! and no tiled twin (issue #24, docs/notes/gc-tiled-storage.md section 5;
//! the twin's LOD addresses are tests/es3_tex3d_lod_addr_gc.rs).
//!
//! With `vivante::owned::set_enabled(true)` an RGBA8 texture of
//!
//! - a 3D 13x9x5 with its full chain (13x9x5, 6x4x2, 3x2x1, 1x1x1),
//! - a 2D array 17x6 of 4 layers with its full chain (17x6, 8x3, 4x1, 2x1,
//!   1x1; 4 layers a level)
//!
//! is laid out as `vivante::owned::owned_layout` says: 16x4 padding, levels
//! on 64 bytes, the base on 64 bytes, a 3D level holding `max(depth >> l, 1)`
//! slices. For each of them, and for a glTexImage3D of level 0 followed by a
//! glTexSubImage3D box that crosses layers (of both targets), this file
//! checks that
//!
//! - every texel of every level and layer sits at
//!   `owned::Layout::layer_offset(level, layer)` and is tiled as this file's
//!   own arithmetic says (4x4 tiles, row-major, in rows padded to 16
//!   texels), the bytes outside the texels being zero; the offsets
//!   themselves are also worked out here from Mesa's `setup_miptree` rule
//!   and compared with the layout's;
//! - the descriptor of the draw (`vivante::owned_desc`) gives the base, each
//!   level's offset (LOD_ADDR) and the layout's layer stride (SLICE) and
//!   padded row (LINEAR_STRIDE): that it matches the layout is all that is
//!   asserted of the layer step under HALIGN SIXTEEN, which is not measured
//!   (from Mesa; docs/notes/gc-tiled-storage.md);
//! - no tiled copy is made: `carveout_cpu_bytes` (the counter every copy
//!   adds to, `yakogl_gc_fallback_stats`) does not move across the uploads
//!   and the draws, and no other allocation holds the texels.
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say. A chain grown by one glTexImage3D per level is not here (the GL
//! core's re-layout that keeps levels still copies the old storage as its
//! linear chain, vivante/owned.rs header).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_layered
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
use yakogl::vivante::mipmap::{yakogl_gc_fallback_stats, YakoglGcFallbackStats};
use yakogl::vivante::owned::{self, Kind};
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

/// Texels are RGBA8: 4 bytes.
const BPP: u32 = 4;

/// One texture of the file.
#[derive(Clone, Copy)]
struct Shape {
    name: &'static str,
    target: GLenum,
    /// `Kind::Array2D` or `Kind::Tex3D`.
    kind: Kind,
    w: u32,
    h: u32,
    /// Array layers, or the 3D depth.
    layers: u32,
    levels: u8,
}

const TEX3D: Shape =
    Shape { name: "3D 13x9x5", target: GL_TEXTURE_3D, kind: Kind::Tex3D, w: 13, h: 9, layers: 5, levels: 4 };
const ARRAY: Shape = Shape {
    name: "2D array 17x6x4",
    target: GL_TEXTURE_2D_ARRAY,
    kind: Kind::Array2D,
    w: 17,
    h: 6,
    layers: 4,
    levels: 5,
};

impl Shape {
    /// Texels and layers of level `l`.
    fn level(&self, l: u32) -> (u32, u32, u32) {
        let d = if self.kind == Kind::Tex3D { (self.layers >> l).max(1) } else { self.layers };
        ((self.w >> l).max(1), (self.h >> l).max(1), d)
    }
}

/// Round `v` up to a multiple of `a`.
fn align(v: u32, a: u32) -> u32 {
    v.div_ceil(a) * a
}

/// The bytes of texel (x, y) of layer `z` of level `l` in upload `salt`:
/// they name all of those, so a texel in the wrong place or from another
/// upload is seen; never all zero, so a texel is told from the padding.
fn texel(salt: u32, l: u32, z: u32, x: u32, y: u32) -> [u8; 4] {
    [(x + 1) as u8, (y + 1) as u8, (((z + 1) << 4) | (l + 1)) as u8, 0xa0 | salt as u8]
}

/// The box (x, y, z, w, h, d) of level `l` as GL takes it: rows of `w`
/// texels, back to back (GL_UNPACK_ALIGNMENT 1), `h` rows a layer.
fn image(salt: u32, l: u32, (x, y, z, w, h, d): (u32, u32, u32, u32, u32, u32)) -> Vec<u8> {
    let mut v = Vec::new();
    for k in 0..d {
        for j in 0..h {
            for i in 0..w {
                v.extend(texel(salt, l, z + k, x + i, y + j));
            }
        }
    }
    v
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer: tiles
/// row-major, a tile's texels row-major.
fn tiled_at(x: u32, y: u32, tw: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * BPP) as usize
}

/// What the storage holds once the texels were uploaded with the salt
/// `salt_of(level, layer, x, y)` gives, laid out here from Mesa's
/// `setup_miptree` and not from the layout under test: a level
/// `align(w, 16) x align(h, 4)` padded, one layer `pitch * padded_h` bytes,
/// a 3D level's slices each on that stride and the next level on
/// `align(size, 64) * depth` (a 2D array's layers share one level size
/// `layers * stride`); zero in every padding byte. Returns the bytes and,
/// per level, its offset and layer stride.
fn expected(s: &Shape, levels_n: u8, salt_of: impl Fn(u32, u32, u32, u32) -> u32) -> (Vec<u8>, Vec<(usize, usize)>) {
    let mut at = 0usize;
    let mut levels = Vec::new();
    let mut out = Vec::new();
    for l in 0..u32::from(levels_n) {
        let (lw, lh, ld) = s.level(l);
        let (pw, ph) = (align(lw, 16), align(lh, 4));
        let stride = (pw * ph * BPP) as usize;
        /* the level's size: all the array's layers, or one 3D slice */
        let (size, slices) = if s.kind == Kind::Tex3D { (stride, ld as usize) } else { (stride * ld as usize, 1) };
        at = at.next_multiple_of(64);
        levels.push((at, stride));
        out.resize(at + size.next_multiple_of(64) * slices, 0);
        for z in 0..ld {
            let layer_at = at + z as usize * if s.kind == Kind::Tex3D { size.next_multiple_of(64) } else { stride };
            for y in 0..lh {
                for x in 0..lw {
                    let o = layer_at + tiled_at(x, y, pw);
                    out[o..o + 4].copy_from_slice(&texel(salt_of(l, z, x, y), l, z, x, y));
                }
            }
        }
        at += size.next_multiple_of(64) * slices;
    }
    out.resize(at, 0);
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

type Box3 = (u32, u32, u32, u32, u32, u32);

/// A glTexSubImage3D of `b` of level `l` with `salt`'s texels.
fn sub_image(s: &Shape, salt: u32, l: u32, b: Box3) {
    let (x, y, z, w, h, d) = b;
    let img = image(salt, l, b);
    // SAFETY: plain GL call; `img` holds the box's texels.
    unsafe {
        glTexSubImage3D(
            s.target,
            l as GLint,
            x as GLint,
            y as GLint,
            z as GLint,
            w as GLsizei,
            h as GLsizei,
            d as GLsizei,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            img.as_ptr().cast(),
        )
    };
    no_error(&format!("glTexSubImage3D of level {l}"));
}

/// How the storage comes to be.
#[derive(Clone, Copy, PartialEq)]
enum Via {
    /// glTexStorage3D of the whole chain, then a glTexSubImage3D of each
    /// level whole.
    Storage,
    /// glTexImage3D of level 0 alone.
    Image,
}

/// Make the texture on unit 0 and upload every level with salt 0. Returns
/// the storage the uploads allocated: its GPU address and size.
fn upload(s: &Shape, via: Via, levels: u8, bytes: usize) -> (u64, usize) {
    let before = allocations();
    let (w, h, d) = s.level(0);
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let mut name: GLuint = 0;
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(s.target, name);
        match via {
            Via::Storage => {
                glTexStorage3D(s.target, GLsizei::from(levels), GL_RGBA8, w as GLsizei, h as GLsizei, d as GLsizei);
                no_error("glTexStorage3D");
            }
            Via::Image => {
                let img = image(0, 0, (0, 0, 0, w, h, d));
                glTexImage3D(
                    s.target,
                    0,
                    GL_RGBA8 as GLint,
                    w as GLsizei,
                    h as GLsizei,
                    d as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    img.as_ptr().cast(),
                );
                no_error("glTexImage3D");
            }
        }
    }
    if via == Via::Storage {
        for l in 0..u32::from(levels) {
            let (lw, lh, ld) = s.level(l);
            sub_image(s, 0, l, (0, 0, 0, lw, lh, ld));
        }
    }
    // SAFETY: plain GL calls.
    unsafe {
        let mip = if via == Via::Storage { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(s.target, GL_TEXTURE_MIN_FILTER, mip as GLint);
        glTexParameteri(s.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(s.target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(s.target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    }
    no_error("texture");
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "{}: one allocation of the layout's {bytes} bytes: {new:x?}", s.name);
    new[0]
}

/// One quad that samples the texture on unit 0: the last kick's writes.
fn draw(s: &Shape) -> Vec<(u32, u32)> {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let (prec, coord) = if s.kind == Kind::Tex3D {
        ("highp sampler3D", "vec3(0.3, 0.5, 0.5)")
    } else {
        ("highp sampler2DArray", "vec3(0.3, 0.5, 1.0)")
    };
    let fs = format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform {prec} s;\nout vec4 o;\nvoid main() {{ o = texture(s, {coord}); }}\n"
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
        assert_eq!(ok, 1, "{}: link failed", s.name);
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

/// Does the storage of `s` hold the uploads (and the sub-image box) at the
/// bytes the test tiled, are the descriptors the layout's, and was no copy
/// made? `levels` levels, the box `sub` of level 0 after the uploads.
fn check(s: &Shape, via: Via, sub: Option<Box3>) {
    let n = if via == Via::Storage { s.levels } else { 1 };
    /* the layout under test agrees with the one computed here */
    let (want0, lv0) = expected(s, n, |_, _, _, _| 0);
    let layout = owned::owned_layout(s.kind, BPP, s.w, s.h, s.layers, n, owned::PAD_X).expect("a layout");
    assert_eq!(layout.align, 64, "{}: an RGBA8 texture starts on 64 bytes", s.name);
    let bytes = layout.bytes as usize;
    assert_eq!(want0.len(), bytes, "{}: the storage's size", s.name);
    for (l, (off, stride)) in lv0.iter().enumerate() {
        let lv = &layout.level[l];
        assert_eq!(lv.off as usize, *off, "{}: level {l}'s offset", s.name);
        assert_eq!(lv.layer_stride as usize, *stride, "{}: level {l}'s layer stride", s.name);
        assert_eq!(lv.layers, s.level(l as u32).2, "{}: level {l}'s layers", s.name);
        assert_eq!(layout.layer_offset(l as u8, 0), *off, "{}: level {l}'s first layer", s.name);
    }

    let copied0 = fallback_cpu_bytes();
    let (gpu, size) = upload(s, via, n, bytes);
    assert_eq!(gpu % 64, 0, "{}: the storage is on 64 bytes", s.name);
    assert!(size >= bytes, "{}: the allocation holds the layout's bytes", s.name);
    same(&format!("{}: the storage after the uploads is the source, tiled", s.name), &read_gpu(gpu, bytes), &want0);

    /* a box cut by tiles on both axes and crossing layers, then the bytes
     * of every layer at layer_offset */
    if let Some(b) = sub {
        sub_image(s, 1, 0, b);
    }
    let salt_of = |l: u32, z: u32, x: u32, y: u32| match sub {
        Some((bx, by, bz, bw, bh, bd)) => {
            u32::from(l == 0 && x >= bx && x < bx + bw && y >= by && y < by + bh && z >= bz && z < bz + bd)
        }
        None => 0,
    };
    let (want, _) = expected(s, n, salt_of);
    let stored = read_gpu(gpu, bytes);
    same(&format!("{}: the storage after the sub-image", s.name), &stored, &want);
    for l in 0..n {
        let (lw, lh, ld) = s.level(u32::from(l));
        let pw = align(lw, 16);
        for z in 0..ld {
            let at = layout.layer_offset(l, z);
            for (x, y) in [(0, 0), (lw - 1, lh - 1), (lw / 2, lh / 2), (lw - 1, 0)] {
                let o = at + tiled_at(x, y, pw);
                let t = texel(salt_of(u32::from(l), z, x, y), u32::from(l), z, x, y);
                assert_eq!(
                    &stored[o..o + 4],
                    &t,
                    "{}: texel ({x},{y}) of layer {z} of level {l} at layer_offset",
                    s.name
                );
            }
        }
    }

    /* the draw: the descriptor's words are the layout's */
    let stream = draw(s);
    let d = descriptor(&stream, 0).unwrap_or_else(|| panic!("{}: a descriptor in slot 0", s.name));
    let word = |reg: u32| d[reg as usize / 4];
    assert_eq!(
        word(GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
        texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "{}: ADDRESSING TILED",
        s.name
    );
    assert_eq!(
        word(GC_TEXDESC_LINEAR_STRIDE),
        layout.level[0].pitch,
        "{}: LINEAR_STRIDE: level 0's padded row",
        s.name
    );
    assert_eq!(word(GC_TEXDESC_LINEAR_STRIDE), align(s.w, 16) * BPP, "{}: LINEAR_STRIDE as padded here", s.name);
    assert_eq!(word(GC_TEXDESC_SLICE), layout.level[0].layer_stride, "{}: SLICE: the layout's layer stride", s.name);
    for (l, (off, _)) in lv0.iter().enumerate() {
        let a = u64::from(word(texdesc_lod_addr(l as u32)));
        assert_eq!(a, gpu + layout.level[l].off as u64, "{}: LOD_ADDR({l}) is the layout's", s.name);
        assert_eq!(a, gpu + *off as u64, "{}: LOD_ADDR({l}) is Mesa's rule", s.name);
        assert_eq!(a % 64, 0, "{}: level {l} on 64 bytes", s.name);
    }
    assert!(descriptor(&stream, 1).is_none(), "{}: no companion slot for 4-byte texels", s.name);

    /* no tiled copy: the counter every copy adds to did not move, the
     * storage is as it was, and no other allocation holds level 0's first
     * tile row of layer 0 */
    assert_eq!(fallback_cpu_bytes(), copied0, "{}: the uploads and the draw made no tiled copy", s.name);
    same(&format!("{}: the storage after the draw", s.name), &read_gpu(gpu, bytes), &want);
    let key = &want[..16];
    for (a, n) in allocations() {
        if a == gpu {
            continue;
        }
        assert!(
            !read_gpu(a, n).windows(key.len()).any(|w| w == key),
            "{}: the allocation at 0x{a:x} ({n} bytes) holds the texture's texels: a copy",
            s.name
        );
    }
    let again = descriptor(&draw(s), 0).expect("a descriptor in slot 0");
    assert_eq!(again, d, "{}: the second draw's descriptor", s.name);
    assert_eq!(fallback_cpu_bytes(), copied0, "{}: the second draw made no tiled copy", s.name);
}

#[test]
fn a_mipmapped_3d_texture_is_tiled_slice_by_slice_with_its_lod_addresses() {
    on_gc7000(|| check(&TEX3D, Via::Storage, None));
}

#[test]
fn a_mipmapped_2d_array_is_tiled_layer_by_layer_with_its_layer_stride() {
    on_gc7000(|| check(&ARRAY, Via::Storage, None));
}

/// glTexImage3D, then a box of 9x5 texels at (1,1) across layers 1..4 of a
/// 3D texture (depth 5): cut by tiles on both axes.
#[test]
fn a_3d_teximage_and_a_subimage_box_across_slices() {
    on_gc7000(|| check(&TEX3D, Via::Image, Some((1, 1, 1, 9, 5, 3))));
}

#[test]
fn a_2d_array_teximage_and_a_subimage_box_across_layers() {
    on_gc7000(|| check(&ARRAY, Via::Image, Some((2, 1, 1, 11, 4, 3))));
}
