// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): immutable textures (glTexStorage2D and
//! glTexStorage3D) of the owned classes live in one 4x4-tiled owned resource
//! and keep every texel (issue #24, docs/notes/gc-tiled-storage.md).
//!
//! With `vivante::owned::set_enabled(true)` the textures made here are a
//! cube with full mips, an RGBA32F 2D texture of 3 levels, an NPOT 13x9
//! RGBA16F one, a 2D array of 5 layers with mips and an 8x5x6 3D texture with
//! mips. Each is filled only by glTexSubImage2D/3D, level by level, in
//! partial rectangles (the later ones overwriting the earlier). The test
//! checks that
//!
//! - the owned layout holds as many levels as the immutable texture has;
//! - the whole storage is the texels 4x4-tiled at the layout's offsets and
//!   zero in the padding, and `read_texels` gives every texel of every level
//!   and layer back;
//! - glGenerateMipmap on an immutable cube keeps its storage, its level
//!   count and level 0;
//! - a draw that reads level 2 programs that level's address in the storage.
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_texstorage
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    owned_layout, read_texels, GlesTextureBind, TexelRect, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8,
    GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE,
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

/* ---- the textures ------------------------------------------------------- */

/// One texture of a class: what GL is told and what the storage holds.
#[derive(Clone, Copy)]
struct Tex {
    /// Tells the textures of this file apart in their texels.
    id: u32,
    target: GLenum,
    kind: Kind,
    type_: u8,
    internal: GLenum,
    format: GLenum,
    data_type: GLenum,
    texfmt: u8,
    bpp: u32,
    w: u32,
    h: u32,
    /// An array's layers or a 3D texture's depth; 1 otherwise.
    layers: u32,
    /// The levels glTexStorage* is asked for.
    levels: u8,
    /// The levels the store holds: the whole chain of the base size, as the
    /// GL core keeps one (`chain_levels`); the asked levels are its first.
    stored: u8,
    sampler: &'static str,
    coord: &'static str,
}

impl Tex {
    fn layout(&self) -> Layout {
        owned::owned_layout(self.kind, self.bpp, self.w, self.h, self.layers, self.stored, owned::PAD_X)
            .expect("a layout")
    }
}

/// Layers level `l` of `t` holds: six faces, the array's layers, a volume's
/// halving depth.
fn level_layers(t: &Tex, l: u32) -> u32 {
    match t.kind {
        Kind::Cube => 6,
        Kind::Array2D => t.layers,
        Kind::Tex3D => (t.layers >> l).max(1),
        Kind::Tex2D => 1,
    }
}

fn level_size(t: &Tex, l: u32) -> (u32, u32) {
    ((t.w >> l).max(1), (t.h >> l).max(1))
}

/// The bytes of texel (x, y) of layer `layer` of level `l` of `t` in upload
/// `salt`: they name all of those, so a texel in the wrong place or from
/// another upload is seen. Finite floats and halves, which no conversion
/// touches; never all zero, so a texel is told from the padding.
fn texel(t: &Tex, salt: u32, l: u32, layer: u32, x: u32, y: u32) -> Vec<u8> {
    let tag = t.id * 64 + salt * 32 + l * 8 + layer;
    match t.bpp {
        1 => vec![((tag * 29 + y * 8 + x) % 255 + 1) as u8],
        4 => vec![tag as u8, (x + 1) as u8, (y + 1) as u8, 0xa5],
        8 => [tag, x, y, 0x2a].iter().flat_map(|v| ((0x3c00 + v) as u16).to_le_bytes()).collect(),
        _ => [tag, x, y, 42].iter().flat_map(|v| (1.0 + *v as f32).to_le_bytes()).collect(),
    }
}

/// The rectangle (`x`, `y`, `w`, `h`) of one layer as GL takes it: rows of
/// `w` texels, back to back (GL_UNPACK_ALIGNMENT 1).
fn image(t: &Tex, salt: u32, l: u32, layer: u32, (x, y, w, h): (u32, u32, u32, u32)) -> Vec<u8> {
    (0..h).flat_map(|j| (0..w).flat_map(move |i| texel(t, salt, l, layer, x + i, y + j))).collect()
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of `bpp`-byte
/// texels: tiles row-major, a tile's texels row-major.
fn tiled_at(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// What the storage of `t` holds once every level and layer was uploaded
/// with the salt `salt_of(level, layer, x, y)` gives: each texel tiled in
/// its layer at the layout's offset, a 128-bit texel's halves in the level's
/// two planes, and zero in every padding byte.
fn expected(t: &Tex, salt_of: impl Fn(u32, u32, u32, u32) -> u32) -> Vec<u8> {
    let layout = t.layout();
    let mut out = vec![0u8; layout.bytes as usize];
    for l in 0..u32::from(t.levels) {
        let lv = &layout.level[l as usize];
        let (lw, lh) = level_size(t, l);
        assert_eq!((lv.width, lv.height, lv.layers), (lw, lh, level_layers(t, l)), "level {l} of the layout");
        for layer in 0..lv.layers {
            let at = lv.off as usize + (layer * lv.layer_stride) as usize;
            for y in 0..lh {
                for x in 0..lw {
                    let px = texel(t, salt_of(l, layer, x, y), l, layer, x, y);
                    match layout.second_plane_offset(l as u8) {
                        Some(p1) => {
                            let o = at + tiled_at(x, y, lv.padded_width, 8);
                            out[o..o + 8].copy_from_slice(&px[..8]);
                            out[o + p1 as usize..o + p1 as usize + 8].copy_from_slice(&px[8..]);
                        }
                        None => {
                            let o = at + tiled_at(x, y, lv.padded_width, t.bpp);
                            out[o..o + px.len()].copy_from_slice(&px);
                        }
                    }
                }
            }
        }
    }
    out
}

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}
static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The words of slot `slot`'s descriptor in the last kick, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

const fn full_chain(w: u32, h: u32, kind: Kind, layers: u32) -> u8 {
    let mut m = if w > h { w } else { h };
    if matches!(kind, Kind::Tex3D) && layers > m {
        m = layers;
    }
    (32 - m.leading_zeros()) as u8
}

const fn tex(id: u32, kind: Kind, internal: GLenum, w: u32, h: u32, layers: u32, levels: u8) -> Tex {
    let (target, type_, sampler, coord) = match kind {
        Kind::Cube => (GL_TEXTURE_CUBE_MAP, GLES_TEXTYPE_CUBE, "samplerCube", "vec3(0.3, 0.5, 0.7)"),
        Kind::Array2D => (GL_TEXTURE_2D_ARRAY, GLES_TEXTYPE_2D_ARRAY, "sampler2DArray", "vec3(0.3, 0.5, 1.0)"),
        Kind::Tex3D => (GL_TEXTURE_3D, GLES_TEXTYPE_3D, "sampler3D", "vec3(0.3, 0.5, 0.7)"),
        Kind::Tex2D => (GL_TEXTURE_2D, GLES_TEXTYPE_2D, "sampler2D", "vec2(0.3, 0.5)"),
    };
    let (format, data_type, texfmt, bpp) = match internal {
        GL_RGBA8 => (GL_RGBA, GL_UNSIGNED_BYTE, GLES_TEXFMT_RGBA8, 4),
        GL_RGBA16F => (GL_RGBA, GL_HALF_FLOAT, GLES_TEXFMT_RGBA16F, 8),
        _ => (GL_RGBA, GL_FLOAT, GLES_TEXFMT_RGBA32F, 16),
    };
    Tex {
        id,
        target,
        kind,
        type_,
        internal,
        format,
        data_type,
        texfmt,
        bpp,
        w,
        h,
        layers,
        levels,
        stored: full_chain(w, h, kind, layers),
        sampler,
        coord,
    }
}

const CUBE: Tex = tex(1, Kind::Cube, GL_RGBA8, 16, 16, 1, 5);
/// The three levels of a 4x3 texture are its whole chain; a 10x6 one has a fourth.
const WIDE128: Tex = tex(2, Kind::Tex2D, GL_RGBA32F, 4, 3, 1, 3);
const WIDE128_SHORT: Tex = tex(6, Kind::Tex2D, GL_RGBA32F, 10, 6, 1, 3);
const NPOT: Tex = tex(3, Kind::Tex2D, GL_RGBA16F, 13, 9, 1, 4);
const ARRAY: Tex = tex(4, Kind::Array2D, GL_RGBA8, 12, 8, 5, 4);
const VOLUME: Tex = tex(5, Kind::Tex3D, GL_RGBA8, 8, 5, 6, 4);

/// The rectangles each level and layer is filled by, in order: the later
/// overwrites the earlier. Salt 0 is the first fill, 1 the overlay.
fn fills(t: &Tex, l: u32) -> Vec<(u32, (u32, u32, u32, u32))> {
    let (w, h) = level_size(t, l);
    let cut = (w / 3).max(1).min(w);
    let mut v = vec![(0, (0, 0, cut, h))];
    if cut < w {
        v.push((0, (cut, 0, w - cut, h)));
    }
    /* an overlay cut by tiles on every side */
    if w > 2 && h > 2 {
        v.push((1, (1, 1, w - 2, h - 2)));
    }
    v
}

/// The salt of the last fill that covers texel (x, y) of level `l`.
fn salt_of(t: &Tex, l: u32, x: u32, y: u32) -> u32 {
    fills(t, l)
        .iter()
        .rev()
        .find(|(_, (rx, ry, rw, rh))| x >= *rx && x < rx + rw && y >= *ry && y < ry + rh)
        .map(|f| f.0)
        .expect("every texel is filled")
}

fn sub_image(t: &Tex, salt: u32, l: u32, layer: u32, rect: (u32, u32, u32, u32)) {
    let (x, y, w, h) = rect;
    let img = image(t, salt, l, layer, rect);
    let (xi, yi, wi, hi, li) = (x as GLint, y as GLint, w as GLsizei, h as GLsizei, l as GLint);
    // SAFETY: plain GL calls; `img` holds the rectangle's texels.
    unsafe {
        match t.kind {
            Kind::Tex2D => glTexSubImage2D(t.target, li, xi, yi, wi, hi, t.format, t.data_type, img.as_ptr().cast()),
            Kind::Cube => glTexSubImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer,
                li,
                xi,
                yi,
                wi,
                hi,
                t.format,
                t.data_type,
                img.as_ptr().cast(),
            ),
            Kind::Array2D | Kind::Tex3D => glTexSubImage3D(
                t.target,
                li,
                xi,
                yi,
                layer as GLint,
                wi,
                hi,
                1,
                t.format,
                t.data_type,
                img.as_ptr().cast(),
            ),
        }
    }
    no_error(&format!("sub-image of level {l} layer {layer}"));
}

/// glTexStorage2D/3D for `t` on a new texture bound to unit 0.
fn storage(t: &Tex) -> GLuint {
    let (w, h, n) = (t.w as GLsizei, t.h as GLsizei, GLsizei::from(t.levels));
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        match t.kind {
            Kind::Tex2D | Kind::Cube => glTexStorage2D(t.target, n, t.internal, w, h),
            Kind::Array2D | Kind::Tex3D => glTexStorage3D(t.target, n, t.internal, w, h, t.layers as GLsizei),
        }
        let mip = if t.levels > 1 { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(t.target, GL_TEXTURE_MIN_FILTER, mip as GLint);
        glTexParameteri(t.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(t.target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(t.target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    }
    no_error("glTexStorage");
    name
}

/// The storage the GL core holds for texture `name`: the binding the texel
/// hooks name it by, and the level count it keeps.
fn bind_of(t: &Tex, name: GLuint) -> (GlesTextureBind, u8) {
    let c = yakogl::gl::context::current().expect("a current context");
    let slot = yakogl::gl::names::slot_of(c, yakogl::gl::names::Kind::Texture, name).expect("a texture name");
    let o = c.texture_object(slot).expect("a texture object");
    assert!(o.mem.gpu != 0, "the texture has storage");
    let cpu = with_platform(|p| p.allocs[&o.mem.gpu].mem.as_ptr() as *const c_void);
    let b = GlesTextureBind {
        format: t.texfmt,
        type_: t.type_,
        layers: if t.kind == Kind::Cube { 6 } else { t.layers as u16 },
        base_gpu: o.mem.gpu,
        cpu,
        width: t.w,
        height: t.h,
        bytes: o.mem.size as u32,
        mip_levels: o.chain_levels,
        owned: 1,
        ..GlesTextureBind::ZERO
    };
    (b, o.chain_levels)
}

/// Every texel of every level and layer through `read_texels`, each
/// compared with `want(level, layer, x, y)`.
fn check_texels(t: &Tex, b: &GlesTextureBind, want: impl Fn(u32, u32, u32, u32) -> Vec<u8>) {
    for l in 0..u32::from(t.levels) {
        let (lw, lh) = level_size(t, l);
        for layer in 0..level_layers(t, l) {
            let mut got = vec![0xeeu8; (lw * lh * t.bpp) as usize];
            let r = TexelRect { level: l as u8, layer, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
            // SAFETY: `got` holds lh rows of lw texels; `b` names the live storage.
            unsafe { read_texels(b, &r, got.as_mut_ptr(), lw * t.bpp) };
            let want = &want;
            let texels: Vec<u8> = (0..lh).flat_map(|y| (0..lw).flat_map(move |x| want(l, layer, x, y))).collect();
            assert_eq!(got, texels, "read_texels: level {l} layer {layer} of texture {}", t.id);
        }
    }
}

/// Make `t` immutable, fill it by glTexSubImage only and check everything.
fn check(t: &Tex) {
    let name = storage(t);
    for l in 0..u32::from(t.levels) {
        for layer in 0..level_layers(t, l) {
            for (salt, rect) in fills(t, l) {
                sub_image(t, salt, l, layer, rect);
            }
        }
    }
    let (b, chain_levels) = bind_of(t, name);
    let layout = t.layout();
    assert_eq!(chain_levels, t.stored, "the GL core keeps the chain of the base size");
    assert!(chain_levels >= t.levels, "the store holds every immutable level");
    let hook = owned_layout(t.type_, t.texfmt, t.w, t.h, if t.kind == Kind::Cube { 6 } else { t.layers }, chain_levels)
        .expect("the texture is owned");
    assert_eq!(hook.levels, chain_levels, "the owned layout's level count is the store's");
    assert_eq!(hook.bytes, layout.bytes, "the owned layout's size");
    assert_eq!(b.bytes, layout.bytes, "the allocation is the layout's size");
    let want = expected(t, |l, _, x, y| salt_of(t, l, x, y));
    assert_eq!(read_gpu(b.base_gpu, layout.bytes as usize), want, "the storage, tiled at the layout's offsets");
    check_texels(t, &b, |l, layer, x, y| texel(t, salt_of(t, l, x, y), l, layer, x, y));
}

#[test]
fn an_immutable_cube_with_full_mips_keeps_every_texel_in_owned_storage() {
    on_gc7000(|| check(&CUBE));
}

#[test]
fn an_immutable_rgba32f_2d_texture_of_three_levels_keeps_every_texel() {
    on_gc7000(|| check(&WIDE128));
}

/// Three levels asked of a size whose chain has four: the store holds the
/// four, and the three asked are as uploaded.
#[test]
fn an_immutable_rgba32f_texture_asked_fewer_levels_than_its_chain_keeps_the_asked_ones() {
    on_gc7000(|| {
        assert_eq!((WIDE128_SHORT.levels, WIDE128_SHORT.stored), (3, 4));
        check(&WIDE128_SHORT);
    });
}

#[test]
fn an_immutable_npot_rgba16f_texture_keeps_every_texel() {
    on_gc7000(|| check(&NPOT));
}

#[test]
fn an_immutable_2d_array_of_five_layers_keeps_every_texel() {
    on_gc7000(|| check(&ARRAY));
}

#[test]
fn an_immutable_3d_texture_keeps_every_texel_of_its_halving_depth() {
    on_gc7000(|| check(&VOLUME));
}

/// One call of glTexSubImage3D that fills every layer of a level of an
/// array, and of the volume, lands in each layer.
#[test]
fn one_sub_image_over_all_layers_lands_in_every_layer() {
    on_gc7000(|| {
        for t in [ARRAY, VOLUME] {
            let name = storage(&t);
            let l = 1u32;
            let (lw, lh) = level_size(&t, l);
            let n = level_layers(&t, l);
            let img: Vec<u8> = (0..n).flat_map(|k| image(&t, 2, l, k, (0, 0, lw, lh))).collect();
            // SAFETY: a plain GL call; `img` holds n layers of the level.
            unsafe {
                glTexSubImage3D(
                    t.target,
                    l as GLint,
                    0,
                    0,
                    0,
                    lw as GLsizei,
                    lh as GLsizei,
                    n as GLsizei,
                    t.format,
                    t.data_type,
                    img.as_ptr().cast(),
                )
            };
            no_error("glTexSubImage3D over all layers");
            let (b, _) = bind_of(&t, name);
            for layer in 0..n {
                let mut got = vec![0u8; (lw * lh * t.bpp) as usize];
                let r = TexelRect { level: l as u8, layer, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
                // SAFETY: `got` holds the level's rows.
                unsafe { read_texels(&b, &r, got.as_mut_ptr(), lw * t.bpp) };
                assert_eq!(got, image(&t, 2, l, layer, (0, 0, lw, lh)), "texture {} layer {layer}", t.id);
            }
        }
    });
}

/// One quad that samples `t` on unit 0 at level `lod`: the last kick's writes.
fn draw_lod(t: &Tex, lod: u32) -> Vec<(u32, u32)> {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {} s;\nout vec4 o;\nvoid main() {{ o = textureLod(s, {}, {lod}.0); }}\n",
        t.sampler, t.coord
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
        assert_eq!(ok, 1, "link failed");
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

/// A draw that reads level 2 of each immutable texture programs the
/// descriptor of its owned storage: TILED, every level's address in the
/// storage at the layout's offset (level 2's among them), and no tiled copy.
#[test]
fn a_draw_that_reads_level_2_samples_the_owned_storage() {
    /* a context of its own each: the texels of two textures must not meet in the no-copy scan */
    for t in [CUBE, WIDE128, NPOT, ARRAY, VOLUME] {
        on_gc7000(|| {
            let name = storage(&t);
            for l in 0..u32::from(t.levels) {
                for layer in 0..level_layers(&t, l) {
                    sub_image(&t, 0, l, layer, (0, 0, level_size(&t, l).0, level_size(&t, l).1));
                }
            }
            let (b, _) = bind_of(&t, name);
            let layout = t.layout();
            let stream = draw_lod(&t, 2);
            let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
            let word = |reg: u32| d[reg as usize / 4];
            assert_eq!(
                word(GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
                texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                "texture {}: ADDRESSING TILED",
                t.id
            );
            for l in 0..u32::from(t.levels) {
                assert_eq!(
                    u64::from(word(texdesc_lod_addr(l))),
                    b.base_gpu + u64::from(layout.level[l as usize].off),
                    "texture {}: level {l}'s address",
                    t.id
                );
            }
            /* no allocation but the texture's holds its first tile row of level 0 */
            let want = expected(&t, |_, _, _, _| 0);
            let key = &want[..(4 * layout.plane_bpp()) as usize];
            for (a, size) in allocations() {
                if a != b.base_gpu {
                    assert!(
                        !read_gpu(a, size).windows(key.len()).any(|w| w == key),
                        "texture {}: the allocation at 0x{a:x} ({size} bytes; the texture is at 0x{:x}, {} bytes) holds the texels: a tiled copy",
                        t.id, b.base_gpu, b.bytes
                    );
                }
            }
            assert_eq!(
                read_gpu(b.base_gpu, layout.bytes as usize),
                expected(&t, |_, _, _, _| 0),
                "texture {}: the storage after the draw",
                t.id
            );
        });
    }
}

/// glGenerateMipmap on an immutable cube: the storage, its level count and
/// level 0 stay; the levels above 0 stay where the layout puts them (the
/// host OSAL runs no GPU, so their pixels are the board's).
#[test]
fn generate_mipmap_on_an_immutable_cube_keeps_the_storage_and_level_0() {
    on_gc7000(|| {
        let t = CUBE;
        let name = storage(&t);
        for face in 0..6 {
            let (w, h) = level_size(&t, 0);
            sub_image(&t, 0, 0, face, (0, 0, w, h));
        }
        let (b, n0) = bind_of(&t, name);
        let allocs0 = allocations();
        // SAFETY: plain GL calls on the bound cube.
        unsafe {
            glGenerateMipmap(t.target);
            glFinish();
        }
        no_error("glGenerateMipmap");
        let (b1, n1) = bind_of(&t, name);
        assert_eq!((b1.base_gpu, b1.bytes, n1), (b.base_gpu, b.bytes, n0), "the storage and level count are kept");
        assert_eq!(n1, t.levels, "the immutable level count");
        assert!(
            allocations().iter().filter(|a| !allocs0.contains(a)).all(|a| a.0 != b.base_gpu),
            "the texture is not reallocated"
        );
        /* level 0 is as uploaded, in every face */
        for face in 0..6 {
            let (w, h) = level_size(&t, 0);
            let mut got = vec![0u8; (w * h * t.bpp) as usize];
            let r = TexelRect { level: 0, layer: face, x: 0, y: 0, w, h, ..Default::default() };
            // SAFETY: `got` holds the level's rows.
            unsafe { read_texels(&b1, &r, got.as_mut_ptr(), w * t.bpp) };
            assert_eq!(got, image(&t, 0, 0, face, (0, 0, w, h)), "face {face} of level 0");
        }
        /* and a draw reads the chain's level 2 from the same storage */
        let layout = t.layout();
        let stream = draw_lod(&t, 2);
        let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
        for l in 0..u32::from(t.levels) {
            assert_eq!(
                u64::from(d[texdesc_lod_addr(l) as usize / 4]),
                b.base_gpu + u64::from(layout.level[l as usize].off),
                "level {l}'s address"
            );
        }
    });
}
